#!/usr/bin/env python3
"""Regression tests for the SLO evidence checker (readiness #870)."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

import check_slo_baseline as check


def report(load=0.4, cohorts=("default", "durability-everysec", "memory-bound")):
    data = {
        "schema": 1,
        "environment": {
            "cpu_model": "Test CPU",
            "kernel": "Linux test",
            "rustc": "rustc 1.100.0",
            "loadavg_1min": load,
        },
        "cohorts": {},
    }
    for name in cohorts:
        data["cohorts"][name] = {
            "rounds": [{"ops_per_second": 1000.0, "p50_ms": 1.0, "p99_ms": 10.0, "errors": 0}],
            "medians": {"ops_per_second": 1000.0, "p50_ms": 1.0, "p99_ms": 10.0, "errors": 0},
            "spread": {
                "ops_per_second": {"min": 1000.0, "median": 1000.0, "max": 1000.0, "ratio_max_min": 1.0},
                "p50_ms": {"min": 1.0, "median": 1.0, "max": 1.0, "ratio_max_min": 1.0},
                "p99_ms": {"min": 10.0, "median": 10.0, "max": 10.0, "ratio_max_min": 1.0},
            },
        }
    return data


DOC = """# SLOs

| Objective | Status |
| --- | --- |
| `throughput_ops_per_second_min` | unvalidated |
| `p50_ms_max` | unvalidated |
| `p99_ms_max` | unvalidated |
| `errors_max` | unvalidated |
| `restart_seconds_max` | unvalidated |
| `rss_bytes_max` | unvalidated |

[cohort](benchmark-reports/slo-baseline-2026-12-01.md)
"""


class BaselineCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)
        (self.root / "ci").mkdir()
        (self.root / "docs/benchmark-reports").mkdir(parents=True)
        (self.root / check.SLO).write_text(json.dumps({
            "schema": 1,
            "objectives": {key: 1 for key in check.OBJECTIVE_KEYS},
        }), encoding="utf-8")
        (self.root / check.DOC).write_text(DOC, encoding="utf-8")
        self.write_report(report())

    def write_report(self, data, name="slo-baseline-2026-12-01.json"):
        (self.root / check.REPORT_GLOB.replace("slo-baseline-*.json", name)).write_text(
            json.dumps(data), encoding="utf-8"
        )

    def test_valid_cohort_passes(self):
        self.assertEqual(0, check.main(["--root", str(self.root)]))

    def test_missing_objective_in_slo_file_fails(self):
        (self.root / check.SLO).write_text(json.dumps({"schema": 1, "objectives": {}}), encoding="utf-8")
        self.assertEqual(1, check.main(["--root", str(self.root)]))

    def test_missing_environment_field_fails(self):
        data = report()
        del data["environment"]["loadavg_1min"]
        self.write_report(data)
        self.assertEqual(1, check.main(["--root", str(self.root)]))

    def test_missing_cohort_fails(self):
        self.write_report(report(cohorts=("default", "memory-bound")))
        self.assertEqual(1, check.main(["--root", str(self.root)]))

    def test_missing_spread_fails(self):
        data = report()
        del data["cohorts"]["default"]["spread"]
        self.write_report(data)
        self.assertEqual(1, check.main(["--root", str(self.root)]))

    def test_missing_unvalidated_marker_fails(self):
        (self.root / check.DOC).write_text(
            DOC.replace("unvalidated", "measured"), encoding="utf-8"
        )
        self.assertEqual(1, check.main(["--root", str(self.root)]))

    def test_contended_cohort_requires_unvalidated_status(self):
        self.write_report(report(load=24.3))
        self.assertEqual(0, check.main(["--root", str(self.root)]))
        (self.root / check.DOC).write_text(DOC.replace("unvalidated", "validated"), encoding="utf-8")
        self.assertEqual(1, check.main(["--root", str(self.root)]))

    def test_unlinked_cohort_fails(self):
        self.write_report(report(), name="slo-baseline-2027-01-01.json")
        self.assertEqual(1, check.main(["--root", str(self.root)]))


if __name__ == "__main__":
    unittest.main()
