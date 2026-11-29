#!/usr/bin/env python3
"""Offline controls for scripts/security_review_probe.py."""

from __future__ import annotations

import io
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import security_review_probe as probe  # noqa: E402


class ProbeTests(unittest.TestCase):
    def test_dry_run_lists_runnable_and_skipped_cases(self):
        buffer = io.StringIO()
        with redirect_stdout(buffer):
            self.assertEqual(0, probe.main(["--dry-run"]))
        plan = buffer.getvalue()
        for case, _ in probe.CASES:
            self.assertIn(case, plan)
        for case in probe.SKIPPED:
            self.assertIn(f"{case}: SKIP", plan)

    def test_every_charter_case_is_runnable_or_skipped_with_a_reason(self):
        self.assertEqual(set(probe.RUNNABLE), {case for case, _ in probe.CASES})
        self.assertEqual(
            set(probe.RUNNABLE) | set(probe.SKIPPED),
            {f"P-{index:02d}" for index in range(1, 15)},
        )
        self.assertTrue(all(reason for reason in probe.SKIPPED.values()))

    def test_missing_binary_fails_closed(self):
        buffer = io.StringIO()
        with redirect_stderr(buffer):
            self.assertEqual(2, probe.main(["--binary", "/nonexistent/rillcache"]))
        self.assertIn("missing server binary", buffer.getvalue())

    def test_summary_is_a_table_keyed_by_case(self):
        table = probe.summarize(
            [
                {"case": "P-01", "status": "pass", "detail": "observed as expected"},
                {"case": "P-06", "status": "skip", "detail": "needs TLS material"},
            ]
        )
        lines = table.strip().splitlines()
        self.assertEqual(4, len(lines))
        self.assertIn("| P-01 | pass |", lines[2])
        self.assertIn("| P-06 | skip |", lines[3])


if __name__ == "__main__":
    unittest.main()
