

from agentic_intelligence.models import KnowledgeEdge, KnowledgeNode
from agentic_intelligence.readiness import ReadinessEvaluator
from agentic_intelligence.research_gate import ResearchGate
from agentic_intelligence.store import KnowledgeStore


def test_research_gate_requires_reachable_source_kind(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-AUTH", "task", "Auth", "Implement auth",
                                    payload={"required_source_kinds": ["official_standard", "maintained_oss"]}))
    store.upsert_node(KnowledgeNode("SOURCE-OIDC", "source", "OIDC", "https://openid.net",
                                    payload={"kind": "official_standard"}))
    store.add_edge(KnowledgeEdge("TASK-AUTH", "SOURCE-OIDC", "references"))
    report = ResearchGate(store).evaluate("TASK-AUTH")
    assert not report.passed
    assert report.missing == ("maintained_oss",)
    assert any(blocker["code"] == "research_gate_missing" for blocker in ReadinessEvaluator(store).evaluate().blockers)
    store.upsert_node(KnowledgeNode("SOURCE-OSS", "source", "OSS", "https://github.com/o/r",
                                    payload={"kind": "maintained_oss"}))
    store.add_edge(KnowledgeEdge("TASK-AUTH", "SOURCE-OSS", "references"))
    assert ResearchGate(store).evaluate("TASK-AUTH").passed
    store.close()


def test_research_gate_rejects_stale_or_discarded_sources(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-AUTH", "task", "Auth", "Implement auth",
                                    payload={"required_source_kinds": ["official_standard"]}))
    source = KnowledgeNode("SOURCE-OIDC", "source", "OIDC", "https://openid.net",
                           payload={"kind": "official_standard"})
    store.upsert_node(source)
    store.add_edge(KnowledgeEdge("TASK-AUTH", source.id, "references"))
    assert ResearchGate(store).evaluate("TASK-AUTH").passed
    for status, freshness, successor in (
        ("stale", "high", None),
        ("needs_revalidation", "high", None),
        ("unsupported", "high", None),
        ("blocked", "high", None),
        ("discovered", "stale", None),
        ("discovered", "high", "SOURCE-NEW"),
    ):
        source.status = status
        source.freshness = freshness
        source.superseded_by = successor
        store.upsert_node(source)
        assert ResearchGate(store).evaluate("TASK-AUTH").missing == ("official_standard",)
    store.close()
