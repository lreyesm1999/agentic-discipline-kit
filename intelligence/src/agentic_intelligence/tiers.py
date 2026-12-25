"""Explicit reuse of scoped knowledge without copying it between projects."""

from __future__ import annotations

import hashlib
import json
from dataclasses import replace

from .knowledge_compiler import ClaimNormalizer
from .models import KnowledgeEdge, KnowledgeNode
from .patterns import PatternCandidate, PatternValidator
from .store import KnowledgeStore


def _source_independence(store: KnowledgeStore, patterns: list[KnowledgeNode]) -> dict[str, object]:
    """Distinct source IDs do not establish independence without an explicit review."""
    reviewed: list[str] = []
    missing = False
    for pattern in patterns:
        source_ids = pattern.payload.get("corroborating_source_ids")
        if not isinstance(source_ids, list):
            missing = True
            continue
        for source_id in source_ids:
            source = store.get_node(source_id) if isinstance(source_id, str) else None
            review = source.payload.get("independence_review") if source is not None else None
            if isinstance(review, dict) and review.get("established") is True and isinstance(source_id, str):
                reviewed.append(source_id)
            else:
                missing = True
    established = not missing and bool(reviewed)
    return {
        "distinct_source_ids": True,
        "established": established,
        "reason": "reviewed_source_independence" if established else "distinct_ids_are_not_independence",
        "reviewed_source_ids": sorted(set(reviewed)),
    }


class KnowledgeFederator:
    def __init__(self, store: KnowledgeStore, catalog: list[KnowledgeNode] | None = None) -> None:
        self.store = store
        self.catalog = catalog

    def for_task(self, task: KnowledgeNode) -> list[KnowledgeNode]:
        if task.type != "task":
            raise ValueError("A task node is required")
        requested = task.payload.get("knowledge_tags", [])
        if not isinstance(requested, list) or any(not isinstance(tag, str) for tag in requested):
            raise ValueError("knowledge_tags must be a list of strings")
        tags = set(requested)
        if not tags:
            return []
        project_id = task.payload.get("project_id") or task.scope_id
        visible = []
        for node in self.catalog if self.catalog is not None else self.store.list_nodes():
            if not tags.intersection(node.tags):
                continue
            if node.tier == "domain" and node.domain != task.domain:
                continue
            if node.tier == "global" and node.scope_id is not None:
                continue
            if node.tier == "project" and (project_id is None or node.scope_id != project_id):
                continue
            if node.tier == "task" and node.scope_id != task.id:
                continue
            if node.payload.get("promotion_review") and not KnowledgePromotionService(self.store).is_current(node):
                node = replace(node, status="stale", freshness="stale")
            visible.append(node)
        precedence = {"task": 0, "project": 1, "domain": 2, "global": 3}
        return sorted(visible, key=lambda node: (precedence[node.tier], -node.priority, node.id))


