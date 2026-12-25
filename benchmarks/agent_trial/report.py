"""Summarise a trial: `python benchmarks/agent_trial/report.py <folder>`.

Every run counts, also the ones that failed or reached a limit. The interval resamples
tasks, not runs, because the runs of one task are not independent.
"""

from __future__ import annotations

import json
import random
import statistics
import sys
from pathlib import Path
from typing import Any

SAMPLES = 10_000


def value(row: dict[str, Any], measure: str) -> float | None:
    if measure == "tokens":
        known = [n for n in row["tokens"].values() if n is not None]
        return float(sum(known)) if len(known) == len(row["tokens"]) else None
    return None if row[measure] is None else float(row[measure])


def difference(rows: list[dict[str, Any]], arm: str, measure: str) -> dict[str, Any]:
    """The mean difference between an arm and the base, in pairs of task and repetition."""
    found = {(r["task"], r["repeat"], r["arm"]): value(r, measure) for r in rows}
    pairs: dict[str, list[float]] = {}
    for (task, repeat, name), result in found.items():
        base = found.get((task, repeat, "base"))
        if name == arm and result is not None and base is not None:
            pairs.setdefault(task, []).append(result - base)
    if not pairs:
        return {"pairs": 0, "mean": None, "ci95": None}
    rng, tasks = random.Random(1), list(pairs)
    means = sorted(
        statistics.mean(d for t in rng.choices(tasks, k=len(tasks)) for d in pairs[t])
        for _ in range(SAMPLES)
    )
    return {
        "pairs": sum(map(len, pairs.values())),
        "tasks": len(tasks),
        "mean": statistics.mean(d for t in tasks for d in pairs[t]),
        # With one task there is nothing to resample.
        "ci95": [means[SAMPLES // 40], means[-SAMPLES // 40 - 1]] if len(tasks) > 1 else None,
    }


def summary(rows: list[dict[str, Any]]) -> dict[str, Any]:
    measures = ("solved", "tokens", "seconds", "cost_usd", "turns")
    arms: dict[str, Any] = {}
    for arm in dict.fromkeys(["base", *(r["arm"] for r in rows)]):
        own = [r for r in rows if r["arm"] == arm]
        known = {m: [v for r in own if (v := value(r, m)) is not None] for m in measures}
        arms[arm] = {
            "runs": len(own),
            "solved": sum(bool(r["solved"]) for r in own),
            "not_done": sorted(r["status"] for r in own if r["status"] != "done"),
            "median": {m: statistics.median(known[m]) if known[m] else None for m in measures[1:]},
            "missing": {m: len(own) - len(known[m]) for m in measures[1:]},
        }
        if arm != "base":
            arms[arm]["against_base"] = {m: difference(rows, arm, m) for m in measures}
    return {"runs": len(rows), "arms": arms}


def main() -> int:
    folder = Path(sys.argv[1])
    lines = (folder / "runs.jsonl").read_text(encoding="utf-8").splitlines()
    print(json.dumps(summary([json.loads(line) for line in lines]), indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
