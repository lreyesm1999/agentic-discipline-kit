"""Shadow mode (ADK3-210): ask v2 and another control plane the same, and list what differs.

    python scripts/assurance_shadow.py PROJECT [--all] [--part 1/4] [--report FILE] -- adk-mcp

Both read the control store of PROJECT; v2 stays the authority. Only operations v2 calls
read-only are asked, and the run fails if the store changed meanwhile. The questions come
from the records of the store, so a real project asks about its own tasks and knowledge.

The report names operations, arguments and the place of each difference, never the content.
Exit codes: 0 every answer is the same, 1 some differ, 2 the comparison could not be made.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections import Counter
from collections.abc import Iterator
from itertools import combinations
from pathlib import Path
from random import Random
from typing import Any

from agentic_discipline.control.api import LOCAL_ONLY, READ_ONLY
from agentic_discipline.control.mcp import Session
from agentic_discipline.control.plane import Plane

# It describes the Python installation, so there is nothing to compare it with.
NOT_COMPARED = {"doctor"}
SAMPLE = 200
BUDGETS = (1, 4_000, 32_000, 1_000_000)
MAX_LISTED = 100
PLAN_KEYS = {
    "objective",
    "scope",
    "out_of_scope",
    "requirements",
    "acceptance",
    "dependencies",
    "boundaries",
    "context",
    "verification",
    "required_evidence",
    "rollback",
    "definition_of_done",
    "risk",
    "budget",
}

Question = tuple[str, dict[str, Any]]


class Server:
    """An MCP server on stdio, asked one question at a time."""

    def __init__(self, command: list[str], project: Path) -> None:
        self.process = subprocess.Popen(
            [*command, str(project)], stdin=subprocess.PIPE, stdout=subprocess.PIPE
        )

    def ask(self, message: dict[str, Any]) -> Any:
        assert self.process.stdin is not None and self.process.stdout is not None
        self.process.stdin.write(json.dumps(message).encode() + b"\n")
        self.process.stdin.flush()
        if "id" not in message:
            return None
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError(f"The server ended while answering {message['method']}")
        response = json.loads(line)
        if not isinstance(response, dict) or response.get("id") != message["id"]:
            raise RuntimeError(f"The answer to {message['method']} is not a response to it")
        return response

    def close(self) -> None:
        # The pipes are closed too: the server ends with its input.
        self.process.communicate(timeout=30)


def questions(plane: Plane, limit: int | None) -> Iterator[Question]:
    """Everything worth asking about the records there are; `limit` of each kind of record."""
    store = plane.store
    random = Random(0)

    def some(items: list[Any]) -> list[Any]:
        return items if limit is None or len(items) <= limit else random.sample(items, limit)

    for name in (
        "status",
        "work_next",
        "get_ready_tasks",
        "task_list",
        "knowledge_health",
        "timeline",
        "assurance_status",
        "assurance_debt",
        "assurance_registry",
        "assurance_integrity",
        "query_knowledge",
    ):
        yield name, {}
    yield "timeline", {"limit": 5}

    contracts = {task["id"]: task for task in store.list("task")}
    tasks = sorted(contracts)
    for task in some(tasks):
        for name in ("readiness", "assurance_status", "assurance_plan", "assurance_debt"):
            yield name, {"task_id": task}
        for budget in BUDGETS:
            yield "get_context", {"task_id": task, "budget": budget}
        yield "timeline", {"identifier": task}
        # The contract of a task is a plan that passed; without a part, one that does not.
        plan = {k: contracts[task][k] for k in sorted(PLAN_KEYS & contracts[task].keys())}
        yield "plan_audit", {"plan": plan}
        yield "plan_audit", {"plan": {k: plan[k] for k in list(plan)[1:]}}
    for left, right in some(list(combinations(tasks, 2))):
        yield "parallel_safety", {"left": left, "right": right}
    for obligation in some(sorted(item["id"] for item in store.list("obligation"))):
        yield "assurance_explain", {"obligation_id": obligation}

    entities = sorted(store.list("entity"), key=lambda entity: str(entity["id"]))
    for entity in some(entities):
        for name in ("knowledge_show", "knowledge_history", "impact_analysis"):
            yield name, {"identifier": entity["id"]}
        yield "query_knowledge", {"text": entity["name"], "historical": True, "limit": 20}
    for version in range(0, store.knowledge_version + 1, max(1, store.knowledge_version // 5)):
        yield "query_knowledge", {"at_version": version, "limit": 50}

    # A record that does not exist is an answer too.
    for name, key in (
        ("readiness", "task_id"),
        ("get_context", "task_id"),
        ("assurance_plan", "task_id"),
        ("assurance_explain", "obligation_id"),
        ("knowledge_show", "identifier"),
        ("impact_analysis", "identifier"),
    ):
        yield name, {key: "missing"}


def difference(left: Any, right: Any, where: str = "$") -> str | None:
    """The first place where two JSON values differ; 1, 1.0 and true are three values."""
    if type(left) is not type(right):
        return where
    if isinstance(left, dict):
        if left.keys() != right.keys():
            return f"{where}.{min(left.keys() ^ right.keys())}"
        pairs = ((left[key], right[key], f"{where}.{key}") for key in left)
    elif isinstance(left, list):
        if len(left) != len(right):
            return f"{where}[{min(len(left), len(right))}]"
        pairs = ((a, b, f"{where}[{i}]") for i, (a, b) in enumerate(zip(left, right, strict=True)))
    else:
        return None if left == right else where
    return next((found for a, b, place in pairs if (found := difference(a, b, place))), None)


def answer(response: Any) -> Any:
    """What a response says: the verdict of the operation, or why there is none."""
    if "result" not in response:
        return {"error": response["error"]}
    result = response["result"]
    return {
        "isError": result["isError"],
        "value": json.loads(result["content"][0]["text"]),
    }


def state(plane: Plane) -> tuple[Any, ...]:
    row = plane.store.db.execute("SELECT max(seq), count(*) FROM events").fetchone()
    return (*row, plane.store.knowledge_version, plane.store.db.total_changes)


def share(text: str) -> tuple[int, int]:
    number, _, parts = text.partition("/")
    if not 1 <= int(number) <= int(parts):
        raise ValueError(text)
    return int(number), int(parts)


def compare(
    project: Path, command: list[str], limit: int | None, part: tuple[int, int] = (1, 1)
) -> dict[str, Any]:
    asked: Counter[str] = Counter()
    refused: Counter[str] = Counter()
    differences: list[dict[str, Any]] = []
    with Plane(project) as plane:
        before = state(plane)
        everything = list(questions(plane, limit))
        # Some operations are much slower than others, so every part gets some of each.
        Random(0).shuffle(everything)
        session, server = Session(plane), Server(command, project)
        try:
            opening = {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {}}
            for message in (
                {"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": opening},
                {"jsonrpc": "2.0", "method": "notifications/initialized"},
            ):
                session.receive(message)
                server.ask(message)
            for number, (name, arguments) in enumerate(everything[part[0] - 1 :: part[1]], 1):
                if name not in READ_ONLY or name in LOCAL_ONLY:
                    raise RuntimeError(f"{name} is not read-only")
                message = {
                    "jsonrpc": "2.0",
                    "id": number,
                    "method": "tools/call",
                    "params": {"name": name, "arguments": arguments},
                }
                asked[name] += 1
                expected = answer(session.receive(message))
                refused[name] += expected.get("isError", True)
                place = difference(expected, answer(server.ask(message)))
                if place:
                    differences.append({"operation": name, "arguments": arguments, "at": place})
        finally:
            server.close()
        if state(plane) != before:
            raise RuntimeError("The store changed during the comparison; run it again")
    if not asked:
        raise RuntimeError("This part has no questions, so nothing was compared")
    never = READ_ONLY - LOCAL_ONLY - asked.keys()
    return {
        "part": f"{part[0]}/{part[1]}",
        "asked": dict(sorted(asked.items())),
        "refused_by_v2": dict(sorted((+refused).items())),
        "not_asked": sorted(never),
        "not_compared": sorted(NOT_COMPARED),
        "total": asked.total(),
        "differences": len(differences),
        "listed": differences[:MAX_LISTED],
    }


def main(arguments: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Compare another control plane with v2")
    parser.add_argument("project", type=Path)
    parser.add_argument("--all", action="store_true", help="ask about every record, not a sample")
    parser.add_argument(
        "--part", type=share, default=(1, 1), metavar="I/N", help="ask only this part of N"
    )
    parser.add_argument("--report", type=Path, help="write the report here as well")
    parser.add_argument("server", nargs="+", help="the command of the server, after --")
    options = parser.parse_args(arguments)
    try:
        report = compare(
            options.project, options.server, None if options.all else SAMPLE, options.part
        )
    except (RuntimeError, OSError, ValueError, KeyError, subprocess.TimeoutExpired) as error:
        print(f"assurance_shadow: {error}", file=sys.stderr)
        return 2
    text = json.dumps(report, indent=2, ensure_ascii=False)
    if options.report:
        options.report.write_text(text + "\n", encoding="utf-8")
    print(text)
    return 1 if report["differences"] else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
