"""Persistent context cache keyed by the reachable graph and role contract."""

from __future__ import annotations

import hashlib
import json
from collections import deque
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any

from .compiler import ContextCompiler
from .models import ContextContract, ContextItem, ContextPack, KnowledgeNode
from .store import KnowledgeStore
from .tiers import KnowledgeFederator
from .validation import SchemaValidator


@dataclass(frozen=True, slots=True)
class CachedContext:
    pack: ContextPack
    hit: bool


class ContextCache:
    def __init__(self, store: KnowledgeStore, directory: Path) -> None:
        self.store = store
        self.directory = directory

    def _key_and_fingerprint(self, root_id: str, contract: ContextContract) -> tuple[str, str]:
        contract_data = asdict(contract)
        key_data = json.dumps({"root": root_id, "contract": contract_data}, sort_keys=True)
        key = hashlib.sha256(key_data.encode()).hexdigest()
        traversed = self.store.traverse(root_id, contract.max_depth)
        if not traversed:
            raise KeyError(root_id)
        reachable = {node.id for node, _, _ in traversed}
        root = traversed[0][0]
        if root.type == "task":
            for node in KnowledgeFederator(self.store).for_task(root):
                reachable.add(node.id)
                if node.payload.get("promotion_review"):
                    reachable.update(node.source_ids)
                    corroborating = node.payload.get("corroborating_source_ids")
                    if isinstance(corroborating, list):
                        reachable.update(item for item in corroborating if isinstance(item, str))
        dependencies = {root_id}
        queue = deque([root_id])
        while queue:
            current = queue.popleft()
            for node, edge, direction in self.store.neighbors(current):
                if direction == "out" and edge.relation in {"depends_on", "constrained_by"} and node.id not in dependencies:
                    dependencies.add(node.id)
                    queue.append(node.id)
        fingerprint_nodes = reachable | dependencies
        versions = []
        for node_id in fingerprint_nodes:
            candidate = self.store.get_node(node_id)
            if candidate is not None:
                versions.append((node_id, candidate.version, candidate.content_hash))
        graph_data = {
            "nodes": sorted(versions),
            "edges": sorted((edge.source, edge.target, edge.relation, edge.confidence,
                             json.dumps(edge.payload, sort_keys=True))
                            for edge in self.store.list_edges()
                            if edge.source in fingerprint_nodes and edge.target in fingerprint_nodes),
        }
        fingerprint = hashlib.sha256(json.dumps(graph_data, sort_keys=True).encode()).hexdigest()
        return key, fingerprint

    @staticmethod
    def _restore(data: dict[str, Any]) -> ContextPack:
        SchemaValidator().validate("context", data)
        items = [ContextItem(KnowledgeNode(**item["node"]), item["score"],
                             item["estimated_tokens"], item["reason"])
                 for item in data["items"]]
        return ContextPack(
            id=data["id"], root_id=data["root_id"], contract=data["contract"],
            items=items, estimated_tokens=data["estimated_tokens"],
            excluded=data.get("excluded", []), blocking_unknowns=data.get("blocking_unknowns", []),
            information_needs=data.get("information_needs", []), entropy=data.get("entropy", "low"),
            execution_confidence=data.get("execution_confidence", 1.0),
            confidence_reasons=data.get("confidence_reasons", []),
        )

    def get_or_compile(self, root_id: str, contract: ContextContract) -> CachedContext:
        key, fingerprint = self._key_and_fingerprint(root_id, contract)
        path = self.directory / f"{key}.json"
        if path.exists():
            try:
                cached = json.loads(path.read_text(encoding="utf-8"))
                if cached["fingerprint"] == fingerprint:
                    return CachedContext(self._restore(cached["pack"]), True)
            except (KeyError, TypeError, ValueError, json.JSONDecodeError):
                pass
        pack = ContextCompiler(self.store).compile(root_id, contract)
        self.directory.mkdir(parents=True, exist_ok=True)
        temp = path.with_suffix(".tmp")
        temp.write_text(json.dumps({"fingerprint": fingerprint, "pack": pack.to_dict()},
                                   sort_keys=True), encoding="utf-8")
        temp.replace(path)
        return CachedContext(pack, False)
