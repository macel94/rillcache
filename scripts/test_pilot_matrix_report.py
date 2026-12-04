#!/usr/bin/env python3
"""Offline validation tests for the issue #872 TLS matrix report."""

from __future__ import annotations

import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("pilot_matrix_report", ROOT / "scripts/pilot_matrix_report.py")
reporter = importlib.util.module_from_spec(SPEC)
sys.modules.setdefault(SPEC.name, reporter)
SPEC.loader.exec_module(reporter)


def matrix():
    records = []
    for label in reporter.LABELS:
        for size in reporter.SIZES:
            for inflight in reporter.INFLIGHT:
                records.append({
                    "label": label,
                    "value_bytes": size,
                    "inflight": inflight,
                    "connections": 32,
                    "keys": 10_000,
                    "read_ratio": 0.8,
                    "ttl_seconds": 300,
                    "warmup_seconds": 300,
                    "run_seconds": 900,
                    "tls": True,
                    "smoke": False,
                    "clean": True,
                    "warmup_errors": 0,
                    "runs": [
                        {
                            "run": number,
                            "seconds": 900.01,
                            "operations": 100,
                            "operations_per_second": 20_000.0 + number,
                            "p50_us": 1024,
                            "p95_us": 2048,
                            "p99_us": 4096,
                            "p999_us": 8192,
                            "errors": 0,
                            "hit_rate": 1.0,
                            "server_rss_bytes": 10_000_000 + number,
                            "server_cgroup_bytes": 20_000_000 + number,
                        }
                        for number in (1, 2, 3)
                    ],
                })
    return {
        "issue": 872,
        "managed": True,
        "smoke": False,
        "declared": json.loads(json.dumps(reporter.EXPECTED_DECLARED)),
        "pins": {
            "sdk": {"version": "10.0.404"},
            "packages": {
                "StackExchange.Redis": "3.4.35",
                "Microsoft.Extensions.Caching.StackExchangeRedis": "10.0.15",
            },
        },
        "client_sha256": "c" * 64,
        "tls_pinned_by_sha256": "a" * 64,
        "records": records,
    }


