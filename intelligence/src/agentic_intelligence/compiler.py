from __future__ import annotations

import hashlib
import json
from collections import defaultdict
from dataclasses import asdict

from .context_quality import ConfidencePropagator, ContextEntropy, ContextQueryPlanner
from .contradictions import ContradictionDetector
from .firewall import ContextFirewall
from .models import ContextContract, ContextItem, ContextPack, KnowledgeNode
from .store import KnowledgeStore
from .tiers import KnowledgeFederator
from .validation import SchemaValidator

TYPE_WEIGHTS = {
    "constraint": 28,
    "requirement": 26,
    "business_rule": 25,
    "invariant": 25,
    "acceptance_test": 22,
    "decision": 20,
    "risk": 18,
    "pattern": 14,
    "anti_pattern": 14,
    "evidence": 8,
    "research_finding": 8,
}


class ContextCompiler:
    def __init__(self, store: KnowledgeStore, federator: KnowledgeFederator | None = None):
        self.store = store
        self.firewall = ContextFirewall()
        self.federator = federator or KnowledgeFederator(store)

    @staticmethod
    def estimate_tokens(node: KnowledgeNode) -> int:
        serialized = json.dumps(node.to_dict(), sort_keys=True, ensure_ascii=False)
        return max(1, len(serialized) // 4)

    @staticmethod
    def _semantic_key(node: KnowledgeNode) -> str:
        normalized = " ".join(node.statement.lower().split())
        return hashlib.sha256(normalized.encode()).hexdigest()

    def compile(self, root_id: str, contract: ContextContract) -> ContextPack:
        SchemaValidator().validate("contract", asdict(contract))
        traversed = self.store.traverse(root_id, max_depth=contract.max_depth)
        if not traversed:
            raise KeyError(f"Unknown root node: {root_id}")
        root = traversed[0][0]
        if root.type == "task":
            present = {node.id for node, _, _ in traversed}
            traversed.extend((node, 1, "federated")
                             for node in self.federator.for_task(root)
                             if node.id not in present)
        required_types = list(dict.fromkeys(contract.required_types + root.payload.get("required_context_types", [])))
        resolved_losers: dict[str, str] = {}
        conflict_decisions = {node.id for node in self.store.list_nodes(node_type="decision")
                              if node.payload.get("conflict_id")}
        valid_resolutions: set[str] = set()
        if conflict_decisions:
            for conflict in ContradictionDetector(self.store).detect():
                if conflict.status != "resolved" or conflict.resolution_id is None:
                    continue
                valid_resolutions.add(conflict.resolution_id)
                resolution = self.store.get_node(conflict.resolution_id)
                if resolution is None:
                    continue
                chosen_id = resolution.payload["chosen_node_id"]
                for node_id in conflict.node_ids:
                    if node_id != chosen_id:
                        resolved_losers[node_id] = conflict.resolution_id
        invalid_resolutions = conflict_decisions - valid_resolutions

        candidates: list[ContextItem] = []
        excluded: list[dict[str, str]] = []
        seen_semantics: set[str] = set()
        blocking_unknowns: list[str] = []

        for node, depth, relation in traversed:
            if node.id in invalid_resolutions and node.id != root_id:
                excluded.append({"id": node.id, "reason": "stale conflict resolution"})
                continue
            if node.id in resolved_losers and node.id != root_id:
                excluded.append({"id": node.id, "reason": f"resolved by {resolved_losers[node.id]}"})
                continue
            semantic_key = self._semantic_key(node)
            if semantic_key in seen_semantics and node.id != root_id:
                excluded.append({"id": node.id, "reason": "semantic duplicate"})
                continue
            seen_semantics.add(semantic_key)

            is_unknown = node.status in {"ambiguous", "blocked"} or node.epistemic_type == "assumption"
            if is_unknown:
                blocking_unknowns.append(node.id)

            decision = self.firewall.evaluate(node, contract)
            if not decision.allowed and node.id != root_id:
                excluded.append({"id": node.id, "reason": decision.reason})
                continue

            if is_unknown and not contract.include_blocking_unknowns and node.id != root_id:
                excluded.append({"id": node.id, "reason": "blocking uncertainty excluded by contract"})
                continue

            required_bonus = 30 if node.type in required_types else 0
            optional_bonus = 8 if node.type in contract.optional_types else 0
            root_bonus = 100 if node.id == root_id else 0
            distance_bonus = max(0, 24 - depth * 8)
            type_bonus = TYPE_WEIGHTS.get(node.type, 5)
            confidence_bonus = node.confidence * 20
            applicability_bonus = node.applicability * 20
            priority_bonus = node.priority / 5
            score = (
                root_bonus + required_bonus + optional_bonus + distance_bonus + type_bonus
                + confidence_bonus + applicability_bonus + priority_bonus
            )
            candidates.append(
                ContextItem(
                    node=node,
                    score=score,
                    estimated_tokens=self.estimate_tokens(node),
                    reason=f"depth={depth}; relation={relation}",
                )
            )

        required_groups: dict[str, list[ContextItem]] = defaultdict(list)
        for item in candidates:
            required_groups[item.node.type].append(item)
        missing = [t for t in required_types if not required_groups.get(t)]
        for t in missing:
            excluded.append({"id": f"TYPE:{t}", "reason": "required type missing from reachable graph"})

        candidates.sort(key=lambda i: (i.node.id == root_id, i.score), reverse=True)
        selected: list[ContextItem] = []
        tokens = 0

        # First reserve at least one item from each required type when available.
        reserved_ids: set[str] = set()
        for t in required_types:
            group = sorted(required_groups.get(t, []), key=lambda i: i.score, reverse=True)
            if group:
                item = group[0]
                if tokens + item.estimated_tokens <= contract.max_tokens or item.node.id == root_id:
                    selected.append(item)
                    reserved_ids.add(item.node.id)
                    tokens += item.estimated_tokens

        for item in candidates:
            if item.node.id in reserved_ids:
                continue
            if tokens + item.estimated_tokens > contract.max_tokens and item.node.id != root_id:
                excluded.append({"id": item.node.id, "reason": "token budget"})
                continue
            selected.append(item)
            tokens += item.estimated_tokens

        selected_types = {item.node.type for item in selected}
        for node_type in required_types:
            if node_type not in selected_types and node_type not in missing:
                excluded.append({"id": f"TYPE:{node_type}", "reason": "required type omitted by token budget"})

        selected.sort(key=lambda i: i.score, reverse=True)
        digest = hashlib.sha256(json.dumps({
            "root": root_id, "contract": asdict(contract),
            "nodes": sorted((i.node.id, i.node.version, i.node.semantic_hash, i.node.content_hash)
                            for i in selected),
        }, sort_keys=True).encode()).hexdigest()[:12]
        confidence, confidence_reasons = ConfidencePropagator.evaluate(self.store, root_id)
        plan = ContextQueryPlanner.plan(traversed[0][0], contract)
        pack = ContextPack(
            id=f"CTX-{digest.upper()}",
            root_id=root_id,
            contract=contract.name,
            items=selected,
            estimated_tokens=tokens,
            excluded=excluded,
            blocking_unknowns=sorted(set(blocking_unknowns)),
            information_needs=[need.node_type for need in plan.needs],
            execution_confidence=confidence,
            confidence_reasons=confidence_reasons,
        )
        pack.entropy = ContextEntropy.classify(pack)
        SchemaValidator().validate("context", pack.to_dict())
        return pack
