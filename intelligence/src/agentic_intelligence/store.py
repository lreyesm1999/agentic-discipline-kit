from __future__ import annotations

import hashlib
import json
import sqlite3
from collections import deque
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path
from typing import Iterable, Iterator

from .models import KnowledgeEdge, KnowledgeNode
from .validation import SchemaValidator

SCHEMA = """
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS nodes (
    id TEXT PRIMARY KEY,
    type TEXT NOT NULL,
    title TEXT NOT NULL,
    statement TEXT NOT NULL,
    domain TEXT NOT NULL,
    tier TEXT NOT NULL DEFAULT 'project',
    scope_id TEXT,
    status TEXT NOT NULL,
    epistemic_type TEXT NOT NULL,
    confidence REAL NOT NULL,
    applicability REAL NOT NULL,
    priority INTEGER NOT NULL,
    freshness TEXT NOT NULL,
    version INTEGER NOT NULL,
    source_ids_json TEXT NOT NULL,
    tags_json TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT '',
    semantic_hash TEXT NOT NULL DEFAULT '',
    content_hash TEXT NOT NULL DEFAULT '',
    superseded_by TEXT
);
CREATE INDEX IF NOT EXISTS idx_nodes_type ON nodes(type);
CREATE INDEX IF NOT EXISTS idx_nodes_domain ON nodes(domain);
CREATE INDEX IF NOT EXISTS idx_nodes_status ON nodes(status);

CREATE TABLE IF NOT EXISTS edges (
    source TEXT NOT NULL,
    target TEXT NOT NULL,
    relation TEXT NOT NULL,
    confidence REAL NOT NULL,
    payload_json TEXT NOT NULL,
    PRIMARY KEY (source, target, relation),
    FOREIGN KEY (source) REFERENCES nodes(id) ON DELETE CASCADE,
    FOREIGN KEY (target) REFERENCES nodes(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_edges_source ON edges(source);
CREATE INDEX IF NOT EXISTS idx_edges_target ON edges(target);
CREATE TABLE IF NOT EXISTS node_history (
    node_id TEXT NOT NULL, version INTEGER NOT NULL, snapshot_json TEXT NOT NULL,
    PRIMARY KEY (node_id, version)
);
CREATE TABLE IF NOT EXISTS changes (
    id TEXT PRIMARY KEY, node_id TEXT NOT NULL, old_version INTEGER NOT NULL,
    new_version INTEGER NOT NULL, old_semantic_hash TEXT NOT NULL,
    new_semantic_hash TEXT NOT NULL, created_at TEXT NOT NULL
);
"""


