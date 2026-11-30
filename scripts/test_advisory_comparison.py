#!/usr/bin/env python3
"""Offline tests for the advisory comparison harness.

These tests never start a reference server. They pin the case table, the
comparability and refusal rules, provenance hashing and the rendered report, so a
regression in those rules fails the offline CI graph instead of silently
publishing a mismatched comparison.
"""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advisory_comparison as ac  # noqa: E402


class CaseTable(unittest.TestCase):
    def test_ids_are_unique_and_named(self):
        ids = [case.id for case in ac.CASES]
        self.assertEqual(len(ids), len(set(ids)))
        for case in ac.CASES:
            self.assertTrue(case.id.startswith(f"{case.group}/"), case.id)
            self.assertTrue(case.commands, case.id)
            self.assertGreater(case.cardinality, 0)
            self.assertGreater(case.payload, 0)
            self.assertGreaterEqual(case.pipeline, 1)
            self.assertGreaterEqual(case.clients, 1)

    def test_comparability_key_names_the_full_setup(self):
        case = ac.CASE_INDEX["mixed/read-write"]
        key = case.comparability_key()
        for part in (case.id, str(case.cardinality), str(case.payload), str(case.pipeline), str(case.clients), case.durability):
            self.assertIn(part, key)

    def test_select_by_group_and_id(self):
        groups = ac.select_cases("collections")
        self.assertTrue(groups)
        self.assertTrue(all(case.group == "collections" for case in groups))
        only = ac.select_cases("mixed/read-write")
        self.assertEqual([case.id for case in only], ["mixed/read-write"])

    def test_select_rejects_unknown(self):
        with self.assertRaises(SystemExit):
            ac.select_cases("nope")
        with self.assertRaises(SystemExit):
            ac.select_cases("")


class Evaluation(unittest.TestCase):
    def setUp(self):
        self.case = ac.CASE_INDEX["collections/hash/hset"]
        self.engine = ac.Engine("rillcache", "rillcache", "/bin/true")

    def test_missing_binary_is_not_run(self):
        row = ac.evaluate(ac.Engine("redis", "redis", None), self.case, None, set())
        self.assertEqual(row["status"], "not-run")
        self.assertIn("no binary", row["reason"])

    def test_missing_capability_is_not_comparable(self):
        durability = ac.CASE_INDEX["deployment/durability-always"]
        dragonfly = ac.Engine("dragonfly", "dragonfly", "/bin/true")
        row = ac.evaluate(dragonfly, durability, None, set())
        self.assertEqual(row["status"], "not-comparable")
        self.assertIn("durability", row["reason"])
        self.assertNotIn("rank", row)

    def test_errors_make_a_row_invalid(self):
        metrics = {"ops_per_second": 10.0, "errors": 3}
        row = ac.evaluate(self.engine, self.case, metrics, {"acl-auth"})
        self.assertEqual(row["status"], "invalid")
        self.assertIn("error", row["reason"])

    def test_recovery_mismatch_is_invalid(self):
        case = ac.CASE_INDEX["deployment/durability-always"]
        metrics = {
            "ops_per_second": 10.0,
            "errors": 0,
            "acked_keys": 8,
            "recovered_keys": 7,
        }
        row = ac.evaluate(self.engine, case, metrics, {"durability", "acl-auth"})
        self.assertEqual(row["status"], "invalid")

    def test_clean_metrics_are_measured(self):
        metrics = {"ops_per_second": 10.0, "errors": 0, "memory_bytes": 1024}
        row = ac.evaluate(self.engine, self.case, metrics, {"acl-auth"})
        self.assertEqual(row["status"], "measured")
        self.assertEqual(row["memory_bytes"], 1024)


