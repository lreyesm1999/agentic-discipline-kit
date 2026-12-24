"""Deterministic conflicts plus an optional semantic conflict backend."""

from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass, replace
from datetime import datetime, timezone
from itertools import combinations
from typing import Protocol

from .models import KnowledgeNode
from .store import KnowledgeStore


def operand_fingerprint(node: KnowledgeNode) -> str:
    if node.content_hash:
        return node.content_hash
    content = {key: value for key, value in node.to_dict().items()
               if key not in {"created_at", "updated_at", "content_hash", "semantic_hash"}}
    return hashlib.sha256(json.dumps(content, sort_keys=True).encode()).hexdigest()


@dataclass(frozen=True, slots=True)
class Contradiction:
    topic: str
    node_ids: tuple[str, ...]
    values: tuple[str, ...]
    kind: str = "value"
    confidence: float = 1.0
    status: str = "unresolved"
    affected: tuple[str, ...] = ()
    resolution_id: str | None = None

    @property
    def id(self) -> str:
        digest = hashlib.sha256(f"{self.kind}:{'|'.join(self.node_ids)}".encode()).hexdigest()[:12].upper()
        return f"CONFLICT-{digest}"


class SemanticConflictBackend(Protocol):
    def conflict(self, left: str, right: str) -> float: ...


