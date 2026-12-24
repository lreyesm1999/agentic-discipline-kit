"""Portable handoff into Agentic Discipline's .agentic directory."""

from __future__ import annotations

import hashlib
import json
import shutil
from pathlib import Path

from .models import KnowledgeEdge, KnowledgeNode
from .store import KnowledgeStore


class AgenticDisciplineBridge:
    FILES = {
        "manifest.json": "manifest.json",
        "handoff/readiness.json": "readiness.json",
        "handoff/constraints.jsonl": "constraints.jsonl",
        "handoff/executable-constraints.jsonl": "executable-constraints.jsonl",
        "handoff/unresolved.jsonl": "unresolved.jsonl",
        "handoff/changes.jsonl": "changes.jsonl",
        "handoff/latest-context.json": "latest-context.json",
        "handoff/context-summary.json": "context-summary.json",
    }

    @classmethod
    def publish(cls, project_root: Path, export_dir: Path) -> Path | None:
        agentic = project_root / ".agentic"
        if not agentic.is_dir():
            return None
        target = agentic / "intelligence"
        target.mkdir(parents=True, exist_ok=True)
        for source_name, target_name in cls.FILES.items():
            source = export_dir / source_name
            destination = target / target_name
            if source.exists():
                shutil.copyfile(source, destination)
            elif destination.exists():
                destination.unlink()
        return target

    @staticmethod
    def ingest_requirement_gaps(project_root: Path, store: KnowledgeStore) -> list[str]:
        path = project_root / ".agentic" / "intelligence" / "requirement-gaps.jsonl"
        if not path.exists():
            return []
        created = []
        for line_number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if not line.strip():
                continue
            record = json.loads(line)
            task_id = record.get("task")
            question = record.get("question")
            if record.get("type") != "requirement_gap" or not isinstance(task_id, str) or not isinstance(question, str) or not question.strip():
                raise ValueError(f"Invalid requirement gap at line {line_number}")
            if store.get_node(task_id) is None:
                raise ValueError(f"Unknown task in requirement gap: {task_id}")
            digest = hashlib.sha256(f"{task_id}:{question}".encode()).hexdigest()[:12].upper()
            node_id = f"ASM-GAP-{digest}"
            if store.get_node(node_id):
                continue
            store.upsert_node(KnowledgeNode(
                node_id, "assumption", "Requirement gap", question.strip(),
                status="blocked", epistemic_type="assumption", confidence=0.0,
                payload={"origin": "agentic_discipline", "task": task_id, "line": line_number},
            ))
            store.add_edge(KnowledgeEdge(task_id, node_id, "depends_on"))
            created.append(node_id)
        return created
