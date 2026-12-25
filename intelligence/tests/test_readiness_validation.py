import json

import pytest

from agentic_intelligence.compiler import ContextCompiler
from agentic_intelligence.exporter import HandoffExporter
from agentic_intelligence.models import ContextContract, ContextPack, KnowledgeEdge, KnowledgeNode
from agentic_intelligence.readiness import ReadinessEvaluator
from agentic_intelligence.store import KnowledgeStore
from agentic_intelligence.validation import SchemaValidator


def test_invalid_node_is_rejected_before_persistence(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    with pytest.raises(ValueError, match="confidence"):
        store.upsert_node(KnowledgeNode("REQ-1", "requirement", "bad", "bad", confidence=1.5))
    assert store.list_nodes() == []
    store.close()


def test_schema_validator_rejects_invalid_handoff_and_contract():
    validator = SchemaValidator()
    with pytest.raises(ValueError, match="Invalid handoff"):
        validator.validate("handoff", {"format": "wrong"})
    with pytest.raises(ValueError, match="Invalid contract"):
        validator.validate("contract", {"name": "test", "max_tokens": 1})


def test_missing_provenance_and_required_context_block(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("EVD-1", "evidence", "Evidence", "Claim"))
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Do", payload={"required_context_types": ["requirement"]}))
    codes = {blocker["code"] for blocker in ReadinessEvaluator(store).evaluate().blockers}
    assert {"missing_provenance", "missing_required_context_type"} <= codes
    store.close()


def test_unrelated_constraint_does_not_satisfy_task_requirement(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement",
                                    payload={"required_constraint_types": ["constraint"]}))
    store.upsert_node(KnowledgeNode("CON-UNRELATED", "constraint", "Constraint", "Unrelated rule",
                                    confidence=0.9))
    report = ReadinessEvaluator(store).evaluate()
    assert {blocker["id"] for blocker in report.blockers
            if blocker["code"] == "missing_mandatory_constraint"} == {"TASK-1"}
    store.add_edge(KnowledgeEdge("TASK-1", "CON-UNRELATED", "constrained_by"))
    report = ReadinessEvaluator(store).evaluate()
    assert not any(blocker["code"] == "missing_mandatory_constraint" for blocker in report.blockers)
    constraint = store.get_node("CON-UNRELATED")
    assert constraint is not None
    constraint.freshness = "stale"
    store.upsert_node(constraint)
    report = ReadinessEvaluator(store).evaluate()
    assert any(blocker["code"] == "missing_mandatory_constraint" for blocker in report.blockers)
    store.close()


def test_high_entropy_blocks_only_affected_task(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Do", status="approved",
                                    payload={"required_context_types": ["constraint", "business_rule"]}))
    store.upsert_node(KnowledgeNode("TASK-2", "task", "Other", "Do other", status="approved"))
    report = ReadinessEvaluator(store).evaluate()
    affected = {blocker["id"] for blocker in report.blockers if blocker["code"] == "high_context_entropy"}
    assert affected == {"TASK-1"}
    assert report.metrics["high_entropy_tasks"] == 1
    store.close()


def test_empty_graph_cannot_be_ready(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    report = ReadinessEvaluator(store).evaluate()
    assert not report.ready
    assert {blocker["id"] for blocker in report.blockers if blocker["code"] == "missing_core_type"} == {
        "project", "task", "requirement",
    }
    store.close()


def test_handoff_blocks_when_latest_context_omits_required_type(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("PROJECT-1", "project", "Project", "A project"))
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement the task"))
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "Requirement", "A requirement"))
    store.upsert_node(KnowledgeNode("CON-1", "constraint", "Constraint", "Mandatory but disconnected"))
    context = ContextCompiler(store).compile(
        "TASK-1", ContextContract(name="safety", required_types=["constraint"])
    )
    assert any(item["id"] == "TYPE:constraint" for item in context.excluded)
    out = HandoffExporter(store).export(tmp_path / "export", latest_context=context)
    manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
    readiness = json.loads((out / "handoff" / "readiness.json").read_text(encoding="utf-8"))
    assert not manifest["ready_for_agentic_discipline"]
    assert {blocker["code"] for blocker in readiness["blockers"]} >= {"context_required_type_missing"}
    store.close()


def test_handoff_blocks_when_applicable_mandatory_constraint_is_filtered(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("PROJECT-1", "project", "Project", "A project"))
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement the task"))
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "Requirement", "A requirement"))
    store.upsert_node(KnowledgeNode(
        "CON-1", "constraint", "Approved", "One effect per callback",
        status="approved", epistemic_type="user_decision", applicability=0.1,
        payload={"constraint": {"scope": "callback", "rule": "idempotent", "severity": "mandatory",
                                "verification": "automated_test_required"}},
    ))
    store.add_edge(KnowledgeEdge("TASK-1", "CON-1", "constrained_by"))
    assert ReadinessEvaluator(store).evaluate().ready
    context = ContextCompiler(store).compile("TASK-1", ContextContract(name="handoff"))
    assert "CON-1" not in {item.node.id for item in context.items}
    out = HandoffExporter(store).export(tmp_path / "export", latest_context=context)
    readiness = json.loads((out / "handoff" / "readiness.json").read_text(encoding="utf-8"))
    assert not readiness["ready"]
    assert {item["constraint_id"] for item in readiness["blockers"]
            if item["code"] == "context_mandatory_constraint_missing"} == {"CON-1"}
    store.close()


def test_handoff_rejects_context_without_a_task_root(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("PROJECT-1", "project", "Project", "A project"))
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement the task"))
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "Requirement", "A requirement"))
    assert ReadinessEvaluator(store).evaluate().ready
    context = ContextPack("CTX-INVALID", "PROJECT-1", "handoff", [], 0)
    out = HandoffExporter(store).export(tmp_path / "export", latest_context=context)
    readiness = json.loads((out / "handoff" / "readiness.json").read_text(encoding="utf-8"))
    assert {item["code"] for item in readiness["blockers"]} == {"context_root_not_task"}
    store.close()
