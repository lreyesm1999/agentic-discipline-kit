"""The `plane` operation of the differential oracle (ADK3-210): scripts of service calls.

A request is {root, files, clock, script}. The project at `root` is created with `files`,
committed and adopted by v2, copied aside, and the script runs on it through the real v2
`Plane`. Then the untouched copy takes its place at the same path, so
`crates/assurance-plane/tests/plane` runs the same script there and compares every result
and every table. The clock only moves when a step says so; ids and tokens are counted.

An argument of the form {"$ref": [step, key, ...]} is the value a former step answered, or
the text "missing" when that step has no such value.
"""

from __future__ import annotations

import ast
import dataclasses
import json
import os
import secrets
import shutil
import sqlite3
import subprocess
import sysconfig
import warnings
from collections.abc import Callable, Iterator
from contextlib import contextmanager, suppress
from pathlib import Path
from random import Random
from types import SimpleNamespace
from typing import Any

from agentic_discipline.common import AgenticError
from agentic_discipline.control import (
    discovery,
    knowledge,
    mcp,
    plane,
    store,
    verification,
    workspaces,
)
from agentic_discipline.control.api import call
from agentic_discipline.control.assurance import migration, service
from agentic_discipline.control.contracts import ControlError, digest
from agentic_discipline.control.intelligence import intelligence_snapshot
from agentic_discipline.evidence import sha256_file
from agentic_discipline.quality import GateResult, run_gate

GIT_IDENTITY = {
    "GIT_AUTHOR_NAME": "oracle",
    "GIT_AUTHOR_EMAIL": "oracle@example.invalid",
    "GIT_COMMITTER_NAME": "oracle",
    "GIT_COMMITTER_EMAIL": "oracle@example.invalid",
    "GIT_AUTHOR_DATE": "1700000000 +0000",
    "GIT_COMMITTER_DATE": "1700000000 +0000",
}


class World:
    """The clock, ids and session tokens both runtimes are given."""

    def __init__(self, now: float) -> None:
        self.now = now
        self.ids = 0
        self.tokens = 0
        # How long every verifier takes by this clock, whatever it really took.
        self.verifier_seconds = 0.25

    def uid(self, prefix: str) -> str:
        self.ids += 1
        return f"{prefix}-{self.ids:032x}"

    def token(self, _size: int) -> str:
        self.tokens += 1
        return f"session-{self.tokens}"

    def run_gate(self, gate: dict[str, Any], cwd: Path) -> GateResult:
        result = run_gate(gate, cwd=cwd)
        self.now += self.verifier_seconds
        return dataclasses.replace(result, duration_seconds=self.verifier_seconds)


@contextmanager
def deterministic(world: World) -> Iterator[None]:
    clock = SimpleNamespace(time=lambda: world.now)
    tokens = SimpleNamespace(
        token_urlsafe=world.token,
        token_hex=secrets.token_hex,
        compare_digest=secrets.compare_digest,
    )
    original_put = store.Store.put

    def put(self: store.Store, kind: str, data: dict[str, Any], **options: Any) -> dict[str, Any]:
        # v2 lists a claim's conflicts in set order, which changes with every process.
        if kind == "claim" and "conflicts" in data:
            data = {**data, "conflicts": sorted(data["conflicts"])}
        written: dict[str, Any] = original_put(self, kind, data, **options)
        return written

    replaced: list[tuple[Any, str, Any]] = [
        (store.Store, "put", put),
        (store, "time", clock),
        (store, "uid", world.uid),
        (plane, "time", clock),
        (plane, "uid", world.uid),
        (plane, "secrets", tokens),
        (knowledge, "uid", world.uid),
        (verification, "time", clock),
        (verification, "uid", world.uid),
        (verification, "run_gate", world.run_gate),
        (service, "time", clock),
        (service, "uid", world.uid),
        (migration, "time", clock),
        (workspaces, "uid", world.uid),
    ]
    originals = [(module, name, getattr(module, name)) for module, name, _ in replaced]
    for module, name, value in replaced:
        setattr(module, name, value)
    try:
        yield
    finally:
        for module, name, value in originals:
            setattr(module, name, value)


