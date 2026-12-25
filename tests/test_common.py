from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace

import pytest

from agentic_discipline import common
from agentic_discipline.common import AgenticError
from agentic_discipline.integrity import audit_diff


def test_run_git_success(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        common.subprocess,
        "run",
        lambda *_args, **_kwargs: SimpleNamespace(returncode=0, stdout="ok\n", stderr=""),
    )
    assert common.run_git(["status"]) == "ok\n"


def test_run_git_failure(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        common.subprocess,
        "run",
        lambda *_args, **_kwargs: SimpleNamespace(returncode=1, stdout="", stderr="boom"),
    )
    with pytest.raises(AgenticError, match="boom"):
        common.run_git(["status"])


def test_run_git_failure_without_a_message_still_explains_itself(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        common.subprocess,
        "run",
        lambda *_args, **_kwargs: SimpleNamespace(returncode=128, stdout="", stderr="  \n"),
    )
    with pytest.raises(AgenticError) as caught:
        common.run_git(["status"])
    assert str(caught.value) == "git command failed"


def test_changed_files(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(common, "run_git", lambda _args, cwd=None: "a.py\0 b.py\0")
    assert common.changed_files("main") == ["a.py", " b.py"]


def _repository(root: Path, settings: dict[str, str]) -> None:
    run = common.run_git
    run(["init", "-q"], cwd=root)
    for name, value in {
        "user.name": "t",
        "user.email": "t@example.invalid",
        "commit.gpgsign": "false",
        "core.autocrlf": "false",
        **settings,
    }.items():
        run(["config", name, value], cwd=root)


def test_no_name_and_no_setting_hides_a_changed_file(tmp_path: Path) -> None:
    settings = {"core.quotePath": "true", "diff.noprefix": "true", "diff.renames": "true"}
    _repository(tmp_path, settings)
    (tmp_path / "specs").mkdir()
    (tmp_path / "tests").mkdir()
    (tmp_path / "specs" / "moved.md").write_text("the same words\n" * 9, encoding="utf-8")
    (tmp_path / "tests" / "with space.py").write_text("assert True\n", encoding="utf-8")
    common.run_git(["add", "-A"], cwd=tmp_path)
    common.run_git(["commit", "-qm", "first"], cwd=tmp_path)
    (tmp_path / "specs" / "moved.md").rename(tmp_path / "moved.md")
    (tmp_path / "specs").mkdir(exist_ok=True)
    (tmp_path / "specs" / "ñ.md").write_text("new\n", encoding="utf-8")
    (tmp_path / "tests" / "with space.py").write_text("pass\n", encoding="utf-8")
    common.run_git(["add", "-A"], cwd=tmp_path)

    changed = common.changed_files("HEAD", cwd=tmp_path)
    findings = audit_diff(common.run_git(["diff", "--unified=0", "HEAD", "--"], cwd=tmp_path))

    assert sorted(changed) == ["moved.md", "specs/moved.md", "specs/ñ.md", "tests/with space.py"]
    assert [(item.file, item.pattern) for item in findings] == [
        ("tests/with space.py", "assertion_removed")
    ]


@pytest.mark.parametrize(
    ("header", "file"),
    [
        ("--- a/x\n+++ b/tests/a.py", "tests/a.py"),
        ("--- a/x\n+++ b/tests/a b.py\t", "tests/a b.py"),
        ('--- a/x\n+++ "b/tests/a\\tb.py"', "tests/a\\tb.py"),
        ("--- a/tests/old one.py\t\n+++ /dev/null", "tests/old one.py"),
        ('--- "a/tests/a\\"b.py"\n+++ /dev/null', 'tests/a\\"b.py'),
    ],
)
def test_the_file_of_a_change_is_read_from_every_kind_of_header(header: str, file: str) -> None:
    findings = audit_diff(f"{header}\n@@ -1 +0,0 @@\n-assert True\n")

    assert [(item.file, item.pattern) for item in findings] == [(file, "assertion_removed")]
