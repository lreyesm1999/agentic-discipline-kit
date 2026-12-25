"""Shadow mode says what differs from v2, and never calls an unmade comparison a match."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

from agentic_discipline.control.plane import Plane, adopt

# The mutation runner copies only src/ and tests/ into mutants/, so look upwards for scripts/.
SHADOW = next(
    candidate
    for parent in Path(__file__).resolve().parents
    if (candidate := parent / "scripts" / "assurance_shadow.py").is_file()
)
# v2 itself behind a pipe, with one line to change what it does.
SERVER = """
import sys
from pathlib import Path
from agentic_discipline.control import mcp
from agentic_discipline.control.plane import Plane
with Plane(Path(sys.argv[1])) as plane:
    {change}
    mcp.serve(plane, sys.stdin, sys.stdout)
"""


@pytest.fixture
def project(tmp_path: Path) -> Path:
    root = tmp_path / "project"
    root.mkdir()
    (root / "app.py").write_text("def total():\n    return 1\n", encoding="utf-8")
    subprocess.run(["git", "init", "-q"], cwd=root, check=True)
    subprocess.run(["git", "add", "."], cwd=root, check=True)
    adopt(root)
    with Plane(root) as plane:
        plane.reconcile()
    return root


def shadow(project: Path, change: str, *options: str) -> tuple[int, dict[str, Any], str]:
    server = project.parent / "server.py"
    server.write_text(SERVER.format(change=change), encoding="utf-8")
    completed = subprocess.run(
        [sys.executable, str(SHADOW), str(project), *options, "--", sys.executable, str(server)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        timeout=120,
    )
    report = json.loads(completed.stdout) if completed.stdout else {}
    return completed.returncode, report, completed.stderr


def test_the_same_answers_are_a_match(project: Path) -> None:
    code, report, errors = shadow(project, "pass")
    assert (code, report["differences"]) == (0, 0), errors
    assert report["asked"]["knowledge_show"] > 1
    assert report["refused_by_v2"]["readiness"] == 1
    assert report["total"] == sum(report["asked"].values())
    assert "doctor" in report["not_asked"]


def test_a_difference_is_placed_without_its_content(project: Path) -> None:
    code, report, _ = shadow(
        project, "plane.status = lambda f=plane.status: {**f(), 'knowledge_version': 'private'}"
    )
    assert code == 1
    found = {entry["operation"]: entry["at"] for entry in report["listed"]}
    assert found["status"] == "$.value.data.knowledge_version"
    assert "private" not in json.dumps(report)


@pytest.mark.parametrize(
    ("change", "reason"),
    [
        ("sys.exit(0)", "ended while answering"),
        ("plane.reconcile(); plane.approve_command(['x'])", "changed during the comparison"),
        ("mcp.Session.receive = lambda s, m: {'id': 99, 'result': {}}", "not a response to it"),
        ("mcp.Session.receive = lambda s, m: [1]", "not a response to it"),
    ],
)
def test_an_unmade_comparison_is_not_a_match(project: Path, change: str, reason: str) -> None:
    code, report, errors = shadow(project, change)
    assert (code, report) == (2, {})
    assert reason in errors


def test_a_part_answers_only_for_what_it_asked(project: Path) -> None:
    code, report, errors = shadow(project, "pass", "--part", "2/40")
    assert code == 0, errors
    assert 0 < report["total"] < 5
    assert "status" in report["not_asked"] or "status" in report["asked"]
    assert not set(report["not_asked"]) & set(report["asked"])
    assert len(report["not_asked"]) > 15


def test_a_part_without_questions_is_not_a_match(project: Path) -> None:
    code, report, errors = shadow(project, "pass", "--part", "5000/5000")
    assert (code, report) == (2, {})
    assert "nothing was compared" in errors
