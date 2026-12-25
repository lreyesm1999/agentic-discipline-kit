"""Run the agent trial: every task with every arm, in random order, under a spending limit.

    python benchmarks/agent_trial/run.py --model <full id> --budget-usd <limit> --out <folder>

This spends money or usage of the account that the agent is signed in with. The design is
in docs/execution/evidence/ADK3-410-design.md; `report.py` reads the results.
"""

from __future__ import annotations

import argparse
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from check_tasks import PASSED, TASKS, run

HERE = Path(__file__).parent
SKILL = HERE.parents[1] / "registry" / "skills" / "engineering-simplicity" / "SKILL.md"
ARMS = ("base", "context", "skill", "placebo")
FOR_TESTS = "You can run the tests with `python -m pytest`. Nobody will answer questions."
TOKENS = (
    "input_tokens",
    "cache_creation_input_tokens",
    "cache_read_input_tokens",
    "output_tokens",
)


def addition(arm: str, task: Path) -> str:
    """The text an arm adds to the request."""
    if arm == "base":
        return ""
    if arm == "context":
        return (task / "context.txt").read_text(encoding="utf-8")
    skill = SKILL.read_text(encoding="utf-8").split("\n---\n", 1)[1].strip()
    if arm == "skill":
        return skill
    text = (HERE / "placebo.md").read_text(encoding="utf-8")
    if len(text) < len(skill):
        raise SystemExit("placebo.md is shorter than the skill")
    return text[: len(skill)]


def prompt(arm: str, task: Path) -> str:
    request = (task / "request.md").read_text(encoding="utf-8").strip()
    extra = addition(arm, task)
    parts = [request, FOR_TESTS, *([f"<guidance>\n{extra}\n</guidance>"] if extra else [])]
    return "\n\n".join(parts) + "\n"


def command(options: argparse.Namespace, limit: float) -> list[str]:
    """No personal settings, skills, plugins or servers, and files only inside the folder."""
    return [
        *options.agent,
        "-p",
        *("--output-format", "json"),
        *("--model", options.model),
        *("--effort", options.effort),
        *("--max-budget-usd", f"{limit:.2f}"),
        "--safe-mode",
        "--restricted",
        "--strict-mcp-config",
        "--no-session-persistence",
        *("--permission-mode", "acceptEdits"),
        *("--permission-prompts", "none"),
        *("--tools", "Read,Edit,Write,Glob,Grep,Bash"),
        *("--allowedTools", "Bash(python -m pytest:*)"),
    ]


def ask(options: argparse.Namespace, repo: Path, text: str, limit: float) -> dict[str, Any]:
    """Run the agent once. What it does not report is None, never zero."""
    env = {
        name: value
        for name, value in os.environ.items()
        if not name.startswith("CLAUDE") or name == "CLAUDE_CONFIG_DIR"
    }
    started = time.perf_counter()
    answer: dict[str, Any] = {}
    try:
        done = subprocess.run(
            command(options, limit),
            cwd=repo,
            env=env,
            input=text.encode(),
            capture_output=True,
            timeout=options.timeout,
            check=False,
        )
        exit_code: int | None = done.returncode
        try:
            parsed = json.loads(done.stdout)
            answer = parsed if isinstance(parsed, dict) else {}
        except ValueError:
            answer = {}
        status = "done" if answer.get("subtype") == "success" and not answer.get("is_error") else ""
        status = status or str(answer.get("subtype") or "no answer")
    except subprocess.TimeoutExpired:
        exit_code, status = None, "timeout"
    usage = answer.get("usage") or {}
    return {
        "status": status,
        "exit": exit_code,
        "seconds": round(time.perf_counter() - started, 3),
        "cost_usd": answer.get("total_cost_usd"),
        "turns": answer.get("num_turns"),
        "tokens": {name: usage.get(name) for name in TOKENS},
        "models": sorted(answer.get("modelUsage") or {}),
    }