class Summarising(unittest.TestCase):
    def test_median_and_range_are_recorded(self):
        rows = [
            {"case": "c", "engine": "e", "status": "measured", "ops_per_second": rate}
            for rate in (10.0, 30.0, 20.0)
        ]
        merged = ac.summarise(rows, rounds=3)
        self.assertEqual(len(merged), 1)
        entry = merged[0]
        self.assertEqual(entry["ops_per_second"], 20.0)
        self.assertEqual(entry["round_min"], 10.0)
        self.assertEqual(entry["round_max"], 30.0)

    def test_missing_rounds_invalidates_the_row(self):
        rows = [{"case": "c", "engine": "e", "status": "measured", "ops_per_second": 5.0}]
        merged = ac.summarise(rows, rounds=3)
        self.assertEqual(merged[0]["status"], "invalid")
        self.assertIn("1 of 3", merged[0]["reason"])

    def test_rank_only_within_a_comparability_key(self):
        rows = [
            {"case": "c", "comparability_key": "c|1", "status": "measured", "ops_per_second": 10.0},
            {"case": "c", "comparability_key": "c|1", "status": "measured", "ops_per_second": 20.0},
            {"case": "c", "comparability_key": "c|2", "status": "measured", "ops_per_second": 5.0},
            {"case": "c", "comparability_key": "c|1", "status": "not-comparable"},
        ]
        ac.rank(rows)
        self.assertEqual(rows[0]["rank"], 2)
        self.assertEqual(rows[1]["rank"], 1)
        self.assertEqual(rows[2]["rank"], 1)
        self.assertNotIn("rank", rows[3])


class Rendering(unittest.TestCase):
    def document(self):
        engines = [ac.Engine("rillcache", "rillcache", "/bin/true")]
        document = ac.provenance(engines)
        document["capabilities"] = {"rillcache": ["acl-auth", "durability"]}
        document["notes"] = []
        document["failures"] = []
        document["rows"] = [
            {
                "case": "collections/hash/hset",
                "engine": "rillcache",
                "status": "measured",
                "ops_per_second": 1234.5,
                "round_min": 1200.0,
                "round_max": 1300.0,
                "rounds": [1200.0, 1234.5, 1300.0],
                "rank": 1,
            },
            {
                "case": "deployment/durability-always",
                "engine": "dragonfly",
                "status": "not-comparable",
                "reason": "dragonfly cannot provide durability in this configuration",
                "rounds": [],
            },
        ]
        return document

    def test_provenance_hashes_the_binary(self):
        document = self.document()
        entry = document["engines"]["rillcache"]
        self.assertEqual(document["schema"], ac.SCHEMA)
        self.assertEqual(document["generator"], ac.GENERATOR)
        self.assertEqual(len(entry["sha256"]), 64)
        self.assertIn("version", entry)

    def test_markdown_states_scope_and_refusals(self):
        document = self.document()
        document["failures"] = ["collections/hash/hset/redis: boom"]
        text = ac.render_markdown(document)
        self.assertIn("Advisory evidence only", text)
        self.assertIn("not-comparable", text)
        self.assertIn("Refused evidence", text)
        self.assertIn("collections/hash/hset", text)
        self.assertIn("1234.50", text)

    def test_exit_code_counts_invalid_rows_and_failures(self):
        document = self.document()
        self.assertEqual(ac.exit_code(document), 0)
        document["rows"][0]["status"] = "invalid"
        self.assertEqual(ac.exit_code(document), 1)
        document["failures"] = ["boom", "bang"]
        self.assertEqual(ac.exit_code(document), 3)


class ReplyValidation(unittest.TestCase):
    def test_hash_set_accepts_integer_replies(self):
        case = ac.CASE_INDEX["collections/hash/hset"]
        ac.validate_replies(case, [1, 0, 1])

    def test_hash_set_rejects_an_ok_string(self):
        case = ac.CASE_INDEX["collections/hash/hset"]
        with self.assertRaises(AssertionError):
            ac.validate_replies(case, ["OK"])

    def test_durability_set_requires_ok(self):
        case = ac.CASE_INDEX["deployment/durability-always"]
        ac.validate_replies(case, ["OK"])
        with self.assertRaises(AssertionError):
            ac.validate_replies(case, [1])

    def test_stream_reply_is_a_bulk_id(self):
        case = ac.CASE_INDEX["collections/stream/xadd"]
        ac.validate_replies(case, [b"1-0"])
        with self.assertRaises(AssertionError):
            ac.validate_replies(case, [1])


