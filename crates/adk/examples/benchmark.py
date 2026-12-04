"""Measure the local Observer CLI on the repository's synthetic fixture."""

import argparse
import json
import math
import platform
import statistics
import subprocess
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path


def benchmark(binary: Path, samples: int) -> dict:
    fixture = Path(__file__).with_name("events.jsonl").resolve()
    with tempfile.TemporaryDirectory(prefix="adk-observer-") as store:
        command = [str(binary), "--data-dir", store]

        def run(*args: str) -> str:
            return subprocess.run(
                [*command, *args], capture_output=True, check=True, encoding="utf-8", timeout=30
            ).stdout

        run("setup")
        first = json.loads(run("observe", "--input", str(fixture)))
        replay = json.loads(run("observe", "--input", str(fixture)))
        exported = [json.loads(line) for line in run("export").splitlines()]
        expected = [json.loads(line) for line in fixture.read_text("utf-8").splitlines()]
        if (
            first != {"inserted": len(expected), "duplicates": 0}
            or replay
            != {
                "inserted": 0,
                "duplicates": len(expected),
            }
            or exported != expected
        ):
            raise RuntimeError("the synthetic event replay changed")

        for _ in range(5):
            run("status")
        timings = []
        for _ in range(samples):
            start = time.perf_counter_ns()
            run("status")
            timings.append((time.perf_counter_ns() - start) / 1_000_000)
        timings.sort()

        version = subprocess.run(
            [str(binary), "--version"],
            capture_output=True,
            check=True,
            encoding="utf-8",
            timeout=30,
        ).stdout.strip()
        return {
            "timestamp": datetime.now(timezone.utc).isoformat(),
            "platform": platform.platform(),
            "architecture": platform.machine(),
            "version": version,
            "fixture": "two synthetic observations, local SQLite",
            "first_import": first,
            "replay": replay,
            "exported_events": len(exported),
            "status_warmups": 5,
            "status_samples": samples,
            "status_p50_ms": round(statistics.median(timings), 3),
            "status_p95_ms": round(timings[math.ceil(0.95 * samples) - 1], 3),
            "binary_bytes": binary.stat().st_size,
        }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--samples", type=int, default=40)
    arguments = parser.parse_args()
    if arguments.samples < 1:
        parser.error("--samples must be positive")
    print(json.dumps(benchmark(arguments.binary.resolve(), arguments.samples), indent=2))


if __name__ == "__main__":
    main()