class MatrixReportTests(unittest.TestCase):
    def test_complete_report_retains_identity_limits_and_every_run(self):
        data = matrix()
        import hashlib
        digest = hashlib.sha256(json.dumps(data).encode()).hexdigest()
        text = reporter.render(
            data,
            digest,
            source_sha="8b18f26a3e57472dfd55098b70a618af0deb0af7",
            source_url="https://github.com/macel94/rillcache/issues/872#issuecomment-7381038613",
            host="Hetzner ccx33",
            location="hel1",
        )
        self.assertIn("**Not recorded in the matrix JSON**", text)
        self.assertIn("Candidate binary SHA-256 | **Not recorded in the matrix JSON**", text)
        self.assertIn("Client assembly SHA-256 | `" + "c" * 64, text)
        self.assertIn("not an acceptance pass", text.lower())
        self.assertIn("does not assess whether the", text)
        self.assertIn("0/4 size/in-flight cohorts: none", text)
        self.assertIn("| 1024 | 1 | rillcache |", text)
        self.assertIn("20001 / 20002 / 20003", text)
        self.assertEqual(text.count("| 1024 |"), 6)
        self.assertEqual(text.count("| 16384 |"), 6)

    def test_report_binds_recorded_candidate_binary_to_source_identity(self):
        data = matrix()
        data["candidate_binary_sha256"] = "b" * 64
        for record in data["records"]:
            if record["label"] == "rillcache":
                record["candidate_binary_sha256"] = "b" * 64
        data["candidate_source_sha"] = "a" * 40
        data["candidate_source_dirty"] = False
        text = reporter.render(
            data, "c" * 64, source_sha="a" * 40,
            source_url="https://github.com/macel94/rillcache/issues/872#issuecomment-7381038613",
            host="Hetzner ccx33", location="hel1",
        )
        self.assertIn("Candidate binary SHA-256 | `" + "b" * 64, text)
        self.assertIn("Candidate source worktree dirty | `false`", text)
        self.assertIn("This matrix records candidate binary SHA-256", text)
        self.assertNotIn("Not recorded in the matrix JSON", text)

    def test_rejects_smoke_incomplete_wrong_scope_and_source_identity(self):
        cases = []
        bad = matrix()
        bad["smoke"] = True
        cases.append((bad, "complete managed"))
        bad = matrix()
        bad["declared"]["run_seconds"] = 45
        cases.append((bad, "declared matrix parameters"))
        bad = matrix()
        bad["pins"]["sdk"]["version"] = "10.0.403"
        cases.append((bad, "client SDK/package pins"))
        bad = matrix()
        bad["candidate_binary_sha256"] = "not-a-digest"
        cases.append((bad, "candidate binary SHA-256"))
        bad = matrix()
        bad["candidate_binary_sha256"] = "b" * 64
        bad["records"][0]["candidate_binary_sha256"] = "a" * 64
        cases.append((bad, "differs from matrix candidate identity"))
        bad = matrix()
        bad["records"].pop()
        cases.append((bad, "exactly 12"))
        bad = matrix()
        bad["records"][1] = dict(bad["records"][0])
        cases.append((bad, "duplicate cohort"))
        for data, expected in cases:
            with self.subTest(expected=expected), self.assertRaisesRegex(reporter.EvidenceError, expected):
                reporter.load_matrix_from_data(data)
        with self.assertRaisesRegex(reporter.EvidenceError, "full lowercase 40-character"):
            reporter.render(
                matrix(), "a" * 64, source_sha="deadbeef", source_url="https://example.test/run",
                host="test", location="test",
            )
        mismatch = matrix()
        mismatch["candidate_source_sha"] = "a" * 40
        with self.assertRaisesRegex(reporter.EvidenceError, "differs from the matrix"):
            reporter.render(
                mismatch, "a" * 64, source_sha="b" * 40, source_url="https://example.test/run",
                host="test", location="test",
            )

    def test_rejects_errors_incomplete_runs_and_invalid_latency(self):
        mutations = (
            (lambda data: data["records"][0]["runs"][0].update(errors=1), "errors or a non-100% hit rate"),
            (lambda data: data["records"][0]["runs"].pop(), "all three runs"),
            (lambda data: data["records"][0]["runs"].__setitem__(0, "bad run"), "malformed run"),
            (lambda data: data["records"][0]["runs"][0].update(p99_us=float("nan")), "invalid p99_us"),
            (lambda data: data["records"][0]["runs"][0].update(operations=0), "invalid operation count"),
            (lambda data: data["records"][0]["runs"][0].update(p95_us=5000), "unordered latency percentiles"),
            (lambda data: data["records"][0]["runs"][0].update(seconds=899.5), "short or invalid measured run"),
            (lambda data: data["records"][0].update(clean=False), "did not complete cleanly"),
        )
        for mutate, expected in mutations:
            data = matrix()
            mutate(data)
            with self.subTest(expected=expected), self.assertRaisesRegex(reporter.EvidenceError, expected):
                reporter.load_matrix_from_data(data)

    def test_invalid_utf8_matrix_is_reported_as_evidence_error(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "matrix.json"
            path.write_bytes(b"\xff")
            with self.assertRaisesRegex(reporter.EvidenceError, "cannot read matrix JSON"):
                reporter.load_matrix(path)

    def test_cli_writes_a_reproducible_report_from_retained_json(self):
        data = matrix()
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "matrix.json"
            source.write_text(json.dumps(data), encoding="utf-8")
            output = root / "report.md"
            status = reporter.main([
                "--matrix", str(source),
                "--source-sha", "8b18f26a3e57472dfd55098b70a618af0deb0af7",
                "--source-url", "https://github.com/macel94/rillcache/issues/872#issuecomment-7381038613",
                "--host", "Hetzner ccx33", "--location", "hel1", "--out", str(output),
            ])
            self.assertEqual(status, 0)
            first = output.read_text(encoding="utf-8")
            status = reporter.main([
                "--matrix", str(source),
                "--source-sha", "8b18f26a3e57472dfd55098b70a618af0deb0af7",
                "--source-url", "https://github.com/macel94/rillcache/issues/872#issuecomment-7381038613",
                "--host", "Hetzner ccx33", "--location", "hel1", "--out", str(output),
            ])
            self.assertEqual(status, 0)
            self.assertEqual(first, output.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
