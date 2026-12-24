"""Graph integrity checks beyond JSON Schema and SQLite foreign keys."""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime, timezone

from .models import EpistemicType, NodeStatus
from .store import KnowledgeStore

VALID_STATUSES = {status.value for status in NodeStatus}
VALID_EPISTEMIC_TYPES = {kind.value for kind in EpistemicType}


@dataclass(frozen=True, slots=True)
class GraphIssue:
    code: str
    node_ids: tuple[str, ...]


class GraphValidator:
    ACYCLIC_RELATIONS = {"depends_on", "constrained_by", "supersedes"}

    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store

    def validate(self) -> list[GraphIssue]:
        nodes = {node.id: node for node in self.store.list_nodes()}
        issues: list[GraphIssue] = []
        adjacency: dict[str, list[str]] = {node_id: [] for node_id in nodes}
        for edge in self.store.list_edges():
            if edge.source not in nodes or edge.target not in nodes:
                issues.append(GraphIssue("dangling_edge", (edge.source, edge.target)))
            elif edge.relation in self.ACYCLIC_RELATIONS:
                adjacency[edge.source].append(edge.target)
        state: dict[str, int] = {}
        for root_id in adjacency:
            if state.get(root_id, 0):
                continue
            state[root_id] = 1
            path = [root_id]
            stack = [(root_id, iter(adjacency[root_id]))]
            while stack:
                node_id, targets = stack[-1]
                try:
                    target = next(targets)
                except StopIteration:
                    state[node_id] = 2
                    stack.pop()
                    path.pop()
                    continue
                if state.get(target) == 1:
                    issues.append(GraphIssue("prohibited_cycle", tuple(path[path.index(target):] + [target])))
                elif state.get(target, 0) == 0:
                    state[target] = 1
                    path.append(target)
                    stack.append((target, iter(adjacency[target])))
        for node in nodes.values():
            if node.status not in VALID_STATUSES:
                issues.append(GraphIssue("invalid_status", (node.id,)))
            if node.epistemic_type not in VALID_EPISTEMIC_TYPES:
                issues.append(GraphIssue("invalid_epistemic_type", (node.id,)))
            if not isinstance(node.version, int) or node.version < 1:
                issues.append(GraphIssue("invalid_version", (node.id,)))
            temporal_bounds: dict[str, datetime] = {}
            for field in ("effective_from", "effective_to"):
                value = node.payload.get(field)
                if value is None:
                    continue
                if not isinstance(value, str):
                    issues.append(GraphIssue("invalid_temporal_metadata", (node.id,)))
                    continue
                try:
                    parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
                    temporal_bounds[field] = parsed if parsed.tzinfo else parsed.replace(tzinfo=timezone.utc)
                except ValueError:
                    issues.append(GraphIssue("invalid_temporal_metadata", (node.id,)))
            start_time = temporal_bounds.get("effective_from")
            end_time = temporal_bounds.get("effective_to")
            if start_time and end_time:
                if start_time > end_time:
                    issues.append(GraphIssue("invalid_temporal_metadata", (node.id,)))
            if node.superseded_by:
                successor = nodes.get(node.superseded_by)
                if successor is None:
                    issues.append(GraphIssue("dangling_supersession", (node.id, node.superseded_by)))
                elif successor.type != node.type or successor.domain != node.domain:
                    issues.append(GraphIssue("invalid_supersession", (node.id, successor.id)))
            if node.type in {"evidence", "research_finding"} and not node.source_ids:
                issues.append(GraphIssue("missing_provenance", (node.id,)))
            for source_id in node.source_ids:
                if source_id not in nodes:
                    issues.append(GraphIssue("missing_source_id", (node.id, source_id)))
        visited: set[str] = set()
        for start in nodes:
            if start in visited:
                continue
            supersession_path: list[str] = []
            positions: dict[str, int] = {}
            current: str | None = start
            while current and current in nodes and current not in visited:
                if current in positions:
                    issues.append(GraphIssue("prohibited_cycle", tuple(
                        supersession_path[positions[current]:] + [current])))
                    break
                positions[current] = len(supersession_path)
                supersession_path.append(current)
                current = nodes[current].superseded_by
            visited.update(supersession_path)
        return issues
