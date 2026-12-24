import sqlite3

import pytest

from agentic_intelligence.models import KnowledgeEdge, KnowledgeNode
from agentic_intelligence.store import KnowledgeStore


def test_bulk_import_is_transactional(tmp_path):
    store = KnowledgeStore(tmp_path / "state.db")
    store.import_nodes(KnowledgeNode(f"N-{i}", "note", str(i), str(i)) for i in range(100))
    store.import_edges(KnowledgeEdge(f"N-{i}", f"N-{i+1}", "depends_on") for i in range(99))
    assert len(store.list_nodes()) == 100
    assert len(store.list_edges()) == 99
    with pytest.raises(sqlite3.IntegrityError):
        store.import_edges([KnowledgeEdge("N-1", "MISSING", "depends_on")])
    assert len(store.list_edges()) == 99
    store.close()
