"""One readiness decision shared by CLI checks and handoff export."""

from __future__ import annotations

from dataclasses import asdict, dataclass, field
from typing import Any, cast

from .compiler import ContextCompiler
from .contradictions import ContradictionDetector, operand_fingerprint
from .discovery_engine import DiscoverySession
from .executable_constraints import ConstraintCompiler
from .graph_validation import GraphValidator
from .models import ContextContract
from .research_gate import ResearchGate
from .semantic_review import SemanticReviewService
from .store import KnowledgeStore
from .tiers import KnowledgeFederator
from .validation import SchemaValidator


@dataclass(slots=True)
class ReadinessReport:
    ready: bool
    blockers: list[dict[str, Any]] = field(default_factory=list)
    warnings: list[dict[str, Any]] = field(default_factory=list)
    metrics: dict[str, int] = field(default_factory=dict)

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


class ReadinessEvaluator:
    def __init__(self, store: KnowledgeStore) -> None:
        self.store = store
        self.validator = SchemaValidator()

    def evaluate(self) -> ReadinessReport:
        nodes = self.store.list_nodes()
        edges = self.store.list_edges()
        federator = KnowledgeFederator(self.store, nodes)
        context_compiler = ContextCompiler(self.store, federator)
        ids = {node.id for node in nodes}
        nodes_by_id = {node.id: node for node in nodes}
        blockers: list[dict[str, Any]] = []
        warnings: list[dict[str, Any]] = []
        for required_type in ("project", "task", "requirement"):
            if not any(node.type == required_type for node in nodes):
                blockers.append({"code": "missing_core_type", "id": required_type})

        for node in nodes:
            for error in self.validator.errors("node", node.to_dict()):
                blockers.append({"code": "schema_error", "id": node.id, "detail": error})
            if node.epistemic_type == "assumption":
                blockers.append({"code": "blocking_assumption", "id": node.id})
            if node.status in {"ambiguous", "blocked"}:
                blockers.append({"code": node.status, "id": node.id})
            if node.status == "contradicted":
                blockers.append({"code": "contradicted_status", "id": node.id})
            if node.payload.get("origin") == "discovery_extraction" and node.status in {"discovered", "needs_revalidation"}:
                blockers.append({"code": "unreviewed_discovery_candidate", "id": node.id})
            for source_id in node.source_ids:
                if source_id not in ids:
                    blockers.append({"code": "invalid_provenance", "id": node.id, "source_id": source_id})
            if node.type in {"evidence", "research_finding", "feedback_signal"} and not node.source_ids:
                blockers.append({"code": "missing_provenance", "id": node.id})
            required_constraint_types = node.payload.get("required_constraint_types", [])
            required_context_types = node.payload.get("required_context_types", [])
            if required_constraint_types or required_context_types:
                reachable = [n for n, _, _ in self.store.traverse(node.id)]
                if node.type == "task":
                    reachable.extend(federator.for_task(node))
            for constraint_type in required_constraint_types:
                if not any(n.type == constraint_type for n in reachable):
                    blockers.append({"code": "missing_mandatory_constraint", "id": node.id, "type": constraint_type})
            for required_type in required_context_types:
                if not any(n.type == required_type for n in reachable):
                    blockers.append({"code": "missing_required_context_type", "id": node.id, "type": required_type})
            if node.freshness == "stale" or node.status in {"stale", "needs_revalidation"}:
                warnings.append({"code": "stale_knowledge", "id": node.id})

        for edge in edges:
            for error in self.validator.errors("edge", edge.to_dict()):
                blockers.append({"code": "schema_error", "id": f"{edge.source}->{edge.target}", "detail": error})
            if edge.source not in ids or edge.target not in ids:
                blockers.append({"code": "dangling_edge", "id": f"{edge.source}->{edge.target}"})
            if (edge.relation == "semantic_conflict_candidate" and edge.source in ids and edge.target in ids):
                current_hashes = {
                    node_id: operand_fingerprint(nodes_by_id[node_id]) for node_id in (edge.source, edge.target)
                }
                if edge.payload.get("operand_hashes") != current_hashes:
                    blockers.append({"code": "stale_semantic_conflict_candidate",
                                     "id": f"{edge.source}->{edge.target}"})
                elif edge.payload.get("review_status") == "pending":
                    blockers.append({"code": "unreviewed_semantic_conflict",
                                     "id": f"{edge.source}->{edge.target}"})
            if (edge.relation == "contradicts" and edge.payload.get("origin") == "semantic_conflict_review"
                    and edge.payload.get("review_status") == "approved"
                    and edge.source in ids and edge.target in ids):
                if edge.payload.get("operand_hashes") != {
                    node_id: operand_fingerprint(nodes_by_id[node_id]) for node_id in (edge.source, edge.target)
                }:
                    blockers.append({"code": "stale_semantic_conflict_review",
                                     "id": f"{edge.source}->{edge.target}"})

        for task in (node for node in nodes if node.type == "task" and
                     (node.payload.get("required_source_kinds") or node.payload.get("required_source_ids")
                      or node.payload.get("domain_source_requirements") is not None)):
            research_report = ResearchGate(self.store).evaluate(task.id)
            for kind in research_report.missing:
                blockers.append({"code": "research_gate_missing", "id": task.id, "kind": kind})
            for source_id in research_report.missing_source_ids:
                blockers.append({"code": "research_gate_source_missing", "id": task.id,
                                 "source_id": source_id})
            if research_report.invalid_policy:
                blockers.append({"code": "invalid_research_coverage_policy", "id": task.id})
            for kind in research_report.coverage_missing:
                blockers.append({"code": "research_coverage_missing", "id": task.id, "kind": kind})
        high_entropy_tasks = 0
        for task in (node for node in nodes if node.type == "task"):
            applicable = {linked.id: linked for linked, _, _ in self.store.traverse(task.id)}
            applicable.update({linked.id: linked for linked in federator.for_task(task)})
            for linked in applicable.values():
                if linked.type not in {"constraint", "invariant"}:
                    continue
                constraint = ConstraintCompiler.compile(linked)
                if constraint and constraint.severity == "mandatory" and not constraint.normative:
                    blockers.append({"code": "unapproved_mandatory_constraint", "id": task.id,
                                     "constraint_id": linked.id})
            required_constraints = task.payload.get("required_constraint_types", [])
            pack = context_compiler.compile(task.id, ContextContract(
                name="readiness", required_types=required_constraints,
            ))
            for exclusion in pack.excluded:
                excluded_id = str(exclusion.get("id", ""))
                if excluded_id.startswith("TYPE:"):
                    node_type = excluded_id.removeprefix("TYPE:")
                    code = ("missing_mandatory_constraint" if node_type in required_constraints
                            else "missing_required_context_type")
                    blocker = {"code": code, "id": task.id, "type": node_type}
                    if blocker not in blockers:
                        blockers.append(blocker)
            if pack.entropy in {"high", "critical"}:
                high_entropy_tasks += 1
                blockers.append({"code": "high_context_entropy", "id": task.id, "level": pack.entropy})
        for issue in GraphValidator(self.store).validate():
            if issue.code in {"prohibited_cycle", "dangling_supersession", "invalid_supersession",
                              "invalid_temporal_metadata", "invalid_status", "invalid_epistemic_type",
                              "invalid_version"}:
                blockers.append({"code": issue.code, "id": ",".join(issue.node_ids)})

        conflicts = ContradictionDetector(self.store).detect()
        valid_resolution_ids = {conflict.resolution_id for conflict in conflicts
                                if conflict.status == "resolved"}
        for decision in (node for node in nodes if node.type == "decision" and node.payload.get("conflict_id")):
            if decision.id not in valid_resolution_ids:
                warnings.append({"code": "stale_conflict_resolution", "id": decision.id})
        for decision in (node for node in nodes if node.type == "decision" and node.payload.get("semantic_merge")):
            if not SemanticReviewService.valid_merge(self.store, decision):
                blockers.append({"code": "stale_semantic_merge", "id": decision.id})
        for conflict in conflicts:
            if conflict.status == "unresolved":
                blockers.append({"code": "contradiction", "id": ",".join(conflict.node_ids), "topic": conflict.topic})
        discovery_coverage = 0
        session_path = self.store.path.parent / "discovery.json"
        if session_path.exists():
            session = DiscoverySession.load(session_path)
            coverage = session.coverage()
            discovery_coverage = cast(int, coverage["percent"])
            for topic in cast(list[str], coverage["missing"]):
                blockers.append({"code": "discovery_gap", "id": str(topic)})
            if not any(node.type == "source" for node in nodes):
                blockers.append({"code": "missing_research", "id": session.id})
        return ReadinessReport(
            ready=not blockers,
            blockers=blockers,
            warnings=warnings,
            metrics={"nodes": len(nodes), "edges": len(edges), "contradictions": len(conflicts),
                     "resolved_conflicts": sum(conflict.status == "resolved" for conflict in conflicts),
                     "discovery_coverage": discovery_coverage,
                     "research_sources": sum(node.type == "source" for node in nodes),
                     "high_entropy_tasks": high_entropy_tasks},
        )