class ValidationExpectations(unittest.TestCase):
    def test_hash_rows_keep_the_seeded_cardinality(self):
        case = ac.CASE_INDEX["collections/hash/hset"]
        self.assertEqual(ac.expected_cardinality(case, writes=5000), case.cardinality)

    def test_appending_rows_grow_by_every_successful_write(self):
        for case_id in ("collections/list/lpush", "collections/stream/xadd"):
            case = ac.CASE_INDEX[case_id]
            self.assertEqual(
                ac.expected_cardinality(case, writes=321), case.cardinality + 321
            )

    def test_overwriting_rows_keep_the_seeded_cardinality(self):
        for case_id in (
            "collections/hash/hset",
            "collections/set/sadd",
            "collections/zset/zadd",
        ):
            case = ac.CASE_INDEX[case_id]
            self.assertEqual(ac.expected_cardinality(case, writes=321), case.cardinality)


class ReplyParsing(unittest.TestCase):
    class FakeSocket:
        def __init__(self, payload: bytes):
            self.payload = payload
            self.sent = b""

        def recv(self, _size):
            chunk, self.payload = self.payload, b""
            return chunk

        def sendall(self, data):
            self.sent += data

        def settimeout(self, _timeout):
            pass

        def close(self):
            pass

    def session(self, payload: bytes):
        session = ac.Session.__new__(ac.Session)
        session.sock = self.FakeSocket(payload)
        session.buf = b""
        return session

    def test_bulk_string_header_is_not_read_twice(self):
        session = self.session(b"$8\r\nexpected\r\n")
        self.assertEqual(session.call("GET", "k"), b"expected")

    def test_mixed_reply_stream_stays_aligned(self):
        payload = (
            b"+OK\r\n"
            b"$14\r\n796053399660-0\r\n"
            b":3\r\n"
            b"$-1\r\n"
            b"*2\r\n$3\r\nfoo\r\n$3\r\nbar\r\n"
        )
        session = self.session(payload)
        self.assertEqual(session.call("SET", "k", "v"), "OK")
        self.assertEqual(session.call("XADD", "s", "*"), b"796053399660-0")
        self.assertEqual(session.call("XLEN", "s"), 3)
        self.assertEqual(session.call("GET", "missing"), b"")
        self.assertEqual(session.call("MGET", "a", "b"), [b"foo", b"bar"])

    def test_error_reply_is_raised(self):
        session = self.session(b"-ERR unknown command\r\n")
        with self.assertRaises(ac.ReplyError):
            session.call("NOPE")


class BinaryResolution(unittest.TestCase):
    def test_relative_paths_are_absolutised(self):
        self.assertIsNone(ac.resolve_binary(None))
        resolved = ac.resolve_binary("target/release/rillcache")
        self.assertTrue(Path(resolved).is_absolute())
        self.assertTrue(resolved.endswith("target/release/rillcache"))

    def test_engine_start_uses_an_absolute_path(self):
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "engine"
            binary.write_text("#!/bin/sh\nexit 0\n")
            binary.chmod(0o755)
            engine = ac.Engine("rillcache", "rillcache", ac.resolve_binary(str(binary)))
            self.assertTrue(Path(engine.binary).is_absolute())
            case = ac.CASE_INDEX["collections/hash/hset"]
            args = ac.start_args(engine, case, 1234, directory, None, None)
            self.assertTrue(Path(args[0]).is_absolute())


class EndToEndRefusal(unittest.TestCase):
    def test_a_failing_engine_is_refused_and_reported(self):
        with tempfile.TemporaryDirectory() as directory:
            fake = Path(directory) / "failing-engine"
            fake.write_text("#!/bin/sh\nexit 1\n")
            fake.chmod(0o755)
            report = Path(directory) / "out.json"
            result = subprocess.run(
                [
                    sys.executable,
                    str(Path(ac.__file__)),
                    "--rillcache",
                    str(fake),
                    "--cases",
                    "collections/hash/hset",
                    "--rounds",
                    "1",
                    "--seconds",
                    "0.2",
                    "--json",
                    str(report),
                ],
                capture_output=True,
                text=True,
                timeout=180,
                env={**__import__("os").environ, "ADVISORY_STARTUP_TIMEOUT": "1"},
            )
            self.assertNotEqual(result.returncode, 0, result.stderr)
            self.assertIn("Refusing", result.stderr)
            document = json.loads(report.read_text())
            self.assertTrue(document["failures"])
            self.assertEqual(document["rows"][0]["status"], "invalid")


if __name__ == "__main__":
    unittest.main(verbosity=2)
