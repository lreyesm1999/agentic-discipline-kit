"""Task-scoped source-category gate before critical execution."""

from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass

from .models import KnowledgeNode
from .raw_archive import RawArtifactArchive
from .review_identity import prove_review
from .store import KnowledgeStore


@dataclass(frozen=True, slots=True)
class ResearchGateReport:
    passed: bool
    reviewed: tuple[str, ...]
    missing: tuple[str, ...]
    missing_source_ids: tuple[str, ...] = ()
    invalid_policy: bool = False
    coverage_missing: tuple[str, ...] = ()


def parse_domain_source_requirements(domain: str, declared: object) -> tuple[str, ...] | None:
    """Return caller-declared kinds for one domain. Absent domains add no requirements."""
    if not isinstance(declared, dict):
        return None
    if domain not in declared:
        return ()
    required = declared[domain]
    if not isinstance(required, list) or any(not isinstance(item, str) or not item.strip() for item in required):
        return None
    return tuple(dict.fromkeys(item.strip() for item in required))


class SourceReviewService:
    """Record an explicit review bound to archived source bytes and metadata."""

    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store
        self.archive = RawArtifactArchive(store.path.parent / "raw")

    @staticmethod
    def _fingerprint(node: KnowledgeNode) -> str:
        fields = {"title": node.title, "statement": node.statement,
                  **{key: node.payload.get(key) for key in
                     ("uri", "kind", "commit_sha", "version", "raw_hash")}}
        return hashlib.sha256(json.dumps(fields, sort_keys=True).encode()).hexdigest()

    def is_current(self, node: KnowledgeNode) -> bool:
        review = node.payload.get("source_review")
        digest = node.payload.get("raw_hash")
        if (not isinstance(review, dict) or review.get("status") != "approved"
                or not review.get("reviewed_by") or not review.get("reason")
                or review.get("fingerprint") != self._fingerprint(node)
                or not isinstance(digest, str)):
            return False
        try:
            return self.archive.load(digest) is not None
        except ValueError:
            return False

    def approve(self, source_id: str, *, reviewed_by: str, reason: str,
                signature: str | None = None, signing_key: bytes | None = None) -> KnowledgeNode:
        if not reviewed_by.strip() or not reason.strip():
            raise ValueError("Source review requires reviewer and reason")
        node = self.store.get_node(source_id)
        if (node is None or node.type != "source" or node.status in
                {"stale", "needs_revalidation", "unsupported", "blocked"}
                or node.freshness == "stale" or node.superseded_by):
            raise ValueError("Only an active source can be reviewed")
        digest = node.payload.get("raw_hash")
        if not isinstance(digest, str):
            raise ValueError("Source review requires archived bytes")
        try:
            archived = self.archive.load(digest)
        except ValueError as exc:
            raise ValueError("Source archive failed integrity check") from exc
        if archived is None:
            raise ValueError("Source review requires archived bytes")
        proof = prove_review(subject_id=source_id, content_hash=digest, approved=True,
                             reviewed_by=reviewed_by, reason=reason, signature=signature,
                             signing_key=signing_key)
        review = {
            "status": "approved", "reviewed_by": reviewed_by.strip(),
            "reason": reason.strip(), "fingerprint": self._fingerprint(node),
            "authentication": proof.method, "authenticated": proof.authenticated,
        }
        if proof.signature is not None:
            review["signature"] = proof.signature
        node.payload["source_review"] = review
        self.store.upsert_node(node)
        return node


class ResearchGate:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def evaluate(self, task_id: str) -> ResearchGateReport:
        task = self.store.get_node(task_id)
        if task is None or task.type != "task":
            raise KeyError(task_id)
        required = set(task.payload.get("required_source_kinds", []))
        required_ids = set(task.payload.get("required_source_ids", []))
        strict = task.payload.get("research_require_reviewed") is True
        reachable = self.store.traverse(task_id, max_depth=3)
        reviewer = SourceReviewService(self.store) if strict else None
        accepted = [node for node, _, _ in reachable
                    if node.type == "source"
                    and node.status not in {"stale", "needs_revalidation", "unsupported", "blocked"}
                    and node.freshness != "stale" and not node.superseded_by
                    and (reviewer is None or reviewer.is_current(node))]
        reviewed = {node.payload.get("kind") for node in accepted}
        accepted_ids = {node.id for node in accepted}
        missing = tuple(sorted(required - reviewed))
        missing_ids = tuple(sorted(required_ids - accepted_ids))
        invalid_policy = False
        coverage_missing: tuple[str, ...] = ()
        declared = task.payload.get("domain_source_requirements")
        if declared is not None:
            parsed = parse_domain_source_requirements(task.domain, declared)
            if parsed is None:
                invalid_policy = True
            else:
                present = {node.payload.get("kind") for node in accepted}
                coverage_missing = tuple(kind for kind in parsed if kind not in present)
        passed = not missing and not missing_ids and not invalid_policy and not coverage_missing
        return ResearchGateReport(passed, tuple(sorted(kind for kind in required & reviewed if isinstance(kind, str))),
                                  missing, missing_ids, invalid_policy, coverage_missing)
