import sqlite3

import pytest

from agentic_intelligence.compiler import ContextCompiler
from agentic_intelligence.context_cache import ContextCache
from agentic_intelligence.models import ContextContract, KnowledgeNode
from agentic_intelligence.patterns import PatternMiner, PatternSynthesizer
from agentic_intelligence.readiness import ReadinessEvaluator
from agentic_intelligence.store import KnowledgeStore
from agentic_intelligence.tiers import KnowledgeFederator, KnowledgePromotionService
from agentic_intelligence.validation import SchemaValidator


def test_tagged_knowledge_is_federated_from_all_four_tiers_without_copy(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    task = KnowledgeNode("TASK-1", "task", "Task", "Implement inventory", domain="hospitality",
                         scope_id="PROJECT-1", confidence=1.0,
                         payload={"project_id": "PROJECT-1", "knowledge_tags": ["inventory"],
                                  "required_context_types": ["constraint"]})
    store.upsert_node(task)
    nodes = [
        KnowledgeNode("CON-GLOBAL", "constraint", "Global", "Inventory updates must be atomic",
                      tier="global", tags=["inventory"], confidence=0.9),
        KnowledgeNode("PAT-DOMAIN", "pattern", "Hotel", "Use explicit reservation holds",
                      domain="hospitality", tier="domain", tags=["inventory"], confidence=0.9),
        KnowledgeNode("CON-PROJECT", "constraint", "Project", "Use local inventory rules",
                      tier="project", scope_id="PROJECT-1", tags=["inventory"], confidence=0.9),
        KnowledgeNode("CON-TASK", "constraint", "Task", "Check current request scope",
                      tier="task", scope_id="TASK-1", tags=["inventory"], confidence=0.9),
        KnowledgeNode("CON-OTHER-PROJECT", "constraint", "Other", "Other project's rule",
                      tier="project", scope_id="PROJECT-2", tags=["inventory"], confidence=0.9),
        KnowledgeNode("PAT-OTHER-DOMAIN", "pattern", "Other", "Marketplace pattern",
                      domain="marketplace", tier="domain", tags=["inventory"], confidence=0.9),
        KnowledgeNode("CON-OTHER-TASK", "constraint", "Other", "Another task's rule",
                      tier="task", scope_id="TASK-2", tags=["inventory"], confidence=0.9),
    ]
    store.import_nodes(nodes)
    visible = KnowledgeFederator(store).for_task(task)
    assert {node.id for node in visible} == {"CON-GLOBAL", "PAT-DOMAIN", "CON-PROJECT", "CON-TASK"}
    pack = ContextCompiler(store).compile(task.id, ContextContract(min_confidence=0.5))
    assert {item.node.id for item in pack.items} == {task.id, *[node.id for node in visible]}
    assert "missing_required_context_type" not in {
        item["code"] for item in ReadinessEvaluator(store).evaluate().blockers
    }
    assert len(store.list_nodes()) == 8
    store.close()


def test_cache_invalidates_when_relevant_shared_tier_changes(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Implement", confidence=1.0,
                                    payload={"knowledge_tags": ["payments"]}))
    cache = ContextCache(store, tmp_path / "cache")
    contract = ContextContract(min_confidence=0.5)
    first = cache.get_or_compile("TASK-1", contract)
    assert not first.hit
    assert cache.get_or_compile("TASK-1", contract).hit
    store.upsert_node(KnowledgeNode("CON-GLOBAL", "constraint", "Global", "Idempotent callbacks",
                                    tier="global", tags=["payments"], confidence=0.9))
    second = cache.get_or_compile("TASK-1", contract)
    assert not second.hit
    assert second.pack.id != first.pack.id
    assert cache.get_or_compile("TASK-1", contract).hit
    store.close()


