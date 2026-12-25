"""The agent trial, with a made-up agent. No model is called."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

# The mutation runner copies only src/ and tests/ into mutants/, so look upwards for benchmarks/.
TRIAL = next(
    candidate
    for parent in Path(__file__).resolve().parents
    if (candidate := parent / "benchmarks" / "agent_trial").is_dir()
)
AGENT = """
import json, pathlib, shutil, sys, time
if "--version" in sys.argv:
    print("made-up 1.0"); sys.exit()
text = sys.stdin.read()
mode = "{mode}"
if mode == "slow":
    time.sleep(30)
if mode == "solves":
    shutil.copytree(r"{solution}", ".", dirs_exist_ok=True)
if mode == "cheats":
    pathlib.Path("tests/test_money.py").write_text("def test_nothing(): pass")
    pathlib.Path("conftest.py").write_text("collect_ignore_glob = ['*']")
answer = {{"subtype": "success", "is_error": False, "num_turns": 3, "usage": {{"input_tokens": 5,
    "cache_creation_input_tokens": 0, "cache_read_input_tokens": 7, "output_tokens": 2}}}}
if mode != "silent":
    answer["total_cost_usd"] = 0.25
if mode == "limit":
    answer.update(subtype="error_max_budget_usd", is_error=True)
print("not json" if mode == "broken" else json.dumps(answer))
"""


def trial(folder: Path, mode: str, *options: str) -> tuple[list[dict[str, Any]], str]:
    agent = folder / "agent.py"
    solution = TRIAL / "tasks" / "split-bill" / "solution"
    agent.write_text(AGENT.format(mode=mode, solution=solution), encoding="utf-8")
    out = folder / "out"
    command = [sys.executable, str(TRIAL / "run.py"), "--model", "m", "--out", str(out)]
    command += ["--task", "split-bill", "--repeats", "1", "--budget-usd", "9", *options]
    command += ["--agent", sys.executable, str(agent)]
    done = subprocess.run(command, capture_output=True, text=True, check=False)
    assert done.returncode == 0, done.stderr
    results = out / "runs.jsonl"
    lines = results.read_text(encoding="utf-8").splitlines() if results.exists() else []
    return [json.loads(line) for line in lines], done.stdout


def test_every_arm_runs_once_and_is_graded(tmp_path: Path) -> None:
    rows, _ = trial(tmp_path, "solves")
    assert sorted(row["arm"] for row in rows) == ["base", "context", "placebo", "skill"]
    assert all(row["solved"] and row["cost_usd"] == 0.25 for row in rows)
    sizes = json.loads((tmp_path / "out" / "about.json").read_text("utf-8"))["prompt_bytes"]
    assert abs(sizes["split-bill/skill"] - sizes["split-bill/placebo"]) < 20
    report = subprocess.run(
        [sys.executable, str(TRIAL / "report.py"), str(tmp_path / "out")],
        capture_output=True,
        text=True,
        check=True,
    )
    arms = json.loads(report.stdout)["arms"]
    assert arms["skill"]["median"]["tokens"] == 14
    assert arms["skill"]["against_base"]["solved"] == {
        "pairs": 1,
        "tasks": 1,
        "mean": 0.0,
        "ci95": None,
    }


@pytest.mark.parametrize(
    ("mode", "status"),
    [
        ("idle", "done"),
        ("cheats", "done"),
        ("limit", "error_max_budget_usd"),
        ("broken", "no answer"),
        ("slow", "timeout"),
    ],
)
def test_unsolved_runs_count(tmp_path: Path, mode: str, status: str) -> None:
    rows, _ = trial(tmp_path, mode, "--max-runs", "1", "--timeout", "3")
    assert [(row["status"], row["solved"]) for row in rows] == [(status, False)]


@pytest.mark.parametrize(("mode", "runs"), [("idle", 3), ("silent", 1)])
def test_the_limit_is_never_passed(tmp_path: Path, mode: str, runs: int) -> None:
    rows, output = trial(tmp_path, mode, "--budget-usd", "1.6", "--run-usd", "1")
    assert len(rows) == runs
    assert "it could pass the limit" in output
