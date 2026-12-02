"""Offline pilot matrix wiring and evidence validation regressions."""

import copy
from contextlib import contextmanager, redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import dotnet_benchmark as benchmark


class MatrixTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.output = Path(work.name) / "dotnet"

    def record(self, config, label="rillcache", address="127.0.0.1:1234", pid=123):
        return {
            **config, "label": label, "server": address, "server_pid": pid, "tls": True,
            "warmup_errors": 0, "clean": True,
            "runs": [
                {"run": i + 1, "seconds": config["run_seconds"], "operations": 100,
                 "errors": 0, "operations_per_second": 100 / config["run_seconds"],
                 "p50_us": 100, "p95_us": 100, "p99_us": 100, "p999_us": 100,
                 "hit_rate": 1, "server_rss_bytes": 4096, "server_cgroup_bytes": 8192}
                for i in range(config["runs"])
            ],
        }

    def test_strict_record_does_not_accept_plaintext_bad_timings_or_partial_repeats(self):
        config = benchmark.configurations(False)[0]
        clean = self.record(config)
        expected = (config, clean["label"], clean["server"], True, clean["server_pid"])
        benchmark.validate_record(clean, *expected)
        invalid = [dict(clean, tls=False), dict(clean, warmup_errors=1), dict(clean, runs=[])]
        for field, value in [("seconds", 1), ("operations_per_second", float("nan")),
                             ("server_rss_bytes", 0), ("errors", 1)]:
            record = copy.deepcopy(clean)
            record["runs"][0][field] = value
            invalid.append(record)
        for record in invalid:
            with self.subTest(record=record), self.assertRaises((ValueError, TypeError)):
                benchmark.validate_record(record, *expected)

    def run_managed(self, smoke=False, fail=False):
        active, joined = [], []

        @contextmanager
        def start(label, _candidate, _work):
            self.assertEqual(active, [])
            active.append(label)
            try:
                yield "127.0.0.1:1234", 123
            finally:
                joined.append(active.pop())

        def command(argv, _log, **_kwargs):
            def arg(name):
                return argv[argv.index(name) + 1]
            self.assertEqual(active, [arg("--label")])
            self.assertEqual(arg("--tls-cert-fingerprint"), "pinned")
            self.assertEqual(arg("--server-pid"), "123")
            settings = next(c for c in benchmark.configurations(smoke)
                            if c["value_bytes"] == int(arg("--value-bytes")) and c["inflight"] == int(arg("--inflight")))
            for key, value in settings.items():
                self.assertEqual(arg("--" + key.replace("_", "-")), str(value))
            Path(arg("--out")).write_text(json.dumps(self.record(settings, active[0])))
            return {"exit_code": int(fail)}

        with (mock.patch.object(benchmark.pilot_servers, "managed_server", start),
              mock.patch.object(benchmark.dotnet_pilot, "find_dotnet", return_value=Path("dotnet")),
              mock.patch.object(benchmark.dotnet_pilot, "certificate_fingerprint", return_value="pinned"),
              mock.patch.object(benchmark.dotnet_pilot, "build"),
              mock.patch.object(benchmark.subprocess, "check_output", return_value="10.0.404\n"),
              mock.patch.object(benchmark.common, "checked"),
              mock.patch.object(benchmark.common, "command", side_effect=command),
              mock.patch.object(benchmark.common, "digest", return_value="hash"),
              redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO())):
            result = benchmark.main(["--managed", "--output", str(self.output)] + (["--smoke"] if smoke else []))
        return result, joined

    def test_matrix_requires_twelve_isolated_cells_and_three_repetitions(self):
        result, joined = self.run_managed()
        self.assertEqual(result, 0)
        self.assertEqual(joined, ["rillcache"] * 4 + ["redis"] * 4 + ["valkey"] * 4)
        matrix = json.loads((self.output / "matrix.json").read_text())
        self.assertEqual(sum(len(cell["runs"]) for cell in matrix["records"]), 36)
        for cell in matrix["records"]:
            self.assertEqual((cell["keys"], cell["connections"], cell["read_ratio"], cell["ttl_seconds"]),
                             (10_000, 32, 0.8, 300))
            self.assertEqual((cell["warmup_seconds"], cell["run_seconds"], len(cell["runs"])), (300, 900, 3))
        self.assertEqual({(cell["value_bytes"], cell["inflight"]) for cell in matrix["records"]},
                         {(1024, 1), (1024, 16), (16_384, 1), (16_384, 16)})
        self.assertTrue(json.loads((self.output / "status.json").read_text())["complete"])

    def test_failed_smoke_joins_server_and_retains_non_evidence_status(self):
        result, joined = self.run_managed(smoke=True, fail=True)
        self.assertEqual(result, 1)
        self.assertEqual(joined, ["rillcache"])
        self.assertEqual(json.loads((self.output / "status.json").read_text()),
                         {"complete": False, "managed": True, "smoke": True})
        self.assertFalse((self.output / "matrix.json").exists())

    def test_non_smoke_external_plaintext_is_refused(self):
        with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as exc:
            benchmark.main(["--server", "one=127.0.0.1:1234", "--output", str(self.output)])
        self.assertEqual(exc.exception.code, 2)
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
