#!/usr/bin/env python3
"""Tests for the pre-declared pilot soak thresholds (issue #872)."""

from __future__ import annotations

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "check_soak_thresholds", ROOT / "scripts/check_soak_thresholds.py"
)
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

THRESHOLDS = json.loads((ROOT / "ci/pilot-soak-thresholds.json").read_text())


def report(**overrides):
    base = {
        "duration_seconds": 86400,
        "clients": 4,
        "samples": [
            {"at_seconds": 5, "rss_kib": 4096, "journal_bytes": 1024},
            {"at_seconds": 86400, "rss_kib": 8192, "journal_bytes": 2048},
        ],
        "rewrites": 24,
        "errors": [],
        "recovered_keys": 512,
        "operations": 1_000_000,
        "graceful_stop": True,
        "recovery_seconds": 0.1,
    }
    base.update(overrides)
    return base


class ThresholdTests(unittest.TestCase):
    def test_a_clean_run_passes_every_declared_bound(self):
        results = checker.grade(report(), THRESHOLDS["thresholds"])
        failed = [name for name, passed, _ in results if not passed]
        self.assertEqual(failed, [])

    def test_short_run_fails_the_declared_duration(self):
        results = dict(
            (name, passed) for name, passed, _ in checker.grade(
                report(duration_seconds=300), THRESHOLDS["thresholds"]
            )
        )
        self.assertFalse(results["duration"])

    def test_any_error_reply_fails(self):
        results = dict(
            (name, passed) for name, passed, _ in checker.grade(
                report(errors=["-ERR append-only write failed"]), THRESHOLDS["thresholds"]
            )
        )
        self.assertFalse(results["error_replies"])

    def test_rss_growth_and_peak_are_graded(self):
        growing = report()
        growing["samples"][1]["rss_kib"] = 4096 + 70000
        results = dict(
            (name, passed)
            for name, passed, _ in checker.grade(growing, THRESHOLDS["thresholds"])
        )
        self.assertFalse(results["rss_growth"])
        peaking = report()
        for sample in peaking["samples"]:
            sample["rss_kib"] = 300000
        results = dict(
            (name, passed)
            for name, passed, _ in checker.grade(peaking, THRESHOLDS["thresholds"])
        )
        self.assertFalse(results["rss_peak"])

    def test_lost_acknowledged_keys_and_non_graceful_stop_fail(self):
        results = dict(
            (name, passed)
            for name, passed, _ in checker.grade(
                report(recovered_keys=0, graceful_stop=False), THRESHOLDS["thresholds"]
            )
        )
        self.assertFalse(results["recovered_keys"])
        self.assertFalse(results["graceful_stop"])

    def test_cli_enforces_checked_in_thresholds(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "report.json"
            args = [str(path), "--thresholds", str(ROOT / "ci/pilot-soak-thresholds.json")]
            for record, exit_code in [(report(), 0), (report(graceful_stop=False), 1),
                                      (report(operations=0), 2)]:
                path.write_text(json.dumps(record))
                self.assertEqual(checker.main(args), exit_code)

    def test_missing_and_slow_restarts_never_pass(self):
        legacy = report()
        del legacy["recovery_seconds"]
        for record in [legacy, report(recovery_seconds=5.1)]:
            results = {name: passed for name, passed, _ in checker.grade(record, THRESHOLDS["thresholds"])}
            self.assertFalse(results["recovery_seconds"])

    def test_a_long_request_with_short_observed_run_fails(self):
        short = report()
        short["samples"][-1]["at_seconds"] = 15
        results = {name: passed for name, passed, _ in checker.grade(short, THRESHOLDS["thresholds"])}
        self.assertFalse(results["duration"])

    def test_incomplete_thresholds_are_rejected(self):
        with self.assertRaises(ValueError):
            checker.grade(report(), {"min_duration_seconds": 1})

    def test_a_report_without_samples_is_rejected(self):
        with self.assertRaises(ValueError):
            checker.grade(report(samples=[]), THRESHOLDS["thresholds"])


if __name__ == "__main__":
    unittest.main()
