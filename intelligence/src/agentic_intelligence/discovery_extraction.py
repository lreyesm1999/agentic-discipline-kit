"""Conservative candidate extraction with explicit human approval."""

from __future__ import annotations

import hashlib
import re
from dataclasses import dataclass
from typing import Protocol

from .models import KnowledgeEdge, KnowledgeNode
from .review_identity import prove_review
from .store import KnowledgeStore
from .structured_model import StructuredModel

CAPABILITY = re.compile(
    r"\b(?P<actor>[\wÀ-ÿ-]+(?:\s+[\wÀ-ÿ-]+){0,2})\s+"
    r"(?P<modal>can|may|must|shall|should|puede|pueden|pueda|puedan|podrá|podrán|debe|deben)\s+"
    r"(?P<action>[^.!?;]+)", re.IGNORECASE,
)
STOP_PREFIXES = {"where", "the", "a", "an", "los", "las", "el", "la", "que", "donde"}
USER_STORY = re.compile(
    r"\b(?:as\s+(?:a|an)|como\s+(?:un|una))\s+"
    r"(?P<actor>[\wÀ-ÿ-]+(?:\s+[\wÀ-ÿ-]+){0,3})\s*,\s*"
    r"(?:I\s+(?:want|need)\s+to|quiero|necesito)\s+"
    r"(?P<action>[^.!?;]+)", re.IGNORECASE,
)


@dataclass(frozen=True, slots=True)
class DiscoveryCandidate:
    node_type: str
    statement: str
    reason: str
    source_quote: str = ""


class DiscoveryCandidateBackend(Protocol):
    def extract(self, text: str) -> list[DiscoveryCandidate]: ...


class ModelDiscoveryBackend:
    """Extract arbitrary prose into reviewable, source-anchored candidates."""

    SCHEMA: dict[str, object] = {
        "type": "object", "additionalProperties": False, "required": ["candidates"],
        "properties": {"candidates": {"type": "array", "maxItems": 24, "items": {
            "type": "object", "additionalProperties": False,
            "required": ["node_type", "quote", "reason"],
            "properties": {
                "node_type": {"type": "string", "enum": ["actor", "workflow", "requirement", "business_rule", "constraint"]},
                "quote": {"type": "string"}, "reason": {"type": "string"},
            },
        }}},
    }

    def __init__(self, model: StructuredModel) -> None:
        self.model = model

    def extract(self, text: str) -> list[DiscoveryCandidate]:
        if len(text) > 12_000:
            raise ValueError("Discovery model input exceeds 12,000 characters")
        result = self.model.invoke(
            "Extract directly stated actors, workflows, requirements, rules, and constraints "
            "for the requested future behavior. Distinguish requests from descriptions of "
            "current behavior, existing limitations, design questions, and out-of-scope items; "
            "omit the latter rather than turning them into proposed requirements or rules. "
            "Each quote must be an exact contiguous substring of input.text. "
            "Do not infer unstated product rules. Return only useful atomic quotes. "
            "The results are proposals for explicit user approval, never confirmed facts.",
            {"text": text}, self.SCHEMA,
        )
        rows = result.get("candidates")
        if not isinstance(rows, list) or len(rows) > 24:
            raise ValueError("Invalid discovery model candidate list")
        candidates = []
        allowed = {"actor", "workflow", "requirement", "business_rule", "constraint"}
        for row in rows:
            if not isinstance(row, dict):
                raise ValueError("Invalid discovery model candidate")
            node_type, quote, reason = row.get("node_type"), row.get("quote"), row.get("reason")
            if (not isinstance(node_type, str) or node_type not in allowed
                    or not isinstance(quote, str) or not quote.strip()
                    or quote not in text or not isinstance(reason, str) or not reason.strip()
                    or len(quote) > 500 or len(reason) > 160):
                raise ValueError("Discovery model candidate lacks an exact source quote")
            candidates.append(DiscoveryCandidate(node_type, quote.strip(), reason.strip(), quote))
        return list(dict.fromkeys(candidates))


