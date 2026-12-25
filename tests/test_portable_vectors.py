"""Replay the language-neutral vectors in tests/vectors against the v2 runtime.

Each JSON file names a `kind`; one interpreter per kind turns a case's `input` into
calls on the current Python implementation and compares the outcome with `expected`.
The files are the contract: a v3 port reuses them with its own interpreters, so
nothing here may decide a verdict the runtime did not produce.
"""

from __future__ import annotations

import hashlib
import json
import re
import sys
from collections.abc import Callable, Iterator
from functools import partial
from pathlib import Path
from typing import Any

import pytest

from agentic_discipline.control.contracts import ControlError, relative_path
from agentic_discipline.control.plane import Plane, adopt
from agentic_discipline.control.verification import (
    check_changes,
    complete,
    completion_proof,
    fresh,
    verify,
)
from agentic_discipline.evidence import append_evidence, verify_ledger

VECTORS = Path(__file__).parent / "vectors"
# Search upwards rather than use parents[1]: mutmut runs this file from a copy in
# mutants/tests/, and mutants/ has no AGENTS.md.
REPOSITORY = next(
    parent for parent in Path(__file__).resolve().parents if (parent / "AGENTS.md").is_file()
)
FORMAT = "adk-vectors/1"


def _suites() -> list[dict[str, Any]]:
    suites = []
    for path in sorted(VECTORS.rglob("*.json")):
        suite = json.loads(path.read_text(encoding="utf-8"))
        suite["_path"] = path.relative_to(VECTORS).as_posix()
        suites.append(suite)
    return suites


SUITES = _suites()


def _cases(kind: str) -> list[Any]:
    return [
        pytest.param(suite, case, id=f"{suite['suite']}::{case['id']}")
        for suite in SUITES
        if suite["kind"] == kind
        for case in suite["cases"]
    ]


def _outcome(action: Callable[[], Any]) -> tuple[str, Any]:
    try:
        return "ok", action()
    except ControlError as error:
        return "error", error.code


@pytest.fixture
def plane(tmp_path: Path) -> Iterator[Plane]:
    (tmp_path / "app.py").write_text("value = 1\n", encoding="utf-8")
    (tmp_path / "test_app.py").write_text("import app\nassert app.value == 1\n", encoding="utf-8")
    adopt(tmp_path)
    with Plane(tmp_path) as project:
        yield project


def _contract(command: list[str], requirements: list[str] | None = None) -> dict[str, Any]:
    return {
        "objective": "Verify value",
        "scope": ["app.py", "test_app.py"],
        "out_of_scope": ["deployment"],
        "requirements": requirements or [],
        "acceptance": ["Value is one"],
        "dependencies": [],
        "boundaries": ["value API"],
        "context": [],
        "verification": [{"kind": "unit", "command": command, "acceptance": [0]}],
        "required_evidence": ["unit"],
        "rollback": "Revert app.py",
        "definition_of_done": "Current proof and checkpoint",
        "risk": "LOW",
        "budget": {
            "max_runtime": 30,
            "max_retries": 2,
            "max_files": 2,
            "max_lines": 100,
            "max_external_calls": 0,
            "max_cost": 0,
        },
    }


UNIT = [sys.executable, "-B", "test_app.py"]
CHECKPOINT = {
    "completed_work": ["local change"],
    "modified_files": ["app.py"],
    "commands_run": [],
    "tests_run": [],
    "test_results": [],
    "failures": [],
    "discoveries": [],
    "assumptions": [],
    "pending_issues": [],
    "current_hypothesis": "Tests establish acceptance",
    "next_action": "Verify then finish",
}


def _force(project: Plane, kind: str, identifier: str, **fields: Any) -> Any:
    with project.store.transaction():
        current = project.store.get(identifier, kind)
        return project.store.put(kind, {**current, **fields}, expected=current["version"])


# --- corpus shape -------------------------------------------------------------------


