"""The differential oracle used by crates/assurance answers with v2's own verdicts."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from typing import Any

# The mutation runner copies only src/ and tests/ into mutants/, so look upwards for scripts/.
ORACLE = next(
    candidate
    for parent in Path(__file__).resolve().parents
    if (candidate := parent / "scripts" / "assurance_oracle.py").is_file()
)
INITIALIZE = {
    "jsonrpc": "2.0",
    "id": 1,
    "method": "initialize",
    "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {}},
}


def ask(requests: list[dict[str, Any]]) -> list[dict[str, Any]]:
    completed = subprocess.run(
        [sys.executable, str(ORACLE)],
        input=json.dumps(requests).encode("utf-8"),
        capture_output=True,
        check=True,
        timeout=120,
    )
    answers: list[dict[str, Any]] = json.loads(completed.stdout)
    return answers


def claim(authority: str, value: int) -> dict[str, Any]:
    return {
        "predicate": "retention_days",
        "value": value,
        "source_ref": "brief.md",
        "authority": authority,
        "confidence": 1,
        "observation": "DECLARED",
    }


def test_oracle_answers_every_operation_with_v2_verdicts() -> None:
    lines = [
        json.dumps(INITIALIZE) + "\n",
        '{"jsonrpc":"2.0","method":"notifications/initialized"}\n',
        '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"status","arguments":{"fail":true}}}\n',
        '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status","arguments":{"crash":1}}}\n',
        '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"status"}}\n',
        "nope\n",
    ]
    answers = ask(
        [
            {"op": "relative_path", "value": "./src/app.py"},
            {"op": "relative_path", "value": "../x"},
            {"op": "encode", "value": {"b": 1.0, "a": "é"}},
            {"op": "safe_data", "value": {"note": "password=x"}},
            {"op": "safe_data", "value": ["plain"]},
            {
                "op": "transition",
                "from": "READY",
                "to": "CANCELLED",
                "reason": "\x1c",
                "active_run": False,
            },
            {"op": "ready", "from": "READY", "blocker": None, "approved": True},
            {"op": "ready", "from": "PLANNED", "blocker": None, "approved": False},
            {
                "op": "claims",
                "subject_lifecycle": "ACTIVE",
                "claims": [claim("human", 30), claim("human", 45)],
                "readiness": True,
            },
            {"op": "tables"},
            {"op": "mcp_catalogue"},
            {"op": "mcp", "lines": lines},
            {"op": "unknown"},
        ]
    )
    assert answers[:9] == [
        {"path": "src/app.py"},
        {"error": "INVALID_PATH"},
        {"encoded": '{"a":"\\u00e9","b":1.0}'},
        {"error": "SECRET_REJECTED"},
        {"ok": True},
        {"error": "INVALID_TRANSITION"},
        {"state": "READY"},
        {"error": "NOT_READY"},
        {
            "steps": [{"disposition": "CANONICAL"}, {"disposition": "CONFLICTING"}],
            "final": ["CONFLICTING", "CONFLICTING"],
            "readiness": "BLOCKED",
        },
    ]
    assert answers[9]["authorities"]["human"] == 6
    assert answers[9]["transitions"]["CANCELLED"] == []
    catalogue = {tool["name"]: tool for tool in answers[10]["tools"]}
    assert catalogue["status"]["read_only"] and catalogue["task_create"]["local_only"]
    output = [json.loads(line) for line in answers[11]["output"]]
    assert output[0]["result"]["protocolVersion"] == "2025-06-18"
    assert json.loads(output[1]["result"]["content"][0]["text"]) == {
        "code": "TOOL_REFUSED",
        "message": "refused status",
    }
    assert json.loads(output[2]["result"]["content"][0]["text"])["code"] == "OPERATION_FAILED"
    assert output[3]["result"]["structuredContent"] == {"tool": "status", "arguments": {}}
    assert output[4]["error"]["code"] == -32700
    assert answers[12] == {"exception": "ValueError"}
