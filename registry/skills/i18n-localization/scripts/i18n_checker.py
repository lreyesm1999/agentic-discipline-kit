#!/usr/bin/env python3
"""Deterministic heuristic audit for locale catalogs and user-facing text."""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

DEFAULT_EXCLUDED_DIRS = {
    ".git",
    ".next",
    ".pytest_cache",
    "__pycache__",
    "build",
    "coverage",
    "dist",
    "node_modules",
    "spec",
    "test",
    "tests",
    "vendor",
    "venv",
}
LOCALE_PATTERNS = (
    "**/locales/**/*.json",
    "**/translations/**/*.json",
    "**/lang/**/*.json",
    "**/i18n/**/*.json",
    "**/messages/*.json",
)
CODE_TYPES = {".tsx": "jsx", ".jsx": "jsx", ".ts": "jsx", ".js": "jsx", ".vue": "vue", ".py": "python"}
I18N_SIGNAL = re.compile(r"\bt\s*\(|\$t\s*\(|\b_\s*\(|\bgettext\s*\(|\buseTranslations\b|\bFormattedMessage\b")
SEVERITY_ORDER = {"info": 0, "warning": 1, "error": 2}


def finding(severity: str, code: str, message: str, **details) -> dict:
    return {"severity": severity, "code": code, "message": message, **details}


def is_excluded(path: Path, root: Path, excluded: set[str]) -> bool:
    parts = path.relative_to(root).parts
    return any(part in excluded for part in parts[:-1]) or ".test." in path.name or ".spec." in path.name


def flatten_keys(value, prefix: str = "") -> set[str]:
    if not isinstance(value, dict):
        return {prefix} if prefix else set()
    keys: set[str] = set()
    for key, child in value.items():
        current = f"{prefix}.{key}" if prefix else str(key)
        if isinstance(child, dict):
            keys.update(flatten_keys(child, current))
        else:
            keys.add(current)
    return keys


def find_locale_files(root: Path, excluded: set[str]) -> list[Path]:
    files = {path for pattern in LOCALE_PATTERNS for path in root.glob(pattern) if path.is_file() and not is_excluded(path, root, excluded)}
    return sorted(files, key=lambda path: path.relative_to(root).as_posix())


def locale_and_namespace(path: Path) -> tuple[str, str]:
    parent = path.parent.name
    if parent in {"locales", "translations", "lang", "i18n", "messages"}:
        return path.stem, "default"
    return parent, path.stem


def check_locale_completeness(locale_files: list[Path], base_locale: str | None) -> dict:
    catalogs: dict[str, dict[str, set[str]]] = {}
    findings: list[dict] = []
    for path in locale_files:
        locale, namespace = locale_and_namespace(path)
        try:
            content = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeError, json.JSONDecodeError) as error:
            findings.append(finding("error", "invalid-catalog", str(error), file=str(path)))
            continue
        if not isinstance(content, dict):
            findings.append(finding("error", "invalid-catalog-root", "Catalog root must be an object.", file=str(path)))
            continue
        catalogs.setdefault(locale, {})[namespace] = flatten_keys(content)

    locales = sorted(catalogs)
    if not locales:
        return {"base_locale": None, "locales": [], "findings": findings + [finding("info", "no-catalogs", "No JSON locale catalogs were found.")]}
    base = base_locale or locales[0]
    if base not in catalogs:
        findings.append(finding("error", "unknown-base-locale", f"Base locale {base} was not found."))
        return {"base_locale": base, "locales": locales, "findings": findings}

    namespaces = sorted({namespace for by_namespace in catalogs.values() for namespace in by_namespace})
    for locale in locales:
        if locale == base:
            continue
        for namespace in namespaces:
            expected = catalogs[base].get(namespace, set())
            actual = catalogs[locale].get(namespace, set())
            missing = sorted(expected - actual)
            extra = sorted(actual - expected)
            if missing:
                findings.append(finding("error", "missing-keys", f"{locale}/{namespace} is missing {len(missing)} keys.", locale=locale, namespace=namespace, keys=missing))
            if extra:
                findings.append(finding("warning", "extra-keys", f"{locale}/{namespace} has {len(extra)} keys absent from {base}.", locale=locale, namespace=namespace, keys=extra))
    return {"base_locale": base, "locales": locales, "findings": findings}


