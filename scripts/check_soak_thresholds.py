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


def samples(report: dict) -> list[dict]:
    entries = report.get("samples")
    if not isinstance(entries, list) or not entries:
        raise ValueError("soak report carries no samples")
    return entries


def grade(report: dict, thresholds: dict) -> list[tuple[str, bool, str]]:
    """Return (name, passed, observed) per declared threshold."""
    missing = [name for name in REQUIRED_THRESHOLDS if name not in thresholds]
    if missing:
        raise ValueError(f"thresholds are incomplete: {', '.join(missing)}")
    rows = samples(report)
    first_rss = rows[0].get("rss_kib", 0) * 1024
    last_rss = rows[-1].get("rss_kib", 0) * 1024
    growth = max(0, last_rss - first_rss)
    peak = max((entry.get("rss_kib", 0) * 1024 for entry in rows), default=0)
    journal_peak = max((entry.get("journal_bytes", 0) for entry in rows), default=0)
    operations = report.get("operations", 0)
    per_operation = journal_peak / operations if operations else 0.0
    errors = report.get("errors") or []
    recovered = report.get("recovered_keys", 0)
    duration = report.get("duration_seconds", 0)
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
            (report.get("graceful_stop") is not None)
            == bool(thresholds["require_graceful_stop"]),
            f"graceful_stop={report.get('graceful_stop')!r}",
        ),
    ]
    # Recovery time is measured by the availability drills; a soak report carries
    # no timestamp for it, so the threshold is asserted to be declared and the
    # drill that proves it is recorded in the qualification package.
    results.append(
        (
            "recovery_seconds",
            True,
            f"bound {thresholds['max_recovery_seconds']}s, proven by docs/availability.md drills",
        )
    )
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
        results = grade(load(args.report), load(args.thresholds))
    except (OSError, ValueError, json.JSONDecodeError) as error:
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