def test_every_vector_file_is_well_formed() -> None:
    kinds = {
        "documented_order",
        "claim_sequence",
        "path_policy",
        "evidence_binding",
        "ledger",
        "task_transitions",
    }
    assert {s["kind"] for s in SUITES} == kinds
    for suite in SUITES:
        assert suite["format"] == FORMAT, suite["_path"]
        assert suite["suite"] and suite["source"] and suite["description"], suite["_path"]
        identifiers = [case["id"] for case in suite["cases"]]
        assert identifiers and len(identifiers) == len(set(identifiers)), suite["_path"]
        for case in suite["cases"]:
            assert set(case) == {"id", "input", "expected"}, (suite["_path"], case["id"])


# --- authority: documented order -----------------------------------------------------


def _documented_list(heading: str) -> list[str]:
    text = (REPOSITORY / "AGENTS.md").read_text(encoding="utf-8")
    section = text.split(heading + "\n", 1)[1].split("\n## ", 1)[0]
    numbered = re.findall(r"^\d+\.\s+(.+?)\s*$", section, re.M)
    if numbered:
        return numbered
    block = section.split("```text\n", 1)[1].split("```", 1)[0]
    return [line.removeprefix("→").strip() for line in block.splitlines() if line.strip()]


def test_documented_order_matches_agents_md() -> None:
    (suite,) = [s for s in SUITES if s["kind"] == "documented_order"]
    for section in suite["sections"].values():
        assert _documented_list(section["heading"]) == section["items"]


@pytest.mark.parametrize(("suite", "case"), _cases("documented_order"))
def test_documented_order_vector(suite: dict[str, Any], case: dict[str, Any]) -> None:
    items = _documented_list(suite["sections"][case["input"]["section"]]["heading"])
    challenger = items.index(case["input"]["challenger"])
    incumbent = items.index(case["input"]["incumbent"])
    assert {"may_override": challenger < incumbent} == case["expected"]


# --- authority: claim disposition ----------------------------------------------------


def test_claim_authority_ranks_match_the_runtime() -> None:
    from agentic_discipline.control.contracts import AUTHORITIES

    (suite,) = [s for s in SUITES if s["kind"] == "claim_sequence"]
    assert suite["authority_ranks"] == AUTHORITIES


@pytest.mark.parametrize(("suite", "case"), _cases("claim_sequence"))
def test_claim_sequence_vector(plane: Plane, suite: dict[str, Any], case: dict[str, Any]) -> None:
    given = case["input"]
    subject = plane.knowledge.apply(
        [
            {
                "graph": "requirement",
                "type": "requirement",
                "name": "Orders retention",
                "source_ref": "brief.md",
                "authority": "human",
                "confidence": 1,
                "observation": "DECLARED",
                "lifecycle": given["subject_lifecycle"],
            }
        ],
        plane.store.knowledge_version,
        "seed",
    )["entities"][0]
    task_id = None
    if "readiness" in case["expected"]:
        plane.approve_command(UNIT)
        task_id = plane.create_task(_contract(UNIT, [subject["id"]]))["id"]

    steps, created = [], []
    for claim in given["claims"]:
        data = {
            "subject": subject["id"],
            "predicate": "retention_days",
            "value": claim["value"],
            "source_ref": "brief.md",
            "authority": claim["authority"],
            "confidence": 1,
            "observation": claim["observation"],
        }
        if "id" in claim:
            data["id"] = claim["id"]
        for key in claim.get("omit", []):
            del data[key]
        kind, value = _outcome(partial(plane.knowledge.claim, data))
        if kind == "ok":
            created.append(value["id"])
            steps.append({"disposition": value["disposition"]})
        else:
            steps.append({"error": value})

    observed: dict[str, Any] = {
        "steps": steps,
        "final": [plane.store.get(i, "claim")["disposition"] for i in created],
    }
    if task_id is not None:
        observed["readiness"] = plane.readiness(task_id)["status"]
    assert observed == case["expected"]


# --- authority: path policy ----------------------------------------------------------


def test_default_protected_paths_match_adoption(plane: Plane) -> None:
    (suite,) = [s for s in SUITES if s["kind"] == "path_policy"]
    assert plane.policy()["protected_paths"] == suite["default_protected_paths"]


