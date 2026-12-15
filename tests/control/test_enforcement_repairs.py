"""Adversarial checks for the completion, checkpoint and ownership gates.

These talk to a real control-plane database and the real filesystem. Nothing here stubs
the verdict that decides whether a task may close.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest
from assurance_support import PASSES, checkpoint, claimed, contract, sources

from agentic_discipline.control.assurance import service
from agentic_discipline.control.assurance.resolver import obligations_for
from agentic_discipline.control.contracts import ControlError
from agentic_discipline.control.plane import Plane, adopt
from agentic_discipline.control.verification import (
    classify_changes,
    complete,
    verify,
)


@pytest.fixture
def plane(tmp_path: Path) -> Any:
    sources(tmp_path, {"src/a.py": "value = 1\n", "src/b.py": "other = 1\n"})
    adopt(tmp_path)
    with Plane(tmp_path) as opened:
        yield opened


def _claimed(plane: Any, scope: list[str]) -> tuple[str, str]:
    return claimed(plane, contract(scope=scope, verification=[{"kind": "unit", "command": PASSES, "acceptance": [0]}]))


def _break(plane: Any, task_id: str) -> None:
    """Leave one mandatory obligation that no recorded verifier can close.

    It is a separate record from the compiled claim, so a later recompile cannot
    quietly replace its verifiers and mark it resolved.
    """
    service.compile_plan(plane, task_id, phase="INITIAL")
    obligation = next(item for item in obligations_for(plane, task_id) if item["mandatory"])
    with plane.store.transaction():
        plane.store.put(
            "obligation",
            {
                **obligation,
                "id": "PO-open",
                "claim": "this claim has no verifier",
                "required_verifiers": ["missing-verifier"],
                "status": "UNRESOLVED",
                "mandatory": True,
                "enforced": True,
            },
        )


def test_unresolved_mandatory_obligation_blocks_completion(plane: Any) -> None:
    task_id, session = _claimed(plane, ["src/a.py"])
    (plane.root / "src" / "a.py").write_text("value = 2\n", encoding="utf-8")
    _break(plane, task_id)
    verify(plane, task_id, session)
    plane.checkpoint(task_id, session, checkpoint())

    with pytest.raises(ControlError) as refused:
        complete(plane, task_id, session)

    assert refused.value.code == "PROOF_DEBT"
    assert plane.store.get(task_id, "task")["state"] != "COMPLETED"
    assert plane.store.get("PO-open", "obligation")["status"] == "UNRESOLVED"


def test_resolved_mandatory_obligation_can_complete(plane: Any) -> None:
    task_id, session = _claimed(plane, ["src/a.py"])
    (plane.root / "src" / "a.py").write_text("value = 2\n", encoding="utf-8")
    service.compile_plan(plane, task_id, phase="INITIAL")
    verify(plane, task_id, session)
    plane.checkpoint(task_id, session, checkpoint())

    completed = complete(plane, task_id, session)

    assert completed["state"] == "COMPLETED"
    assert obligations_for(plane, task_id)[0]["status"] == "VERIFIED"
    certification = completed["certification"]
    assert certification["task_id"] == task_id
    assert certification["evidence_ids"]
    assert "contract_hash" in certification
    assert "diff_hash" in certification
    assert certification["files"]["src/a.py"]
    assert certification["completed_at"] == completed["completed_at"]


def test_optional_unresolved_obligation_does_not_block(plane: Any) -> None:
    task_id, session = _claimed(plane, ["src/a.py"])
    (plane.root / "src" / "a.py").write_text("value = 2\n", encoding="utf-8")
    service.compile_plan(plane, task_id, phase="INITIAL")
    required = next(item for item in obligations_for(plane, task_id) if item["mandatory"])
    optional = {
        **required,
        "id": "PO-optional",
        "claim": "optional note",
        "mandatory": False,
        "enforced": False,
        "status": "UNRESOLVED",
        "required_verifiers": ["missing-verifier"],
    }
    with plane.store.transaction():
        plane.store.put("obligation", optional)
    verify(plane, task_id, session)
    plane.checkpoint(task_id, session, checkpoint())

    completed = complete(plane, task_id, session)

    assert completed["state"] == "COMPLETED"
    assert plane.store.get("PO-optional", "obligation")["status"] == "UNRESOLVED"


def test_checkpoint_refuses_a_file_outside_scope_and_a_lying_list(plane: Any) -> None:
    task_id, session = _claimed(plane, ["src/a.py"])
    (plane.root / "src" / "a.py").write_text("value = 2\n", encoding="utf-8")
    (plane.root / "src" / "b.py").write_text("other = 2\n", encoding="utf-8")
    before = {item["id"] for item in plane.store.list("checkpoint")}

    with pytest.raises(ControlError) as verify_refused:
        verify(plane, task_id, session)
    with pytest.raises(ControlError) as checkpoint_refused:
        plane.checkpoint(
            task_id,
            session,
            {**checkpoint(), "modified_files": ["src/a.py"]},
        )

    assert verify_refused.value.code == "SCOPE_EXCEEDED"
    assert checkpoint_refused.value.code == "SCOPE_EXCEEDED"
    assert {item["id"] for item in plane.store.list("checkpoint")} == before


def test_a_lie_about_in_scope_files_is_rejected(plane: Any) -> None:
    task_id, session = _claimed(plane, ["src"])
    (plane.root / "src" / "a.py").write_text("value = 2\n", encoding="utf-8")

    with pytest.raises(ControlError) as refused:
        plane.checkpoint(
            task_id,
            session,
            {**checkpoint(), "modified_files": ["src/a.py", "src/b.py"]},
        )

    assert refused.value.code == "INVALID_CHECKPOINT"
    assert plane.store.list("checkpoint") == []


def test_a_change_after_completion_is_drift_and_not_part_of_the_closed_task(plane: Any) -> None:
    task_id, session = _claimed(plane, ["src/a.py"])
    (plane.root / "src" / "a.py").write_text("value = 2\n", encoding="utf-8")
    service.compile_plan(plane, task_id, phase="INITIAL")
    verify(plane, task_id, session)
    plane.checkpoint(task_id, session, checkpoint())
    complete(plane, task_id, session)
    certified = plane.store.get(task_id, "task")["certification"]["files"]["src/a.py"]

    (plane.root / "src" / "a.py").write_text("value = 9\n", encoding="utf-8")

    drift = [
        item
        for item in classify_changes(plane)
        if item["disposition"] == "POST_CHECKPOINT_DRIFT" and item["path"] == "src/a.py"
    ]
    assert drift and drift[0]["task_id"] == task_id
    assert plane.store.get(task_id, "task")["state"] == "COMPLETED"
    assert plane.store.get(task_id, "task")["certification"]["files"]["src/a.py"] == certified
    assert not any(
        task["state"] not in {"COMPLETED", "CANCELLED"}
        and "src/a.py" in task["scope"]
        and task["id"] != task_id
        for task in plane.store.list("task")
    )


def test_a_file_written_with_no_owner_stays_unmanaged(plane: Any) -> None:
    (plane.root / "src" / "stray.py").write_text("stray = 1\n", encoding="utf-8")

    found = [item for item in classify_changes(plane) if item["path"] == "src/stray.py"]

    assert found == [{"path": "src/stray.py", "disposition": "UNMANAGED"}]
    task_id, session = _claimed(plane, ["src/a.py"])
    (plane.root / "src" / "a.py").write_text("value = 2\n", encoding="utf-8")
    service.compile_plan(plane, task_id, phase="INITIAL")
    verify(plane, task_id, session)
    plane.checkpoint(task_id, session, checkpoint())
    completed = complete(plane, task_id, session)

    assert "src/stray.py" not in completed["certification"]["files"]
    assert [item["disposition"] for item in classify_changes(plane) if item["path"] == "src/stray.py"] == [
        "UNMANAGED"
    ]


def test_an_execution_task_without_a_work_request_is_refused(plane: Any) -> None:
    payload = contract()
    del payload["task_type"]

    with pytest.raises(ControlError) as refused:
        plane.create_task(payload)

    assert refused.value.code == "WORK_REQUEST_REQUIRED"
    assert plane.store.list("task") == []


def test_a_full_execution_flow_completes_only_after_proof_and_checkpoint(plane: Any) -> None:
    with plane.store.transaction():
        request = plane.store.put(
            "work_request",
            {
                "task_id": "",
                "request": "keep the value",
                "digest": "audit",
                "provenance": {},
                "created_at": 0,
            },
        )
    payload = contract(scope=["src/a.py"])
    del payload["task_type"]
    payload["task_type"] = "execution"
    payload["work_request_id"] = request["id"]
    for verifier in payload["verification"]:
        plane.approve_command(verifier["command"])
    task = plane.create_task(payload)
    plane.ready(task["id"])
    session = plane.join("worker", ["code"])["session"]
    plane.claim(task["id"], session)
    (plane.root / "src" / "a.py").write_text("value = 2\n", encoding="utf-8")
    service.compile_plan(plane, task["id"], phase="INITIAL")

    with pytest.raises(ControlError) as too_soon:
        complete(plane, task["id"], session)
    assert too_soon.value.code == "INVALID_TRANSITION"

    verify(plane, task["id"], session)
    with pytest.raises(ControlError) as no_checkpoint:
        complete(plane, task["id"], session)
    assert no_checkpoint.value.code == "CHECKPOINT_REQUIRED"

    plane.checkpoint(task["id"], session, checkpoint())
    completed = complete(plane, task["id"], session)

    assert completed["state"] == "COMPLETED"
    stored = plane.store.get(task["id"], "task")
    assert stored["work_request_id"] == request["id"]
    assert obligations_for(plane, task["id"])[0]["status"] == "VERIFIED"
    assert stored["certification"]["evidence_ids"]
    assert stored["proof"] == stored["certification"]["evidence_ids"]
    checkpoint_row = plane.store.list("checkpoint")[0]
    assert checkpoint_row["content_hash"]
    assert checkpoint_row["payload"]["certification"]["task_id"] == task["id"]
