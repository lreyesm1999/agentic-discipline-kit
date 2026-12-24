from __future__ import annotations

from dataclasses import asdict, dataclass, field
from enum import StrEnum
from typing import Any


class EpistemicType(StrEnum):
    FACT = "fact"
    USER_DECISION = "user_decision"
    INFERENCE = "inference"
    ASSUMPTION = "assumption"
    RECOMMENDATION = "recommendation"
    OBSERVATION = "observation"


class NodeStatus(StrEnum):
    DISCOVERED = "discovered"
    UNDERSTOOD = "understood"
    VALIDATED = "validated"
    APPROVED = "approved"
    IMPLEMENTED = "implemented"
    VERIFIED = "verified"
    CONTRADICTED = "contradicted"
    AMBIGUOUS = "ambiguous"
    UNSUPPORTED = "unsupported"
    STALE = "stale"
    NEEDS_REVALIDATION = "needs_revalidation"
    BLOCKED = "blocked"


class Freshness(StrEnum):
    HIGH = "high"
    MEDIUM = "medium"
    LOW = "low"
    STALE = "stale"


class KnowledgeTier(StrEnum):
    GLOBAL = "global"
    DOMAIN = "domain"
    PROJECT = "project"
    TASK = "task"


@dataclass(slots=True)
class KnowledgeNode:
    id: str
    type: str
    title: str
    statement: str
    domain: str = "general"
    tier: str = KnowledgeTier.PROJECT
    scope_id: str | None = None
    status: str = NodeStatus.DISCOVERED
    epistemic_type: str = EpistemicType.OBSERVATION
    confidence: float = 0.5
    applicability: float = 1.0
    priority: int = 50
    freshness: str = Freshness.HIGH
    version: int = 1
    source_ids: list[str] = field(default_factory=list)
    tags: list[str] = field(default_factory=list)
    payload: dict[str, Any] = field(default_factory=dict)
    created_at: str = ""
    updated_at: str = ""
    semantic_hash: str = ""
    content_hash: str = ""
    superseded_by: str | None = None

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass(slots=True)
class KnowledgeEdge:
    source: str
    target: str
    relation: str
    confidence: float = 1.0
    payload: dict[str, Any] = field(default_factory=dict)

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass(slots=True)
class ContextContract:
    name: str = "default"
    required_types: list[str] = field(default_factory=list)
    optional_types: list[str] = field(default_factory=list)
    excluded_types: list[str] = field(default_factory=list)
    min_confidence: float = 0.55
    min_applicability: float = 0.5
    max_tokens: int = 12000
    max_depth: int = 3
    allow_stale: bool = False
    include_blocking_unknowns: bool = True
    allowed_domains: list[str] = field(default_factory=list)
    allowed_technologies: list[str] = field(default_factory=list)
    require_provenance: bool = True


@dataclass(slots=True)
class ContextItem:
    node: KnowledgeNode
    score: float
    estimated_tokens: int
    reason: str


@dataclass(slots=True)
class ContextPack:
    id: str
    root_id: str
    contract: str
    items: list[ContextItem]
    estimated_tokens: int
    excluded: list[dict[str, Any]] = field(default_factory=list)
    blocking_unknowns: list[str] = field(default_factory=list)
    information_needs: list[str] = field(default_factory=list)
    entropy: str = "low"
    execution_confidence: float = 1.0
    confidence_reasons: list[str] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "root_id": self.root_id,
            "contract": self.contract,
            "estimated_tokens": self.estimated_tokens,
            "blocking_unknowns": self.blocking_unknowns,
            "information_needs": self.information_needs,
            "entropy": self.entropy,
            "execution_confidence": self.execution_confidence,
            "confidence_reasons": self.confidence_reasons,
            "items": [
                {
                    "node": item.node.to_dict(),
                    "score": round(item.score, 4),
                    "estimated_tokens": item.estimated_tokens,
                    "reason": item.reason,
                }
                for item in self.items
            ],
            "excluded": self.excluded,
        }
