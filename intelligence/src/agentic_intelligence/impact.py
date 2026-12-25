from __future__ import annotations

from dataclasses import dataclass

from .store import KnowledgeStore


@dataclass(slots=True)
class ImpactResult:
    root_id: str
    direct: list[str]
    transitive: list[str]
    potential: list[str]

    def to_dict(self) -> dict[str, object]:
        return {
            "root_id": self.root_id,
            "direct": self.direct,
            "transitive": self.transitive,
            "potential": self.potential,
        }


class ImpactAnalyzer:
    DIRECT_RELATIONS = {
        "depends_on", "implements", "implemented_by", "verifies", "verified_by", "calls",
        "constrained_by", "affects", "supersedes",
    }

    def __init__(self, store: KnowledgeStore):
        self.store = store

    def analyze(self, root_id: str, max_depth: int = 4) -> ImpactResult:
        traversed = self.store.traverse(root_id, max_depth=max_depth)
        if not traversed:
            raise KeyError(root_id)
        direct: list[str] = []
        transitive: list[str] = []
        potential: list[str] = []
        for node, depth, relation in traversed[1:]:
            if depth == 1 and relation in self.DIRECT_RELATIONS:
                direct.append(node.id)
            elif depth <= 2:
                transitive.append(node.id)
            else:
                potential.append(node.id)
        return ImpactResult(root_id, sorted(set(direct)), sorted(set(transitive)), sorted(set(potential)))
