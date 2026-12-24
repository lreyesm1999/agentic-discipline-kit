from __future__ import annotations

import json
from pathlib import Path

from .delta import DeltaContextCompiler
from .disclosure import ContextDisclosure
from .executable_constraints import ConstraintCompiler
from .models import ContextPack
from .readiness import ReadinessEvaluator
from .store import KnowledgeStore
from .tiers import KnowledgeFederator
from .validation import SchemaValidator


class HandoffExporter:
    def __init__(self, store: KnowledgeStore):
        self.store = store

    def export(self, output_dir: str | Path, latest_context: ContextPack | None = None) -> Path:
        out = Path(output_dir)
        graph = out / "graph"
        handoff = out / "handoff"
        contexts = out / "contexts"
        graph.mkdir(parents=True, exist_ok=True)
        handoff.mkdir(parents=True, exist_ok=True)
        contexts.mkdir(parents=True, exist_ok=True)

        nodes = self.store.list_nodes()
        edges = self.store.list_edges()
        validator = SchemaValidator()
        report = ReadinessEvaluator(self.store).evaluate()
        if latest_context:
            validator.validate("context", latest_context.to_dict())
            task = self.store.get_node(latest_context.root_id)
            if task is None or task.type != "task":
                report.blockers.append({"code": "context_root_not_task", "id": latest_context.root_id})
            else:
                applicable = {node.id: node for node, _, _ in self.store.traverse(task.id)}
                applicable.update({node.id: node for node in KnowledgeFederator(self.store).for_task(task)})
                included_ids = {item.node.id for item in latest_context.items}
                for node in applicable.values():
                    if node.type not in {"constraint", "invariant"}:
                        continue
                    compiled = ConstraintCompiler.compile(node)
                    if compiled and compiled.severity == "mandatory" and compiled.normative and node.id not in included_ids:
                        report.blockers.append({
                            "code": "context_mandatory_constraint_missing",
                            "id": task.id, "constraint_id": node.id,
                        })
            for exclusion in latest_context.excluded:
                excluded_id = str(exclusion.get("id", ""))
                if excluded_id.startswith("TYPE:"):
                    report.blockers.append({
                        "code": "context_required_type_missing",
                        "id": latest_context.root_id,
                        "type": excluded_id.removeprefix("TYPE:"),
                        "reason": str(exclusion.get("reason", "")),
                    })
            report.ready = not report.blockers
        self._write_jsonl(graph / "nodes.jsonl", [n.to_dict() for n in nodes])
        self._write_jsonl(graph / "edges.jsonl", [e.to_dict() for e in edges])

        unresolved = report.blockers
        constraints = [n.to_dict() for n in nodes if n.type in {"constraint", "invariant"}]
        executable_constraints = [compiled.to_dict() for node in nodes if node.type in {"constraint", "invariant"}
                                  if (compiled := ConstraintCompiler.compile(node)) is not None]
        for constraint in executable_constraints:
            validator.validate("executable_constraint", constraint)

        manifest = {
            "format": "agentic-intelligence-handoff",
            "version": 1,
            "nodes": len(nodes),
            "edges": len(edges),
            "blocking_unknowns": sorted({str(n["id"]) for n in unresolved}),
            "ready_for_agentic_discipline": report.ready,
        }
        validator.validate("handoff", manifest)
        (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        (out / "snapshot.json").write_text(
            json.dumps({"domains": sorted({n.domain for n in nodes}), "node_types": sorted({n.type for n in nodes})}, indent=2),
            encoding="utf-8",
        )
        self._write_jsonl(handoff / "constraints.jsonl", constraints)
        self._write_jsonl(handoff / "executable-constraints.jsonl", executable_constraints)
        self._write_jsonl(handoff / "unresolved.jsonl", unresolved)
        self._write_jsonl(handoff / "changes.jsonl", [
            DeltaContextCompiler(self.store).compile(str(change["id"])).to_dict()
            for change in self.store.list_changes()
        ])
        (handoff / "readiness.json").write_text(json.dumps(report.to_dict(), indent=2), encoding="utf-8")

        agentic_handoff = {
            **manifest,
            "instructions": {
                "on_blocking_unknown": "return to discovery; do not invent behavior",
                "consume": ["executable-constraints.jsonl (normative=true only)",
                            "constraints.jsonl (raw reference; inspect approval before treating as normative)",
                            "unresolved.jsonl", "context-summary.json when present",
                            "latest-context.json only when details are needed"],
            },
        }
        (handoff / "agentic-handoff.json").write_text(json.dumps(agentic_handoff, indent=2), encoding="utf-8")

        if latest_context:
            (contexts / f"{latest_context.id}.json").write_text(
                json.dumps(latest_context.to_dict(), indent=2), encoding="utf-8"
            )
            (handoff / "latest-context.json").write_text(
                json.dumps(latest_context.to_dict(), indent=2), encoding="utf-8"
            )
            (handoff / "context-summary.json").write_text(
                json.dumps(ContextDisclosure(self.store).render(latest_context, "L2"), indent=2), encoding="utf-8"
            )
        else:
            for name in ("latest-context.json", "context-summary.json"):
                (handoff / name).unlink(missing_ok=True)
        return out

    @staticmethod
    def _write_jsonl(path: Path, rows: list[dict[str, object]]) -> None:
        path.write_text("".join(json.dumps(r, sort_keys=True) + "\n" for r in rows), encoding="utf-8")
