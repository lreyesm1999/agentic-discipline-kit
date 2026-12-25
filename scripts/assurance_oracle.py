#!/usr/bin/env python3
"""Differential oracle for the Rust assurance core (ADK3-210).

Reads a JSON array of requests on stdin and writes a JSON array of answers, one per
request, computed by the v2 Python runtime itself (`agentic_discipline.control`).
`crates/assurance/tests/differential.rs` generates the requests and compares the
answers with the Rust port. Nothing here decides a verdict; it only calls v2.

Requests (`op`):
  relative_path  {value}                              -> {path} | {error}
  encode         {value}                              -> {encoded}
  safe_data      {value}                              -> {ok: true} | {error}
  transition     {from, to, reason, active_run}       -> {state} | {error}
  ready          {from, blocker, approved}            -> {state} | {error}
  claims         {subject_lifecycle, claims, readiness} -> {steps, final[, readiness]}
  tables         {}                                   -> {authorities, transitions}
  mcp_catalogue  {}                                   -> {tools: [{name, schema, read_only, local_only}]}
  python_symbols {count, seed}                        -> {files: [{text, symbols or null}]}
  mcp            {lines}                              -> {output: [response lines]}
  store          {path, clock, script}                -> {results, snapshot}
  store_read     {path}                               -> {snapshot} | {error}
  plane          {root, files, clock, script}         -> {seeded, results, tables, audit}
                 (see assurance_plane_oracle.py)

The `mcp` op runs the real v2 `mcp.serve` loop over the given lines with `api.call`
replaced by a deterministic stub, so only the protocol layer is compared: a tool call
whose arguments hold `fail` raises ControlError("TOOL_REFUSED", "refused <name>"), one
holding `crash` raises KeyError("crash"), any other echoes {"tool", "arguments"}.

The `store` op opens (creating if needed) the v2 `Store` at `path`, with `time.time()`
replaced by `clock.start + n * clock.step` and `uid(prefix)` by `prefix-<n as 32 hex>`, runs
the `script` (see `run_step`) and answers with each step's result and a `snapshot` of
everything v2 reads back. `store_read` answers the snapshot of an existing database.
`crates/assurance-store/tests/cross_runtime.rs` runs the same script and snapshot in Rust.
"""

from __future__ import annotations

import io
import json
import sqlite3
import sys
import tempfile
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from functools import partial
from pathlib import Path
from types import SimpleNamespace
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from assurance_plane_oracle import corpus_symbols, plane_script

from agentic_discipline.control import mcp
from agentic_discipline.control import store as store_module
from agentic_discipline.control.api import LOCAL_ONLY, READ_ONLY, SCHEMAS
from agentic_discipline.control.contracts import (
    AUTHORITIES,
    TRANSITIONS,
    ControlError,
    encode,
    relative_path,
    safe_data,
)
from agentic_discipline.control.plane import Plane, adopt
from agentic_discipline.control.store import Store

UNIT = ["python", "-B", "test_app.py"]
UNAPPROVED = ["python", "-B", "unapproved.py"]


def contract(command: list[str], requirements: list[str]) -> dict[str, Any]:
    return {
        "objective": "Verify value",
        "scope": ["app.py", "test_app.py"],
        "out_of_scope": ["deployment"],
        "requirements": requirements,
        "acceptance": ["Value is one"],
        "dependencies": [],
        "boundaries": ["value API"],
        "context": [],
        "verification": [{"kind": "unit", "command": command, "acceptance": [0]}],
        "required_evidence": ["unit"],
        "rollback": "Revert app.py",
        "definition_of_done": "Current proof and checkpoint",
        "risk": "LOW",
        "budget": {
            "max_runtime": 30,
            "max_retries": 2,
            "max_files": 2,
            "max_lines": 100,
            "max_external_calls": 0,
            "max_cost": 0,
        },
    }


# The name `mcp` imported from `api`; replacing it keeps the comparison on the protocol.
PATCHED = "call"


def stub_call(
    plane: Plane, name: str, args: dict[str, Any], *, local: bool = False
) -> dict[str, Any]:
    if args.get("fail"):
        raise ControlError("TOOL_REFUSED", f"refused {name}")
    if args.get("crash"):
        raise KeyError("crash")
    return {"tool": name, "arguments": args}


def mcp_session(plane: Plane, lines: list[str]) -> dict[str, Any]:
    original = getattr(mcp, PATCHED)
    setattr(mcp, PATCHED, stub_call)
    try:
        destination = io.StringIO()
        source = io.StringIO("".join(lines), newline="")
        mcp.serve(plane, source, destination)
    finally:
        setattr(mcp, PATCHED, original)
    return {"output": destination.getvalue().splitlines()}


