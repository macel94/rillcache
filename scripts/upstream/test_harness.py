"""Offline lightweight harness tests: no native builds or benchmark execution."""

import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import common
import compatibility as compat
import performance as perf
from prepare import validate_pins


class ScopeTests(unittest.TestCase):
    def test_existing_rust_and_competitor_pins_agree(self):
        validate_pins()

    def test_workflow_security_and_verified_actions(self):
        for name in ("upstream-compatibility", "upstream-performance"):
            text = (common.ROOT / f".github/workflows/{name}.yml").read_text()
            self.assertIn("runs-on: ubuntu-latest", text)
            self.assertNotIn("ubuntu-24.04", text)
            self.assertIn("contents: read", text)
            self.assertNotIn("write", text)
            self.assertNotIn("pull_request_target", text)
            self.assertNotIn("continue-on-error", text)
            self.assertIn("if: always()", text)
            self.assertIn("persist-credentials: false", text)
            for line in text.splitlines():
                if "uses: " not in line:
                    continue
                action, sha = line.split("uses: ")[1].split()[0].split("@")
                self.assertEqual(common.PINS["actions"][action]["sha"], sha)
        text = (common.ROOT / ".github/workflows/upstream-performance.yml").read_text()
        self.assertIn("  workflow_dispatch:", text)
        self.assertNotIn("  pull_request:", text)
        self.assertNotIn("matrix:", text)

    def test_manifest_selection_matches_matrix(self):
        text = (common.ROOT / ".github/workflows/upstream-compatibility.yml").read_text()
        self.assertIn("fail-fast: false", text)
        embedded = common.SCOPE["compatibility"]["embedded_suites"]
        for suite in common.SCOPE["compatibility"]["suites"]:
            if suite not in embedded:
                self.assertIn(f"path: {suite}}}", text)
        self.assertEqual(embedded, {
            "unit/type/set": "unit/keyspace",
            "unit/bitfield": "unit/keyspace",
            "unit/scan": "unit/keyspace",
            "unit/quit": "unit/keyspace",
            "unit/geo": "unit/keyspace",
            "unit/type/hash": "unit/keyspace",
        })
        self.assertEqual(
            ["unit/type/set", "unit/bitfield", "unit/scan", "unit/quit", "unit/geo", "unit/type/hash"],
            compat.embedded_suites("unit/keyspace"),
        )
        self.assertEqual([], compat.embedded_suites("unit/type/string"))
        self.assertGreaterEqual(perf.CONFIG["repetitions"], 5)
        self.assertEqual(common.SCOPE["compatibility"]["diagnostic_suites"], [])
        self.assertIn("unit/type/hash", common.SCOPE["compatibility"]["suites"])
        exclusions = common.SCOPE["compatibility"]["named_test_exclusions"]
        names = [item["name"] for item in exclusions]
        self.assertTrue(
            {
                "Hash ziplist of various encodings",
                "Hash ziplist of various encodings - sanitize dump",
            }.issubset(names)
        )
        self.assertIn("DELEX frees like DEL under lazyfree-lazy-user-del", names)
        self.assertIn("/^INCREX", names)
        for exclusion in exclusions:
            self.assertTrue(exclusion["reason"])
            if exclusion["name"].startswith("Hash ziplist"):
                self.assertIn("DUMP/RESTORE", exclusion["reason"])
                self.assertIn("RDB", exclusion["reason"])
        self.assertIn("--skiptest", (common.ROOT / "scripts/upstream/compatibility.py").read_text())
        self.assertNotIn("path: unit/type/hash}", text)
        self.assertNotIn("hash_diagnostic", text)
        self.assertNotIn("hash-diagnostic", text)
        request_limits = common.SCOPE["compatibility"]["request_limits"]
        self.assertEqual(8 * 1024 * 1024, request_limits["candidate_max_bulk_bytes"])
        self.assertEqual(16 * 1024 * 1024, request_limits["candidate_max_frame_bytes"])
        self.assertEqual(request_limits["candidate_max_bulk_bytes"], request_limits["native_proto_max_bulk_len"])
        self.assertEqual(request_limits["candidate_max_frame_bytes"], request_limits["native_query_buffer_limit"])
        self.assertEqual(2 * 1024 * 1024, request_limits["mget_reply_bytes"])
        launcher = (common.ROOT / "scripts/upstream/common.py").read_text()
        self.assertIn('"--max-bulk-bytes", "8388608", "--max-frame-bytes", "16777216"', launcher)
        self.assertIn('"--proto-max-bulk-len", "8388608"', launcher)
        self.assertIn('"--client-query-buffer-limit", "16777216"', launcher)
        self.assertEqual(0, perf.CONFIG["keyspace"] % 128)
        for pipeline in perf.CONFIG["pipelines"]:
            self.assertEqual(0, perf.CONFIG["requests"] % pipeline)
            self.assertEqual(0, perf.CONFIG["warmup_requests"] % pipeline)