def git(root: Path, *arguments: str) -> None:
    subprocess.run(
        ["git", "-c", "commit.gpgsign=false", *arguments],
        cwd=root,
        check=True,
        capture_output=True,
        env={**os.environ, **GIT_IDENTITY},
        timeout=60,
    )


def write(root: Path, name: str, text: str) -> None:
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.encode("utf-8"))


def prepare(root: Path, files: dict[str, str]) -> None:
    root.mkdir(parents=True)
    for name, text in files.items():
        write(root, name, text)
    git(root, "init", "-q", "-b", "main")
    # A rebase that v2 starts by itself needs an identity too.
    git(root, "config", "user.name", "oracle")
    # Git for Windows rewrites line ends by default, and every hash here is of LF text.
    git(root, "config", "core.autocrlf", "false")
    git(root, "config", "user.email", "oracle@example.invalid")
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "baseline")
    plane.adopt(root)


def discard(root: Path) -> None:
    # Git writes its objects read-only, and Windows does not delete read-only files.
    for path in (root / ".git").rglob("*"):
        if path.is_file():
            path.chmod(0o600)
    shutil.rmtree(root)


def resolve(value: Any, results: list[dict[str, Any]]) -> Any:
    if isinstance(value, dict):
        if "$ref" in value:
            step, *keys = value["$ref"]
            found: Any = results[step].get("ok") if step < len(results) else None
            for key in keys:
                try:
                    found = found[key]
                except (KeyError, IndexError, TypeError):
                    return "missing"
            return "missing" if found is None else found
        return {key: resolve(item, results) for key, item in value.items()}
    if isinstance(value, list):
        return [resolve(item, results) for item in value]
    return value


