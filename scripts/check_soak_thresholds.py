#!/usr/bin/env python3
"""Grade a `scripts/soak.py` report against pre-declared pilot thresholds (issue #872).

The thresholds live in `ci/pilot-soak-thresholds.json` and are committed *before*
the soak runs, so a long run cannot be graded after the fact. This checker is
deliberately separate from the soak: the soak reports what happened, this grades
it against what was promised.

Exit codes: 0 pass, 1 threshold violation, 2 invalid input.
Standard library only.
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

REQUIRED_THRESHOLDS = (
    "min_duration_seconds",
    "max_error_count",
    "max_rss_growth_bytes",
    "max_rss_peak_bytes",
    "max_journal_bytes_per_operation",
    "max_recovery_seconds",
    "min_recovered_keys",
    "require_graceful_stop",
)


def load(path: Path) -> dict:
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)


def number(record: dict, key: str, *, integer: bool = False, positive: bool = False):
    value = record.get(key)
    if (type(value) not in ((int,) if integer else (int, float))
            or (type(value) is float and not math.isfinite(value))
            or value < 0 or (positive and value == 0)):
        raise ValueError(f"missing or invalid {key}")
    return value


def grade(report: dict, thresholds: dict) -> list[tuple[str, bool, str]]:
    """Return (name, passed, observed) per declared threshold."""
    missing = [name for name in REQUIRED_THRESHOLDS if name not in thresholds]
    if missing:
        raise ValueError(f"thresholds are incomplete: {', '.join(missing)}")
    for name in REQUIRED_THRESHOLDS:
        if name != "require_graceful_stop":
            number(thresholds, name)
    require_graceful = thresholds["require_graceful_stop"]
    if type(require_graceful) is not bool:
        raise ValueError("require_graceful_stop must be a boolean")
    rows = report.get("samples")
    if not isinstance(rows, list) or not rows or not all(isinstance(row, dict) for row in rows):
        raise ValueError("soak report carries no valid samples")
    times = [number(row, "at_seconds") for row in rows]
    if times != sorted(times):
        raise ValueError("soak timestamps are out of order")
    rss = [number(row, "rss_kib", integer=True, positive=True) * 1024 for row in rows]
    growth = max(0, rss[-1] - rss[0])
    peak = max(rss)
    journal_peak = max(number(row, "journal_bytes", integer=True) for row in rows)
    operations = number(report, "operations", integer=True, positive=True)
    per_operation = journal_peak / operations
    errors = report.get("errors")
    if not isinstance(errors, list) or not all(isinstance(error, str) for error in errors):
        raise ValueError("soak report requires an error list")
    recovered = number(report, "recovered_keys", integer=True)
    requested = number(report, "duration_seconds", positive=True)
    duration = min(requested, times[-1])
    graceful = report.get("graceful_stop")
    if type(graceful) is not bool:
        raise ValueError("graceful_stop must be a boolean")
    recovery = (number(report, "recovery_seconds", positive=True)
                if "recovery_seconds" in report else None)
    results = [
        (
            "duration",
            duration >= thresholds["min_duration_seconds"],
            f"{duration}s (minimum {thresholds['min_duration_seconds']}s)",
        ),
        (
            "error_replies",
            len(errors) <= thresholds["max_error_count"],
            f"{len(errors)} error(s) (maximum {thresholds['max_error_count']})",
        ),
        (
            "rss_growth",
            growth <= thresholds["max_rss_growth_bytes"],
            f"{growth} bytes (maximum {thresholds['max_rss_growth_bytes']})",
        ),
        (
            "rss_peak",
            peak <= thresholds["max_rss_peak_bytes"],
            f"{peak} bytes (maximum {thresholds['max_rss_peak_bytes']})",
        ),
        (
            "journal_bytes_per_operation",
            per_operation <= thresholds["max_journal_bytes_per_operation"],
            f"{per_operation:.1f} bytes/op (maximum {thresholds['max_journal_bytes_per_operation']})",
        ),
        (
            "recovered_keys",
            recovered >= thresholds["min_recovered_keys"],
            f"{recovered} key(s) (minimum {thresholds['min_recovered_keys']})",
        ),
        (
            "graceful_stop",
            not require_graceful or graceful,
            f"graceful_stop={graceful!r}",
        ),
        (
            "recovery_seconds",
            recovery is not None and recovery <= thresholds["max_recovery_seconds"],
            "not measured by this run" if recovery is None else
            f"{recovery:.6f}s (maximum {thresholds['max_recovery_seconds']}s)",
        ),
    ]
    return results


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path, help="soak.py --json output")
    parser.add_argument(
        "--thresholds",
        type=Path,
        default=Path("ci/pilot-soak-thresholds.json"),
        help="pre-declared thresholds (default: ci/pilot-soak-thresholds.json)",
    )
    args = parser.parse_args(argv)
    try:
        report = load(args.report)
        declaration = load(args.thresholds)
        if not isinstance(report, dict) or not isinstance(declaration, dict):
            raise ValueError("the report and threshold declaration must be JSON objects")
        thresholds = declaration.get("thresholds")
        if declaration.get("schema") != 1 or not isinstance(thresholds, dict):
            raise ValueError("expected a schema 1 declaration with a thresholds object")
        results = grade(report, thresholds)
    except (OSError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    failed = 0
    for name, passed, observed in results:
        status = "PASS" if passed else "FAIL"
        if not passed:
            failed += 1
        print(f"{status}  {name}: {observed}")
    if failed:
        print(f"{failed} threshold(s) violated", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