class ProcessTests(unittest.TestCase):
    def test_embedded_suites_run_as_children_and_propagate_failures(self):
        children = [type("Completed", (), {"returncode": code})() for code in (0, 1, 0, 0, 0, 0)]
        with patch.object(compat.subprocess, "run", side_effect=children) as run:
            self.assertEqual(1, compat.run_embedded_suites("unit/keyspace", "redis"))
        self.assertEqual(6, run.call_count)
        for call, suite in zip(
            run.call_args_list,
            ("unit/type/set", "unit/bitfield", "unit/scan", "unit/quit", "unit/geo", "unit/type/hash"),
        ):
            argv = call.args[0]
            self.assertEqual("--reference", argv[2])
            self.assertEqual("redis", argv[3])
            self.assertEqual("--suite", argv[4])
            self.assertEqual(suite, argv[5])
            self.assertEqual({"check": False}, call.kwargs)

    def test_embedded_suite_signal_exit_is_not_a_pass(self):
        children = [type("Completed", (), {"returncode": code})() for code in (-9, 0, 0, 0, 0, 0)]
        with patch.object(compat.subprocess, "run", side_effect=children):
            self.assertEqual(2, compat.run_embedded_suites("unit/keyspace", "redis"))

    def test_preserves_true_child_status_and_logs(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            result = common.command([sys.executable, "-c", "print('original log'); raise SystemExit(7)"], directory)
            self.assertEqual(7, result["exit_code"])
            self.assertEqual(7, json.loads((directory / "command.json").read_text())["exit_code"])
            self.assertIn("original log", (directory / "stdout.log").read_text())

    def test_timeout_is_not_a_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            result = common.command([sys.executable, "-c", "import time; time.sleep(30)"], Path(tmp), timeout=0.05)
            self.assertTrue(result["timed_out"])
            self.assertNotEqual(0, result["exit_code"])

    def test_environment_probe_allows_delayed_success_within_bound(self):
        result = common.probe([sys.executable, "-c", "import time; time.sleep(0.15); print('ready')"],
                              timeout=1, capture_output=True, text=True, check=False)
        self.assertEqual(0, result.returncode)
        self.assertEqual("ready\n", result.stdout)

    def test_environment_probe_times_out_and_reaps_hung_process(self):
        with self.assertRaises(subprocess.TimeoutExpired):
            common.probe([sys.executable, "-c", "import time; time.sleep(30)"],
                         timeout=0.1, capture_output=True, text=True, check=False)


class ErrorDialectTests(unittest.TestCase):
    def test_launcher_records_public_dialect_and_keeps_native_servers_unchanged(self):
        for name, dialect in (("rillcache", "redis"), ("rillcache", "valkey"),
                              ("rillcache", None), ("redis", None), ("valkey", None)):
            with self.subTest(name=name, dialect=dialect), tempfile.TemporaryDirectory() as tmp:
                directory = Path(tmp)
                with patch.object(common.subprocess, "Popen") as popen, patch.object(common, "Client") as client, \
                     patch.object(common, "terminate", return_value=0):
                    popen.return_value.poll.return_value = None
                    popen.return_value.pid = 12345
                    client.return_value.__enter__.return_value.call.return_value = b"PONG"
                    with common.server(name, directory, port=1234, compatibility=True, error_dialect=dialect):
                        pass
                identity = json.loads((directory / "server.json").read_text())
                argv = identity["argv"]
                self.assertEqual(argv, popen.call_args.args[0])
                if dialect is not None:
                    self.assertEqual(dialect, argv[argv.index("--error-dialect") + 1])
                else:
                    self.assertNotIn("--error-dialect", argv)
                self.assertEqual((dialect or "valkey") if name == "rillcache" else None,
                                 identity["error_dialect"])

    def test_bad_dialect_and_native_overrides_fail_before_spawning(self):
        with patch.object(common.subprocess, "Popen") as popen:
            for name, dialect in (("rillcache", "auto"), ("rillcache", "redis\0"), ("redis", "redis")):
                with self.subTest(name=name, dialect=dialect), self.assertRaises(ValueError):
                    with common.server(name, "/unused", error_dialect=dialect):
                        self.fail("invalid dialect entered server context")
            popen.assert_not_called()

    def test_entire_original_suite_uses_explicit_reference_dialect_and_failures_stay_red(self):
        for reference, name in (("redis", "rillcache"), ("valkey", "rillcache"), ("redis", "redis")):
            with self.subTest(reference=reference, name=name), tempfile.TemporaryDirectory() as tmp:
                directory = Path(tmp)
                (directory / "tcl").mkdir()
                (directory / "tcl/stdout.log").write_text("[err]: Real assertion in tests/unit/type/string.tcl\n[1/1 done]: unit/type/string\n")
                (directory / "tcl/stderr.log").write_text("")
                with patch.object(compat, "server") as server, patch.object(compat, "source", return_value=directory), \
                     patch.object(compat, "prerequisites", return_value=[]), \
                     patch.object(compat, "command", return_value={"exit_code": 1}) as command:
                    proc = unittest.mock.MagicMock()
                    proc.poll.return_value = None
                    server.return_value.__enter__.return_value = (proc, 1234)
                    result = compat.run(reference, "unit/type/string", name, directory)
                dialect = reference if name == "rillcache" else None
                server.assert_called_once_with(name, directory / "instance", compatibility=True, error_dialect=dialect)
                self.assertEqual(dialect, result["error_dialect"])
                self.assertEqual("test_failures", result["status"])
                self.assertEqual(["Real assertion"], result["events"]["err"])
                argv = command.call_args.args[0]
                self.assertEqual("unit/type/string", argv[argv.index("--single") + 1])
                self.assertEqual(" ".join("-" + tag for tag in common.SCOPE["compatibility"]["denied_tags"]),
                                 argv[argv.index("--tags") + 1])
                skips = [argv[index + 1] for index, part in enumerate(argv) if part == "--skiptest"]
                self.assertEqual([item["name"] for item in common.SCOPE["compatibility"]["named_test_exclusions"]], skips)


class RespTests(unittest.TestCase):
    def test_binary_command(self):
        self.assertEqual(b"*2\r\n$4\r\nECHO\r\n$3\r\na\x00b\r\n", common.resp_command("ECHO", b"a\0b"))

    def test_reply_types(self):
        for wire, expected in ((b"+PONG\r\n", b"PONG"), (b":4\r\n", 4), (b"$-1\r\n", None),
                               (b"$3\r\na\0b\r\n", b"a\0b"), (b"*2\r\n:1\r\n+OK\r\n", [1, b"OK"])):
            self.assertEqual(expected, common.read_reply(io.BytesIO(wire)))

    def test_invalid_reply_never_becomes_success(self):
        for wire in (b"", b"+no", b"$999999999\r\n", b"$-5\r\n", b"$3\r\na", b"*999999\r\n", b"?wat\r\n"):
            with self.subTest(wire=wire), self.assertRaises((ValueError, ConnectionError)):
                common.read_reply(io.BytesIO(wire))
        with self.assertRaisesRegex(RuntimeError, "unknown command"):
            common.read_reply(io.BytesIO(b"-ERR unknown command\r\n"))


class CompatibilityTests(unittest.TestCase):
    def item(self, log="[ok]: Test (12 ms)\n[1/1 done]: unit/type/incr\n", **kwargs):
        return {"events": compat.events(log), "exit_code": 0, **kwargs}

    def test_success_requires_executed_tests_and_completed_unit(self):
        self.assertEqual("passed_selected_scope", compat.classify(self.item()))
        for log in ("All tests passed without errors!", "[ignore]: Not supported on external server"):
            self.assertEqual("zero_tests_or_harness_error", compat.classify(self.item(log)))

    def test_diagnostic_requires_a_candidate_pass_for_each_native_pass(self):
        native = {"ok": ["same", "same", "skipped", "missing"]}
        candidate = {"ok": ["same", "extra"], "skip": ["skipped"]}
        self.assertEqual(["same", "skipped", "missing"], compat.missing_native_passes(native, candidate))
        self.assertEqual([], compat.missing_native_passes(native, native))

    def test_setup_failure_separate_from_test_failure(self):
        result = self.item('[exception]: ERR unknown command flushall\n', exit_code=1,
                           missing_prerequisites=["FLUSHALL"])
        self.assertEqual("prerequisite_blocked", compat.classify(result))
        result = self.item('[err]: Some assertion in tests/unit/type/incr.tcl\n[1/1 done]: unit/type/incr\n')
        self.assertEqual("test_failures", compat.classify(result))

    def test_timeout_crash_and_exception_cannot_pass(self):
        self.assertEqual("timeout", compat.classify(self.item(timed_out=True)))
        self.assertEqual("server_exit", compat.classify(self.item(server_alive=False)))
        self.assertEqual("harness_error_or_unreached_tests", compat.classify(self.item("[ok]: A (1 ms)\n[exception]: setup failed\n")))
        self.assertEqual("prerequisite_or_harness_error", compat.classify(self.item(exit_code=1)))

    def test_ansi_duplicates_and_skip_events(self):
        data = compat.events("[\x1b[32mok\x1b[0m]: A (3 ms)\n[err]: B in tests/unit/x.tcl\n*** [err]: B in tests/unit/x.tcl\n[skip]: C\n[ignore]: Tag: slow denied\n")
        self.assertEqual(["A"], data["ok"])
        self.assertEqual(["B"], data["err"])
        self.assertEqual(["C"], data["skip"])
        self.assertEqual(1, len(data["ignore"]))
        self.assertFalse(data["unit_completed"])

    def test_bare_durable_err_is_not_an_executed_assertion(self):
        item = self.item('[err]: ERR unsupported CONFIG parameter\n[1/1 done]: unit/keyspace\n', exit_code=1)
        self.assertEqual([], item['events']['err'])
        self.assertEqual(['ERR unsupported CONFIG parameter'], item['events']['harness_error'])
        self.assertEqual(0, compat.test_counts(item['events'])['tests_executed'])
        self.assertEqual('zero_tests_or_harness_error', compat.classify(item))

    def test_prior_passes_do_not_hide_a_file_error_even_with_zero_child_exit(self):
        item = self.item('[ok]: First real test (3 ms)\n[err]: outside test body\n[1/1 done]: unit/keyspace\n')
        self.assertEqual('harness_error_or_unreached_tests', compat.classify(item))
        counts = compat.test_counts(item['events'])
        self.assertEqual(1, counts['tests_executed'])
        self.assertEqual(1, counts['tests_passed'])
        self.assertEqual(0, counts['named_test_failures'])
        self.assertEqual(1, counts['harness_errors'])

    def test_named_failures_and_file_errors_remain_distinct(self):
        item = self.item('[err]: Original assertion in tests/unit/keyspace.tcl\n[err]: file setup failed\n[1/1 done]: unit/keyspace\n', exit_code=1)
        self.assertEqual('test_and_harness_failures', compat.classify(item))
        counts = compat.test_counts(item['events'])
        self.assertEqual(1, counts['tests_executed'])
        self.assertEqual(1, counts['named_test_failures'])
        self.assertEqual(1, counts['harness_errors'])

    def test_missing_prerequisite_err_stays_blocked_with_zero_tests(self):
        item = self.item('[err]: FLUSHALL failed outside test\n', exit_code=1, missing_prerequisites=['FLUSHALL'])
        self.assertEqual('prerequisite_blocked', compat.classify(item))
        self.assertEqual(0, compat.test_counts(item['events'])['tests_executed'])

    def test_err_test_prefix_requires_a_complete_original_tcl_filename(self):
        item = self.item('[err]: text in tests/not-a-tcl-file\n[err]: Named case in tests/unit/type/string.tcl\n')
        self.assertEqual(['Named case'], item['events']['err'])
        self.assertEqual(['text in tests/not-a-tcl-file'], item['events']['harness_error'])

    def test_inventory_lists_unselected_modules_and_protocol(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = Path(tmp)
            units = (
                "unit/type/string", "unit/geo", "unit/type/set", "unit/bitfield", "unit/scan", "unit/quit",
                "unit/type/hash", "unit/moduleapi/a", "unit/protocol", "integration/repl",
            )
            for unit in units:
                file = tree / f"tests/{unit}.tcl"
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("# original")
            inventory = compat.inventory(tree, "unit/type/string")
            self.assertEqual(10, len(inventory))
            self.assertEqual(1, sum(item["selected_in_this_job"] for item in inventory))
            self.assertTrue(all(item["reason"] for item in inventory))
            by_unit = {item["unit"]: item for item in inventory}
            self.assertEqual("mandatory", by_unit["unit/type/string"]["classification"])
            self.assertEqual("mandatory", by_unit["unit/geo"]["classification"])
            self.assertTrue(by_unit["unit/geo"]["selected_in_matrix"])
            self.assertEqual("mandatory", by_unit["unit/type/set"]["classification"])
            self.assertTrue(by_unit["unit/type/set"]["selected_in_matrix"])
            self.assertEqual("mandatory", by_unit["unit/bitfield"]["classification"])
            self.assertTrue(by_unit["unit/bitfield"]["selected_in_matrix"])
            self.assertEqual("mandatory", by_unit["unit/scan"]["classification"])
            self.assertTrue(by_unit["unit/scan"]["selected_in_matrix"])
            self.assertEqual("mandatory", by_unit["unit/quit"]["classification"])
            self.assertTrue(by_unit["unit/quit"]["selected_in_matrix"])
            self.assertEqual("mandatory", by_unit["unit/type/hash"]["classification"])
            self.assertTrue(by_unit["unit/type/hash"]["selected_in_matrix"])
            self.assertEqual("excluded", by_unit["unit/protocol"]["classification"])
            protocol_reason = by_unit["unit/protocol"]["reason"]
            self.assertIn("not a zero-test unit", protocol_reason)
            self.assertIn("availability-zone", protocol_reason)
            self.assertIn("CLIENT LIST qbuf", protocol_reason)
            self.assertNotIn("zero executed tests", protocol_reason)


class PerformanceTests(unittest.TestCase):
    HEADER = '"test","rps","avg_latency_ms","min_latency_ms","p50_latency_ms","p95_latency_ms","p99_latency_ms","max_latency_ms"\n'
    ROW = '"GET data:__rand_int__","100000","0.1","0.01","0.1","0.2","0.3","1.0"\n'

    def test_csv_valid_and_rejects_empty_multiple_wrong_test_nonfinite(self):
        self.assertEqual(100000, perf.parse_csv(self.HEADER + self.ROW, "get-hit")["rps"])
        for text in (self.HEADER, self.HEADER + self.ROW * 2,
                     (self.HEADER + self.ROW).replace('GET data:__rand_int__', ''),
                     (self.HEADER + self.ROW).replace('"p95_latency_ms"', '"wrong_field"'),
                     (self.HEADER + self.ROW).replace("GET data", "SET data"),
                     (self.HEADER + self.ROW).replace("100000", "nan"),
                     (self.HEADER + self.ROW).replace("100000", "0"),
                     (self.HEADER + self.ROW).replace('"0.3"', '"0.02"')):
            with self.subTest(text=text), self.assertRaises(ValueError):
                perf.parse_csv(text, "get-hit")

    def test_generator_options_identical_except_endpoint(self):
        args = perf.generator_argv(1234, "get-hit", 16, 300000, 1)
        self.assertIn("--csv", args)
        self.assertIn("data:__rand_int__", args)
        self.assertEqual(str(perf.CONFIG["seed"]), args[args.index("--seed") + 1])
        self.assertEqual("1", args[args.index("--threads") + 1])

    def test_incomplete_cohort_cannot_be_valid_or_zero_errors(self):
        result = perf.aggregate([])
        self.assertEqual(30, len(result))
        self.assertTrue(all(not r["matched_cohort_valid"] for r in result))
        self.assertTrue(all(r["workload_errors"] is None for r in result))

    def test_complete_and_duplicate_cohorts(self):
        samples = []
        for name in perf.SERVERS:
            for repetition in range(perf.CONFIG["repetitions"]):
                item = {"workload": "ping", "pipeline": 1, "server": name, "repetition": repetition,
                        "status": "valid", "rps": 100, "resources": {"user_s": 1, "system_s": 1, "peak_rss_kib": 1024}}
                for field in ("avg_latency_ms", "p50_latency_ms", "p95_latency_ms", "p99_latency_ms", "server_cpu_seconds",
                              "server_cpu_percent_one_core", "server_rss_kib", "server_peak_rss_kib"):
                    item[field] = 1
                samples.append(item)
        rows = [r for r in perf.aggregate(samples) if r["workload"] == "ping" and r["pipeline"] == 1]
        self.assertTrue(all(r["matched_cohort_valid"] for r in rows))
        samples[-1] = samples[0]
        rows = [r for r in perf.aggregate(samples) if r["workload"] == "ping" and r["pipeline"] == 1]
        self.assertTrue(all(not r["matched_cohort_valid"] for r in rows))
        self.assertTrue(all(r["workload_errors"] is None for r in rows))

    def test_hit_dataset_never_accepts_missing_values(self):
        client = unittest.mock.MagicMock()
        client.__enter__.return_value = client
        client.call.return_value = b"PONG"
        client.batch.return_value = [None] * 128
        with patch.object(perf, "Client", return_value=client), self.assertRaisesRegex(ValueError, "hit dataset"):
            perf.dataset(1, "get-hit")
        client.batch.return_value = [perf.VALUE] * 128
        with patch.object(perf, "Client", return_value=client):
            self.assertEqual(perf.CONFIG["keyspace"], perf.dataset(1, "get-hit")["keys"])

    def test_incr_and_miss_validation(self):
        client = unittest.mock.MagicMock()
        client.__enter__.return_value = client
        client.call.return_value = b"PONG"
        client.batch.return_value = [None] * 128
        with patch.object(perf, "Client", return_value=client):
            self.assertTrue(perf.dataset(1, "get-miss")["validated"])
            with self.assertRaisesRegex(ValueError, "aggregate"):
                perf.dataset(1, "incr", total=3)
        client.batch.return_value = [b"1"] * 128
        with patch.object(perf, "Client", return_value=client):
            self.assertTrue(perf.dataset(1, "incr", total=perf.CONFIG["keyspace"])["validated"])
            with self.assertRaisesRegex(ValueError, "aggregate"):
                perf.dataset(1, "incr", total=3)

    def test_no_local_expensive_execution(self):
        with patch.dict("os.environ", {"GITHUB_ACTIONS": "false"}):
            import prepare
            with self.assertRaisesRegex(RuntimeError, "Expensive builds"):
                prepare.build()


if __name__ == "__main__":
    unittest.main()