class KnowledgePromotionService:
    """Review corroborated project patterns before domain-wide reuse."""

    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    @staticmethod
    def _fingerprint(node: KnowledgeNode) -> str:
        content = {"type": node.type, "statement": node.statement, "domain": node.domain,
                   "tier": node.tier, "tags": node.tags, "source_ids": node.source_ids,
                   "corroborating_source_ids": node.payload.get("corroborating_source_ids"),
                   "supporting_domains": node.payload.get("supporting_domains"),
                   "confidence": node.confidence, "applicability": node.applicability}
        if "source_independence" in node.payload:
            content["source_independence"] = node.payload["source_independence"]
        return hashlib.sha256(json.dumps(content, sort_keys=True).encode()).hexdigest()

    def is_current(self, node: KnowledgeNode) -> bool:
        review = node.payload.get("promotion_review")
        if not isinstance(review, dict) or review.get("fingerprint") != self._fingerprint(node):
            return False
        corroborating = node.payload.get("corroborating_source_ids")
        if not isinstance(corroborating, list) or any(not isinstance(item, str) for item in corroborating):
            return False
        related = [*node.source_ids, *corroborating]
        hashes = review.get("support_hashes")
        if not isinstance(hashes, dict) or set(hashes) != set(related):
            return False
        return all((source := self.store.get_node(node_id)) is not None
                   and source.status not in {"stale", "needs_revalidation", "unsupported", "blocked",
                                             "contradicted"}
                   and source.freshness != "stale" and not source.superseded_by
                   and hashes.get(node_id) == source.content_hash
                   and (source.tier != "domain" or not source.payload.get("promotion_review")
                        or self.is_current(source))
                   for node_id in related)

    def promote_to_global(self, node_ids: list[str], *, tags: list[str], reviewed_by: str,
                          reason: str) -> KnowledgeNode:
        """Create a reusable inference from independently supported domain patterns."""
        if not reviewed_by.strip() or not reason.strip():
            raise ValueError("Promotion requires a reviewer and reason")
        if not tags or any(not isinstance(tag, str) or not tag.strip() for tag in tags):
            raise ValueError("Promotion requires nonempty knowledge tags")
        if len(node_ids) < 2 or len(set(node_ids)) != len(node_ids):
            raise ValueError("Global promotion requires distinct domain patterns")
        nodes = [self.store.get_node(node_id) for node_id in node_ids]
        if any(node is None or node.tier != "domain" or node.type not in {"pattern", "anti_pattern"}
               or node.status != "approved" or node.epistemic_type != "inference"
               or node.freshness == "stale" or node.superseded_by
               or node.payload.get("candidate") is not True
               or not node.payload.get("promotion_review") or not self.is_current(node)
               for node in nodes):
            raise ValueError("Global promotion requires current reviewed domain patterns")
        patterns = [node for node in nodes if node is not None]
        if len({node.domain for node in patterns}) < 2:
            raise ValueError("Global promotion requires at least two domains")
        if len({node.type for node in patterns}) != 1 or len({ClaimNormalizer.normalize(node.statement)
                                                             for node in patterns}) != 1:
            raise ValueError("Global promotion requires matching pattern type and statement")
        source_sets = [set(node.payload["corroborating_source_ids"]) for node in patterns]
        if any(not sources for sources in source_sets) or len(set.union(*source_sets)) != sum(
                len(sources) for sources in source_sets):
            raise ValueError("Global promotion requires independent source records")
        support_ids = sorted({support for node in patterns
                              for support in [node.id, *node.source_ids,
                                              *node.payload["corroborating_source_ids"]]})
        support_hashes = {}
        for support_id in support_ids:
            support = self.store.get_node(support_id)
            if support is None:
                raise ValueError("Global promotion support disappeared")
            support_hashes[support_id] = support.content_hash
        first = patterns[0]
        sorted_ids = sorted(node_ids)
        digest = hashlib.sha256(json.dumps(sorted_ids).encode()).hexdigest()[:12].upper()
        prefix = "ANTI" if first.type == "anti_pattern" else "PAT"
        global_id = f"{prefix}-GLOBAL-{digest}"
        if self.store.get_node(global_id) is not None:
            raise ValueError("Global promotion already exists; review the existing node")
        global_node = KnowledgeNode(
            global_id, first.type, first.title, first.statement, domain="general", tier="global",
            status="approved", epistemic_type="inference",
            confidence=min(node.confidence for node in patterns),
            applicability=min(node.applicability for node in patterns),
            source_ids=sorted_ids,
            tags=sorted({tag.strip() for tag in tags} | {tag for node in patterns for tag in node.tags}),
            payload={"candidate": True,
                     "corroborating_source_ids": sorted(set(support_ids) - set(sorted_ids)),
                     "supporting_domains": sorted({node.domain for node in patterns}),
                     "source_independence": _source_independence(self.store, patterns)},
        )
        global_node.payload["promotion_review"] = {
            "from_tier": "domain", "from_node_ids": sorted_ids,
            "reviewed_by": reviewed_by.strip(), "reason": reason.strip(),
            "fingerprint": self._fingerprint(global_node), "support_hashes": support_hashes,
        }
        with self.store.batch():
            self.store.upsert_node(global_node)
            for node_id in sorted_ids:
                self.store.add_edge(KnowledgeEdge(global_id, node_id, "supported_by"))
        return global_node

    def promote_to_domain(self, node_id: str, *, tags: list[str], reviewed_by: str,
                          reason: str) -> KnowledgeNode:
        if not reviewed_by.strip() or not reason.strip():
            raise ValueError("Promotion requires a reviewer and reason")
        if not tags or any(not isinstance(tag, str) or not tag.strip() for tag in tags):
            raise ValueError("Promotion requires nonempty knowledge tags")
        node = self.store.get_node(node_id)
        if (node is None or node.type not in {"pattern", "anti_pattern"} or node.tier != "project"
                or node.domain == "general" or node.superseded_by
                or node.status in {"stale", "needs_revalidation", "unsupported", "blocked", "contradicted"}
                or node.freshness == "stale" or node.payload.get("candidate") is not True):
            raise ValueError("Only active, synthesized project patterns can be promoted")
        source_ids = node.payload.get("corroborating_source_ids")
        if not isinstance(source_ids, list) or any(not isinstance(item, str) for item in source_ids):
            raise ValueError("Pattern lacks corroborating source IDs")
        candidate = PatternCandidate(node.statement, tuple(node.source_ids), tuple(source_ids),
                                     node.type == "anti_pattern")
        issues = PatternValidator(self.store).validate(candidate)
        if issues:
            raise ValueError(f"Invalid promotion evidence: {', '.join(issues)}")
        if any((source := self.store.get_node(source_id)) is None
               or source.status in {"stale", "needs_revalidation", "unsupported", "blocked"}
               or source.freshness == "stale" or source.superseded_by
               for source_id in source_ids):
            raise ValueError("Promotion requires active corroborating sources")
        prior_hash = node.content_hash
        prior_scope = node.scope_id
        node.tier = "domain"
        node.scope_id = None
        node.tags = sorted(set(node.tags) | {tag.strip() for tag in tags})
        node.status = "approved"
        support_hashes = {}
        for support_id in [*node.source_ids, *source_ids]:
            support = self.store.get_node(support_id)
            if support is None:
                raise ValueError("Promotion support disappeared")
            support_hashes[support_id] = support.content_hash
        node.payload["promotion_review"] = {
            "from_tier": "project", "from_scope_id": prior_scope,
            "source_content_hash": prior_hash, "reviewed_by": reviewed_by.strip(),
            "reason": reason.strip(), "fingerprint": self._fingerprint(node),
            "support_hashes": support_hashes,
        }
        self.store.upsert_node(node)
        return node
