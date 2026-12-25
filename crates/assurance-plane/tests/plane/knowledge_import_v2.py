"""Opens a project that already exists with the real v2 control plane.

Reads {root, calls: [{do, ...}]} on stdin and writes one {ok} or {error} per call. The v2
package is the one next to `ADK_ORACLE_SCRIPT` (default: this repository).
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from typing import Any

SCRIPTS = Path(__file__).resolve().parents[4] / "scripts"
SOURCE = Path(os.environ.get("ADK_ORACLE_SCRIPT", SCRIPTS / "x")).resolve().parents[1] / "src"
sys.path.insert(0, str(SOURCE))
# `doctor` starts another interpreter.
os.environ["PYTHONPATH"] = str(SOURCE)

from agentic_discipline.control.assurance import migration as assurance  # noqa: E402
from agentic_discipline.control.contracts import ControlError  # noqa: E402
from agentic_discipline.control.diagnostics import doctor  # noqa: E402
from agentic_discipline.control.migration import rollback_changeset  # noqa: E402
from agentic_discipline.control.plane import Plane  # noqa: E402
from agentic_discipline.control.store import Store  # noqa: E402


def backup(plane: Plane, path: Path) -> dict[str, Any]:
    plane.store.backup(path)
    with Store(path) as copy:
        kinds = [row[0] for row in copy.db.execute("SELECT DISTINCT kind FROM records")]
        same = all(copy.list(kind) == plane.store.list(kind) for kind in kinds)
        return {"audit": copy.audit(), "same": same, "kinds": sorted(kinds)}


def assurance_and_back(plane: Plane) -> dict[str, Any]:
    done = assurance.migrate(plane)
    return assurance.rollback(plane, done["migration_id"], "rehearsal")


def run(plane: Plane, call: dict[str, Any]) -> Any:
    graph = plane.knowledge
    actions = {
        "status": plane.status,
        "readiness": lambda: plane.readiness(call["task"]),
        "doctor": lambda: doctor(plane),
        "audit": plane.store.audit,
        "backup": lambda: backup(plane, Path(call["path"])),
        "rollback": lambda: rollback_changeset(plane, call["id"], "not wanted"),
        "assurance": lambda: assurance_and_back(plane),
        "context": lambda: plane.context(call["task"], call["budget"]),
        "history": lambda: plane.store.history(call["id"]),
        "impact": lambda: graph.impact(call["id"], "in", 4),
        "query": lambda: graph.query(call["text"], None, True, 500),
        "link": lambda: graph.link(call["source"], call["target"], call["relation"]),
        "claim": lambda: graph.claim(call["data"]),
    }
    return actions[call["do"]]()


def main() -> None:
    request = json.load(sys.stdin)
    answers = []
    with Plane(Path(request["root"])) as plane:
        for call in request["calls"]:
            try:
                answers.append({"ok": run(plane, call)})
            except ControlError as error:
                answers.append({"error": error.code})
    json.dump(answers, sys.stdout)


main()
