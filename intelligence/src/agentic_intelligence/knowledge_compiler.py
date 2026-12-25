"""Conservative compilation of attributed claims into canonical graph nodes."""

from __future__ import annotations

import hashlib
import math
import re
from dataclasses import dataclass, field
from typing import Protocol

from .models import KnowledgeEdge, KnowledgeNode
from .research_providers import RawArtifact, SourceRecord
from .store import KnowledgeStore


@dataclass(frozen=True, slots=True)
class ExtractedClaim:
    statement: str
    source_id: str
    domain: str = "general"
    locator: str = ""
    epistemic_type: str = "observation"


@dataclass(frozen=True, slots=True)
class MergeDecision:
    incoming_statement: str
    canonical_id: str
    reason: str
    similarity: float


@dataclass(frozen=True, slots=True)
class SemanticCandidate:
    incoming_id: str
    existing_id: str
    similarity: float


@dataclass(slots=True)
class CompilationResult:
    source_ids: list[str] = field(default_factory=list)
    evidence_ids: list[str] = field(default_factory=list)
    merges: list[MergeDecision] = field(default_factory=list)
    semantic_candidates: list[SemanticCandidate] = field(default_factory=list)


class ClaimNormalizer:
    @staticmethod
    def normalize(statement: str) -> str:
        return " ".join(re.findall(r"[\w]+", statement.casefold()))

    @classmethod
    def semantic_hash(cls, statement: str) -> str:
        return hashlib.sha256(cls.normalize(statement).encode()).hexdigest()


class SimilarityBackend(Protocol):
    def similarity(self, left: str, right: str) -> float: ...


class SemanticDeduplicator:
    def __init__(self, backend: SimilarityBackend | None = None, threshold: float = 0.92,
                 backend_id: str = "unspecified") -> None:
        self.backend = backend
        if not 0 <= threshold <= 1:
            raise ValueError("Semantic similarity threshold must be 0..1")
        self.threshold = threshold
        self.backend_id = backend_id

    def match(self, statement: str, candidates: list[KnowledgeNode]) -> tuple[KnowledgeNode, str, float] | None:
        normalized = ClaimNormalizer.normalize(statement)
        for candidate in candidates:
            if ClaimNormalizer.normalize(candidate.statement) == normalized:
                return candidate, "normalized_hash", 1.0
        if self.backend:
            best: tuple[KnowledgeNode, str, float] | None = None
            for candidate in candidates:
                score = self.backend.similarity(statement, candidate.statement)
                if (math.isfinite(score) and score >= self.threshold
                        and self._compatible(statement, candidate.statement)
                        and (best is None or score > best[2])):
                    best = candidate, "semantic_similarity", score
            return best
        return None

    @staticmethod
    def _compatible(left: str, right: str) -> bool:
        negations = {"not", "never", "no", "forbidden", "cannot", "mustn't"}
        left_negative = bool(set(ClaimNormalizer.normalize(left).split()) & negations)
        right_negative = bool(set(ClaimNormalizer.normalize(right).split()) & negations)
        if left_negative == right_negative:
            return True
        left_terms = set(ClaimNormalizer.normalize(left).split()) - negations
        right_terms = set(ClaimNormalizer.normalize(right).split()) - negations
        overlap = len(left_terms & right_terms) / max(len(left_terms | right_terms), 1)
        return overlap < 0.5


class ClaimExtractor:
    @staticmethod
    def extract(artifact: RawArtifact, text: str, domain: str = "general") -> list[ExtractedClaim]:
        # Sentence segmentation is intentionally conservative; each statement remains an observation.
        sentences = [part.strip() for part in re.split(r"(?<=[.!?])\s+", text) if part.strip()]
        return [ExtractedClaim(sentence, artifact.source.id, domain, f"sentence:{index + 1}")
                for index, sentence in enumerate(sentences)]


