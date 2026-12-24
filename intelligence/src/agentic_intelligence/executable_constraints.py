"""Compile explicitly structured constraints without promoting proposals to rules."""

from __future__ import annotations

from dataclasses import asdict, dataclass
from typing import Any

from .models import KnowledgeNode


@dataclass(frozen=True, slots=True)
class ExecutableConstraint:
    id: str
    scope: str
    rule: str
    severity: str
    verification: str
    statement: str
    normative: bool
    status: str
    epistemic_type: str
    source_ids: tuple[str, ...]

    def to_dict(self) -> dict[str, Any]:
        record = asdict(self)
        record["source_ids"] = list(self.source_ids)
        return record


class ConstraintCompiler:
    SEVERITIES = {"mandatory", "recommended", "informational"}

    @classmethod
    def compile(cls, node: KnowledgeNode) -> ExecutableConstraint | None:
        if node.type not in {"constraint", "invariant"}:
            raise ValueError("Only constraint or invariant nodes can carry executable constraints")
        spec = node.payload.get("constraint")
        if spec is None:
            return None
        if not isinstance(spec, dict):
            raise ValueError("Constraint specification must be an object")
        for field in ("scope", "rule", "verification"):
            if not isinstance(spec.get(field), str) or not spec[field].strip():
                raise ValueError(f"Constraint {field} must be a nonempty string")
        if spec.get("severity") not in cls.SEVERITIES:
            raise ValueError("Constraint severity must be mandatory, recommended, or informational")
        normative = (spec["severity"] == "mandatory" and node.status == "approved"
                     and node.epistemic_type == "user_decision")
        return ExecutableConstraint(
            node.id, spec["scope"].strip(), spec["rule"].strip(), spec["severity"],
            spec["verification"].strip(), node.statement, normative, node.status,
            node.epistemic_type, tuple(node.source_ids),
        )
