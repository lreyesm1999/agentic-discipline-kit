#!/usr/bin/env python3
"""Differential oracle for the Rust gates (`crates/gates`).

Reads one JSON request per line and answers each with one JSON line, computed by the Python
runtime itself. `crates/gates/tests/differential.rs` generates the requests. Nothing here
decides a verdict; it only calls Python.

Requests (`op`):
  cli             {cwd, argv}             -> {code, stdout, stderr, crash}
  schema          {data, name}            -> {errors}
  quality_config  {cwd, path}             -> {config} | {error, agentic}
  audit           {diff, defined}         -> {findings, retired, plain}
  search          {pattern, flags, text}  -> {error} | {search, match, full, all}
  loads           {text}                  -> {shown} | {syntax} | {value}
  text            {text}                  -> one answer per string method that was ported
  unicode         {}                      -> the ranges of the character classes
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import re
import shlex
import sys
import traceback
import warnings
from collections.abc import Callable
from dataclasses import asdict
from pathlib import Path
from typing import Any

from agentic_discipline import cli
from agentic_discipline.common import AgenticError
from agentic_discipline.evolution import register_lifecycle
from agentic_discipline.integrity import audit_changes, audit_diff
from agentic_discipline.validation import load_quality_config, validate_schema

HOME = Path.cwd()


@contextlib.contextmanager
def inside(folder: str) -> Any:
    os.chdir(folder)
    try:
        yield
    finally:
        os.chdir(HOME)


def run_cli(request: dict[str, Any]) -> dict[str, Any]:
    stdout, stderr = io.StringIO(), io.StringIO()
    crash = None
    sys.argv = ["agentic-discipline", *request["argv"]]
    with inside(request["cwd"]):
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            try:
                cli.main()
                code: Any = 0
            except SystemExit as exc:
                code = exc.code
            except Exception as exc:  # what a user would see as a traceback
                code = 1
                crash = traceback.format_exception_only(exc)[-1]
    return {
        "code": code,
        "stdout": stdout.getvalue(),
        "stderr": stderr.getvalue(),
        "crash": crash,
    }


def quality_config(request: dict[str, Any]) -> dict[str, Any]:
    with inside(request["cwd"]):
        try:
            return {"config": load_quality_config(Path(request["path"]))}
        except (AgenticError, OSError, ValueError) as exc:
            return {"error": str(exc), "agentic": isinstance(exc, AgenticError)}


def lifecycle(request: dict[str, Any]) -> dict[str, Any]:
    with inside(request["cwd"]):
        try:
            register_lifecycle(Path("."), request["item"])
        except (AgenticError, OSError, ValueError) as exc:
            return {"code": 2, "stderr": str(exc)}
        return {"code": 0}


def audit(request: dict[str, Any]) -> dict[str, Any]:
    result = audit_changes(request["diff"], lambda name: name in request["defined"])
    return {**asdict(result), "plain": [asdict(item) for item in audit_diff(request["diff"])]}


def search(request: dict[str, Any]) -> dict[str, Any]:
    text = request["text"]
    try:
        pattern = re.compile(request["pattern"], request["flags"])
    except (re.error, ValueError, OverflowError) as exc:
        return {"error": str(exc)}

    def spans(match: re.Match[str] | None) -> list[list[int] | None] | None:
        if match is None:
            return None
        found = [match.span(index) for index in range(pattern.groups + 1)]
        return [None if span == (-1, -1) else list(span) for span in found]

    return {
        "search": spans(pattern.search(text)),
        "match": spans(pattern.match(text)),
        "full": spans(pattern.fullmatch(text)),
        "all": [spans(match) for match in pattern.finditer(text)],
    }


def loads(request: dict[str, Any]) -> dict[str, Any]:
    try:
        value = json.loads(request["text"])
    except json.JSONDecodeError as exc:
        return {"syntax": [exc.msg, exc.lineno, exc.colno]}
    except ValueError as exc:
        return {"value": str(exc)}
    return {"shown": [json.dumps(value, indent=2), json.dumps(value, sort_keys=True), repr(value)]}


def attempt(function: Callable[[], Any]) -> Any:
    try:
        return function()
    except ValueError as exc:
        return f"ValueError: {exc}"


def text(request: dict[str, Any]) -> dict[str, Any]:
    value = request["text"]
    data = value.encode("latin-1", "replace")
    return {
        "lines": value.splitlines(),
        "strip": value.strip(),
        "split": value.split(),
        "repr": repr(value),
        "path": str(Path(value)),
        "float": attempt(lambda: repr(float(value))),
        "int": attempt(lambda: str(int(value))),
        "posix": attempt(lambda: shlex.split(value)),
        "other": attempt(lambda: shlex.split(value, posix=False)),
        "join": shlex.join(value.split("a")),
        "decode": attempt(lambda: data.decode("utf-8")),
        "replace": data.decode("utf-8", "replace"),
        "identifier": value.isidentifier(),
    }


def unicode(_request: dict[str, Any]) -> dict[str, Any]:
    everything = [chr(code) for code in range(0x110000) if not 0xD800 <= code < 0xE000]

    def ranges(allowed: Callable[[str], Any]) -> list[list[int]]:
        found: list[list[int]] = []
        for character in everything:
            if not allowed(character):
                continue
            code = ord(character)
            if found and found[-1][1] == code - 1:
                found[-1][1] = code
            else:
                found.append([code, code])
        return found

    return {
        "word": ranges(re.compile(r"\w").match),
        "digit": ranges(re.compile(r"\d").match),
        "space": ranges(re.compile(r"\s").match),
        "printable": ranges(str.isprintable),
        "start": ranges(str.isidentifier),
        "rest": ranges(lambda character: ("a" + character).isidentifier()),
        "values": [int(c) for c in everything if c.isdecimal()],
        "folded": {
            str(ord(letter)): ranges(re.compile(re.escape(letter), re.IGNORECASE).match)
            for letter in folding_letters()
        },
    }


def folding_letters() -> str:
    """Every character that some other one is taken for when case is ignored."""

    changed = [chr(code) for code in range(0x3000) if chr(code).lower() != chr(code)]
    return "".join(changed[::7]) + "iIsSkK\u0130\u0131\u017f\u212a\u00b5\u03c2\u1e9e\ufb05"


OPERATIONS: dict[str, Callable[[dict[str, Any]], dict[str, Any]]] = {
    "cli": run_cli,
    "schema": lambda request: {"errors": validate_schema(request["data"], request["name"])},
    "quality_config": quality_config,
    "lifecycle": lifecycle,
    "audit": audit,
    "search": search,
    "loads": loads,
    "text": text,
    "unicode": unicode,
}


def main() -> None:
    warnings.simplefilter("ignore")
    # What a command under test reads must not be the requests.
    requests = os.fdopen(os.dup(0), encoding="utf-8")
    answers = os.fdopen(os.dup(1), "w", encoding="utf-8")
    nothing = os.open(os.devnull, os.O_RDWR)
    os.dup2(nothing, 0)
    for line in requests:
        request = json.loads(line)
        answers.write(json.dumps(OPERATIONS[request["op"]](request)) + "\n")
        answers.flush()


if __name__ == "__main__":
    main()
