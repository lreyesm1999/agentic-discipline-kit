import pytest

from agentic_intelligence.graph_validation import GraphValidator
from agentic_intelligence.models import KnowledgeNode
from agentic_intelligence.readiness import ReadinessEvaluator
from agentic_intelligence.store import KnowledgeStore


def test_assumption_cannot_become_user_decision_without_authority(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("ASM-1", "assumption", "A", "Unknown", epistemic_type="assumption"))
    promoted = store.get_node("ASM-1")
    assert promoted is not None
    promoted.epistemic_type = "user_decision"
    with pytest.raises(ValueError, match="explicit user answer"):
        store.upsert_node(promoted)
    assert store.get_node("ASM-1").epistemic_type == "assumption"
    promoted.payload["decision_authority"] = "explicit_user_answer"
    store.upsert_node(promoted)
    assert store.get_node("ASM-1").epistemic_type == "user_decision"
    store.close()


@pytest.mark.parametrize(
    ("target_id", "target_type", "target_domain", "expected"),
    [
        ("missing", None, None, "dangling_supersession"),
        ("B", "requirement", "general", "invalid_supersession"),
        ("B", "evidence", "other", "invalid_supersession"),
        ("A", None, None, "prohibited_cycle"),
    ],
)
def test_invalid_supersession_blocks_readiness(tmp_path, target_id, target_type, target_domain, expected):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("A", "evidence", "A", "Claim", source_ids=["SRC"],
                                    superseded_by=target_id))
    store.upsert_node(KnowledgeNode("SRC", "source", "S", "Source"))
    if target_type is not None:
        store.upsert_node(KnowledgeNode("B", target_type, "B", "Claim", domain=target_domain))
    assert expected in {issue.code for issue in GraphValidator(store).validate()}
    assert expected in {item["code"] for item in ReadinessEvaluator(store).evaluate().blockers}
    store.close()


def test_supersession_chain_cycle_is_rejected(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    for node_id, target_id in (("A", "B"), ("B", "C"), ("C", "A")):
        store.upsert_node(KnowledgeNode(node_id, "requirement", node_id, node_id,
                                        superseded_by=target_id))
    assert any(issue.code == "prohibited_cycle" and len(issue.node_ids) == 4
               for issue in GraphValidator(store).validate())
    assert not ReadinessEvaluator(store).evaluate().ready
    store.close()
