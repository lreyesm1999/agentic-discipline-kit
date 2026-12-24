"""Packaged, validated context contracts by agent role."""

from __future__ import annotations

import json
from importlib import resources

from .models import ContextContract
from .validation import SchemaValidator


class ContractRegistry:
    @staticmethod
    def load(name: str) -> ContextContract:
        if "/" in name or "\\" in name or name.startswith("."):
            raise ValueError("Invalid contract name")
        resource = resources.files("agentic_intelligence").joinpath("contracts", f"{name}.json")
        if not resource.is_file():
            raise KeyError(name)
        data = json.loads(resource.read_text(encoding="utf-8"))
        SchemaValidator().validate("contract", data)
        return ContextContract(**data)

    @staticmethod
    def names() -> list[str]:
        directory = resources.files("agentic_intelligence").joinpath("contracts")
        return sorted(path.name.removesuffix(".json") for path in directory.iterdir() if path.name.endswith(".json"))