@contextmanager
def deterministic_store(clock: dict[str, float]) -> Iterator[None]:
    """Replaces the two inputs `store.py` takes from the world, then restores them."""
    ticks = iter(range(1 << 62))
    ids = iter(range(1 << 62))
    replaced = {
        "time": SimpleNamespace(time=lambda: clock["start"] + next(ticks) * clock["step"]),
        "uid": lambda prefix: f"{prefix}-{next(ids):032x}",
    }
    originals = {name: getattr(store_module, name) for name in replaced}
    for name, value in replaced.items():
        setattr(store_module, name, value)
    try:
        yield
    finally:
        for name, value in originals.items():
            setattr(store_module, name, value)


class RolledBack(Exception):
    """Raised inside a scripted transaction marked `fail`."""


def store_outcome(action: Callable[[], Any]) -> dict[str, Any]:
    try:
        return {"ok": action()}
    except ControlError as error:
        return {"error": error.code}
    except sqlite3.Error:
        return {"error": "SQLITE"}


def run_step(store: Store, step: dict[str, Any]) -> dict[str, Any]:
    """One scripted call. `tx` runs `steps` in one transaction and rolls back when `fail`."""
    kind = step["do"]
    if kind == "tx":
        results: list[dict[str, Any]] = []
        try:
            with store.transaction():
                results.extend(run_step(store, inner) for inner in step["steps"])
                if step["fail"]:
                    raise RolledBack
        except RolledBack:
            return {"error": "ROLLED_BACK", "steps": results}
        except ControlError as error:
            return {"error": error.code, "steps": results}
        return {"ok": results}
    actions: dict[str, Callable[[], Any]] = {
        "put": lambda: store.put(
            step["kind"], step["data"], expected=step["expected"], actor=step["actor"]
        ),
        "event": lambda: store.event(step["actor"], step["action"], step["data"]),
        "bump": store.bump,
        "get": lambda: store.get(step["id"], step["kind"]),
        "list": lambda: store.list(step["kind"]),
        "history": lambda: store.history(step["id"]),
        "entities_at": lambda: store.entities_at(step["version"]),
        "timeline": lambda: store.timeline(step["id"], step["limit"]),
        "audit": store.audit,
        "knowledge_version": lambda: store.knowledge_version,
    }
    return store_outcome(actions[kind])


def rows(store: Store, sql: str) -> list[dict[str, Any]]:
    return [dict(row) for row in store.db.execute(sql)]


# The actors the generated scripts use; the snapshot filters the timeline by each.
ACTORS = ("local", "agent", "E1")


def snapshot(store: Store) -> dict[str, Any]:
    """Everything v2 reads back from a database, plus its raw tables."""
    ids = [row["id"] for row in rows(store, "SELECT id FROM records ORDER BY id")]
    kinds = [row["kind"] for row in rows(store, "SELECT DISTINCT kind FROM records ORDER BY kind")]
    return {
        "schema_version": store.schema_version,
        "knowledge_version": store.knowledge_version,
        "audit": store_outcome(store.audit),
        "records": [store.get(i) for i in ids],
        "history": [store.history(i) for i in ids],
        "lists": [store.list(k) for k in kinds],
        "entities_at": [store.entities_at(v) for v in range(store.knowledge_version + 1)],
        "timeline": store.timeline(None, 1000),
        "by_actor": [store.timeline(actor, 1000) for actor in ACTORS],
        "tables": {
            table: rows(store, f"SELECT * FROM {table} ORDER BY rowid")
            for table in ("meta", "records", "revisions", "events", "search")
        },
    }


def store_script(request: dict[str, Any]) -> dict[str, Any]:
    with deterministic_store(request["clock"]), Store(Path(request["path"]), create=True) as store:
        results = [run_step(store, step) for step in request["script"]]
        return {"results": results, "snapshot": snapshot(store)}


def store_read(request: dict[str, Any]) -> dict[str, Any]:
    try:
        with Store(Path(request["path"])) as store:
            return {"snapshot": snapshot(store)}
    except ControlError as error:
        return {"error": error.code}


def outcome(action: Callable[[], Any]) -> tuple[bool, Any]:
    try:
        return True, action()
    except ControlError as error:
        return False, error.code


def state_answer(action: Callable[[], dict[str, Any]]) -> dict[str, Any]:
    ok, value = outcome(action)
    return {"state": value["state"]} if ok else {"error": value}