def find_code_files(root: Path, excluded: set[str]) -> list[Path]:
    files = [path for path in root.rglob("*") if path.is_file() and path.suffix.lower() in CODE_TYPES and not is_excluded(path, root, excluded)]
    return sorted(files, key=lambda path: path.relative_to(root).as_posix())


def looks_human_text(value: str) -> bool:
    text = re.sub(r"\s+", " ", value).strip()
    return len(text) >= 2 and any(character.isalpha() for character in text) and not re.fullmatch(r"[A-Za-z0-9_.:/@-]+", text)


def hardcoded_candidates(path: Path) -> list[dict]:
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeError) as error:
        return [finding("error", "read-error", str(error), file=str(path))]
    kind = CODE_TYPES[path.suffix.lower()]
    patterns = {
        "jsx": (re.compile(r">([^<>{}\n]+)<"), re.compile(r"(?:title|placeholder|label|alt|aria-label)\s*=\s*[\"']([^\"']+)[\"']", re.IGNORECASE)),
        "vue": (re.compile(r">([^<>{}\n]+)<"), re.compile(r"(?:title|placeholder|label|alt|aria-label)\s*=\s*[\"']([^\"']+)[\"']", re.IGNORECASE)),
        "python": (re.compile(r"(?:print|flash|raise\s+\w+)\s*\(\s*[\"']([^\"']+)[\"']"),),
    }[kind]
    candidates: list[dict] = []
    for line_number, line in enumerate(lines, 1):
        if I18N_SIGNAL.search(line):
            continue
        for pattern in patterns:
            if any(looks_human_text(match.group(1)) for match in pattern.finditer(line)):
                candidates.append(finding("warning", "hardcoded-text-candidate", "Possible user-facing text outside the translation layer.", file=str(path), line=line_number))
                break
    return candidates


def build_report(root: Path, excluded: set[str], base_locale: str | None, max_files: int | None) -> dict:
    locale_files = find_locale_files(root, excluded)
    code_files = find_code_files(root, excluded)
    selected = code_files[:max_files] if max_files is not None else code_files
    catalogs = check_locale_completeness(locale_files, base_locale)
    code_findings = [item for path in selected for item in hardcoded_candidates(path)]
    all_findings = catalogs["findings"] + code_findings
    summary = {severity: sum(1 for item in all_findings if item["severity"] == severity) for severity in SEVERITY_ORDER}
    return {
        "tool": "i18n-checker",
        "analysis": "catalog-parser-and-code-heuristic",
        "target": str(root),
        "locale_files": len(locale_files),
        "discovered_code_files": len(code_files),
        "scanned_code_files": len(selected),
        "truncated": len(selected) < len(code_files),
        "catalogs": catalogs,
        "code_findings": code_findings,
        "summary": summary,
    }


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", nargs="?", default=".")
    parser.add_argument("--base-locale")
    parser.add_argument("--exclude", action="append", default=[], metavar="DIR")
    parser.add_argument("--max-files", type=int, default=None)
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--fail-on", choices=("error", "warning", "never"), default="error")
    args = parser.parse_args()
    if args.max_files is not None and args.max_files < 1:
        parser.error("--max-files must be positive")
    return args


def main() -> int:
    args = parse_args()
    root = Path(args.target).resolve()
    if not root.is_dir():
        print(f"Target is not a directory: {root}", file=sys.stderr)
        return 2
    report = build_report(root, DEFAULT_EXCLUDED_DIRS | set(args.exclude), args.base_locale, args.max_files)
    if args.json:
        print(json.dumps(report, indent=2, ensure_ascii=False))
    else:
        print(f"i18n checker ({report['analysis']}): {report['scanned_code_files']}/{report['discovered_code_files']} code files")
        for item in report["catalogs"]["findings"] + report["code_findings"]:
            location = f" {item.get('file', '')}:{item.get('line', '')}".rstrip(":")
            print(f"{item['severity'].upper()} {item['code']}{location}: {item['message']}")
        print(f"Summary: {report['summary']}")
    if args.fail_on == "never":
        return 0
    threshold = SEVERITY_ORDER[args.fail_on]
    return 1 if any(count and SEVERITY_ORDER[severity] >= threshold for severity, count in report["summary"].items()) else 0


if __name__ == "__main__":
    raise SystemExit(main())