class KnowledgeCompiler:
    def __init__(self, store: KnowledgeStore, deduplicator: SemanticDeduplicator | None = None) -> None:
        self.store = store
        self.deduplicator = deduplicator or SemanticDeduplicator()

    def compile(self, source: SourceRecord, claims: list[ExtractedClaim]) -> CompilationResult:
        if any(claim.source_id != source.id for claim in claims):
            raise ValueError("Every claim must reference the supplied source")
        with self.store.batch():
            return self._compile(source, claims)

    def _compile(self, source: SourceRecord, claims: list[ExtractedClaim]) -> CompilationResult:
        source_node = KnowledgeNode(
            source.id, "source", source.title, source.uri, status="validated", epistemic_type="observation",
            confidence=source.authority, payload={
                "provider": source.provider, "kind": source.kind, "uri": source.uri,
                "publisher": source.publisher, "license": source.license,
                "commit_sha": source.commit_sha, "raw_hash": source.raw_hash,
                "retrieved_at": source.retrieved_at, "version": source.version,
            },
        )
        self.store.upsert_node(source_node)
        result = CompilationResult(source_ids=[source.id])
        existing = [node for node in self.store.list_nodes(node_type="evidence")
                    if not node.superseded_by and node.status not in {"stale", "unsupported"}]
        exact_index = {(node.domain, node.epistemic_type, ClaimNormalizer.normalize(node.statement)): node
                       for node in existing}
        for node in existing:
            for alias in node.payload.get("aliases", []):
                exact_index[(node.domain, node.epistemic_type, ClaimNormalizer.normalize(alias))] = node
        for claim in claims:
            if not claim.statement.strip():
                continue
            if claim.epistemic_type not in {"observation", "inference", "recommendation"}:
                raise ValueError("External claims cannot become facts or user decisions during compilation")
            normalized = ClaimNormalizer.normalize(claim.statement)
            exact = exact_index.get((claim.domain, claim.epistemic_type, normalized))
            matched = (exact, "normalized_hash", 1.0) if exact else None
            semantic_candidate = None
            if matched is None and self.deduplicator.backend:
                semantic_candidate = self.deduplicator.match(
                    claim.statement, [n for n in existing if n.domain == claim.domain
                                      and n.epistemic_type == claim.epistemic_type])
            if matched:
                node, reason, similarity = matched
                changed = False
                if source.id not in node.source_ids:
                    node.source_ids.append(source.id)
                    changed = True
                locators = node.payload.setdefault("evidence_locations", {})
                if claim.locator and locators.get(source.id) != claim.locator:
                    locators[source.id] = claim.locator
                    changed = True
                if changed:
                    self.store.upsert_node(node)
                result.merges.append(MergeDecision(claim.statement, node.id, reason, similarity))
            else:
                seed = source.id + ClaimNormalizer.semantic_hash(claim.statement)
                digest = hashlib.sha256(seed.encode()).hexdigest()[:12].upper()
                node_id = f"EVD-{digest}"
                occupied = self.store.get_node(node_id)
                if occupied is not None and (occupied.domain != claim.domain
                                             or occupied.epistemic_type != claim.epistemic_type):
                    digest = hashlib.sha256(
                        f"{seed}:{claim.domain}:{claim.epistemic_type}".encode()
                    ).hexdigest()[:12].upper()
                    node_id = f"EVD-{digest}"
                node = KnowledgeNode(
                    node_id, "evidence", claim.statement[:80], claim.statement,
                    domain=claim.domain, status="discovered", epistemic_type=claim.epistemic_type,
                    confidence=source.authority, source_ids=[source.id],
                    payload={"locator": claim.locator, "evidence_locations": {source.id: claim.locator},
                             "source_kind": source.kind},
                )
                self.store.upsert_node(node)
                existing.append(node)
                exact_index[(claim.domain, claim.epistemic_type, normalized)] = node
                if semantic_candidate is not None:
                    similar_node, _, similarity = semantic_candidate
                    self.store.add_edge(KnowledgeEdge(node.id, similar_node.id, "similar_to", similarity,
                                                      {"review_status": "pending",
                                                       "similarity_backend": self.deduplicator.backend_id,
                                                       "operand_hashes": {
                                                          node.id: node.content_hash,
                                                          similar_node.id: similar_node.content_hash,
                                                      }}))
                    result.semantic_candidates.append(SemanticCandidate(node.id, similar_node.id, similarity))
            self.store.add_edge(KnowledgeEdge(node.id, source.id, "derived_from"))
            result.evidence_ids.append(node.id)
        return result
