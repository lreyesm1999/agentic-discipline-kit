"""Small, auditable views over a canonical context pack."""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass
from typing import Any

from .models import ContextPack, KnowledgeNode
from .raw_archive import RawArtifactArchive
from .store import KnowledgeStore


@dataclass(frozen=True, slots=True)
class DisclosureDecision:
    level: str
    reasons: tuple[str, ...]


class ContextDisclosure:
    LEVELS = ("L0", "L1", "L2", "L3", "L4")

    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    @staticmethod
    def _item(node: KnowledgeNode) -> dict[str, Any]:
        return {
            "id": node.id, "type": node.type, "statement": node.statement,
            "status": node.status, "epistemic_type": node.epistemic_type,
            "confidence": node.confidence, "source_ids": node.source_ids,
        }

    @staticmethod
    def choose_level(pack: ContextPack, *, purpose: str = "execution") -> DisclosureDecision:
        if purpose not in {"execution", "verification"}:
            raise ValueError(f"Unknown disclosure purpose: {purpose}")
        reasons: list[str] = []
        if purpose == "verification":
            reasons.append("verification_requires_evidence")
        if pack.blocking_unknowns:
            reasons.append("blocking_unknowns")
        if pack.entropy in {"high", "critical"}:
            reasons.append("high_context_entropy")
        if pack.execution_confidence < 0.75:
            reasons.append("low_execution_confidence")
        if any(item.node.type in {"risk", "anti_pattern"} for item in pack.items):
            reasons.append("risk_signal")
        return DisclosureDecision("L3" if reasons else "L2", tuple(reasons or ["task_context_sufficient"]))

    def render(self, pack: ContextPack, level: str = "L2") -> dict[str, Any]:
        decision = self.choose_level(pack) if level == "auto" else None
        if decision is not None:
            level = decision.level
        if level not in self.LEVELS:
            raise ValueError(f"Unknown disclosure level: {level}")
        root = self.store.get_node(pack.root_id)
        if root is None:
            raise KeyError(pack.root_id)
        nodes = [item.node for item in pack.items]
        view: dict[str, Any] = {
            "context_id": pack.id, "root_id": pack.root_id, "contract": pack.contract,
            "level": level, "task": root.statement,
            "domain": root.domain, "types": dict(sorted(Counter(node.type for node in nodes).items())),
            "information_needs": pack.information_needs, "blocking_unknowns": pack.blocking_unknowns,
            "entropy": pack.entropy, "execution_confidence": pack.execution_confidence,
            "estimated_pack_tokens": pack.estimated_tokens,
        }
        if decision is not None:
            view["disclosure_policy"] = {"selected_level": decision.level, "reasons": decision.reasons}
        if level == "L0":
            return view
        view["domain_context"] = [self._item(node) for node in nodes
                                  if node.type in {"pattern", "anti_pattern", "risk"}]
        if level == "L1":
            return view
        view["task_context"] = [self._item(node) for node in nodes
                                if node.type not in {"source", "evidence", "research_finding", "feedback_signal",
                                                     "pattern", "anti_pattern", "risk"}]
        view["excluded"] = pack.excluded
        if level == "L2":
            return view
        view["evidence"] = [
            {**self._item(node), "locations": node.payload.get("evidence_locations", {}),
             "locator": node.payload.get("locator", "")}
            for node in nodes if node.type in {"evidence", "research_finding", "feedback_signal"}
        ]
        source_ids = {source_id for node in nodes if node.type in {"evidence", "research_finding", "feedback_signal"}
                      for source_id in node.source_ids}
        view["sources"] = [
            {"id": source.id, "uri": source.payload.get("uri", source.statement),
             "kind": source.payload.get("kind", "unknown"), "license": source.payload.get("license", "unknown"),
             "commit_sha": source.payload.get("commit_sha"), "raw_hash": source.payload.get("raw_hash")}
            for source_id in sorted(source_ids)
            if (source := self.store.get_node(source_id)) is not None and source.type == "source"
        ]
        if level == "L4":
            archive = RawArtifactArchive(self.store.path.parent / "raw")
            raw_sources = []
            for source in view["sources"]:
                digest = source.get("raw_hash")
                content = archive.load(digest) if isinstance(digest, str) else None
                raw_source = {"id": source["id"], "raw_hash": digest, "available": content is not None}
                if content is not None:
                    raw_source["content"] = content.decode("utf-8", errors="replace")
                raw_sources.append(raw_source)
            view["raw_sources"] = raw_sources
        return view
