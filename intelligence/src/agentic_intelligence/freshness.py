"""Timestamp and source-version based evidence revalidation."""

from __future__ import annotations

from datetime import datetime, timezone

from .models import KnowledgeNode
from .store import KnowledgeStore


class FreshnessPolicy:
    @staticmethod
    def needs_revalidation(node: KnowledgeNode, *, now: datetime | None = None,
                           current_source_version: str | None = None) -> bool:
        source_version = node.payload.get("source_version")
        if source_version and current_source_version and source_version != current_source_version:
            return True
        revalidate_after = node.payload.get("revalidate_after")
        if not revalidate_after:
            return False
        deadline = datetime.fromisoformat(str(revalidate_after).replace("Z", "+00:00"))
        if deadline.tzinfo is None:
            raise ValueError("revalidate_after must include a timezone")
        reference = now or datetime.now(timezone.utc)
        if reference.tzinfo is None:
            raise ValueError("now must include a timezone")
        return reference >= deadline


class RevalidationScheduler:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def due(self, now: datetime | None = None,
            source_versions: dict[str, str] | None = None) -> list[str]:
        return [node.id for node in self.store.list_nodes()
                if node.status not in {"needs_revalidation", "stale", "unsupported", "blocked",
                                       "ambiguous", "contradicted"}
                and FreshnessPolicy.needs_revalidation(
                    node, now=now, current_source_version=(source_versions or {}).get(node.id))]

    def mark_due(self, now: datetime | None = None,
                 source_versions: dict[str, str] | None = None) -> list[str]:
        ids = self.due(now, source_versions)
        with self.store.batch():
            for node_id in ids:
                node = self.store.get_node(node_id)
                if node is not None:
                    node.payload["status_before_revalidation"] = node.status
                    node.status = "needs_revalidation"
                    node.freshness = "stale"
                    self.store.upsert_node(node)
        return ids

    def record_verification(self, node_id: str, *, verified_by: str, verified_at: datetime,
                            revalidate_after: datetime, source_version: str | None = None) -> KnowledgeNode:
        if not verified_by.strip():
            raise ValueError("Verification requires a reviewer")
        if verified_at.tzinfo is None or revalidate_after.tzinfo is None:
            raise ValueError("Verification timestamps require timezones")
        if revalidate_after <= verified_at:
            raise ValueError("Revalidation deadline must follow verification")
        node = self.store.get_node(node_id)
        if node is None:
            raise KeyError(node_id)
        previous_status = node.payload.pop("status_before_revalidation", None)
        if node.status == "needs_revalidation":
            node.status = previous_status or "discovered"
        node.freshness = "high"
        node.payload["last_verified"] = verified_at.isoformat()
        node.payload["revalidate_after"] = revalidate_after.isoformat()
        node.payload["last_verified_by"] = verified_by.strip()
        if source_version is not None:
            if not source_version.strip():
                raise ValueError("Source version cannot be empty")
            node.payload["source_version"] = source_version.strip()
        self.store.upsert_node(node)
        return node
