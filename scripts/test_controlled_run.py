#!/usr/bin/env python3
"""Offline controls for the controlled-host SLO cohort (#870)."""

from __future__ import annotations

import statistics
import unittest
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

import controlled_run  # noqa: E402


class SpreadTests(unittest.TestCase):
    def test_spread_reports_min_median_max_and_ratio(self):
        rounds = [
            {"ops_per_second": 500.0},
            {"ops_per_second": 530.7},
            {"ops_per_second": 1268.8},
        ]
        result = controlled_run.spread(rounds, "ops_per_second")
        self.assertEqual(result["min"], 500.0)
        self.assertEqual(result["max"], 1268.8)
        self.assertEqual(result["median"], 530.7)
        self.assertEqual(result["ratio_max_min"], 2.538)

    def test_spread_of_identical_rounds_is_one(self):
        rounds = [{"ops_per_second": 1000.0}] * 3
        self.assertEqual(controlled_run.spread(rounds, "ops_per_second")["ratio_max_min"], 1.0)

    def test_zero_round_is_not_a_ratio(self):
        result = controlled_run.spread([{"ops_per_second": 0.0}, {"ops_per_second": 0.0}], "ops_per_second")
        self.assertIsNone(result["ratio_max_min"])


class ObjectiveShapeTests(unittest.TestCase):
    def test_code_suite_objective_keys_match_the_documentation_checker(self):
        import check_slo_baseline

        self.assertEqual(
            set(check_slo_baseline.OBJECTIVE_KEYS),
            {
                "throughput_ops_per_second_min",
                "p50_ms_max",
                "p99_ms_max",
                "errors_max",
                "restart_seconds_max",
                "rss_bytes_max",
            },
        )


if __name__ == "__main__":
    unittest.main()
