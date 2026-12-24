from agentic_intelligence.contradictions import ContradictionDetector
from agentic_intelligence.graph_validation import GraphValidator
from agentic_intelligence.models import KnowledgeEdge, KnowledgeNode
from agentic_intelligence.readiness import ReadinessEvaluator
from agentic_intelligence.store import KnowledgeStore


def test_structured_logical_and_explicit_conflicts(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    common = {"subject": "guest", "predicate": "may_cancel", "object": "reservation"}
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "Allow", "Guest may cancel",
                                    payload={**common, "polarity": True}))
    store.upsert_node(KnowledgeNode("RULE-1", "business_rule", "Deny", "Guest may not cancel",
                                    payload={**common, "polarity": False}))
    conflict = ContradictionDetector(store).detect()[0]
    assert conflict.kind == "logical"
    assert conflict.status == "unresolved"
    assert conflict.id.startswith("CONFLICT-")
    store.upsert_node(KnowledgeNode("DOC-1", "note", "A", "A"))
    store.upsert_node(KnowledgeNode("DOC-2", "note", "B", "B"))
    store.add_edge(KnowledgeEdge("DOC-1", "DOC-2", "contradicts"))
    assert any(item.kind == "source" for item in ContradictionDetector(store).detect())
    store.close()


def test_nonoverlapping_values_are_not_contradictions(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("R1", "business_rule", "Old", "48 hours",
                                    payload={"topic": "cancellation", "value": "48h",
                                             "effective_to": "2025-12-31T00:00:00Z"}))
    store.upsert_node(KnowledgeNode("R2", "business_rule", "New", "72 hours",
                                    payload={"topic": "cancellation", "value": "72h",
                                             "effective_from": "2026-01-01T00:00:00Z"}))
    assert ContradictionDetector(store).detect() == []
    store.close()


def test_optional_semantic_backend_flags_same_topic_conflict(tmp_path):
    class Backend:
        def conflict(self, left, right):
            return 0.93

    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "A", "Cancel until check-in",
                                    payload={"topic": "cancellation"}))
    store.upsert_node(KnowledgeNode("RULE-1", "business_rule", "B", "No cancellation within 24h",
                                    payload={"topic": "cancellation"}))
    conflict = ContradictionDetector(store, Backend()).detect()[0]
    assert conflict.kind == "logical"
    assert conflict.confidence == 0.93
    store.close()


def test_automatic_conflicts_respect_domain_and_validity_window(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("R1", "business_rule", "Hotel", "48 hours", domain="hospitality",
                                    payload={"topic": "cancellation", "value": "48h"}))
    store.upsert_node(KnowledgeNode("R2", "business_rule", "Market", "72 hours", domain="marketplace",
                                    payload={"topic": "cancellation", "value": "72h"}))
    common = {"subject": "guest", "predicate": "may_cancel", "object": "reservation"}
    store.upsert_node(KnowledgeNode("R3", "business_rule", "Old", "May cancel", domain="hospitality",
                                    payload={**common, "polarity": True,
                                             "effective_to": "2025-12-31T00:00:00Z"}))
    store.upsert_node(KnowledgeNode("R4", "business_rule", "New", "Cannot cancel", domain="hospitality",
                                    payload={**common, "polarity": False,
                                             "effective_from": "2026-01-01T00:00:00Z"}))
    assert ContradictionDetector(store).detect() == []
    store.close()


def test_invalid_temporal_metadata_blocks_readiness_without_crashing(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("R1", "business_rule", "First", "48 hours",
                                    payload={"topic": "cancellation", "value": "48h",
                                             "effective_from": "not-a-date"}))
    store.upsert_node(KnowledgeNode("R2", "business_rule", "Second", "72 hours",
                                    payload={"topic": "cancellation", "value": "72h"}))
    store.upsert_node(KnowledgeNode("R3", "business_rule", "Reversed", "Unavailable",
                                    payload={"effective_from": "2027-01-02T00:00:00Z",
                                             "effective_to": "2027-01-01T00:00:00Z"}))
    assert {issue.node_ids[0] for issue in GraphValidator(store).validate()
            if issue.code == "invalid_temporal_metadata"} == {"R1", "R3"}
    assert any(item["code"] == "invalid_temporal_metadata"
               for item in ReadinessEvaluator(store).evaluate().blockers)
    assert len(ContradictionDetector(store).detect()) == 1
    store.close()
