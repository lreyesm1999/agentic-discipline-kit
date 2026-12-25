from datetime import datetime, timedelta, timezone

import pytest

from agentic_intelligence.firewall import ContextFirewall
from agentic_intelligence.freshness import FreshnessPolicy, RevalidationScheduler
from agentic_intelligence.models import ContextContract, KnowledgeNode
from agentic_intelligence.store import KnowledgeStore


def test_due_evidence_is_marked_and_excluded_from_context(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("SOURCE-1", "source", "S", "https://example.org"))
    store.upsert_node(KnowledgeNode("EVD-1", "evidence", "E", "External claim",
                                    source_ids=["SOURCE-1"], confidence=0.9,
                                    payload={"revalidate_after": "2026-01-01T00:00:00Z", "source_version": "v1"}))
    now = datetime(2026, 9, 23, tzinfo=timezone.utc)
    assert RevalidationScheduler(store).due(now) == ["EVD-1"]
    assert RevalidationScheduler(store).mark_due(now) == ["EVD-1"]
    assert RevalidationScheduler(store).due(now) == []
    assert RevalidationScheduler(store).mark_due(now) == []
    node = store.get_node("EVD-1")
    assert node is not None
    assert node.status == "needs_revalidation"
    assert not ContextFirewall().evaluate(node, ContextContract()).allowed
    assert FreshnessPolicy.needs_revalidation(node, current_source_version="v2")
    reviewed = RevalidationScheduler(store).record_verification(
        "EVD-1", verified_by="research reviewer", verified_at=now,
        revalidate_after=now + timedelta(days=30), source_version="v2",
    )
    assert reviewed.status == "discovered" and reviewed.epistemic_type == "observation"
    assert reviewed.freshness == "high"
    assert reviewed.payload["source_version"] == "v2"
    assert RevalidationScheduler(store).due(now) == []
    assert RevalidationScheduler(store).due(now, {"EVD-1": "v3"}) == ["EVD-1"]
    store.close()


def test_freshness_requires_timezone():
    node = KnowledgeNode("EVD-1", "evidence", "E", "E", payload={"revalidate_after": "2026-01-01"})
    with pytest.raises(ValueError, match="timezone"):
        FreshnessPolicy.needs_revalidation(node)
    node.payload["revalidate_after"] = "2026-01-01T00:00:00Z"
    with pytest.raises(ValueError, match="now must include a timezone"):
        FreshnessPolicy.needs_revalidation(node, now=datetime(2026, 9, 23))


def test_revalidation_does_not_clear_blocked_status_or_accept_invalid_review(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "Blocked", "Missing decision",
                                    status="blocked", payload={"revalidate_after": "2026-01-01T00:00:00Z"}))
    scheduler = RevalidationScheduler(store)
    now = datetime(2026, 9, 23, tzinfo=timezone.utc)
    assert scheduler.mark_due(now) == []
    assert store.get_node("REQ-1").status == "blocked"
    with pytest.raises(ValueError, match="deadline"):
        scheduler.record_verification("REQ-1", verified_by="reviewer", verified_at=now,
                                      revalidate_after=now)
    with pytest.raises(ValueError, match="reviewer"):
        scheduler.record_verification("REQ-1", verified_by=" ", verified_at=now,
                                      revalidate_after=now + timedelta(days=1))
    reviewed = scheduler.record_verification("REQ-1", verified_by="reviewer", verified_at=now,
                                             revalidate_after=now + timedelta(days=1))
    assert reviewed.status == "blocked"
    store.close()