class ContradictionDetector:
    def __init__(self, store: KnowledgeStore, semantic_backend: SemanticConflictBackend | None = None) -> None:
        self.store = store
        self.semantic_backend = semantic_backend

    @staticmethod
    def _intervals_overlap(left: KnowledgeNode, right: KnowledgeNode) -> bool:
        def boundary(value: object, default: datetime) -> datetime:
            if not value:
                return default
            try:
                parsed = datetime.fromisoformat(str(value).replace("Z", "+00:00"))
            except ValueError:
                return default  # GraphValidator reports malformed dates; compare conservatively.
            return parsed if parsed.tzinfo else parsed.replace(tzinfo=timezone.utc)

        earliest = datetime.min.replace(tzinfo=timezone.utc)
        latest = datetime.max.replace(tzinfo=timezone.utc)
        left_start = boundary(left.payload.get("effective_from"), earliest)
        left_end = boundary(left.payload.get("effective_to"), latest)
        right_start = boundary(right.payload.get("effective_from"), earliest)
        right_end = boundary(right.payload.get("effective_to"), latest)
        return max(left_start, right_start) <= min(left_end, right_end)

    @staticmethod
    def _same_policy_window(left: KnowledgeNode, right: KnowledgeNode) -> bool:
        """A pairwise preference may suppress a rule only over the same whole window."""
        return all(left.payload.get(key) == right.payload.get(key)
                   for key in ("effective_from", "effective_to"))

    def detect(self) -> list[Contradiction]:
        nodes = [node for node in self.store.list_nodes()
                 if node.status not in {"stale", "unsupported", "needs_revalidation"}]
        by_id = {node.id: node for node in nodes}
        by_topic: dict[tuple[str, str], list[KnowledgeNode]] = {}
        for node in nodes:
            topic = str(node.payload.get("topic", "")).strip()
            if topic:
                by_topic.setdefault((node.domain, topic), []).append(node)

        conflicts: list[Contradiction] = []
        seen: set[tuple[str, ...]] = set()

        def record(left: KnowledgeNode, right: KnowledgeNode, topic: str, kind: str,
                   values: tuple[str, ...], confidence: float = 1.0) -> None:
            pair = tuple(sorted((left.id, right.id)))
            if pair not in seen:
                affected = tuple(sorted({candidate.id for node_id in pair
                                         for candidate, _, _ in self.store.traverse(node_id, max_depth=3)
                                         if candidate.type in {"task", "acceptance_test"}}))
                conflicts.append(Contradiction(topic, pair, values, kind, confidence,
                                               affected=affected))
                seen.add(pair)

        for (_, topic), group in by_topic.items():
            for left, right in combinations(group, 2):
                if not self._intervals_overlap(left, right):
                    continue
                left_value, right_value = left.payload.get("value"), right.payload.get("value")
                if left_value is not None and right_value is not None and left_value != right_value:
                    kind = "temporal" if any("effective_" in key for key in left.payload | right.payload) else "value"
                    record(left, right, topic, kind, tuple(sorted((str(left_value), str(right_value)))))
                elif self.semantic_backend and left_value is None and right_value is None:
                    score = self.semantic_backend.conflict(left.statement, right.statement)
                    if score >= 0.85:
                        record(left, right, topic, "logical", (), score)

        by_claim: dict[tuple[str, str, str, str], list[KnowledgeNode]] = {}
        for node in nodes:
            payload = node.payload
            if all(key in payload for key in ("subject", "predicate", "object", "polarity")):
                key = (node.domain, str(payload["subject"]), str(payload["predicate"]),
                       str(payload["object"]))
                by_claim.setdefault(key, []).append(node)
        for key, group in by_claim.items():
            for left, right in combinations(group, 2):
                if (left.payload["polarity"] != right.payload["polarity"]
                        and self._intervals_overlap(left, right)):
                    record(left, right, f"{key[1]}:{key[2]}", "logical", ())

        for edge in self.store.list_edges():
            if edge.relation == "contradicts" and edge.source in by_id and edge.target in by_id:
                if edge.payload.get("origin") == "semantic_conflict_review":
                    if (edge.payload.get("review_status") != "approved"
                            or edge.payload.get("operand_hashes") != {
                                edge.source: operand_fingerprint(by_id[edge.source]),
                                edge.target: operand_fingerprint(by_id[edge.target]),
                            }):
                        continue
                record(by_id[edge.source], by_id[edge.target], "explicit", "source", ())
        resolved: list[Contradiction] = []
        for conflict in conflicts:
            resolution_id = f"ADR-{conflict.id}"
            decision = by_id.get(resolution_id)
            if decision is None or decision.type != "decision" or decision.status != "approved" or decision.epistemic_type != "user_decision":
                resolved.append(conflict)
                continue
            payload = decision.payload
            if (payload.get("conflict_id") != conflict.id
                    or payload.get("chosen_node_id") not in conflict.node_ids
                    or not self._same_policy_window(by_id[conflict.node_ids[0]],
                                                    by_id[conflict.node_ids[1]])
                    or payload.get("operand_hashes") != {node_id: operand_fingerprint(by_id[node_id])
                                                          for node_id in conflict.node_ids}):
                resolved.append(conflict)
                continue
            resolved.append(replace(conflict, status="resolved", resolution_id=resolution_id))
        preferences: dict[str, set[str]] = {}
        for conflict in resolved:
            if conflict.status != "resolved" or conflict.resolution_id is None:
                continue
            choice = by_id[conflict.resolution_id].payload["chosen_node_id"]
            loser = next(node_id for node_id in conflict.node_ids if node_id != choice)
            preferences.setdefault(choice, set()).add(loser)

        def reaches(start: str, target: str) -> bool:
            pending = list(preferences.get(start, ()))
            visited: set[str] = set()
            while pending:
                node_id = pending.pop()
                if node_id == target:
                    return True
                if node_id not in visited:
                    visited.add(node_id)
                    pending.extend(preferences.get(node_id, ()))
            return False

        consistent = []
        for conflict in resolved:
            if conflict.status == "resolved" and conflict.resolution_id is not None:
                choice = by_id[conflict.resolution_id].payload["chosen_node_id"]
                loser = next(node_id for node_id in conflict.node_ids if node_id != choice)
                if reaches(loser, choice):
                    consistent.append(replace(conflict, status="unresolved", resolution_id=None))
                    continue
            consistent.append(conflict)
        return consistent
