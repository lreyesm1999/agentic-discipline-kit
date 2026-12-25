"""What a task derived from a request may change, and how that is corrected on the record."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

import pytest

from agentic_discipline.adapters import WORKFLOW
from agentic_discipline.bootstrap import initialize_project
from agentic_discipline.common import run_git
from agentic_discipline.control import cli, work
from agentic_discipline.control.contracts import ControlError
from agentic_discipline.control.plane import Plane

GATE = [sys.executable, "-c", "pass"]
FILES = {
    "pyproject.toml": "[project]\nname = 'shop'\nversion = '1'\n",
    "docs/refunds.md": "# Refunds\n\nA refund returns the money of an order.\n",
    "shop/orders.py": "def refund(order):\n    return order\n",
    "shop/mail.py": "def send(text):\n    return text\n",
    "web/pages.py": "PAGES = []\n",
}


@pytest.fixture
def plane(tmp_path: Path) -> Any:
    root = tmp_path / "project"
    for name, text in FILES.items():
        _put(root, name, text)
    run_git(["init"], cwd=root)
    initialize_project(root)
    config = root / "agentic.config.json"
    data = json.loads(config.read_text(encoding="utf-8"))
    data["gates"] = [{"name": "python/tests", "command": GATE}]
    config.write_text(json.dumps(data), encoding="utf-8")
    with Plane(root) as opened:
        opened.reconcile()
        yield opened


def _put(root: Path, name: str, text: str = "x = 1\n") -> None:
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _start(plane: Any, request: str = "Change shop/orders.py") -> tuple[str, str]:
    started = work.start(plane, request)
    return started["task"]["id"], str(started["session"])


def _change(plane: Any, task: str, fields: dict[str, Any], without: tuple[str, ...] = ()) -> None:
    stored = plane.store.get(task, "task")
    kept = {k: v for k, v in stored.items() if k not in without}
    with plane.store.transaction():
        plane.store.put("task", {**kept, **fields}, expected=stored["version"])


def _refuses(code: str, call: Any, *args: Any) -> str:
    with pytest.raises(ControlError) as caught:
        call(*args)
    assert caught.value.code == code
    return str(caught.value)


# --- the scope that is guessed ----------------------------------------------------------


def test_a_document_that_is_named_does_not_hide_the_code_it_describes(plane: Any) -> None:
    derived = work.derive(plane, "Implement the refund described in docs/refunds.md")
    assert derived["contract"]["scope"][0] == "docs/refunds.md"
    assert "shop/orders.py" in derived["contract"]["scope"]
    assert derived["contract"]["scope"].count("docs/refunds.md") == 1
    assert derived["provenance"]["scope_from"] == (
        "paths named in the request and the project's knowledge index"
    )


@pytest.mark.parametrize(
    "request_text", ["Fix the refund in shop/orders.py", "Do docs/refunds.md in shop/orders.py"]
)
def test_code_that_is_named_is_the_whole_scope(plane: Any, request_text: str) -> None:
    derived = work.derive(plane, request_text)
    assert set(derived["contract"]["scope"]) <= {"docs/refunds.md", "shop/orders.py"}
    assert derived["provenance"]["scope_from"] == "paths named in the request"


def test_words_alone_ask_the_index(plane: Any) -> None:
    derived = work.derive(plane, "Improve the refund")
    assert derived["provenance"]["scope_from"] == "the project's knowledge index"


# --- the files that the work creates ----------------------------------------------------


@pytest.mark.parametrize(
    "name",
    [
        "shop/refunds.py",
        "tests/unit/refunds.py",
        "web/test_pages.py",
        "web/pages_test.py",
        "web/pages.test.js",
        "web/pages.spec.ts",
    ],
)
def test_new_neighbours_and_tests_are_added_on_the_record(plane: Any, name: str) -> None:
    task, session = _start(plane)
    _put(plane.root, name)
    assert work.finish(plane, task, session)["status"] == "PASS"
    stored = plane.store.get(task, "task")
    assert stored["scope"] == ["shop/orders.py", name]
    reason = "new files beside the scope, or tests of it"
    assert stored["scope_changes"] == [{"paths": [name], "reason": reason}]
    (obligation,) = plane.store.list("obligation")
    assert obligation["affected_paths"] == sorted(stored["scope"])


@pytest.mark.parametrize("name", ["web/latest.py", "other/new.py", "loose.py", "shop/deep/new.py"])
def test_other_new_files_need_a_reason(plane: Any, name: str) -> None:
    task, session = _start(plane)
    _put(plane.root, name)
    message = _refuses("SCOPE_EXCEEDED", work.verify, plane, task, session)
    assert message == (
        f"Changes outside task scope: {name}. Undo them, or add them to the task with a reason"
        " (work widen)"
    )


@pytest.mark.parametrize("name", ["shop/mail.py", "tests/old.py"])
def test_a_file_that_was_there_is_never_added_by_itself(plane: Any, name: str) -> None:
    _put(plane.root, "tests/old.py")
    task, session = _start(plane)
    _put(plane.root, name, "changed = 2\n")
    assert name in _refuses("SCOPE_EXCEEDED", work.verify, plane, task, session)
    assert "scope_changes" not in plane.store.get(task, "task")


def test_every_file_outside_the_scope_is_named(plane: Any) -> None:
    task, session = _start(plane)
    _put(plane.root, "loose.py")
    _put(plane.root, "web/latest.py")
    message = _refuses("SCOPE_EXCEEDED", work.verify, plane, task, session)
    assert message.startswith("Changes outside task scope: loose.py, web/latest.py. Undo them")


def test_the_neighbours_are_those_of_the_same_folder(plane: Any) -> None:
    _put(plane.root, "web/deep/form.py")
    task, session = _start(plane, "Change web/deep/form.py")
    _put(plane.root, "web/deep/field.py")
    work._admit_new_files(plane, task, session)
    assert plane.store.get(task, "task")["scope"] == ["web/deep/form.py", "web/deep/field.py"]
    _put(plane.root, "web/latest.py")
    assert "web/latest.py" in _refuses("SCOPE_EXCEEDED", work.verify, plane, task, session)


def test_a_link_that_was_there_is_not_a_new_file(plane: Any) -> None:
    task, session = _start(plane)
    _change(plane, task, {"initial_links": {"shop/refunds.py": "link"}})
    _put(plane.root, "shop/refunds.py")
    assert "shop/refunds.py" in _refuses("SCOPE_EXCEEDED", work.verify, plane, task, session)


def test_a_task_from_before_files_were_recorded_takes_nothing_in(plane: Any) -> None:
    task, session = _start(plane)
    _change(plane, task, {}, without=("initial_files", "initial_links"))
    _put(plane.root, "shop/refunds.py")
    work._admit_new_files(plane, task, session)
    assert plane.store.get(task, "task")["scope"] == ["shop/orders.py"]


def test_a_new_file_in_the_root_of_a_project_is_not_a_neighbour(plane: Any) -> None:
    task, session = _start(plane, "Change pyproject.toml")
    _put(plane.root, "extra.py")
    assert "extra.py" in _refuses("SCOPE_EXCEEDED", work.verify, plane, task, session)


def test_a_new_protected_file_is_not_added(plane: Any) -> None:
    task, session = _start(plane)
    _put(plane.root, "policies/test_rules.py")
    _put(plane.root, "shop/refunds.py")
    assert "policies/test_rules.py" in _refuses("SCOPE_EXCEEDED", work.verify, plane, task, session)
    assert plane.store.get(task, "task")["scope"] == ["shop/orders.py", "shop/refunds.py"]


def test_a_contract_that_somebody_wrote_is_left_as_it_is(plane: Any) -> None:
    contract = {**work.derive(plane, "Change shop/orders.py")["contract"], "context": []}
    plane.approve_command(GATE)
    task = plane.create_task(contract)["id"]
    plane.ready(task)
    session = plane.join("Ada", ["code"])["session"]
    plane.claim(task, session)
    _put(plane.root, "shop/refunds.py")
    assert "shop/refunds.py" in _refuses("SCOPE_EXCEEDED", work.verify, plane, task, session)


# --- widening -----------------------------------------------------------------------------


def test_widening_is_recorded_with_its_reason_and_lets_the_work_finish(plane: Any) -> None:
    task, session = _start(plane)
    files = plane.store.get(task, "task")["budget"]["max_files"]
    _put(plane.root, "shop/mail.py", "changed = 2\n")

    paths = ["web", "./shop/mail.py", "shop/mail.py", "shop/orders.py"]
    widened = work.widen(plane, task, session, paths, "  a refund sends a mail ")

    assert (widened["status"], widened["added"]) == ("PASS", ["shop/mail.py", "web"])
    assert widened["scope"] == ["shop/orders.py", "shop/mail.py", "web"]
    assert widened["budget"]["max_files"] == files + 2
    entry = {"paths": ["shop/mail.py", "web"], "reason": "a refund sends a mail"}
    assert plane.store.get(task, "task")["scope_changes"] == [entry]
    written, recorded = plane.store.db.execute(
        "SELECT actor, action FROM events WHERE action IN ('task.write', 'work.widen')"
        " ORDER BY seq DESC LIMIT 2"
    ).fetchall()[::-1]
    assert (written[1], recorded[1]) == ("task.write", "work.widen")
    assert written[0] == recorded[0]
    rows = plane.store.db.execute(
        "SELECT actor, payload FROM events WHERE action='work.widen'"
    ).fetchall()
    assert [json.loads(row[1]) for row in rows] == [{"task": task, **entry}]
    assert rows[0][0] == plane.authenticate(session)["id"]

    again = work.widen(plane, task, session, ["web/pages.py"], "nothing new")
    assert again["added"] == []
    assert again["scope"] == widened["scope"]
    assert plane.store.get(task, "task")["scope_changes"] == [entry]
    second = work.widen(plane, task, session, ["pyproject.toml"], "the version")
    assert second["added"] == ["pyproject.toml"]
    assert len(plane.store.get(task, "task")["scope_changes"]) == 2
    assert work.finish(plane, task, session)["status"] == "PASS"


@pytest.mark.parametrize(
    ("code", "paths", "reason"),
    [
        ("REASON_REQUIRED", ["shop/mail.py"], "  "),
        ("INVALID_PATH", [], "why"),
        ("INVALID_PATH", ["."], "why"),
        ("INVALID_PATH", ["../other.py"], "why"),
        ("SECRET_PATH", [".env"], "why"),
        ("PROTECTED_CHANGE", ["shop/mail.py", "policies/risk.md"], "why"),
    ],
)
def test_what_cannot_be_added(plane: Any, code: str, paths: list[str], reason: str) -> None:
    task, session = _start(plane)
    message = _refuses(code, work.widen, plane, task, session, paths, reason)
    said = {
        "REASON_REQUIRED": "Say why the task needs these paths",
        "PROTECTED_CHANGE": "Protected contracts cannot be added: policies/risk.md",
    }
    if paths in ([], ["."]):
        assert message == "Name the files or directories to add"
    assert message == said.get(code, message)
    assert plane.store.get(task, "task")["scope"] == ["shop/orders.py"]


def test_every_protected_contract_is_named(plane: Any) -> None:
    task, session = _start(plane)
    paths = ["policies/risk.md", "policies/other.md"]
    message = _refuses("PROTECTED_CHANGE", work.widen, plane, task, session, paths, "why")
    assert message.endswith("cannot be added: policies/other.md, policies/risk.md")


def test_a_schema_without_obligations_has_no_plan_to_update(
    plane: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    from agentic_discipline.control.assurance import service

    task, session = _start(plane)
    plans = len(plane.store.list("assurance_plan"))
    work.widen(plane, task, session, ["shop/orders.py"], "nothing new")
    monkeypatch.setattr(service, "enabled", lambda _: False)
    work.widen(plane, task, session, ["web"], "why")
    assert len(plane.store.list("assurance_plan")) == plans


def test_a_task_without_a_plan_gets_none_from_widening(plane: Any) -> None:
    task, session = _start(plane)
    with plane.store.transaction():
        plane.store.db.execute("DELETE FROM records WHERE kind='obligation'")
    plans = len(plane.store.list("assurance_plan"))
    work.widen(plane, task, session, ["web"], "why")
    assert len(plane.store.list("assurance_plan")) == plans


def test_only_the_owner_of_work_in_progress_widens_it(plane: Any) -> None:
    task, session = _start(plane)
    _refuses("UNAUTHORIZED", work.widen, plane, task, "someone else", ["web"], "why")
    said = "Only the scope of a task that is being worked on can be widened"
    _change(plane, task, {"active_run": "RUN-1"})
    args = (plane, task, session, ["web"], "why")
    assert _refuses("INVALID_TRANSITION", work.widen, *args) == said
    _change(plane, task, {"active_run": None})
    work.verify(plane, task, session)
    assert _refuses("INVALID_TRANSITION", work.widen, *args) == said


def test_a_failed_check_can_be_repaired_in_another_file(
    plane: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    task, session = _start(plane)
    stored = plane.store.get(task, "task")
    with plane.store.transaction():
        plane.store.put("task", {**stored, "state": "FAILED"}, expected=stored["version"])
    assert work.widen(plane, task, session, ["web"], "the cause is there")["added"] == ["web"]
    _put(plane.root, "shop/refunds.py")
    work.verify(plane, task, session)
    assert plane.store.get(task, "task")["scope"][-1] == "shop/refunds.py"


def test_what_another_agent_works_on_cannot_be_added(plane: Any) -> None:
    task, session = _start(plane)
    other = plane.store.get(task, "task")
    with plane.store.transaction():
        kept = {k: v for k, v in other.items() if k not in {"id", "version"}}
        rival = plane.store.put("task", {**kept, "scope": ["web/pages.py"]})
        lease = {"task_id": rival["id"], "agent_id": "x", "expires_at": 0, "state": "ACTIVE"}
        active = plane.store.put("lease", lease)
    message = _refuses("PARALLEL_CONFLICT", work.widen, plane, task, session, ["web"], "why")
    assert message == "Another agent is working on these paths"
    apart = work.widen(plane, task, session, ["shop/mail.py"], "nobody else is there")
    assert apart["added"] == ["shop/mail.py"]
    with plane.store.transaction():
        plane.store.put("lease", {**active, "state": "ENDED"}, expected=active["version"])
    assert work.widen(plane, task, session, ["web"], "why")["added"] == ["web"]


def test_a_lease_of_something_that_is_not_a_task_is_refused(plane: Any) -> None:
    task, session = _start(plane)
    with plane.store.transaction():
        lease = {"agent_id": "x", "expires_at": 0, "state": "ACTIVE"}
        plane.store.put("lease", {**lease, "task_id": plane.authenticate(session)["id"]})
    _refuses("NOT_FOUND", work.widen, plane, task, session, ["web"], "why")


# --- where an agent meets it --------------------------------------------------------------


def test_the_command_line_widens(plane: Any, tmp_path: Path) -> None:
    task, session = _start(plane)
    token = tmp_path / "session"
    cli.write_session(token, session)
    argv = ["--root", str(plane.root), "work", "widen", "--task", task, "--session-file"]
    args: argparse.Namespace = cli.parser().parse_args(
        [*argv, str(token), "--path", "web", "--path", "shop/mail.py", "--why", "both change"]
    )
    result = cli.run(args)
    assert result is not None
    assert result["data"]["added"] == ["shop/mail.py", "web"]
    assert plane.store.get(task, "task")["scope_changes"][0]["reason"] == "both change"


def test_the_installed_rule_names_commands_that_exist(plane: Any) -> None:
    installed = (plane.root / "AGENTS.md").read_text(encoding="utf-8")
    assert WORKFLOW in installed
    assert installed.index("How to work here") < installed.index("Non-negotiables")
    for command in ("preflight", "work start", "work widen", "work verify", "work finish"):
        assert f"`agentic {command}" in WORKFLOW
        cli.parser().parse_args(command.split())