class Oracle:
    def __init__(self, plane: Plane) -> None:
        self.plane = plane
        plane.approve_command(UNIT)
        self.subjects = 0

    def force(self, task_id: str, **fields: Any) -> None:
        with self.plane.store.transaction():
            current = self.plane.store.get(task_id, "task")
            self.plane.store.put("task", {**current, **fields}, expected=current["version"])

    def task(self, command: list[str], requirements: list[str] | None = None) -> str:
        return str(self.plane.create_task(contract(command, requirements or []))["id"])

    def transition(self, request: dict[str, Any]) -> dict[str, Any]:
        task_id = self.task(UNIT)
        self.force(
            task_id,
            state=request["from"],
            active_run="run-oracle" if request["active_run"] else None,
        )
        return state_answer(
            lambda: self.plane.transition(task_id, request["to"], request["reason"])
        )

    def ready(self, request: dict[str, Any]) -> dict[str, Any]:
        task_id = self.task(UNIT if request["approved"] else UNAPPROVED)
        self.force(task_id, state=request["from"], blocker=request["blocker"], active_run=None)
        return state_answer(lambda: self.plane.ready(task_id))

    def claims(self, request: dict[str, Any]) -> dict[str, Any]:
        self.subjects += 1
        subject = self.plane.knowledge.apply(
            [
                {
                    "graph": "requirement",
                    "type": "requirement",
                    "name": f"Subject {self.subjects}",
                    "source_ref": "brief.md",
                    "authority": "human",
                    "confidence": 1,
                    "observation": "DECLARED",
                    "lifecycle": request["subject_lifecycle"],
                }
            ],
            self.plane.store.knowledge_version,
            "seed",
        )["entities"][0]
        task_id = self.task(UNIT, [subject["id"]]) if request["readiness"] else None
        steps: list[dict[str, Any]] = []
        created: list[str] = []
        for claim in request["claims"]:
            data = {"subject": subject["id"], **claim}
            ok, value = outcome(partial(self.plane.knowledge.claim, data))
            if ok:
                created.append(value["id"])
                steps.append({"disposition": value["disposition"]})
            else:
                steps.append({"error": value})
        answer: dict[str, Any] = {
            "steps": steps,
            "final": [self.plane.store.get(i, "claim")["disposition"] for i in created],
        }
        if task_id is not None:
            answer["readiness"] = self.plane.readiness(task_id)["status"]
        return answer

    def answer(self, request: dict[str, Any]) -> dict[str, Any]:
        op = request["op"]
        if op == "relative_path":
            ok, value = outcome(lambda: relative_path(request["value"]))
            return {"path": value} if ok else {"error": value}
        if op == "encode":
            return {"encoded": encode(request["value"])}
        if op == "safe_data":
            ok, value = outcome(lambda: safe_data(request["value"]))
            return {"ok": True} if ok else {"error": value}
        if op == "transition":
            return self.transition(request)
        if op == "ready":
            return self.ready(request)
        if op == "claims":
            return self.claims(request)
        if op == "tables":
            return {
                "authorities": AUTHORITIES,
                "transitions": {k: sorted(v) for k, v in TRANSITIONS.items()},
            }
        if op == "mcp_catalogue":
            return {
                "tools": [
                    {
                        "name": name,
                        "schema": specification,
                        "read_only": name in READ_ONLY,
                        "local_only": name in LOCAL_ONLY,
                    }
                    for name, specification in SCHEMAS.items()
                ]
            }
        if op == "python_symbols":
            return corpus_symbols(request["count"], request["seed"])
        if op == "mcp":
            return mcp_session(self.plane, request["lines"])
        if op == "store":
            return store_script(request)
        if op == "store_read":
            return store_read(request)
        if op == "plane":
            return plane_script(request)
        raise ValueError(f"unknown op {op!r}")


def run(requests: list[dict[str, Any]]) -> list[dict[str, Any]]:
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        (root / "app.py").write_text("value = 1\n", encoding="utf-8")
        (root / "test_app.py").write_text("import app\n", encoding="utf-8")
        adopt(root)
        with Plane(root) as plane:
            oracle = Oracle(plane)
            answers = []
            for request in requests:
                try:
                    answers.append(oracle.answer(request))
                except Exception as error:  # a crash is an answer the port must see
                    answers.append({"exception": type(error).__name__})
            return answers


def main() -> int:
    requests = json.loads(sys.stdin.buffer.read().decode("utf-8"))
    sys.stdout.write(json.dumps(run(requests)) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
