"""The filtered import in intelligence/ is what its provenance file says, and is not shipped."""

from __future__ import annotations

import hashlib
import json
import shutil
import tomllib
from pathlib import Path
from typing import Any

import pytest

# Search upwards rather than use parents[1]: mutmut runs this file from a copy in
# mutants/tests/, and mutants/ has no AGENTS.md.
REPOSITORY = next(
    parent for parent in Path(__file__).resolve().parents if (parent / "AGENTS.md").is_file()
)
PROVENANCE = json.loads(
    (REPOSITORY / "provenance" / "intelligence-import.json").read_text(encoding="utf-8")
)
CACHES = {"__pycache__", ".pytest_cache", ".ruff_cache", ".mypy_cache"}


def _blob(data: bytes) -> str:
    """The id Git gives to a file with this content."""
    return hashlib.sha1(b"blob %d\0" % len(data) + data, usedforsecurity=False).hexdigest()


def _problems(root: Path, provenance: dict[str, Any]) -> list[str]:
    problems = []
    declared = {}
    for entry in provenance["files"]:
        declared[entry["destination"]] = entry["sha256"]
        path = root / entry["destination"]
        if entry["destination"] != f"{provenance['destination']}/{entry['source']}":
            problems.append(f"moved: {entry['destination']}")
        if ("modification" in entry) == (entry["sha256"] == entry["source_sha256"]):
            problems.append(f"modification not declared, or not made: {entry['source']}")
        if path.is_file() and "modification" not in entry:
            if _blob(path.read_bytes()) != entry["blob"]:
                problems.append(f"not the source blob: {entry['source']}")
    for entry in provenance["added"]:
        declared[entry["path"]] = entry["sha256"]
    present = {
        path.relative_to(root).as_posix(): path
        for path in (root / provenance["destination"]).rglob("*")
        if not path.is_dir() and not CACHES.intersection(path.parts)
    }
    problems += [f"missing: {name}" for name in sorted(declared.keys() - present.keys())]
    problems += [f"undeclared: {name}" for name in sorted(present.keys() - declared.keys())]
    problems += [
        f"changed: {name}"
        for name in sorted(declared.keys() & present.keys())
        if hashlib.sha256(present[name].read_bytes()).hexdigest() != declared[name]
    ]
    return problems


def test_the_import_is_what_was_declared() -> None:
    assert len(PROVENANCE["files"]) == 63
    assert _problems(REPOSITORY, PROVENANCE) == []


@pytest.mark.parametrize("problem", ["changed", "missing", "undeclared"])
def test_a_difference_is_noticed(tmp_path: Path, problem: str) -> None:
    ignore = shutil.ignore_patterns(*CACHES)
    shutil.copytree(REPOSITORY / "intelligence", tmp_path / "intelligence", ignore=ignore)
    assert _problems(tmp_path, PROVENANCE) == []
    path = tmp_path / "intelligence/src/agentic_intelligence/models.py"
    if problem == "changed":
        path.write_bytes(path.read_bytes() + b"\n")
    elif problem == "missing":
        path.unlink()
    else:
        path.with_name("extra.py").write_text("", encoding="utf-8")
    assert any(found.startswith(problem) for found in _problems(tmp_path, PROVENANCE))


def test_the_package_does_not_include_the_import() -> None:
    setuptools = tomllib.loads((REPOSITORY / "pyproject.toml").read_text(encoding="utf-8"))["tool"][
        "setuptools"
    ]
    roots = [REPOSITORY / where for where in setuptools["packages"]["find"]["where"]]
    assert roots == [REPOSITORY / "src"]
    assert not list(roots[0].rglob("agentic_intelligence"))
    imported = (REPOSITORY / "intelligence").resolve()
    shipped = [
        path.resolve()
        for patterns in setuptools["data-files"].values()
        for pattern in patterns
        for path in REPOSITORY.glob(pattern)
    ]
    assert shipped
    assert not any(path.is_relative_to(imported) for path in shipped)