class Script:
    def __init__(self, current: plane.Plane, world: World) -> None:
        self.plane = current
        self.world = world

    def task(self, step: dict[str, Any]) -> dict[str, Any]:
        task: dict[str, Any] = self.plane.store.get(step["task"], "task")
        return task

    def put(self, step: dict[str, Any]) -> Any:
        """Writes a record as it is; with `merge`, over the fields it already has."""
        with self.plane.store.transaction():
            data = step["data"]
            expected = None
            if step.get("merge"):
                current = self.plane.store.get(data["id"], step["kind"])
                data, expected = {**current, **data}, current["version"]
            return self.plane.store.put(step["kind"], data, expected=expected)

    def evidence(self, step: dict[str, Any]) -> Any:
        """An evidence record as `verify` leaves it, without running the verifier."""
        task = self.task(step)
        verifier = task["verification"][step["verifier"]]
        binding = verification.binding(self.plane, task)
        with self.plane.store.transaction():
            identifier = self.world.uid("EVD")
            folder = self.plane.directory / "evidence"
            folder.mkdir(exist_ok=True)
            artifact = folder / (identifier + ".json")
            artifact.write_bytes(
                json.dumps({"exit_code": step["exit_code"], "result": step["result"]}).encode()
            )
            return self.plane.store.put(
                "evidence",
                {
                    "id": identifier,
                    "task_id": task["id"],
                    "verifier": digest(verifier),
                    "acceptance": verifier["acceptance"],
                    "result": step["result"],
                    "stale": False,
                    "binding": binding,
                    "artifact_hash": sha256_file(artifact),
                    "exit_code": step["exit_code"],
                    "finished_at": self.world.now,
                },
            )

    def folder(self, step: dict[str, Any]) -> Path:
        """The project, or with `in` the workspace of that task."""
        if "in" not in step:
            return self.plane.root
        workspace = self.plane.store.get(step["in"], "task").get("workspace_id") or "missing"
        return Path(self.plane.store.get(workspace, "workspace")["path"])

    def verify(self, step: dict[str, Any]) -> Any:
        """Every verifier of the task, or those at the positions in `verifiers`."""
        specs = None
        if step["verifiers"] is not None:
            declared = self.task(step)["verification"]
            specs = [digest(declared[index]) for index in step["verifiers"]]
        return verification.verify(self.plane, step["task"], step["session"], specs)

    def verifier_seconds(self, step: dict[str, Any]) -> None:
        self.world.verifier_seconds = step["seconds"]

    def symlink(self, step: dict[str, Any]) -> None:
        link, target = self.plane.root / step["path"], Path(step["target"])
        # Windows has a separate kind of link for folders.
        link.symlink_to(target, target_is_directory=(link.parent / target).is_dir())

    def remove(self, step: dict[str, Any]) -> None:
        (self.plane.root / step["path"]).unlink(missing_ok=True)

    def advance(self, step: dict[str, Any]) -> None:
        self.world.now += step["seconds"]

    def measure(self, step: dict[str, Any]) -> Any:
        root, scope = self.plane.root, step["scope"]
        measured = discovery.fingerprint(root, scope)
        return {
            "files": measured,
            "links": discovery.link_fingerprint(root),
            "lines": discovery.line_counts(root, list(measured)),
        }

    def mcp(self, step: dict[str, Any]) -> Any:
        """The answers of a new MCP connection to these requests, after the handshake."""
        session = mcp.Session(self.plane)
        session.initialized = session.ready = True
        return [session.receive(message) for message in step["messages"]]

    def run(self, step: dict[str, Any]) -> Any:
        current, graph = self.plane, self.plane.knowledge
        actions: dict[str, Callable[[], Any]] = {
            "write": lambda: write(self.folder(step), step["path"], step["text"]),
            "remove": lambda: self.remove(step),
            "symlink": lambda: self.symlink(step),
            "advance": lambda: self.advance(step),
            "put": lambda: self.put(step),
            "evidence": lambda: self.evidence(step),
            "measure": lambda: self.measure(step),
            "validate_inputs": lambda: discovery.validate_inputs(current.root, step["scope"]),
            "intelligence": lambda: intelligence_snapshot(current.root, step["task"]),
            "apply": lambda: graph.apply(
                step["changes"],
                current.store.knowledge_version + step["behind"],
                step["reason"],
            ),
            "link": lambda: graph.link(step["source"], step["target"], step["relation"]),
            "query": lambda: graph.query(
                step["text"], step["graph"], step["historical"], step["limit"], step["at_version"]
            ),
            "impact": lambda: graph.impact(step["id"], step["direction"], step["depth"]),
            "record_claim": lambda: graph.claim(step["data"]),
            "resolve_claim": lambda: graph.resolve_claim(step["id"], step["reason"]),
            "lifecycle": lambda: graph.lifecycle(step["id"], step["state"], step["reason"]),
            "approve_command": lambda: current.approve_command(step["command"]),
            "create_task": lambda: current.create_task(step["contract"]),
            "audit_plan": lambda: current.audit_plan(step["contract"]),
            "parallel_safety": lambda: workspaces.parallel_safety(step["left"], step["right"]),
            "readiness": lambda: current.readiness(step["task"]),
            "ready": lambda: current.ready(step["task"]),
            "resolve_blocker": lambda: current.resolve_blocker(step["task"], step["decision"]),
            "transition": lambda: current.transition(step["task"], step["to"], step["reason"]),
            "join": lambda: current.join(step["name"], step["capabilities"]),
            "claim": lambda: current.claim(step["task"], step["session"], step["seconds"]),
            "heartbeat": lambda: current.heartbeat(step["task"], step["session"], step["seconds"]),
            "release": lambda: current.release(step["task"], step["session"], step["blocker"]),
            "checkpoint": lambda: current.checkpoint(step["task"], step["session"], step["data"]),
            "context": lambda: current.context(step["task"], step["budget"]),
            "resume": lambda: current.resume(step["task"], step["session"], step["budget"]),
            "status": current.status,
            "git": lambda: git(self.folder(step), *step["arguments"]),
            "verifier_seconds": lambda: self.verifier_seconds(step),
            "verify": lambda: self.verify(step),
            "complete": lambda: verification.complete(current, step["task"], step["session"]),
            "schema": lambda: migration._set_version(current, step["version"]),
            "migration_plan": lambda: migration.plan(current),
            "migrate": lambda: migration.migrate(current),
            "rollback": lambda: migration.rollback(current, step["id"], step["reason"]),
            "registry": lambda: service.registry(current),
            "register_verifier": lambda: service.register_verifier(current, step["data"]),
            "compile": lambda: service.compile_plan(current, step["task"], phase=step["phase"]),
            "assure": lambda: service.verify(
                current, step["task"], step["session"], rounds=step["rounds"]
            ),
            "assurance_status": lambda: service.status(current, step["task"]),
            "debt": lambda: service.debt_report(current, step["task"]),
            "explain": lambda: service.explain(current, step["id"]),
            "waive": lambda: service.waive(
                current, step["id"], step["reason"], step["authorization"]
            ),
            "resolve_human": lambda: service.resolve_human(
                current, step["id"], step["decision"], accepted=step["accepted"]
            ),
            "integrity": lambda: service.integrity(current),
            "plan_view": lambda: service.plan_view(current, step["task"]),
            "create_workspace": lambda: workspaces.create_workspace(current, step["task"]),
            "integration_gate": lambda: workspaces.integration_gate(
                current, step["task"], step["session"]
            ),
            "cleanup": lambda: workspaces.cleanup(current, step["task"]),
            "refresh": lambda: workspaces.refresh_workspace(current, step["task"]),
            "merge": lambda: workspaces.merge_workspace(current, step["task"], step["session"]),
            "invalidate": lambda: verification.invalidate(current),
            "scan": lambda: discovery.scan(current.root),
            "call": lambda: call(current, step["name"], step["arguments"], local=step["local"]),
            "mcp": lambda: self.mcp(step),
            "ready_tasks": lambda: call(current, "get_ready_tasks", {}, local=True)["data"],
            "changed_paths": lambda: verification.changed_paths(current, self.task(step)),
            "check_changes": lambda: verification.check_changes(current, self.task(step)),
            "binding": lambda: verification.binding(current, self.task(step)),
            "proof_current": lambda: verification.proof_current(current, self.task(step)),
            "completion_proof": lambda: [
                evidence["id"]
                for evidence in verification.completion_proof(current, self.task(step))
            ],
        }
        return actions[step["do"]]()


