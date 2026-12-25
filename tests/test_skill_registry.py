"""The skill catalogue in registry/ is complete, traceable and inactive by default.

Each rule is a function that returns the problems it finds, so the shipped catalogue
must produce none and a deliberately broken copy must produce the expected one.
"""

from __future__ import annotations

import hashlib
import json
import shutil
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest
from jsonschema import Draft202012Validator

# Search upwards rather than use parents[1]: mutmut runs this file from a copy in
# mutants/tests/, and mutants/ has no AGENTS.md.
REPOSITORY = next(
    parent for parent in Path(__file__).resolve().parents if (parent / "AGENTS.md").is_file()
)
REGISTRY = REPOSITORY / "registry"
BATCH = {
    "code-review",
    "systematic-debugging",
    "test-driven-development",
    "to-tickets",
    "wayfinder",
    "api-design",
    "api-documentation-generator",
    "architecture",
    "backend",
    "coding-standards",
    "completion-verification",
    "design-evidence-loop",
    "documentation",
    "feature-delivery",
    "frontend",
    "git-worktrees",
    "i18n-localization",
    "mermaid-expert",
    "nextjs-app-router",
    "planning",
    "prisma-data-modeling",
    "prisma-ddd-expert",
    "prisma-postgres-workflow",
    "quality-assurance",
    "security",
    "testing",
    "ui-design",
    "ui-experience-forge",
    "web-performance",
    "codebase-design",
    "decision-interview",
    "domain-modeling",
    "engineering-simplicity",
    "prototype",
    "to-spec",
    "context-efficiency",
    "graph-first-discovery",
    "handoff",
    "headroom-runtime",
    "research",
    "resolving-merge-conflicts",
    "teach",
    "to-questionnaire",
    "triage",
    "wait-what",
    "wizard",
    "writing-for-agents",
}
SKILLMESH_MANIFEST = {
    "$schema": "../../schemas/skill.schema.json",
    "id": "sample",
    "name": "Sample",
    "version": "1.0.0",
    "description": "A manifest with only the fields of SkillMesh.",
    "category": "quality",
    "entrypoint": "SKILL.md",
    "compatibility": {"agents": ["codex"], "platforms": ["linux"]},
    "technologies": [],
    "dependencies": [],
    "conflicts": [],
    "files": ["manifest.json", "SKILL.md"],
    "sourceRepositories": ["skillmesh-original-synthesis"],
    "tags": [],
}


def _json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def _content(path: Path) -> bytes:
    return path.read_bytes().replace(b"\r\n", b"\n")


def _manifests(registry: Path) -> dict[str, dict[str, Any]]:
    return {path.name: _json(path / "manifest.json") for path in (registry / "skills").iterdir()}


def _presets(registry: Path) -> dict[str, dict[str, Any]]:
    return {path.stem: _json(path) for path in (registry / "presets").glob("*.json")}


def _schema_problems(registry: Path) -> list[str]:
    validator = Draft202012Validator(_json(registry / "skill.schema.json"))
    problems = []
    for folder, manifest in _manifests(registry).items():
        problems += [f"{folder}: {error.message}" for error in validator.iter_errors(manifest)]
        if "provenance" not in manifest:
            problems.append(f"{folder}: catalogue fields missing")
        if manifest["id"] != folder:
            problems.append(f"{folder}: id differs from folder")
    return problems


def _file_problems(registry: Path) -> list[str]:
    problems = []
    for folder, manifest in _manifests(registry).items():
        root = registry / "skills" / folder
        present = {path.relative_to(root).as_posix() for path in root.rglob("*") if path.is_file()}
        hashes = {
            name: "sha256:" + hashlib.sha256(_content(root / name)).hexdigest()
            for name in present - {"manifest.json"}
        }
        if present != set(manifest["files"]):
            problems.append(f"{folder}: files differ from the manifest")
        if manifest["entrypoint"] not in present:
            problems.append(f"{folder}: entrypoint missing")
        if hashes != manifest["file_hashes"]:
            problems.append(f"{folder}: hashes differ")
    return problems


def _size_problems(registry: Path) -> list[str]:
    problems = []
    for folder, manifest in _manifests(registry).items():
        root = registry / "skills" / folder
        entrypoint = len(_content(root / manifest["entrypoint"]))
        references = sum(
            len(_content(root / name))
            for name in manifest["files"]
            if name.startswith("references/")
        )
        measured = {
            "unit": "utf8-bytes-lf",
            "entrypoint": entrypoint,
            "total": entrypoint + references,
        }
        if manifest["estimated_context_size"] != measured:
            problems.append(f"{folder}: size differs, measured {measured}")
    return problems