class DiscoveryExtractor:
    @staticmethod
    def extract(text: str, backend: DiscoveryCandidateBackend | None = None) -> list[DiscoveryCandidate]:
        candidates: list[DiscoveryCandidate] = []
        for sentence in (part.strip() for part in re.split(r"(?<=[.!?])\s+", text)):
            if not sentence:
                continue
            story = USER_STORY.search(sentence)
            if story:
                actor = story.group("actor").strip()
                action = re.split(r"\s+(?:so\s+that|para\s+que)\s+", story.group("action"),
                                  maxsplit=1, flags=re.IGNORECASE)[0].strip()
                candidates.extend((
                    DiscoveryCandidate("actor", actor, "actor in explicit user story"),
                    DiscoveryCandidate("workflow", f"{actor} {action}", "action in explicit user story"),
                    DiscoveryCandidate("requirement", sentence, "explicit user story"),
                ))
            match = CAPABILITY.search(sentence)
            if match:
                actor_words = match.group("actor").split()
                for separator in ("where", "donde"):
                    if separator in [word.casefold() for word in actor_words]:
                        actor_words = actor_words[[word.casefold() for word in actor_words].index(separator) + 1:]
                while len(actor_words) > 1 and actor_words[0].casefold() in STOP_PREFIXES:
                    actor_words.pop(0)
                actor = " ".join(actor_words)
                if actor.casefold() not in {"no sé si", "no se si", "not sure if"}:
                    action = match.group("action").strip()
                    candidates.append(DiscoveryCandidate("actor", actor, "actor in explicit capability sentence"))
                    if not action.casefold().startswith(("not ", "no ")):
                        candidates.append(DiscoveryCandidate("workflow", f"{actor} {action}",
                                                             "action in explicit capability sentence"))
                    candidates.append(DiscoveryCandidate("requirement", sentence, "capability stated in idea or answer"))
            if re.search(r"\b(if|when|si|cuando)\b.+\b(then|entonces)\b", sentence, re.IGNORECASE):
                candidates.append(DiscoveryCandidate("business_rule", sentence, "conditional statement"))
            if re.search(r"\b(must not|shall not|never|no debe[n]?)\b", sentence, re.IGNORECASE):
                candidates.append(DiscoveryCandidate("constraint", sentence, "prohibition statement"))
        if backend is not None:
            candidates.extend(backend.extract(text))
        return list(dict.fromkeys(candidates))

    @classmethod
    def persist(cls, store: KnowledgeStore, *, session_id: str, topic: str,
                text: str, source_id: str, domain: str,
                backend: DiscoveryCandidateBackend | None = None,
                candidates: list[DiscoveryCandidate] | None = None) -> list[str]:
        answer_hash = hashlib.sha256(text.encode()).hexdigest()
        created = []
        extracted = candidates if candidates is not None else cls.extract(text, backend)
        with store.batch():
            for candidate in extracted:
                digest = hashlib.sha256(
                    f"{session_id}:{topic}:{candidate.node_type}:{candidate.statement}".encode()
                ).hexdigest()[:12].upper()
                prefix = {"actor": "ACTOR", "workflow": "FLOW", "requirement": "REQ",
                          "business_rule": "RULE", "constraint": "CON"}[candidate.node_type]
                node_id = f"{prefix}-{digest}"
                existing = store.get_node(node_id)
                if (existing is None or existing.payload.get("answer_hash") != answer_hash
                        or existing.freshness == "stale"):
                    store.upsert_node(KnowledgeNode(
                        node_id, candidate.node_type, candidate.statement[:80], candidate.statement,
                        domain=domain, status="discovered", epistemic_type="inference",
                        confidence=0.65, source_ids=[source_id],
                        payload={"origin": "discovery_extraction", "session_id": session_id,
                                 "topic": topic, "answer_hash": answer_hash, "extraction_reason": candidate.reason,
                                 "source_quote": candidate.source_quote},
                    ))
                store.add_edge(KnowledgeEdge(f"PROJECT-{session_id}", node_id, "contains"))
                if node_id not in created:
                    created.append(node_id)
        return created


class ApprovalManager:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def resolve(self, candidate_id: str, *, approved: bool, authority: str,
                reviewed_by: str, reason: str, signature: str | None = None,
                signing_key: bytes | None = None) -> KnowledgeNode:
        if authority != "explicit_user_response":
            raise ValueError("Discovery candidates require an explicit user response")
        if not reviewed_by.strip() or not reason.strip():
            raise ValueError("Discovery review requires reviewer and reason")
        node = self.store.get_node(candidate_id)
        if node is None or node.payload.get("origin") != "discovery_extraction":
            raise ValueError(f"Unknown discovery candidate: {candidate_id}")
        if approved and (node.status == "needs_revalidation" or node.freshness == "stale"):
            raise ValueError("Outdated candidate cannot be approved as the current answer")
        answer_hash = str(node.payload.get("answer_hash") or "")
        proof = prove_review(subject_id=candidate_id, content_hash=answer_hash, approved=approved,
                             reviewed_by=reviewed_by, reason=reason, signature=signature,
                             signing_key=signing_key)
        node.status = "approved" if approved else "unsupported"
        if approved:
            node.epistemic_type = "user_decision"
            node.confidence = 1.0
        event = {
            "reviewed_by": reviewed_by.strip(), "reason": reason.strip(), "approved": approved,
            "method": proof.method, "authenticated": proof.authenticated,
            "answer_hash": answer_hash,
            "statement_sha256": hashlib.sha256(node.statement.encode()).hexdigest(),
            "signature": proof.signature,
        }
        prior_log = node.payload.get("review_log")
        node.payload["review_log"] = [*prior_log, event] if isinstance(prior_log, list) else [event]
        node.payload["resolution_authority"] = authority
        node.payload["resolution"] = "approved" if approved else "rejected"
        node.payload["reviewed_by"] = reviewed_by.strip()
        node.payload["review_reason"] = reason.strip()
        node.payload["reviewed_answer_hash"] = answer_hash
        node.payload["review_authentication"] = proof.method
        self.store.upsert_node(node)
        return node