def answer_step(script: Script, step: dict[str, Any]) -> dict[str, Any]:
    try:
        return {"ok": script.run(step)}
    except ControlError as error:
        return {"error": error.code, "message": str(error)}
    except sqlite3.Error:
        return {"error": "SQLITE"}
    except KeyError:
        # v2 reads a field the record does not have.
        return {"error": "MALFORMED"}
    except (OSError, AgenticError, subprocess.CalledProcessError):
        return {"error": "OS"}
    except (TypeError, AttributeError, ValueError):
        # Only a step made to give a field a value of the wrong type may break v2.
        if not step.get("odd"):
            raise
        return {"error": "CRASH"}


def tables(current: plane.Plane) -> dict[str, list[dict[str, Any]]]:
    return {
        table: [dict(row) for row in current.store.db.execute(f"SELECT * FROM {table} ORDER BY 1")]
        for table in ("meta", "records", "revisions", "edges", "events")
    }


def corpus_symbols(count: int, seed: int) -> dict[str, Any]:
    """Files of the standard library, each also with one character gone, and their symbols.

    `symbols` is null where Python itself says the text is not valid.
    """
    random = Random(seed)
    paths = sorted(Path(sysconfig.get_paths()["stdlib"]).rglob("*.py"))
    files: list[dict[str, Any]] = []
    for path in random.sample(paths, min(count, len(paths))):
        try:
            whole = path.read_text(encoding="utf-8")
        except UnicodeError:
            continue
        gone = random.randrange(len(whole) + 1)
        for text in (whole, whole[:gone] + whole[gone + 1 :]):
            symbols = None
            with warnings.catch_warnings(), suppress(SyntaxError):
                warnings.simplefilter("ignore")
                symbols = discovery.python_symbols(ast.parse(text))
            files.append({"text": text, "symbols": symbols})
    return {"files": files}


def plane_script(request: dict[str, Any]) -> dict[str, Any]:
    root = Path(request["root"])
    world = World(request["clock"])
    with deterministic(world):
        prepare(root, request["files"])
        pristine = root.with_name(root.name + ".pristine")
        shutil.copytree(root, pristine, symlinks=True)
        results: list[dict[str, Any]] = []
        with plane.Plane(root) as current:
            seeded = {"ids": world.ids, "now": world.now}
            script = Script(current, world)
            for step in request["script"]:
                results.append(answer_step(script, resolve(step, results)))
            # Answers are compared as JSON, so tuples and such become what JSON has.
            answer = {"seeded": seeded, "results": results, "tables": tables(current)}
            answer["audit"] = current.store.audit()
    discard(root)
    pristine.rename(root)
    return answer