def _cycles(graph: dict[str, list[str]]) -> list[str]:
    """Names left after repeatedly removing those whose targets are all removed."""
    pending = dict(graph)
    while ready := [name for name in pending if not set(pending[name]) & set(pending)]:
        for name in ready:
            del pending[name]
    return sorted(pending)


def _reference_problems(registry: Path) -> list[str]:
    manifests, presets = _manifests(registry), _presets(registry)
    aliases = _json(registry / "aliases.json")
    problems = []
    for folder, manifest in manifests.items():
        for field in ("dependencies", "conflicts"):
            missing = set(manifest[field]) - set(manifests)
            problems += [f"{folder}: {field} missing {name}" for name in sorted(missing)]
    for name, preset in presets.items():
        missing = (set(preset["skills"]) - set(manifests)) | (set(preset["extends"]) - set(presets))
        problems += [f"preset {name}: missing {target}" for target in sorted(missing)]
    for kind, known in (("skills", set(manifests)), ("presets", set(presets))):
        for name, target in aliases[kind].items():
            if target not in known:
                problems.append(f"alias {name}: missing {target}")
            if name in known:
                problems.append(f"alias {name}: hides a real id")
    graphs = (
        {name: manifest["dependencies"] for name, manifest in manifests.items()},
        {name: preset["extends"] for name, preset in presets.items()},
    )
    problems += [f"cycle through {name}" for graph in graphs for name in _cycles(graph)]
    names = [*manifests, *presets, *aliases["skills"], *aliases["presets"]]
    problems += [f"{name}: reserved prefix" for name in names if name.startswith("agentic-")]
    return problems


def _activation_problems(registry: Path) -> list[str]:
    problems = []
    for folder, manifest in _manifests(registry).items():
        agent = (registry / "skills" / folder / "agents" / "openai.yaml").read_text("utf-8")
        if manifest.get("default_enabled") is not False:
            problems.append(f"{folder}: enabled by default")
        if "allow_implicit_invocation: false" not in agent:
            problems.append(f"{folder}: implicit invocation allowed in Codex")
        entry = (registry / "skills" / folder / manifest["entrypoint"]).read_text("utf-8")
        frontmatter = entry.split("\n---\n")[0].splitlines()
        if "disable-model-invocation: true" not in frontmatter:
            problems.append(f"{folder}: implicit invocation allowed in Claude Code and Cursor")
    return problems


def _declaration_problems(registry: Path) -> list[str]:
    notice = (registry / "NOTICE").read_text(encoding="utf-8")
    problems = []
    for folder, manifest in _manifests(registry).items():
        entry = (registry / "skills" / folder / manifest["entrypoint"]).read_text("utf-8")
        if manifest["supported_agents"] != manifest["compatibility"]["agents"]:
            problems.append(f"{folder}: supported agents differ")
        header = (
            f'---\nname: {folder}\ndescription: "{manifest["description"]}"\n'
            "disable-model-invocation: true\n---\n"
        )
        if not entry.startswith(header):
            problems.append(f"{folder}: frontmatter differs from the manifest")
        for source in manifest["provenance"]["lineage"]:
            if source["repository"] not in notice or folder not in notice:
                problems.append(f"{folder}: lineage missing from NOTICE")
    return problems


CHECKS = (
    _schema_problems,
    _file_problems,
    _size_problems,
    _reference_problems,
    _activation_problems,
    _declaration_problems,
)


@pytest.mark.parametrize("check", CHECKS)
def test_catalogue_has_no_problems(check: Callable[[Path], list[str]]) -> None:
    assert check(REGISTRY) == []


def test_first_batch_is_the_agreed_one_and_has_no_measurements() -> None:
    manifests = _manifests(REGISTRY)
    assert set(manifests) == BATCH
    assert [name for name, item in manifests.items() if item["evaluation_results"] != []] == []


def test_notice_keeps_the_upstream_licence() -> None:
    notice = (REGISTRY / "NOTICE").read_text(encoding="utf-8")
    for holder in ("2026 Matt Pocock", "2026 DietrichGebert", "2026 VUDOVN", "2025 Jesse Vincent"):
        assert f"Copyright (c) {holder}" in notice
    assert "Permission is hereby granted, free of charge" in notice
    assert "The above copyright notice and this permission notice shall be included" in notice
    assert "https://www.apache.org/licenses/LICENSE-2.0" in notice


