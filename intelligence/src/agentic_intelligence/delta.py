"""Small change packages for affected Agentic Discipline tasks."""

from __future__ import annotations

from dataclasses import asdict, dataclass

from .impact import ImpactAnalyzer
from .store import KnowledgeStore


@dataclass(frozen=True, slots=True)
class DeltaContext:
    change_id: str
    node_id: str
    old_version: int
    new_version: int
    affected: tuple[str, ...]

    def to_dict(self) -> dict[str, object]:
        return asdict(self)


class DeltaContextCompiler:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def compile(self, change_id: str) -> DeltaContext:
        change = next((row for row in self.store.list_changes() if row["id"] == change_id), None)
        if change is None:
            raise KeyError(change_id)
        node_id = str(change["node_id"])
        impact = ImpactAnalyzer(self.store).analyze(node_id)
        affected = tuple(sorted(set(impact.direct + impact.transitive + impact.potential)))
        return DeltaContext(change_id, node_id, int(change["old_version"]), int(change["new_version"]), affected)