@pytest.mark.parametrize(("suite", "case"), _cases("path_policy"))
def test_path_policy_vector(plane: Plane, suite: dict[str, Any], case: dict[str, Any]) -> None:
    given = case["input"]
    if "relative_path" in given:
        kind, value = _outcome(lambda: relative_path(given["relative_path"]))
        observed = {"path": value} if kind == "ok" else {"error": value}
    else:
        target = plane.root / given["changed_path"]
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text("changed\n", encoding="utf-8")
        task = {
            "state": "CLAIMED",
            "scope": ["."],
            "budget": {"max_files": 100, "max_lines": 10_000},
            "initial_files": {},
            "initial_links": {},
        }
        kind, value = _outcome(lambda: check_changes(plane, task))
        observed = {"verdict": "ALLOWED"} if kind == "ok" else {"error": value}
    assert observed == case["expected"]


# --- freshness: evidence binding -----------------------------------------------------


def _predicate(plane: Plane, given: dict[str, Any]) -> dict[str, Any]:
    evidence_id = "evidence-vector"
    recorded = given["recorded_artifact"].encode("utf-8")
    stated = given["artifact_hash"]
    artifact_hash = (
        hashlib.sha256(recorded).hexdigest() if stated == "sha256(recorded_artifact)" else stated
    )
    folder = plane.directory / "evidence"
    folder.mkdir(exist_ok=True)
    if given["current_artifact"] is not None:
        (folder / f"{evidence_id}.json").write_bytes(given["current_artifact"].encode("utf-8"))
    evidence = {
        "id": evidence_id,
        "artifact_hash": artifact_hash,
        "binding": given["recorded_binding"],
    }
    return {"fresh": fresh(plane, evidence, given["current_binding"])}


def _lifecycle(plane: Plane, given: dict[str, Any]) -> dict[str, Any]:
    if not given["verifier_passes"]:
        (plane.root / "test_app.py").write_text("raise SystemExit(1)\n", encoding="utf-8")
    plane.approve_command(UNIT)
    task_id = plane.create_task(_contract(UNIT))["id"]
    plane.ready(task_id)
    session = plane.join("worker", ["code", "terminal"])["session"]
    plane.claim(task_id, session)
    plane.checkpoint(task_id, session, CHECKPOINT)
    report = verify(plane, task_id, session)
    (proof,) = report["evidence"]
    artifact = plane.directory / "evidence" / f"{proof['id']}.json"
    for mutation in given["mutations"]:
        if "write" in mutation:
            target = plane.root / mutation["write"]
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(mutation["text"], encoding="utf-8")
        elif mutation.get("tamper_artifact"):
            artifact.write_bytes(artifact.read_bytes() + b" ")
        elif mutation.get("delete_artifact"):
            artifact.unlink()
        elif mutation.get("mark_stale"):
            _force(plane, "evidence", proof["id"], stale=True)
        elif "set_result" in mutation:
            _force(plane, "evidence", proof["id"], result=mutation["set_result"])
        elif "set_task_acceptance" in mutation:
            _force(plane, "task", task_id, acceptance=mutation["set_task_acceptance"])
        elif "set_task_state" in mutation:
            _force(plane, "task", task_id, state=mutation["set_task_state"])
        else:  # a vector file naming an unknown mutation
            raise AssertionError(f"unknown mutation {mutation}")
    task = plane.store.get(task_id, "task")
    kind, value = _outcome(lambda: completion_proof(plane, task))
    finished, outcome = _outcome(lambda: complete(plane, task_id, session))
    return {
        "verification": report["status"],
        "completion_proof": "ACCEPTED" if kind == "ok" else {"error": value},
        "completion": {"state": outcome["state"]} if finished == "ok" else {"error": outcome},
    }


@pytest.mark.parametrize(("suite", "case"), _cases("evidence_binding"))
def test_evidence_binding_vector(plane: Plane, suite: dict[str, Any], case: dict[str, Any]) -> None:
    given = case["input"]
    if "predicate" in given:
        observed = _predicate(plane, given["predicate"])
    else:
        observed = _lifecycle(plane, given["lifecycle"])
    assert observed == case["expected"]


