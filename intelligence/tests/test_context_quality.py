from agentic_intelligence.compiler import ContextCompiler
from agentic_intelligence.firewall import ContextFirewall
from agentic_intelligence.models import ContextContract, KnowledgeEdge, KnowledgeNode
from agentic_intelligence.store import KnowledgeStore


def test_task_context_reports_entropy_and_dependency_confidence(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement payment", confidence=0.95))
    store.upsert_node(KnowledgeNode("ASM-1", "assumption", "Unknown", "Assume refund", confidence=0.4,
                                    epistemic_type="assumption"))
    store.add_edge(KnowledgeEdge("TASK-1", "ASM-1", "depends_on"))
    contract = ContextContract(required_types=["constraint"], max_tokens=1000)
    pack = ContextCompiler(store).compile("TASK-1", contract)
    assert pack.entropy == "high"
    assert pack.execution_confidence == 0.4
    assert "ASM-1" in pack.blocking_unknowns
    assert pack.information_needs == ["constraint"]
    first_id = pack.id
    store.upsert_node(KnowledgeNode("UNRELATED", "note", "Other", "Other"))
    assert ContextCompiler(store).compile("TASK-1", contract).id == first_id
    root = store.get_node("TASK-1")
    assert root is not None
    root.tags.append("reviewed")
    store.upsert_node(root)
    assert ContextCompiler(store).compile("TASK-1", contract).id != first_id
    store.close()


def test_firewall_reason_codes_for_applicability_and_provenance():
    firewall = ContextFirewall()
    contract = ContextContract(allowed_domains=["payments"], allowed_technologies=["python"])
    evidence = KnowledgeNode("EVD-1", "evidence", "E", "Claim", domain="payments", confidence=0.9)
    assert firewall.evaluate(evidence, contract).reason == "missing_provenance"
    evidence.source_ids = ["SOURCE-1"]
    evidence.applicability = 0.2
    assert firewall.evaluate(evidence, contract).reason == "low_applicability"
    evidence.applicability = 0.9
    evidence.domain = "hotel"
    assert firewall.evaluate(evidence, contract).reason == "domain_mismatch"
    evidence.domain = "payments"
    evidence.payload["technology"] = "java"
    assert firewall.evaluate(evidence, contract).reason == "technology_mismatch"
    evidence.payload["technology"] = "python"
    evidence.superseded_by = "EVD-2"
    assert firewall.evaluate(evidence, contract).reason == "superseded"


def test_confidence_propagates_through_decision_to_assumption(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement", confidence=1.0))
    store.upsert_node(KnowledgeNode("ADR-1", "decision", "Decision", "Use X", confidence=0.8))
    store.upsert_node(KnowledgeNode("ASM-1", "assumption", "Assumption", "Unknown", confidence=0.5,
                                    epistemic_type="assumption"))
    store.add_edge(KnowledgeEdge("TASK-1", "ADR-1", "depends_on"))
    store.add_edge(KnowledgeEdge("ADR-1", "ASM-1", "depends_on"))
    pack = ContextCompiler(store).compile("TASK-1", ContextContract(max_tokens=1000))
    assert pack.execution_confidence == 0.5
    assert any("TASK-1 -> ADR-1 -> ASM-1" in reason for reason in pack.confidence_reasons)
    store.close()


def test_task_declared_context_need_affects_entropy_even_without_contract_requirement(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement", status="approved", confidence=1.0,
                                    payload={"required_context_types": ["constraint"]}))
    pack = ContextCompiler(store).compile("TASK-1", ContextContract())
    assert pack.information_needs == ["constraint"]
    assert pack.entropy == "medium"
    assert {item["id"] for item in pack.excluded} == {"TYPE:constraint"}
    store.close()
