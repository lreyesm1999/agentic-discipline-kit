"""Explicitly reviewed semantic equivalence for attributed evidence nodes."""

from __future__ import annotations

import hashlib

from .models import KnowledgeEdge, KnowledgeNode
from .store import KnowledgeStore


class SemanticReviewService:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def candidates(self) -> list[dict[str, object]]:
        results: list[dict[str, object]] = []
        for edge in self.store.list_edges():
            if edge.relation != "similar_to":
                continue
            incoming = self.store.get_node(edge.source)
            existing = self.store.get_node(edge.target)
            if (incoming is None or existing is None or incoming.type != "evidence"
                    or existing.type != "evidence" or incoming.superseded_by or existing.superseded_by):
                continue
            hashes = {incoming.id: incoming.content_hash, existing.id: existing.content_hash}
            status = str(edge.payload.get("review_status", "pending"))
            if edge.payload.get("operand_hashes") != hashes:
                status = "stale"
            if status == "rejected":
                continue
            results.append({
                "incoming_id": incoming.id, "incoming_statement": incoming.statement,
                "existing_id": existing.id, "existing_statement": existing.statement,
                "similarity": edge.confidence, "similarity_backend": edge.payload.get("similarity_backend"),
                "status": status,
            })
        return results

    def reject_candidate(self, incoming_id: str, existing_id: str, *, reviewed_by: str,
                         reason: str) -> None:
        if not reviewed_by.strip() or not reason.strip():
            raise ValueError("Semantic rejection requires a reviewer and reason")
        edge = next((edge for edge in self.store.list_edges() if edge.source == incoming_id
                     and edge.target == existing_id and edge.relation == "similar_to"), None)
        incoming = self.store.get_node(incoming_id)
        existing = self.store.get_node(existing_id)
        if edge is None or incoming is None or existing is None or incoming.superseded_by or existing.superseded_by:
            raise ValueError("No active semantic candidate for this pair")
        edge.payload.update({
            "review_status": "rejected", "reviewed_by": reviewed_by.strip(), "reason": reason.strip(),
            "operand_hashes": {incoming_id: incoming.content_hash, existing_id: existing.content_hash},
        })
        self.store.add_edge(edge)

    def merge(self, canonical_id: str, duplicate_id: str, *, reviewed_by: str,
              reason: str) -> KnowledgeNode:
        if canonical_id == duplicate_id:
            raise ValueError("Semantic merge needs two distinct evidence nodes")
        if not reviewed_by.strip() or not reason.strip():
            raise ValueError("Semantic merge requires a reviewer and reason")
        canonical = self.store.get_node(canonical_id)
        duplicate = self.store.get_node(duplicate_id)
        if canonical is None or duplicate is None or canonical.type != "evidence" or duplicate.type != "evidence":
            raise ValueError("Semantic merge requires two existing evidence nodes")
        digest = hashlib.sha256(f"{canonical_id}:{duplicate_id}".encode()).hexdigest()[:12].upper()
        decision_id = f"ADR-MERGE-{digest}"
        if duplicate.superseded_by == canonical_id and not canonical.superseded_by:
            prior = self.store.get_node(decision_id)
            if prior is None or not prior.payload.get("semantic_merge"):
                raise ValueError("Existing equivalence has no review decision")
            prior.statement = f"{duplicate_id} is equivalent to {canonical_id}: {reason.strip()}"
            prior.payload.update({
                "reviewed_by": reviewed_by.strip(), "reason": reason.strip(),
                "operand_hashes": {canonical_id: canonical.content_hash,
                                   duplicate_id: duplicate.content_hash},
            })
            self.store.upsert_node(prior)
            return prior
        if (canonical.domain != duplicate.domain or canonical.epistemic_type != duplicate.epistemic_type
                or canonical.superseded_by or duplicate.superseded_by
                or canonical.status in {"stale", "unsupported", "contradicted"}
                or duplicate.status in {"stale", "unsupported", "contradicted"}):
            raise ValueError("Semantic merge operands must have compatible active evidence status")
        if not canonical.source_ids or not duplicate.source_ids:
            raise ValueError("Semantic merge requires provenance for both operands")

        decision = KnowledgeNode(
            decision_id, "decision", "Reviewed semantic equivalence",
            f"{duplicate_id} is equivalent to {canonical_id}: {reason.strip()}",
            domain=canonical.domain, status="approved", epistemic_type="user_decision",
            confidence=1.0, source_ids=[canonical_id, duplicate_id],
            payload={"canonical_id": canonical_id, "duplicate_id": duplicate_id,
                     "reviewed_by": reviewed_by.strip(), "reason": reason.strip(),
                     "decision_authority": "explicit_user_answer", "semantic_merge": True},
        )
        with self.store.batch():
            canonical.source_ids = sorted(set(canonical.source_ids) | set(duplicate.source_ids))
            aliases = canonical.payload.setdefault("aliases", [])
            canonical.payload["aliases"] = sorted(set(aliases) | {duplicate.statement})
            locations = canonical.payload.setdefault("evidence_locations", {})
            locations.update(duplicate.payload.get("evidence_locations", {}))
            self.store.upsert_node(canonical)
            duplicate.superseded_by = canonical_id
            self.store.upsert_node(duplicate)
            decision.payload["operand_hashes"] = {
                canonical_id: canonical.content_hash, duplicate_id: duplicate.content_hash,
            }
            self.store.upsert_node(decision)
            for edge in self.store.list_edges():
                if edge.target == duplicate_id and edge.source != canonical_id:
                    self.store.add_edge(KnowledgeEdge(edge.source, canonical_id, edge.relation,
                                                      edge.confidence, edge.payload))
            for source_id in duplicate.source_ids:
                self.store.add_edge(KnowledgeEdge(canonical_id, source_id, "derived_from"))
            self.store.add_edge(KnowledgeEdge(duplicate_id, canonical_id, "equivalent_to"))
            self.store.add_edge(KnowledgeEdge(decision.id, canonical_id, "resolves"))
            self.store.add_edge(KnowledgeEdge(decision.id, duplicate_id, "resolves"))
        return decision

    @staticmethod
    def valid_merge(store: KnowledgeStore, decision: KnowledgeNode) -> bool:
        if decision.type != "decision" or decision.status != "approved" or not decision.payload.get("semantic_merge"):
            return False
        canonical_id = decision.payload.get("canonical_id")
        duplicate_id = decision.payload.get("duplicate_id")
        canonical = store.get_node(canonical_id) if isinstance(canonical_id, str) else None
        duplicate = store.get_node(duplicate_id) if isinstance(duplicate_id, str) else None
        return bool(canonical and duplicate and duplicate.superseded_by == canonical_id
                    and decision.payload.get("operand_hashes") == {
                        canonical_id: canonical.content_hash, duplicate_id: duplicate.content_hash,
                    })
