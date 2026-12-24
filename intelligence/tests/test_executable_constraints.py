import json

import pytest

from agentic_intelligence.executable_constraints import ConstraintCompiler
from agentic_intelligence.exporter import HandoffExporter
from agentic_intelligence.integration import AgenticDisciplineBridge
from agentic_intelligence.models import KnowledgeEdge, KnowledgeNode
from agentic_intelligence.readiness import ReadinessEvaluator
from agentic_intelligence.store import KnowledgeStore


def _constraint(node_id: str, *, status: str, epistemic_type: str, severity: str) -> KnowledgeNode:
    return KnowledgeNode(
        node_id, "constraint", "Idempotent processing", "A request causes at most one financial effect",
        status=status, epistemic_type=epistemic_type, source_ids=["REQ-1"],
        payload={"constraint": {"scope": "payment_webhooks", "rule": "single_financial_effect",
                                "severity": severity, "verification": "automated_test_required"}},
    )


def test_explicit_approved_mandatory_constraint_is_normative_in_bridge(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "Requirement", "Approved payment behavior"))
    store.upsert_node(_constraint("CON-APPROVED", status="approved", epistemic_type="user_decision",
                                  severity="mandatory"))
    store.upsert_node(_constraint("CON-PROPOSAL", status="discovered", epistemic_type="recommendation",
                                  severity="mandatory"))
    store.upsert_node(_constraint("CON-ADVISORY", status="approved", epistemic_type="user_decision",
                                  severity="recommended"))
    store.upsert_node(KnowledgeNode("CON-LEGACY", "constraint", "Legacy", "Unstructured rule"))
    exported = HandoffExporter(store).export(tmp_path / "export")
    rows = [json.loads(line) for line in (exported / "handoff" / "executable-constraints.jsonl").read_text(
        encoding="utf-8").splitlines()]
    assert len(rows) == 3
    assert {row["id"] for row in rows if row["normative"]} == {"CON-APPROVED"}
    assert all(row["scope"] == "payment_webhooks" and row["verification"] == "automated_test_required"
               for row in rows)
    (tmp_path / ".agentic").mkdir()
    target = AgenticDisciplineBridge.publish(tmp_path, exported)
    assert target is not None
    assert (target / "executable-constraints.jsonl").read_bytes() == (
        exported / "handoff" / "executable-constraints.jsonl").read_bytes()
    store.close()


def test_constraint_spec_is_schema_checked_and_legacy_node_remains_optional(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    legacy = KnowledgeNode("CON-LEGACY", "constraint", "Legacy", "Legacy rule")
    store.upsert_node(legacy)
    assert ConstraintCompiler.compile(legacy) is None
    invalid = _constraint("CON-BAD", status="approved", epistemic_type="user_decision", severity="unknown")
    with pytest.raises(ValueError, match="constraint"):
        store.upsert_node(invalid)
    wrong_type = KnowledgeNode("REQ-BAD", "requirement", "Wrong", "Wrong type",
                               payload=_constraint("X", status="approved", epistemic_type="user_decision",
                                                   severity="mandatory").payload)
    with pytest.raises(ValueError, match="type"):
        store.upsert_node(wrong_type)
    store.close()


def test_task_is_blocked_by_unapproved_mandatory_constraint(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Process payment"))
    store.upsert_node(_constraint("CON-1", status="discovered", epistemic_type="recommendation",
                                  severity="mandatory"))
    store.add_edge(KnowledgeEdge("TASK-1", "CON-1", "constrained_by"))
    report = ReadinessEvaluator(store).evaluate()
    assert {blocker["constraint_id"] for blocker in report.blockers
            if blocker["code"] == "unapproved_mandatory_constraint"} == {"CON-1"}
    unrelated = _constraint("CON-OTHER", status="discovered", epistemic_type="recommendation",
                             severity="mandatory")
    store.upsert_node(unrelated)
    report = ReadinessEvaluator(store).evaluate()
    assert {blocker["constraint_id"] for blocker in report.blockers
            if blocker["code"] == "unapproved_mandatory_constraint"} == {"CON-1"}
    approved = store.get_node("CON-1")
    assert approved is not None
    approved.status = "approved"
    approved.epistemic_type = "user_decision"
    store.upsert_node(approved)
    report = ReadinessEvaluator(store).evaluate()
    assert not any(blocker["code"] == "unapproved_mandatory_constraint" for blocker in report.blockers)
    unrelated.tier = "global"
    unrelated.tags = ["payment"]
    store.upsert_node(unrelated)
    task = store.get_node("TASK-1")
    assert task is not None
    task.payload["knowledge_tags"] = ["payment"]
    store.upsert_node(task)
    report = ReadinessEvaluator(store).evaluate()
    assert {blocker["constraint_id"] for blocker in report.blockers
            if blocker["code"] == "unapproved_mandatory_constraint"} == {"CON-OTHER"}
    store.close()