# --- freshness: ledger ---------------------------------------------------------------


def _rewrite(ledger: Path, records: list[dict[str, Any]]) -> None:
    ledger.write_text(
        "".join(json.dumps(record, sort_keys=True) + "\n" for record in records),
        encoding="utf-8",
    )


@pytest.mark.parametrize(("suite", "case"), _cases("ledger"))
def test_ledger_vector(tmp_path: Path, suite: dict[str, Any], case: dict[str, Any]) -> None:
    given = case["input"]
    ledger = tmp_path / "evidence" / "ledger.jsonl"
    artifacts = []
    statuses = []
    for index, record in enumerate(given["records"], 1):
        artifact = tmp_path / f"artifact-{index}.txt"
        artifact.write_bytes(record["artifact"].encode("utf-8"))
        artifacts.append(artifact)
        appended = append_evidence(
            ledger,
            artifact,
            tool=record["tool"],
            command=record["command"],
            exit_code=record["exit_code"],
        )
        statuses.append(appended["status"])

    records = [json.loads(line) for line in ledger.read_text().splitlines()] if artifacts else []
    for mutation in given["mutations"]:
        if "rewrite_artifact" in mutation:
            artifacts[mutation["rewrite_artifact"] - 1].write_bytes(
                mutation["text"].encode("utf-8")
            )
        elif "delete_artifact" in mutation:
            artifacts[mutation["delete_artifact"] - 1].unlink()
        elif "edit_record" in mutation:
            records[mutation["edit_record"] - 1][mutation["field"]] = mutation["value"]
        elif "remove_field" in mutation:
            del records[mutation["remove_field"] - 1][mutation["field"]]
        elif "drop_record" in mutation:
            del records[mutation["drop_record"] - 1]
        elif "swap_records" in mutation:
            left, right = (i - 1 for i in mutation["swap_records"])
            records[left], records[right] = records[right], records[left]
        else:  # a vector file naming an unknown mutation
            raise AssertionError(f"unknown mutation {mutation}")
    if given["mutations"]:
        _rewrite(ledger, records)

    result = verify_ledger(ledger, check_artifacts=given["check_artifacts"])
    placeholders = {str(a.resolve()): f"<artifact {i}>" for i, a in enumerate(artifacts, 1)}
    errors = []
    for error in result["errors"]:
        for path, label in placeholders.items():
            error = error.replace(path, label)
        errors.append(error)
    observed = {
        "appended_statuses": statuses,
        "status": result["status"],
        "records": result["records"],
        "errors": errors,
    }
    assert observed == case["expected"]


# --- workflow: task transitions ------------------------------------------------------


def test_transition_table_matches_the_runtime() -> None:
    from agentic_discipline.control.contracts import TRANSITIONS

    (suite,) = [s for s in SUITES if s["kind"] == "task_transitions"]
    assert set(suite["states"]) == set(TRANSITIONS)
    assert {state: set(after) for state, after in suite["transitions"].items()} == TRANSITIONS
    assert [s for s in suite["states"] if not TRANSITIONS[s]] == suite["terminal"]


@pytest.mark.parametrize(("suite", "case"), _cases("task_transitions"))
def test_task_transition_vector(plane: Plane, suite: dict[str, Any], case: dict[str, Any]) -> None:
    given = case["input"]
    if given.get("approve_command", True):
        plane.approve_command(UNIT)
    task_id = plane.create_task(_contract(UNIT))["id"]
    _force(
        plane,
        "task",
        task_id,
        state=given["from"],
        active_run="run-vector" if given.get("active_run") else None,
        blocker=given.get("blocker"),
    )
    if given["operation"] == "transition":
        kind, value = _outcome(lambda: plane.transition(task_id, given["to"], given["reason"]))
    else:
        kind, value = _outcome(lambda: plane.ready(task_id))
    observed = {"state": value["state"]} if kind == "ok" else {"error": value}
    assert observed == case["expected"]
    if kind == "error":
        assert plane.store.get(task_id, "task")["state"] == given["from"]