@pytest.mark.parametrize(
    ("change", "valid"),
    [
        ({}, True),
        ({"id": "agentic-sample"}, False),
        ({"dependencies": ["agentic-sample"]}, False),
        ({"files": ["manifest.json", "../SKILL.md"]}, False),
        ({"files": ["manifest.json", "C:/SKILL.md"]}, False),
        ({"entrypoint": "/SKILL.md"}, False),
        ({"default_enabled": False}, False),
        ({"upstream": {}}, False),
    ],
)
def test_schema_reads_skillmesh_manifests(change: dict[str, Any], valid: bool) -> None:
    schema = _json(REGISTRY / "skill.schema.json")
    Draft202012Validator.check_schema(schema)
    assert Draft202012Validator(schema).is_valid({**SKILLMESH_MANIFEST, **change}) is valid


@pytest.fixture
def copy(tmp_path: Path) -> Path:
    return Path(shutil.copytree(REGISTRY, tmp_path / "registry"))


def _edit(registry: Path, skill: str, **fields: Any) -> None:
    path = registry / "skills" / skill / "manifest.json"
    path.write_text(json.dumps({**_json(path), **fields}), encoding="utf-8")


def test_line_endings_do_not_change_hashes_or_sizes(copy: Path) -> None:
    for path in copy.rglob("*.md"):
        path.write_bytes(_content(path).replace(b"\n", b"\r\n"))
    assert _file_problems(copy) + _size_problems(copy) == []


def test_changed_and_unlisted_files_are_reported(copy: Path) -> None:
    (copy / "skills/teach/SKILL.md").write_text("other text\n", encoding="utf-8")
    (copy / "skills/triage/extra.md").write_text("unlisted\n", encoding="utf-8")
    problems = _file_problems(copy)
    assert "teach: hashes differ" in problems
    assert "triage: files differ from the manifest" in problems
    assert [problem.split(":")[0] for problem in _size_problems(copy)] == ["teach"]


def test_missing_targets_and_cycles_are_reported(copy: Path) -> None:
    _edit(copy, "handoff", dependencies=["context-efficiency"])
    _edit(copy, "teach", dependencies=["absent"])
    aliases = {"schemaVersion": 1, "skills": {"old": "gone", "agentic-old": "teach"}, "presets": {}}
    (copy / "aliases.json").write_text(json.dumps(aliases), encoding="utf-8")
    (copy / "presets").mkdir()
    preset = {"id": "loop", "version": "1.0.0", "extends": ["loop"], "skills": ["nowhere"]}
    (copy / "presets/loop.json").write_text(json.dumps(preset), encoding="utf-8")
    assert sorted(_reference_problems(copy)) == [
        "agentic-old: reserved prefix",
        "alias old: missing gone",
        "cycle through context-efficiency",
        "cycle through handoff",
        "cycle through loop",
        "preset loop: missing nowhere",
        "teach: dependencies missing absent",
    ]


def test_undeclared_origin_measurement_and_activation_are_reported(copy: Path) -> None:
    provenance = _manifests(copy)["teach"]["provenance"]
    for field in ("license", "origin", "commit"):
        _edit(copy, "teach", provenance={k: v for k, v in provenance.items() if k != field})
        assert _schema_problems(copy) == [f"teach: '{field}' is a required property"]
    _edit(copy, "teach", provenance=provenance, evaluation_results=[{"score": 1}])
    assert len(_schema_problems(copy)) == 1
    _edit(copy, "teach", evaluation_results=[], default_enabled=True)
    agent = copy / "skills/triage/agents/openai.yaml"
    agent.write_text("policy:\n  allow_implicit_invocation: true\n", encoding="utf-8")
    assert len(_schema_problems(copy)) == 1
    # In the text, the same words protect nothing.
    entry = copy / "skills/wizard/SKILL.md"
    field = "disable-model-invocation: true\n"
    entry.write_text(entry.read_text("utf-8").replace(field, "") + field, encoding="utf-8")
    assert sorted(_activation_problems(copy)) == [
        "teach: enabled by default",
        "triage: implicit invocation allowed in Codex",
        "wizard: implicit invocation allowed in Claude Code and Cursor",
    ]