def test_task_scoped_knowledge_requires_scope_id(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    with pytest.raises(ValueError, match="scope_id"):
        store.upsert_node(KnowledgeNode("CON-1", "constraint", "Rule", "Rule", tier="task"))
    assert store.list_nodes() == []
    store.close()


def test_schema_accepts_legacy_node_without_explicit_tier():
    payload = KnowledgeNode("REQ-1", "requirement", "Rule", "Rule").to_dict()
    payload.pop("tier")
    payload.pop("scope_id")
    SchemaValidator().validate("node", payload)


def test_knowledge_tags_must_be_string_array(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    with pytest.raises(ValueError, match="knowledge_tags"):
        store.upsert_node(KnowledgeNode("TASK-1", "task", "Task", "Task",
                                        payload={"knowledge_tags": "payments"}))
    store.close()


def test_existing_database_gets_project_tier_without_version_bump(tmp_path):
    path = tmp_path / "legacy.db"
    with sqlite3.connect(path) as conn:
        conn.execute("""CREATE TABLE nodes (
            id TEXT PRIMARY KEY, type TEXT, title TEXT, statement TEXT, domain TEXT,
            status TEXT, epistemic_type TEXT, confidence REAL, applicability REAL,
            priority INTEGER, freshness TEXT, version INTEGER, source_ids_json TEXT,
            tags_json TEXT, payload_json TEXT, created_at TEXT, updated_at TEXT,
            semantic_hash TEXT, content_hash TEXT, superseded_by TEXT)""")
        conn.execute("""INSERT INTO nodes VALUES
            ('REQ-1','requirement','Rule','Do X','general','approved','user_decision',
             1.0,1.0,50,'high',3,'[]','[]','{}','','','','',NULL)""")
    store = KnowledgeStore(path)
    node = store.get_node("REQ-1")
    assert node is not None
    assert node.tier == "project" and node.scope_id is None
    store.upsert_node(node)
    assert store.get_node("REQ-1").version == 3
    assert store.list_changes() == []
    store.close()


def test_reviewed_pattern_promotion_reuses_domain_knowledge_without_claiming_fact(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    for source_id in ("SOURCE-1", "SOURCE-2"):
        store.upsert_node(KnowledgeNode(source_id, "source", source_id, "https://example.org",
                                        domain="hospitality"))
    for index in (1, 2):
        store.upsert_node(KnowledgeNode(f"EVD-{index}", "evidence", "Evidence",
                                        "Use explicit reservation holds", domain="hospitality",
                                        source_ids=[f"SOURCE-{index}"]))
    pattern = PatternSynthesizer(store).synthesize(PatternMiner(store).mine()[0])
    pattern.scope_id = "PROJECT-A"
    store.upsert_node(pattern)
    task = KnowledgeNode("TASK-B", "task", "Task", "Implement holds", domain="hospitality",
                         scope_id="PROJECT-B", payload={"knowledge_tags": ["reservations"]})
    store.upsert_node(task)
    assert KnowledgeFederator(store).for_task(task) == []
    with pytest.raises(ValueError, match="reviewer"):
        KnowledgePromotionService(store).promote_to_domain(pattern.id, tags=["reservations"],
                                                            reviewed_by="", reason="corroborated")
    prior_hash = store.get_node(pattern.id).content_hash
    promoted = KnowledgePromotionService(store).promote_to_domain(
        pattern.id, tags=["reservations"], reviewed_by="research reviewer",
        reason="Two independent sources support this reusable pattern",
    )
    assert promoted.tier == "domain" and promoted.scope_id is None
    assert promoted.status == "approved" and promoted.epistemic_type == "inference"
    assert promoted.payload["promotion_review"]["source_content_hash"] == prior_hash
    assert [node.id for node in KnowledgeFederator(store).for_task(task)] == [pattern.id]
    other = KnowledgeNode("TASK-OTHER", "task", "Task", "Implement holds", domain="marketplace",
                          payload={"knowledge_tags": ["reservations"]})
    assert KnowledgeFederator(store).for_task(other) == []
    cache = ContextCache(store, tmp_path / "cache")
    contract = ContextContract(min_confidence=0.5)
    assert pattern.id in {item.node.id for item in cache.get_or_compile(task.id, contract).pack.items}
    assert cache.get_or_compile(task.id, contract).hit
    stale_source = store.get_node("SOURCE-2")
    stale_source.freshness = "stale"
    store.upsert_node(stale_source)
    refreshed = cache.get_or_compile(task.id, contract)
    assert not refreshed.hit
    assert pattern.id not in {item.node.id for item in refreshed.pack.items}
    assert {item["id"] for item in refreshed.pack.excluded} == {pattern.id}
    stale_source.freshness = "high"
    stale_source.statement = "Revised source content"
    store.upsert_node(stale_source)
    revised = cache.get_or_compile(task.id, contract)
    assert not revised.hit
    assert pattern.id not in {item.node.id for item in revised.pack.items}
    store.close()


def test_promotion_rejects_stale_corroboration(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    for source_id in ("SOURCE-1", "SOURCE-2"):
        store.upsert_node(KnowledgeNode(source_id, "source", source_id, "https://example.org",
                                        domain="hospitality"))
    for index in (1, 2):
        store.upsert_node(KnowledgeNode(f"EVD-{index}", "evidence", "Evidence",
                                        "Use explicit reservation holds", domain="hospitality",
                                        source_ids=[f"SOURCE-{index}"]))
    pattern = PatternSynthesizer(store).synthesize(PatternMiner(store).mine()[0])
    stale_source = store.get_node("SOURCE-2")
    stale_source.freshness = "stale"
    store.upsert_node(stale_source)
    with pytest.raises(ValueError, match="active corroborating sources"):
        KnowledgePromotionService(store).promote_to_domain(
            pattern.id, tags=["reservations"], reviewed_by="reviewer", reason="reusable",
        )
    assert store.get_node(pattern.id).tier == "project"
    store.close()


def _reviewed_domain_pattern(store, domain, suffix, statement="Use idempotent requests"):
    for index in (1, 2):
        source_id = f"SOURCE-{suffix}-{index}"
        store.upsert_node(KnowledgeNode(source_id, "source", source_id, "https://example.org",
                                        domain=domain))
        store.upsert_node(KnowledgeNode(f"EVD-{suffix}-{index}", "evidence", "Evidence",
                                        statement, domain=domain, source_ids=[source_id]))
    candidate = next(item for item in PatternMiner(store).mine() if item.statement == statement
                     and store.get_node(item.evidence_ids[0]).domain == domain)
    pattern = PatternSynthesizer(store).synthesize(candidate)
    return KnowledgePromotionService(store).promote_to_domain(
        pattern.id, tags=["reliability"], reviewed_by="domain reviewer", reason="Independent sources",
    )


def test_global_promotion_requires_distinct_reviewed_domains_and_tracks_support(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    hospitality = _reviewed_domain_pattern(store, "hospitality", "H")
    payments = _reviewed_domain_pattern(store, "payments", "P")
    service = KnowledgePromotionService(store)
    with pytest.raises(ValueError, match="distinct domain patterns"):
        service.promote_to_global([hospitality.id, hospitality.id], tags=["reliability"],
                                  reviewed_by="reviewer", reason="cross-domain")
    global_pattern = service.promote_to_global(
        [hospitality.id, payments.id], tags=["reliability"], reviewed_by="global reviewer",
        reason="Applicable in both domains with separate supporting sources",
    )
    assert global_pattern.tier == "global" and global_pattern.domain == "general"
    assert global_pattern.epistemic_type == "inference"
    assert global_pattern.source_ids == sorted([hospitality.id, payments.id])
    assert global_pattern.payload["promotion_review"]["reviewed_by"] == "global reviewer"
    assert service.is_current(global_pattern)
    task = KnowledgeNode("TASK-M", "task", "Task", "Implement", domain="marketplace",
                         payload={"knowledge_tags": ["reliability"]})
    store.upsert_node(task)
    assert [node.id for node in KnowledgeFederator(store).for_task(task)] == [global_pattern.id]
    cache = ContextCache(store, tmp_path / "cache")
    contract = ContextContract(min_confidence=0.5)
    assert global_pattern.id in {item.node.id for item in cache.get_or_compile(task.id, contract).pack.items}
    assert cache.get_or_compile(task.id, contract).hit
    changed = store.get_node("SOURCE-P-2")
    changed.statement = "Changed source"
    store.upsert_node(changed)
    assert not service.is_current(store.get_node(global_pattern.id))
    refreshed = cache.get_or_compile(task.id, contract)
    assert not refreshed.hit
    assert global_pattern.id not in {item.node.id for item in refreshed.pack.items}
    assert {item["id"] for item in refreshed.pack.excluded} == {global_pattern.id}
    store.close()


def test_global_promotion_rejects_unreviewed_or_mismatched_patterns(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    hospitality = _reviewed_domain_pattern(store, "hospitality", "H")
    payments = _reviewed_domain_pattern(store, "payments", "P", "Use transaction retries")
    service = KnowledgePromotionService(store)
    with pytest.raises(ValueError, match="matching pattern"):
        service.promote_to_global([hospitality.id, payments.id], tags=["reliability"],
                                  reviewed_by="reviewer", reason="cross-domain")
    payments.statement = hospitality.statement
    payments.payload.pop("promotion_review")
    store.upsert_node(payments)
    with pytest.raises(ValueError, match="current reviewed"):
        service.promote_to_global([hospitality.id, payments.id], tags=["reliability"],
                                  reviewed_by="reviewer", reason="cross-domain")
    store.close()
