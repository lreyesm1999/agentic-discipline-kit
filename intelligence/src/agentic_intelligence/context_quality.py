"""Explainable context needs, entropy, and dependency confidence."""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass

from .models import ContextContract, ContextPack, KnowledgeNode
from .store import KnowledgeStore


@dataclass(frozen=True, slots=True)
class InformationNeed:
    node_type: str
    reason: str


@dataclass(frozen=True, slots=True)
class RetrievalPlan:
    root_id: str
    needs: tuple[InformationNeed, ...]
    max_depth: int


class ContextQueryPlanner:
    @staticmethod
    def plan(task: KnowledgeNode, contract: ContextContract) -> RetrievalPlan:
        required = list(dict.fromkeys(contract.required_types + task.payload.get("required_context_types", [])))
        needs = tuple(InformationNeed(node_type, "required by task or contract") for node_type in required)
        return RetrievalPlan(task.id, needs, contract.max_depth)


class ContextEntropy:
    @staticmethod
    def classify(pack: ContextPack) -> str:
        missing = sum(item["id"].startswith("TYPE:") for item in pack.excluded)
        low_confidence = int(any(item.node.confidence < 0.6 for item in pack.items))
        score = 2 * len(pack.blocking_unknowns) + 2 * missing + low_confidence
        if score >= 5:
            return "critical"
        if score >= 3:
            return "high"
        if score >= 1:
            return "medium"
        return "low"


class ConfidencePropagator:
    @staticmethod
    def evaluate(store: KnowledgeStore, root_id: str) -> tuple[float, list[str]]:
        root = store.get_node(root_id)
        if root is None:
            raise KeyError(root_id)
        confidence = root.confidence
        reasons = []
        queue: deque[tuple[str, tuple[str, ...]]] = deque([(root_id, (root_id,))])
        seen = {root_id}
        while queue:
            current, path = queue.popleft()
            for node, edge, direction in store.neighbors(current):
                if direction != "out" or edge.relation not in {"depends_on", "constrained_by"}:
                    continue
                if node.confidence < confidence:
                    confidence = node.confidence
                    reasons.append(f"{' -> '.join(path + (node.id,))} (confidence={node.confidence:.2f})")
                if node.id not in seen:
                    seen.add(node.id)
                    queue.append((node.id, path + (node.id,)))
        return confidence, reasons
