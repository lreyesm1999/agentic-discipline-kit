"""Candidate patterns require corroboration from distinct sources."""

from __future__ import annotations

import hashlib
from dataclasses import dataclass

from .knowledge_compiler import ClaimNormalizer
from .models import KnowledgeEdge, KnowledgeNode
from .store import KnowledgeStore


@dataclass(frozen=True, slots=True)
class PatternCandidate:
    statement: str
    evidence_ids: tuple[str, ...]
    source_ids: tuple[str, ...]
    anti_pattern: bool


class PatternMiner:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def mine(self, minimum_sources: int = 2) -> list[PatternCandidate]:
        if minimum_sources < 2:
            raise ValueError("Pattern corroboration requires at least two sources")
        groups: dict[tuple[str, str, bool], list[KnowledgeNode]] = {}
        for evidence in self.store.list_nodes(node_type="evidence"):
            if evidence.superseded_by or evidence.status in {"stale", "unsupported", "contradicted"}:
                continue
            failure_mode = evidence.payload.get("failure_mode")
            if failure_mode is not None and (not isinstance(failure_mode, str) or not failure_mode.strip()):
                continue
            key = (evidence.domain, ClaimNormalizer.normalize(evidence.statement),
                   failure_mode is not None)
            groups.setdefault(key, []).append(evidence)
        candidates = []
        for (_, _, anti_pattern), evidence_nodes in groups.items():
            source_ids = sorted({source for node in evidence_nodes for source in node.source_ids
                                 if (source_node := self.store.get_node(source)) is not None
                                 and source_node.type == "source"})
            if len(source_ids) >= minimum_sources:
                candidates.append(PatternCandidate(
                    evidence_nodes[0].statement,
                    tuple(sorted(node.id for node in evidence_nodes)), tuple(source_ids), anti_pattern,
                ))
        return candidates


class PatternValidator:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def validate(self, candidate: PatternCandidate) -> tuple[str, ...]:
        issues: list[str] = []
        if len(candidate.source_ids) < 2:
            issues.append("insufficient_independent_sources")
        evidence_nodes = [self.store.get_node(node_id) for node_id in candidate.evidence_ids]
        if not evidence_nodes or any(node is None or node.type != "evidence" for node in evidence_nodes):
            issues.append("missing_evidence")
        else:
            live_nodes = [node for node in evidence_nodes if node is not None]
            if any(node.superseded_by or node.status in {"stale", "unsupported", "contradicted"}
                   for node in live_nodes):
                issues.append("inactive_evidence")
            if len({node.domain for node in live_nodes}) != 1:
                issues.append("mixed_domains")
            if any(ClaimNormalizer.normalize(node.statement) != ClaimNormalizer.normalize(candidate.statement)
                   for node in live_nodes):
                issues.append("different_claims")
            if candidate.anti_pattern and any(not isinstance(node.payload.get("failure_mode"), str)
                                              or not node.payload["failure_mode"].strip()
                                              for node in live_nodes):
                issues.append("missing_failure_mode")
            if not candidate.anti_pattern and any(node.payload.get("failure_mode") is not None
                                                  for node in live_nodes):
                issues.append("unexpected_failure_mode")
            if not set(candidate.source_ids).issubset({source for node in live_nodes
                                                       for source in node.source_ids}):
                issues.append("unlinked_source")
        if any((node := self.store.get_node(source_id)) is None or node.type != "source"
               for source_id in candidate.source_ids):
            issues.append("invalid_source")
        return tuple(issues)


class PatternSynthesizer:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def synthesize(self, candidate: PatternCandidate) -> KnowledgeNode:
        issues = PatternValidator(self.store).validate(candidate)
        if issues:
            raise ValueError(f"Invalid pattern candidate: {', '.join(issues)}")
        evidence_nodes = [self.store.get_node(node_id) for node_id in candidate.evidence_ids]
        evidence = [node for node in evidence_nodes if node is not None]
        prefix = "ANTI" if candidate.anti_pattern else "PAT"
        digest = hashlib.sha256((prefix + ClaimNormalizer.normalize(candidate.statement)
                                 + ":".join(sorted(candidate.evidence_ids))).encode()).hexdigest()[:12].upper()
        node = KnowledgeNode(
            f"{prefix}-{digest}", "anti_pattern" if candidate.anti_pattern else "pattern",
            candidate.statement[:80], candidate.statement, domain=evidence[0].domain,
            status="discovered", epistemic_type="inference",
            confidence=min(node.confidence for node in evidence),
            applicability=min(node.applicability for node in evidence),
            source_ids=list(candidate.evidence_ids),
            payload={"candidate": True, "corroborating_source_ids": list(candidate.source_ids),
                     "failure_modes": sorted({node.payload["failure_mode"].strip() for node in evidence
                                              if candidate.anti_pattern})},
        )
        with self.store.batch():
            self.store.upsert_node(node)
            for evidence_id in candidate.evidence_ids:
                self.store.add_edge(KnowledgeEdge(node.id, evidence_id, "supported_by"))
        return node