def solved(task: Path, repo: Path, folder: Path) -> bool:
    """Whether the work passes the hidden tests and the original visible ones."""
    clean = folder / "graded"
    ignored = shutil.ignore_patterns("hidden", "tests", "conftest.py", "pytest.ini", "__pycache__")
    shutil.copytree(repo, clean, ignore=ignored)
    shutil.copytree(task / "repo" / "tests", clean / "tests")
    shutil.copytree(task / "hidden", clean / "hidden")
    return run(clean, "tests") == PASSED and run(clean, "hidden") == PASSED


def plan(tasks: list[Path], repeats: int, seed: int) -> list[tuple[int, Path, str]]:
    """Blocks of one task with every arm; the blocks and the arms in them are shuffled."""
    rng = random.Random(seed)
    order: list[tuple[int, Path, str]] = []
    for repeat in range(repeats):
        for task in rng.sample(tasks, len(tasks)):
            order += [(repeat, task, arm) for arm in rng.sample(ARMS, len(ARMS))]
    return order


def arguments(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0] if __doc__ else None)
    parser.add_argument("--model", required=True, help="the full identifier of the model")
    parser.add_argument("--budget-usd", type=float, required=True, help="limit of the whole trial")
    parser.add_argument("--run-usd", type=float, default=1.0, help="limit of one run")
    parser.add_argument("--out", type=Path, required=True, help="a new folder for the results")
    parser.add_argument("--effort", default="medium")
    parser.add_argument("--repeats", type=int, default=2)
    parser.add_argument("--seed", type=int, default=2026)
    parser.add_argument("--timeout", type=float, default=900, help="seconds for one run")
    parser.add_argument("--max-runs", type=int, help="stop after this many runs")
    parser.add_argument("--task", action="append", help="only this task; can be repeated")
    parser.add_argument("--agent", nargs="+", default=["claude"], help="the command of the agent")
    options = parser.parse_args(argv)
    # On Windows the agent may be a .cmd file, which only its full path can start.
    options.agent[0] = shutil.which(options.agent[0]) or parser.error("the agent is not installed")
    return options


def main(argv: list[str] | None = None) -> int:
    options = arguments(argv)
    tasks = [t for t in sorted(TASKS.iterdir()) if not options.task or t.name in options.task]
    order = plan(tasks, options.repeats, options.seed)
    prompts = {(task, arm): prompt(arm, task) for task in tasks for arm in ARMS}
    version = subprocess.run(
        [*options.agent, "--version"], capture_output=True, text=True, check=False
    )
    options.out.mkdir(parents=True)
    about = {
        "started": datetime.now(UTC).isoformat(timespec="seconds"),
        "agent": version.stdout.strip(),
        "model": options.model,
        "effort": options.effort,
        "budget_usd": options.budget_usd,
        "run_usd": options.run_usd,
        "timeout": options.timeout,
        "seed": options.seed,
        "planned": len(order),
        "arguments": command(options, options.run_usd)[len(options.agent) :],
        "prompt_bytes": {f"{t.name}/{a}": len(p.encode()) for (t, a), p in prompts.items()},
    }
    (options.out / "about.json").write_text(json.dumps(about, indent=2) + "\n", encoding="utf-8")
    spent = 0.0
    for number, (repeat, task, arm) in enumerate(order[: options.max_runs]):
        if spent + options.run_usd > options.budget_usd:
            print(f"Stopped before run {number + 1}: it could pass the limit")
            break
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as name:
            folder = Path(name)
            repo = folder / "repo"
            shutil.copytree(task / "repo", repo)
            row = ask(options, repo, prompts[task, arm], options.run_usd)
            row = {"task": task.name, "arm": arm, "repeat": repeat, **row}
            row["solved"] = row["status"] == "done" and solved(task, repo, folder)
            shutil.copytree(repo, options.out / "work" / f"{number:02}-{task.name}-{arm}")
        # A run that does not say its cost counts as the most it could have spent.
        cost = row["cost_usd"]
        spent += options.run_usd if cost is None else cost
        with (options.out / "runs.jsonl").open("a", encoding="utf-8") as results:
            results.write(json.dumps(row) + "\n")
        print(
            f"{number + 1}/{len(order)} {task.name} {row['status']} spent {spent:.2f}", flush=True
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
