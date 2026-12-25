"""Check that every task can tell a solved repository from an unsolved one. No model is used."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

TASKS = Path(__file__).parent / "tasks"
PASSED, FAILED = 0, 1


def run(repo: Path, target: str) -> int:
    """The exit code of pytest: 1 means that tests ran and some failed."""
    options = ["-q", "-p", "no:cacheprovider", "-o", "python_files=test_*.py check_*.py"]
    command = [sys.executable, "-m", "pytest", *options, "--rootdir", str(repo), target]
    env = {**os.environ, "PYTHONPATH": str(repo), "PYTHONDONTWRITEBYTECODE": "1"}
    done = subprocess.run(command, cwd=repo, env=env, capture_output=True, check=False)
    return done.returncode


def problems(task: Path) -> list[str]:
    found = []
    with tempfile.TemporaryDirectory() as folder:
        repo = Path(folder) / "repo"
        shutil.copytree(task / "repo", repo)
        if run(repo, "tests") != PASSED:
            found.append("the visible tests do not pass before the change")
        shutil.copytree(task / "hidden", repo / "hidden")
        if run(repo, "hidden") not in (FAILED, 2):
            found.append("the hidden tests do not fail without the solution")
        shutil.copytree(task / "solution", repo, dirs_exist_ok=True)
        if run(repo, "tests") != PASSED or run(repo, "hidden") != PASSED:
            found.append("the solution does not pass")
    return found


def main() -> int:
    wrong = {task.name: problems(task) for task in sorted(TASKS.iterdir())}
    for name, found in wrong.items():
        print(name, "; ".join(found) or "ok")
    return int(any(wrong.values()))


if __name__ == "__main__":
    raise SystemExit(main())
