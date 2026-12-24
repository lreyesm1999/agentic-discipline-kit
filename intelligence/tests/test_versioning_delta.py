import json
import sqlite3

from agentic_intelligence.delta import DeltaContextCompiler
from agentic_intelligence.exporter import HandoffExporter
from agentic_intelligence.models import KnowledgeEdge, KnowledgeNode
from agentic_intelligence.store import KnowledgeStore


def test_semantic_change_creates_version_history_and_delta(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("RULE-CANCEL", "business_rule", "Policy", "Cancel within 48h"))
    store.upsert_node(KnowledgeNode("TASK-CANCEL", "task", "Task", "Implement cancellation"))
    store.add_edge(KnowledgeEdge("TASK-CANCEL", "RULE-CANCEL", "depends_on"))
    original = store.get_node("RULE-CANCEL")
    assert original is not None
    changed = store.get_node("RULE-CANCEL")
    assert changed is not None
    changed.statement = "Cancel within 72h"
    store.upsert_node(changed)
    current = store.get_node("RULE-CANCEL")
    assert current is not None
    assert current.version == 2
    assert current.created_at == original.created_at
    assert current.semantic_hash != original.semantic_hash
    assert current.content_hash != original.content_hash
    assert len(store.list_changes()) == 1
    change_id = str(store.list_changes()[0]["id"])
    delta = DeltaContextCompiler(store).compile(change_id)
    assert delta.old_version == 1 and delta.new_version == 2
    assert "TASK-CANCEL" in delta.affected
    out = HandoffExporter(store).export(tmp_path / "export")
    changes = (out / "handoff" / "changes.jsonl").read_text(encoding="utf-8").splitlines()
    assert json.loads(changes[0])["change_id"] == change_id
    store.close()
    with sqlite3.connect(tmp_path / "state.db") as conn:
        assert conn.execute("SELECT COUNT(*) FROM node_history").fetchone()[0] == 1


def test_identical_upsert_does_not_create_semantic_change(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "R", "One"))
    store.upsert_node(KnowledgeNode("REQ-1", "requirement", "R", "One"))
    assert store.get_node("REQ-1").version == 1
    assert store.list_changes() == []
    store.close()
