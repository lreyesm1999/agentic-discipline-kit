#!/usr/bin/env python3
"""What v2 answers to the questions of `Host` (crates/assurance-plane/src/host.rs).

Reads one JSON request per line on stdin and writes one JSON answer per line, until the
input ends. `crates/assurance-plane/tests/plane/host.rs` implements the trait with it.

Requests (`op`):
  quality_config   {path}                          -> {ok: configuration}
  assess_risk      {files}                         -> {ok: {level, signals}}
  is_installed     {path}                          -> {ok: bool}
  preflight        {root, repair, deep, now, ids}  -> {ok: {flight, ids}}
  requires         {flight}                        -> {ok: null}
  render_preflight {flight}                        -> {ok: text}
  installation     {root}                          -> {ok: [healthy, report]}

A refusal is {error, message}, where `error` is null for an `AgenticError` without a code.
`now` and `ids` are the clock and the counter of identifiers of the script that asks.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from assurance_plane_oracle import World, deterministic

from agentic_discipline.adapters import is_installed
from agentic_discipline.common import AgenticError
from agentic_discipline.control import preflight
from agentic_discipline.risk import assess_risk
from agentic_discipline.validation import load_quality_config


def installation(root: str) -> list[Any]:
    """The process that `diagnostics.doctor` runs."""
    result = subprocess.run(
        [sys.executable, "-m", "agentic_discipline", "doctor", "--json"],
        cwd=root,
        text=True,
        capture_output=True,
        check=False,
        timeout=60,
    )
    return [result.returncode == 0, json.loads(result.stdout)]


def answer(request: dict[str, Any]) -> Any:
    op = request["op"]
    if op == "quality_config":
        return load_quality_config(Path(request["path"]))
    if op == "assess_risk":
        assessment = assess_risk("", request["files"])
        signals = [name for name, present in assessment.factors.items() if present]
        return {"level": assessment.level, "signals": signals}
    if op == "is_installed":
        return is_installed(request["path"])
    if op == "preflight":
        world = World(request["now"])
        world.ids = request["ids"]
        with deterministic(world):
            flight = preflight.run(
                Path(request["root"]), repair_first=request["repair"], deep=request["deep"]
            )
        return {"flight": flight, "ids": world.ids}
    if op == "requires":
        return preflight.requires(request["flight"])
    if op == "render_preflight":
        return preflight.render(request["flight"])
    if op == "installation":
        return installation(request["root"])
    raise ValueError(f"unknown operation: {op}")


def main() -> int:
    for line in sys.stdin:
        try:
            result = {"ok": answer(json.loads(line))}
        except AgenticError as error:
            result = {"error": getattr(error, "code", None), "message": str(error)}
        print(json.dumps(result), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
