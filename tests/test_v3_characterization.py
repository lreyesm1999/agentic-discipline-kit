"""Public-interface examples to replay against a future Rust implementation."""

import json
import subprocess
import sys
from pathlib import Path

import pytest

from agentic_discipline.acceptance import parse_feature_text
from agentic_discipline.control.api import call
from agentic_discipline.control.plane import Plane, adopt
from agentic_discipline.risk import assess_risk


@pytest.mark.parametrize(
    ("diff", "paths", "expected"),
    [
        ("+ typo fix", ["README.md"], "LOW"),
        ("+ route endpoint", ["src/api.py"], "STANDARD"),
        (
            "+ auth payment migration security delete crypto transaction",
            [f"src/{index}.py" for index in range(10)],
            "CRITICAL",
        ),
    ],
)
def test_legacy_risk_verdict(diff: str, paths: list[str], expected: str) -> None:
    assert assess_risk(diff, paths).level == expected


def test_legacy_acceptance_traceability() -> None:
    feature = """Feature: Orders
  # REQ: FR-001 SEC-001
  @AC-010
  Scenario: record the order
    Given an order
    When it is accepted
    Then it appears in history
"""
    result = parse_feature_text(feature, "orders")
    (scenario,) = result["scenarios"]
    assert result["feature_id"] == "orders"
    assert scenario["id"] == "AC-010"
    assert scenario["requirements"] == ["FR-001", "SEC-001"]
    assert [step["kind"] for step in scenario["steps"]] == ["given", "when", "then"]


def test_legacy_status_uses_the_versioned_envelope(tmp_path: Path) -> None:
    adopt(tmp_path)
    with Plane(tmp_path) as plane:
        expected = call(plane, "status", {}, local=True)

    result = subprocess.run(
        [
            sys.executable,
            "-m",
            "agentic_discipline.control.cli",
            "--root",
            str(tmp_path),
            "status",
            "--json",
        ],
        check=True,
        capture_output=True,
        text=True,
        timeout=30,
    )

    document = json.loads(result.stdout)
    assert document["api_version"] == expected["api_version"] == "2"
    assert document["operation"] == expected["operation"] == "status"
    assert document["data"]["task_counts"] == expected["data"]["task_counts"]
    assert document["data"]["audit"]["status"] == "PASS"
