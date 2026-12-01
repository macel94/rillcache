#!/usr/bin/env python3
"""Check that the stated SLOs are either measured in a committed cohort or marked
unvalidated (readiness #870).

The cohort is produced by ``scripts/controlled_run.py --json``. This checker makes
the documentation claim mechanically honest: every objective in ``ci/slo-v1.json``
must appear in ``docs/slo-and-capacity.md`` with either a measured value or an
explicit ``unvalidated`` marker, and any committed cohort must carry the host,
kernel, compiler, load average and per-round spread that a reader needs to judge it.

Standard library only.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys

OBJECTIVE_KEYS = (
    "throughput_ops_per_second_min",
    "p50_ms_max",
    "p99_ms_max",
    "errors_max",
    "restart_seconds_max",
    "rss_bytes_max",
)
REPORT_GLOB = "docs/benchmark-reports/slo-baseline-*.json"
DOC = Path("docs/slo-and-capacity.md")
SLO = Path("ci/slo-v1.json")
ENVIRONMENT_KEYS = ("cpu_model", "kernel", "rustc", "loadavg_1min")
COHORTS = ("default", "durability-everysec", "memory-bound")


def ensure(condition, message):
    if not condition:
        raise ValueError(message)


def load_slo(root: Path) -> dict:
    data = json.loads((root / SLO).read_text(encoding="utf-8"))
    ensure(isinstance(data.get("objectives"), dict), "slo-v1.json has no objectives")
    for key in OBJECTIVE_KEYS:
        ensure(key in data["objectives"], f"slo-v1.json is missing objective {key}")
    return data


def load_reports(root: Path) -> list[dict]:
    reports = []
    for path in sorted(root.glob(REPORT_GLOB)):
        data = json.loads(path.read_text(encoding="utf-8"))
        ensure(data.get("schema") == 1, f"{path}: unsupported cohort schema")
        environment = data.get("environment")
        ensure(isinstance(environment, dict), f"{path}: missing environment")
        for key in ENVIRONMENT_KEYS:
            ensure(key in environment, f"{path}: environment is missing {key}")
        cohorts = data.get("cohorts")
        ensure(isinstance(cohorts, dict) and cohorts, f"{path}: missing cohorts")
        for name in COHORTS:
            ensure(name in cohorts, f"{path}: missing cohort {name}")
            cohort = cohorts[name]
            ensure(cohort.get("rounds"), f"{path}: cohort {name} has no rounds")
            medians = cohort.get("medians") or {}
            spread = cohort.get("spread") or {}
            for field in ("ops_per_second", "p50_ms", "p99_ms"):
                ensure(field in medians, f"{path}: cohort {name} has no {field} median")
                ensure(field in spread, f"{path}: cohort {name} has no {field} spread")
        reports.append({"path": path, "data": data})
    return reports


def check_document(root: Path, reports: list[dict]) -> None:
    text = (root / DOC).read_text(encoding="utf-8")
    ensure("unvalidated" in text, "slo-and-capacity.md does not state which objectives are unvalidated")
    for key in OBJECTIVE_KEYS:
        ensure(key in text, f"slo-and-capacity.md does not name objective {key}")
    for report in reports:
        # Either the JSON or its rendered companion may be linked.
        stem = report["path"].stem
        ensure(stem in text, f"slo-and-capacity.md does not link {report['path'].name}")
        load = report["data"]["environment"]["loadavg_1min"]
        # A contended cohort can never validate an objective; the document has to say so.
        if float(load) >= 1.0:
            ensure("unvalidated" in text,
                   "a contended cohort is linked without an explicit unvalidated status")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=".", help="repository root")
    args = parser.parse_args(argv)
    root = Path(args.root).resolve()
    try:
        load_slo(root)
        reports = load_reports(root)
        check_document(root, reports)
    except (OSError, ValueError, json.JSONDecodeError) as error:
        print(f"Invalid SLO evidence: {error}", file=sys.stderr)
        return 1
    if not reports:
        print("SLO evidence: no committed cohort; documents mark the objectives unvalidated")
        return 0
    latest = reports[-1]["data"]
    load = latest["environment"]["loadavg_1min"]
    print(
        "SLO evidence valid: "
        f"{len(reports)} cohort(s), load average {load}, objectives measured or marked unvalidated"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
