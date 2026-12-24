
import pytest

from agentic_intelligence.compiler import ContextCompiler
from agentic_intelligence.disclosure import ContextDisclosure
from agentic_intelligence.models import ContextContract, KnowledgeEdge, KnowledgeNode
from agentic_intelligence.raw_archive import RawArtifactArchive
from agentic_intelligence.research_providers import WebResearchProvider
from agentic_intelligence.research_service import ResearchService
from agentic_intelligence.store import KnowledgeStore


def test_context_disclosure_expands_evidence_only_at_l3(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement", confidence=1.0))
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "Requirement", "User approved behavior",
                                    confidence=1.0, epistemic_type="user_decision"))
    store.upsert_node(KnowledgeNode("SOURCE-1", "source", "Source", "https://example.org/guide",
                                    confidence=0.9, payload={"uri": "https://example.org/guide", "license": "MIT"}))
    store.upsert_node(KnowledgeNode("EVD-1", "evidence", "Evidence", "External observation",
                                    confidence=0.9, source_ids=["SOURCE-1"],
                                    payload={"evidence_locations": {"SOURCE-1": "section:3"}}))
    store.upsert_node(KnowledgeNode("EVD-FEEDBACK-1", "feedback_signal", "Feedback", "Production observation",
                                    confidence=0.9, source_ids=["SOURCE-1"]))
    store.add_edge(KnowledgeEdge("TASK-1", "REQ-1", "implements"))
    store.add_edge(KnowledgeEdge("REQ-1", "EVD-1", "supported_by"))
    store.add_edge(KnowledgeEdge("TASK-1", "EVD-FEEDBACK-1", "warned_by"))
    pack = ContextCompiler(store).compile("TASK-1", ContextContract(min_confidence=0.5))
    disclosure = ContextDisclosure(store)
    l0 = disclosure.render(pack, "L0")
    assert "task_context" not in l0
    l2 = disclosure.render(pack, "L2")
    assert {item["id"] for item in l2["task_context"]} == {"TASK-1", "REQ-1"}
    assert "evidence" not in l2
    l3 = disclosure.render(pack, "L3")
    assert {item["id"] for item in l3["evidence"]} == {"EVD-1", "EVD-FEEDBACK-1"}
    assert next(item for item in l3["evidence"] if item["id"] == "EVD-1")["locations"] == {
        "SOURCE-1": "section:3"}
    assert l3["sources"][0]["uri"] == "https://example.org/guide"
    automatic = disclosure.render(pack, "auto")
    assert automatic["level"] == "L2"
    assert automatic["disclosure_policy"]["reasons"] == ("task_context_sufficient",)
    pack.blocking_unknowns.append("ASSUMPTION-1")
    expanded = disclosure.render(pack, "auto")
    assert expanded["level"] == "L3"
    assert "blocking_unknowns" in expanded["disclosure_policy"]["reasons"]
    assert {item["id"] for item in expanded["evidence"]} == {"EVD-1", "EVD-FEEDBACK-1"}
    assert "raw_sources" not in expanded
    assert disclosure.choose_level(pack, purpose="verification").level == "L3"
    store.close()


def test_research_raw_artifact_is_available_only_at_l4_and_hash_checked(tmp_path):
    store = KnowledgeStore(tmp_path / ".agentic-intelligence" / "state.db")
    run = ResearchService(store, WebResearchProvider(lambda _: b"<p>Verified source sentence.</p>")).run(
        "https://example.org/guide"
    )
    assert len(run.evidence_ids) == 1
    store.upsert_node(KnowledgeNode("TASK-RAW", "task", "Task", "Use the evidence"))
    store.add_edge(KnowledgeEdge("TASK-RAW", run.evidence_ids[0], "informed_by"))
    pack = ContextCompiler(store).compile("TASK-RAW", ContextContract(min_confidence=0.5))
    disclosure = ContextDisclosure(store)
    assert "raw_sources" not in disclosure.render(pack, "L3")
    raw_sources = disclosure.render(pack, "L4")["raw_sources"]
    assert len(raw_sources) == 1
    assert raw_sources[0]["available"]
    assert raw_sources[0]["content"] == "<p>Verified source sentence.</p>"
    digest = raw_sources[0]["raw_hash"]
    archive = RawArtifactArchive(store.path.parent / "raw")
    assert archive.load(digest) == b"<p>Verified source sentence.</p>"
    archive._path(digest).write_bytes(b"tampered")
    with pytest.raises(ValueError, match="hash mismatch"):
        disclosure.render(pack, "L4")
    archive._path(digest).unlink()
    missing = disclosure.render(pack, "L4")["raw_sources"]
    assert missing == [{"id": run.sources[0].id, "raw_hash": digest, "available": False}]
    store.close()
