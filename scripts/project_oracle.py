#!/usr/bin/env python3
"""Differential oracle for the Rust project setup (`crates/project`).

Reads one JSON request per line and answers each with one JSON line, computed by the Python
modules themselves. `crates/project/tests` sends the requests and compares the answers with
the Rust port.

Requests (`op`):
  version      {version}          -> {}  the version that every report shows from now on
  payload      {}                 -> {files: {name: sha256}}  what an installed kit carries
  run          {cwd, program, argv} -> {exit, stdout, crash}  a command, in its own folder;
               `crash` names the exception that ended it with a traceback, if any
  json         {text}             -> {text} | {error}  `json.loads`, then `json.dumps`
  regex        {pattern}          -> {error or null}  `re.compile`
  schema       {name, text}       -> {errors}  `validate_schema`
  quality      {text}             -> {errors}  `validate_quality_config`
  frontmatter  {text}             -> {fields, body} | {error}
  discipline   {text}             -> {fields} | {error}  `load_discipline`
  text         {text}             -> {repr, lines, title, word}  `str` and `shlex`
  fnmatch      {pattern, names}   -> {matches}

The kit is installed from a folder holding just the data files of `pyproject.toml`, as in an
installed wheel, and not from the whole checkout.
"""

from __future__ import annotations

import contextlib
import fnmatch
import hashlib
import io
import json
import os
import re
import shlex
import shutil
import sys
import tempfile
import tomllib
import warnings
from dataclasses import asdict
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import agentic_discipline
from agentic_discipline import cli, skills, validation
from agentic_discipline.common import AgenticError
from agentic_discipline.control import cli as control_cli

REPOSITORY = Path(__file__).resolve().parents[1]
VERSIONED = ("cli", "adapters", "control.cli")


def install_payload(target: Path) -> None:
    """Lay out the data files of the package as `pip` would."""

    configuration = tomllib.loads((REPOSITORY / "pyproject.toml").read_text(encoding="utf-8"))
    for folder, patterns in configuration["tool"]["setuptools"]["data-files"].items():
        destination = target / Path(folder).relative_to("share/agentic-discipline")
        destination.mkdir(parents=True, exist_ok=True)
        for pattern in patterns:
            for source in REPOSITORY.glob(pattern):
                shutil.copy(source, destination)


def set_version(version: str) -> dict[str, Any]:
    agentic_discipline.__version__ = version
    for name in VERSIONED:
        sys.modules[f"agentic_discipline.{name}"].__dict__["__version__"] = version
    return {}


def run(request: dict[str, Any]) -> dict[str, Any]:
    main = {"agentic-discipline": cli.main, "agentic": control_cli.main}[request["program"]]
    output = io.StringIO()
    code: Any = 0
    crash = None
    previous = os.getcwd(), sys.argv
    os.chdir(request["cwd"])
    sys.argv = [request["program"], *request["argv"]]
    try:
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(io.StringIO()):
            main()
    except SystemExit as finished:
        code = finished.code or 0
    except Exception as error:
        code, crash = 1, type(error).__name__
    finally:
        os.chdir(previous[0])
        sys.argv = previous[1]
    return {"exit": code, "stdout": output.getvalue(), "crash": crash}


def loads(text: str) -> dict[str, Any]:
    try:
        return {"text": json.dumps(json.loads(text), indent=2)}
    except ValueError as error:
        return {"error": str(error)}


def compiles(pattern: str) -> dict[str, Any]:
    try:
        re.compile(pattern)
    except (re.error, OverflowError) as error:
        return {"error": str(error)}
    return {"error": None}


def frontmatter(text: str) -> dict[str, Any]:
    try:
        fields, body = skills.parse_frontmatter(text, "label")
    except AgenticError as error:
        return {"error": str(error)}
    return {"fields": list(fields.items()), "body": body}


def discipline(text: str) -> dict[str, Any]:
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "slug" / "SKILL.md"
        path.parent.mkdir()
        path.write_bytes(text.encode("utf-8"))
        try:
            found = skills.load_discipline(path)
        except AgenticError as error:
            return {"error": str(error).replace(str(path), "label")}
    return {"fields": {**asdict(found), "summary": found.summary}}


def facts(text: str) -> dict[str, Any]:
    try:
        words = shlex.split(text)
        word: Any = words[0] if words else None
    except ValueError as error:
        word = {"error": str(error)}
    return {"repr": repr(text), "lines": text.splitlines(), "title": text.title(), "word": word}


def answer(request: dict[str, Any], payload: Path) -> dict[str, Any]:
    operation = request["op"]
    if operation == "version":
        return set_version(request["version"])
    if operation == "payload":
        files = (path for path in payload.rglob("*") if path.is_file())
        return {
            "files": {
                path.relative_to(payload).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
                for path in files
            }
        }
    if operation == "run":
        return run(request)
    if operation == "json":
        return loads(request["text"])
    if operation == "regex":
        return compiles(request["pattern"])
    if operation == "schema":
        data = json.loads(request["text"])
        return {"errors": validation.validate_schema(data, request["name"])}
    if operation == "quality":
        return {"errors": validation.validate_quality_config(json.loads(request["text"]))}
    if operation == "frontmatter":
        return frontmatter(request["text"])
    if operation == "discipline":
        return discipline(request["text"])
    if operation == "text":
        return facts(request["text"])
    if operation == "fnmatch":
        pattern = request["pattern"]
        return {"matches": [fnmatch.fnmatchcase(name, pattern) for name in request["names"]]}
    raise ValueError(f"unknown operation: {operation}")


def main() -> None:
    warnings.simplefilter("ignore")
    with tempfile.TemporaryDirectory() as folder:
        payload = Path(folder).resolve() / "share"
        install_payload(payload)
        os.environ["AGENTIC_DISCIPLINE_CONTRACT_ROOT"] = str(payload)
        # Away from the checkout, whose `schemas/` would otherwise be the first one found.
        os.chdir(folder)
        for line in sys.stdin:
            print(json.dumps(answer(json.loads(line), payload)), flush=True)
        os.chdir(REPOSITORY)


if __name__ == "__main__":
    main()