class KnowledgeStore:
    def __init__(self, path: str | Path):
        self.path = Path(path)
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self.conn = sqlite3.connect(self.path)
        self.conn.row_factory = sqlite3.Row
        self.conn.executescript(SCHEMA)
        columns = {row["name"] for row in self.conn.execute("PRAGMA table_info(nodes)")}
        for name, declaration in {
            "created_at": "TEXT NOT NULL DEFAULT ''",
            "updated_at": "TEXT NOT NULL DEFAULT ''",
            "semantic_hash": "TEXT NOT NULL DEFAULT ''",
            "content_hash": "TEXT NOT NULL DEFAULT ''",
            "superseded_by": "TEXT",
            "tier": "TEXT NOT NULL DEFAULT 'project'",
            "scope_id": "TEXT",
        }.items():
            if name not in columns:
                self.conn.execute(f"ALTER TABLE nodes ADD COLUMN {name} {declaration}")
        self.conn.commit()
        self.validator = SchemaValidator()
        self._bulk = False

    def close(self) -> None:
        self.conn.close()

    @contextmanager
    def batch(self) -> Iterator[None]:
        if self._bulk:
            yield
            return
        self._bulk = True
        try:
            yield
            self.conn.commit()
        except Exception:
            self.conn.rollback()
            raise
        finally:
            self._bulk = False

    def upsert_node(self, node: KnowledgeNode) -> None:
        old = self.get_node(node.id)
        if (old and old.epistemic_type == "assumption" and node.epistemic_type == "user_decision"
                and node.payload.get("decision_authority") != "explicit_user_answer"):
            raise ValueError("Assumption requires an explicit user answer before becoming a decision")
        now = datetime.now(timezone.utc).isoformat()
        semantic_data = {"type": node.type, "domain": node.domain, "tier": node.tier,
                         "scope_id": node.scope_id, "statement": node.statement, "payload": node.payload}
        node.semantic_hash = hashlib.sha256(json.dumps(semantic_data, sort_keys=True).encode()).hexdigest()
        if old:
            old_hash = hashlib.sha256(json.dumps({
                "type": old.type, "domain": old.domain, "tier": old.tier, "scope_id": old.scope_id,
                "statement": old.statement, "payload": old.payload,
            }, sort_keys=True).encode()).hexdigest()
            node.created_at = old.created_at or now
            if old_hash != node.semantic_hash:
                node.version = max(node.version, old.version + 1)
                self.conn.execute("INSERT OR IGNORE INTO node_history VALUES (?, ?, ?)",
                                  (old.id, old.version, json.dumps(old.to_dict(), sort_keys=True)))
                change_id = "CHANGE-" + hashlib.sha256(
                    f"{node.id}:{old.version}:{node.semantic_hash}".encode()).hexdigest()[:12].upper()
                self.conn.execute("INSERT OR IGNORE INTO changes VALUES (?, ?, ?, ?, ?, ?, ?)",
                                  (change_id, node.id, old.version, node.version, old_hash, node.semantic_hash, now))
            else:
                node.version = max(node.version, old.version)
        else:
            node.created_at = now
        node.updated_at = now
        content_data = {key: value for key, value in node.to_dict().items()
                        if key not in {"created_at", "updated_at", "content_hash", "semantic_hash"}}
        node.content_hash = hashlib.sha256(json.dumps(content_data, sort_keys=True).encode()).hexdigest()
        try:
            self.validator.validate("node", node.to_dict())
        except ValueError:
            self.conn.rollback()
            raise
        self.conn.execute(
            """
            INSERT INTO nodes (
                id, type, title, statement, domain, tier, scope_id, status, epistemic_type,
                confidence, applicability, priority, freshness, version,
                source_ids_json, tags_json, payload_json, created_at, updated_at,
                semantic_hash, content_hash, superseded_by
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                type=excluded.type, title=excluded.title, statement=excluded.statement,
                domain=excluded.domain, tier=excluded.tier, scope_id=excluded.scope_id,
                status=excluded.status,
                epistemic_type=excluded.epistemic_type, confidence=excluded.confidence,
                applicability=excluded.applicability, priority=excluded.priority,
                freshness=excluded.freshness, version=excluded.version,
                source_ids_json=excluded.source_ids_json, tags_json=excluded.tags_json,
                payload_json=excluded.payload_json, created_at=excluded.created_at,
                updated_at=excluded.updated_at, semantic_hash=excluded.semantic_hash,
                content_hash=excluded.content_hash, superseded_by=excluded.superseded_by
            """,
            (
                node.id, node.type, node.title, node.statement, node.domain, str(node.tier), node.scope_id,
                str(node.status), str(node.epistemic_type), node.confidence,
                node.applicability, node.priority, str(node.freshness), node.version,
                json.dumps(node.source_ids), json.dumps(node.tags), json.dumps(node.payload),
                node.created_at, node.updated_at, node.semantic_hash, node.content_hash,
                node.superseded_by,
            ),
        )
        if not self._bulk:
            self.conn.commit()

    def add_edge(self, edge: KnowledgeEdge) -> None:
        self.validator.validate("edge", edge.to_dict())
        self.conn.execute(
            """
            INSERT INTO edges(source, target, relation, confidence, payload_json)
            VALUES (?, ?, ?, ?, ?)
            ON CONFLICT(source, target, relation) DO UPDATE SET
                confidence=excluded.confidence, payload_json=excluded.payload_json
            """,
            (edge.source, edge.target, edge.relation, edge.confidence, json.dumps(edge.payload)),
        )
        if not self._bulk:
            self.conn.commit()

    def get_node(self, node_id: str) -> KnowledgeNode | None:
        row = self.conn.execute("SELECT * FROM nodes WHERE id = ?", (node_id,)).fetchone()
        return self._row_to_node(row) if row else None

    def list_nodes(self, *, domain: str | None = None, node_type: str | None = None) -> list[KnowledgeNode]:
        sql = "SELECT * FROM nodes WHERE 1=1"
        args: list[str] = []
        if domain:
            sql += " AND domain = ?"
            args.append(domain)
        if node_type:
            sql += " AND type = ?"
            args.append(node_type)
        sql += " ORDER BY priority DESC, id"
        return [self._row_to_node(r) for r in self.conn.execute(sql, args)]

    def list_edges(self) -> list[KnowledgeEdge]:
        rows = self.conn.execute("SELECT * FROM edges ORDER BY source, target, relation")
        return [self._row_to_edge(r) for r in rows]

    def list_changes(self) -> list[dict[str, str | int]]:
        return [dict(row) for row in self.conn.execute("SELECT * FROM changes ORDER BY created_at, id")]

    def neighbors(self, node_id: str) -> list[tuple[KnowledgeNode, KnowledgeEdge, str]]:
        result: list[tuple[KnowledgeNode, KnowledgeEdge, str]] = []
        outgoing = self.conn.execute("SELECT * FROM edges WHERE source = ?", (node_id,)).fetchall()
        incoming = self.conn.execute("SELECT * FROM edges WHERE target = ?", (node_id,)).fetchall()
        for row in outgoing:
            node = self.get_node(row["target"])
            if node:
                result.append((node, self._row_to_edge(row), "out"))
        for row in incoming:
            node = self.get_node(row["source"])
            if node:
                result.append((node, self._row_to_edge(row), "in"))
        return result

    def traverse(self, root_id: str, max_depth: int = 3) -> list[tuple[KnowledgeNode, int, str]]:
        root = self.get_node(root_id)
        if not root:
            return []
        result = [(root, 0, "root")]
        seen = {root_id}
        queue: deque[tuple[str, int]] = deque([(root_id, 0)])
        while queue:
            current, depth = queue.popleft()
            if depth >= max_depth:
                continue
            edges = self.conn.execute(
                "SELECT * FROM edges WHERE source = ? OR target = ?",
                (current, current),
            ).fetchall()
            for e in edges:
                other = e["target"] if e["source"] == current else e["source"]
                if other in seen:
                    continue
                node = self.get_node(other)
                if not node:
                    continue
                seen.add(other)
                relation = e["relation"]
                result.append((node, depth + 1, relation))
                queue.append((other, depth + 1))
        return result

    def import_nodes(self, nodes: Iterable[KnowledgeNode]) -> None:
        with self.batch():
            for node in nodes:
                self.upsert_node(node)

    def import_edges(self, edges: Iterable[KnowledgeEdge]) -> None:
        with self.batch():
            for edge in edges:
                self.add_edge(edge)

    @staticmethod
    def _row_to_node(row: sqlite3.Row) -> KnowledgeNode:
        return KnowledgeNode(
            id=row["id"], type=row["type"], title=row["title"], statement=row["statement"],
            domain=row["domain"], tier=row["tier"], scope_id=row["scope_id"],
            status=row["status"], epistemic_type=row["epistemic_type"],
            confidence=row["confidence"], applicability=row["applicability"], priority=row["priority"],
            freshness=row["freshness"], version=row["version"],
            source_ids=json.loads(row["source_ids_json"]), tags=json.loads(row["tags_json"]),
            payload=json.loads(row["payload_json"]),
            created_at=row["created_at"], updated_at=row["updated_at"],
            semantic_hash=row["semantic_hash"], content_hash=row["content_hash"],
            superseded_by=row["superseded_by"],
        )

    @staticmethod
    def _row_to_edge(row: sqlite3.Row) -> KnowledgeEdge:
        return KnowledgeEdge(
            source=row["source"], target=row["target"], relation=row["relation"],
            confidence=row["confidence"], payload=json.loads(row["payload_json"]),
        )
