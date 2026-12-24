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


def test_oracle_runs_store_scripts_with_a_deterministic_clock_and_ids(tmp_path: Path) -> None:
    put: dict[str, Any] = {
        "do": "put",
        "kind": "task",
        "data": {},
        "expected": None,
        "actor": "agent",
    }
    script = [
        {"do": "tx", "fail": False, "steps": [{"do": "bump"}, put]},
        {"do": "tx", "fail": True, "steps": [put]},
        {"do": "tx", "fail": False, "steps": [{"do": "tx", "fail": False, "steps": []}]},
        put,
        {"do": "timeline", "id": None, "limit": 0},
        {"do": "get", "id": "nope", "kind": None},
    ]
    clock = {"start": 10.5, "step": 0.25}
    path = tmp_path / "state.db"
    first, read, missing = ask(
        [
            {"op": "store", "path": str(path), "clock": clock, "script": script},
            {"op": "store_read", "path": str(path)},
            {"op": "store_read", "path": str(tmp_path / "missing.db")},
        ]
    )
    task = {"id": "TASK-" + "0" * 32, "version": 1}
    assert first["results"] == [
        {"ok": [{"ok": 1}, {"ok": task}]},
        {"error": "ROLLED_BACK", "steps": [{"ok": {"id": "TASK-" + "0" * 31 + "1", "version": 1}}]},
        {"ok": [{"error": "NESTED_TRANSACTION", "steps": []}]},
        {"error": "TRANSACTION_REQUIRED"},
        {"error": "INVALID_LIMIT"},
        {"error": "NOT_FOUND"},
    ]
    snapshot = first["snapshot"]
    assert snapshot["records"] == [task]
    assert [event["timestamp"] for event in snapshot["tables"]["events"]] == [10.5]
    assert snapshot["audit"]["ok"]["status"] == "PASS"
    assert snapshot["by_actor"][1] == snapshot["timeline"]
    assert read == {"snapshot": snapshot}
    assert missing == {"error": "NOT_ADOPTED"}
    # A second run on the same file restarts the injected clock and ids.
    (again,) = ask([{"op": "store", "path": str(path), "clock": clock, "script": [script[0]]}])
    assert again["results"] == [{"ok": [{"ok": 2}, {"error": "VERSION_CONFLICT"}]}]


def test_oracle_runs_plane_scripts_and_leaves_the_project_untouched(tmp_path: Path) -> None:
    root = tmp_path / "project"
    script = [
        {"do": "write", "path": "app.py", "text": "value = 2\n"},
        {"do": "join", "name": "Ada", "capabilities": ["code"]},
        {"do": "claim", "task": "none", "session": {"$ref": [1, "session"]}, "seconds": 0},
        {"do": "context", "task": {"$ref": [2, "id"]}, "budget": 10},
        {"do": "advance", "seconds": 2},
        {"do": "query", "text": "", "graph": "code", "historical": False, "limit": 0}
        | {"at_version": None},
    ]
    request = {"op": "plane", "root": str(root), "files": {"app.py": "value = 1\n"}}
    (answer,) = ask([{**request, "clock": 10.5, "script": script}])
    assert answer["results"][0] == {"ok": None}
    assert answer["results"][1]["ok"]["session"] == "session-1"
    assert [result.get("error") for result in answer["results"][2:]] == [
        "INVALID_LEASE",
        "NOT_FOUND",
        None,
        "INVALID_QUERY",
    ]
    assert answer["results"][3]["message"] == "Record not found: missing"
    assert answer["audit"]["status"] == "PASS"
    assert answer["tables"]["records"]
    # The script ran on v2's copy; the project left behind is the one that was adopted.
    assert (root / "app.py").read_text(encoding="utf-8") == "value = 1\n"
    assert (root / ".agentic" / "control" / "state.db").is_file()
    assert not (tmp_path / "project.pristine").exists()
