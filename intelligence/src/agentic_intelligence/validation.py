"""JSON Schema gates for persisted and exported knowledge."""

from __future__ import annotations

import json
from functools import lru_cache
from importlib import resources
from typing import Any

from jsonschema import Draft202012Validator

SCHEMAS = {
    "node": "knowledge-node.schema.json",
    "edge": "knowledge-edge.schema.json",
    "contract": "context-contract.schema.json",
    "context": "context-pack.schema.json",
    "handoff": "agentic-handoff.schema.json",
    "executable_constraint": "executable-constraint.schema.json",
}


@lru_cache(maxsize=1)
def _load_schemas() -> dict[str, dict[str, Any]]:
    directory = resources.files("agentic_intelligence").joinpath("schemas")
    schemas: dict[str, dict[str, Any]] = {}
    for name, filename in SCHEMAS.items():
        schema = json.loads(directory.joinpath(filename).read_text(encoding="utf-8"))
        Draft202012Validator.check_schema(schema)
        schemas[name] = schema
    return schemas


class SchemaRegistry:
    def __init__(self) -> None:
        self.schemas = _load_schemas()

    def get(self, name: str) -> dict[str, Any]:
        return self.schemas[name]


class SchemaValidator:
    def __init__(self, registry: SchemaRegistry | None = None) -> None:
        self.registry = registry or SchemaRegistry()

    def errors(self, name: str, value: dict[str, Any]) -> list[str]:
        validator = Draft202012Validator(self.registry.get(name))
        return [
            f"{'.'.join(map(str, error.path)) or '$'}: {error.message}"
            for error in sorted(validator.iter_errors(value), key=lambda e: tuple(map(str, e.path)))
        ]

    def validate(self, name: str, value: dict[str, Any]) -> None:
        errors = self.errors(name, value)
        if errors:
            raise ValueError(f"Invalid {name}: {'; '.join(errors)}")
