#!/usr/bin/env python3
"""Tests for the pilot evidence report generator (issue #872)."""

from __future__ import annotations

import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("pilot_report", ROOT / "scripts/pilot_report.py")
pilot_report = importlib.util.module_from_spec(SPEC)
sys.modules.setdefault(SPEC.name, pilot_report)
SPEC.loader.exec_module(pilot_report)


def evidence(**overrides):
    """Build a minimal evidence tree; overrides replace file contents by name."""
    root = Path(tempfile.mkdtemp(prefix="pilot-evidence-"))
    env = root / "env"
    env.mkdir()
    files = {
        "cpu-model.txt": "model name\t: AMD EPYC-Milan Processor\n",
        "nproc.txt": "8\n",
        "uname.txt": "Linux pilot-x 6.8.0 #1 SMP x86_64\n",
        "started.txt": "Wed Dec  2 00:00:00 UTC 2026\n",
        "finished.txt": "Wed Dec  2 00:10:00 UTC 2026\n",
        "exit.txt": "exit_status=0\n",
        "checked-out.txt": "deadbeef\n",
        "cpupower.txt": "cpupower unavailable\n",
        "binary.sha256": "abc123  target/release/rillcache\n",
    }
    files.update(overrides)
    for name, text in files.items():
        (env / name).write_text(text, encoding="utf-8")
    return root


class ReportTests(unittest.TestCase):
    def test_renders_host_identity_and_matrix(self):
        root = evidence()
        matrix = root / "dotnet"
        matrix.mkdir()
        record = {
            "label": "rillcache",
            "value_bytes": 1024,
            "inflight": 16,
            "runs": [
                {
                    "run": 1,
                    "operations_per_second": 40000.0,
                    "p50_us": 4096,
                    "p95_us": 16384,
                    "p99_us": 32768,
                    "p999_us": 65536,
                    "errors": 0,
                    "hit_rate": 1.0,
                }
            ],
        }
        (matrix / "rillcache-v1024-p16.json").write_text(json.dumps(record), encoding="utf-8")
        text = pilot_report.render(root, "EUR 2.55")
        self.assertIn("AMD EPYC-Milan", text)
        self.assertIn("`deadbeef`", text)
        self.assertIn("| rillcache | 1024 | 16 | 1 | 40000 |", text)
        self.assertIn("EUR 2.55", text)
        self.assertIn("not bare metal", text)

    def test_smoke_and_incomplete_cohorts_are_labelled_non_evidence(self):
        root = evidence()
        matrix = root / "dotnet"
        matrix.mkdir()
        status = matrix / "status.json"
        for smoke, label in ((True, "Short smoke"), (False, "Incomplete benchmark")):
            with self.subTest(smoke=smoke):
                status.write_text(json.dumps({"smoke": smoke, "complete": False, "managed": True}))
                self.assertIn(f"{label} — not pilot qualification evidence", pilot_report.render(root, "EUR 0"))

    def test_gate_manifest_is_reported_with_its_verdict(self):
        root = evidence()
        gate = root / "gate"
        gate.mkdir()
        (gate / "manifest.json").write_text(
            json.dumps(
                {
                    "records": 120,
                    "gate_passed": True,
                    "allowed_cpus": [0, 1, 2, 3],
                    "valkey_version": "v=9.1.2",
                }
            ),
            encoding="utf-8",
        )
        (gate / "summary.md").write_text("| ping | 50000 | 40000 | pass |\n", encoding="utf-8")
        text = pilot_report.render(root, "EUR 0.23")
        self.assertIn("**PASS**", text)
        self.assertIn("120 records", text)
        self.assertIn("| ping | 50000 | 40000 | pass |", text)

    def test_missing_gate_and_matrix_are_stated_not_invented(self):
        root = evidence()
        text = pilot_report.render(root, "EUR 0")
        self.assertIn("gate cohort was not run", text)
        self.assertIn("| no matrix records |", text)
        self.assertIn("not recorded", text)

    def test_missing_environment_fields_degrade_to_unknown(self):
        root = Path(tempfile.mkdtemp(prefix="pilot-evidence-empty-"))
        (root / "env").mkdir()
        text = pilot_report.render(root, "EUR 0")
        self.assertIn("unknown", text)


if __name__ == "__main__":
    unittest.main()
