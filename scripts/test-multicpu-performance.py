#!/usr/bin/env python3
"""Offline tests for official Valkey benchmark orchestration, not timings."""
import contextlib
import copy
import csv
import importlib.util
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.dont_write_bytecode = True
HARNESS = Path(os.environ.get("RILLCACHE_GATE_HARNESS", Path(__file__).with_name("pr-multicpu-performance.py")))
SPEC = importlib.util.spec_from_file_location("multicpu_gate", HARNESS)
gate = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(gate)
# A policy PR is measured by the protected base harness, so the same test file
# must pass against a harness without the paired-bootstrap diagnostic.
PAIRED = hasattr(gate, "BOOTSTRAP_RESAMPLES")
HEADER = ("test", "rps", "avg_latency_ms", "min_latency_ms", "p50_latency_ms", "p95_latency_ms", "p99_latency_ms", "max_latency_ms")


def csv_record(workload, rate=101, p999=None):
    text = io.StringIO()
    writer = csv.writer(text)
    if p999 is None:
        writer.writerow(HEADER)
        writer.writerow([" ".join(gate.workload_command(workload)), rate, .2, .1, .2, .3, .4, .5])
    else:
        writer.writerow(HEADER[:7] + ("p999_latency_ms", "max_latency_ms"))
        writer.writerow([" ".join(gate.workload_command(workload)), rate, .2, .1, .2, .3, .4, p999, .5])
    return text.getvalue()


class GateTests(unittest.TestCase):
    def samples(self):
        return [dict(workload=w, pipeline=p, run=r, variant=v, rps=101 if v == "rillcache" else 100,
                     p99_latency_ms=.4) for w, p, r, v in gate.identities()]

    def test_exact_four_cpu_budget_and_honest_shared_client_fallback(self):
        self.assertEqual(([2, 4, 6, 8], [2, 4, 6, 8]), gate.placement([2, 4, 6, 8]))
        self.assertEqual(([2, 4, 6, 8], [10, 12]), gate.placement([2, 4, 6, 8, 10, 12]))
        for cpus in ([0, 1], [0, 1, 2, True], [0, 1, 2, 2], [3, 2, 1, 0], [-1, 0, 1, 2]):
            with self.subTest(cpus=cpus), self.assertRaises(ValueError):
                gate.placement(cpus)

    def test_official_generator_options_and_conditional_commands(self):
        for w in gate.WORKLOADS:
            for p in gate.PIPELINES:
                args = gate.generator_argv("/valkey-benchmark", 1234, w, p, None, [4, 5])
                self.assertEqual(["taskset", "-c", "4,5", "/valkey-benchmark"], args[:4])
                self.assertEqual(gate.workload_command(w), args[args.index("--") + 1:])
                for flag, expected in (("--duration", "10"), ("-P", str(p)), ("-c", "8"),
                                       ("-r", "1024"), ("--seed", "42"), ("--threads", "2")):
                    # taskset itself also has -c.
                    index = args.index(flag, 4)
                    self.assertEqual(expected, args[index + 1])
                self.assertNotIn("rillcache-bench", " ".join(args))
                self.assertNotIn("-n", args)
                warmup = gate.generator_argv("/valkey-benchmark", 1234, w, p, gate.WARMUP, [4, 5])
                self.assertNotIn("--duration", warmup)
                self.assertEqual("8000", warmup[warmup.index("-n") + 1])

    def test_ten_strict_medians_no_single_loss_tie_or_best_sample_escape(self):
        rows = gate.evaluate(self.samples())
        self.assertEqual(10, len(rows))
        self.assertTrue(all(r["passed"] for r in rows))
        self.assertTrue(all(r["gate"] == "PASS" for r in rows))
        self.assertTrue(gate.gate_passed(rows))
        self.assertIn("PASS: 10/10", gate.summary(rows).replace("**", ""))
        for rate, gate_state, resolved_loss, best_sample in (
            (100, "INCONCLUSIVE", False, True),
            (99, "INCONCLUSIVE", False, True),
            (99, "FAIL", True, False),
        ):
            samples = self.samples()
            for s in samples:
                if (s["workload"], s["pipeline"], s["variant"]) == ("ping", 1, "rillcache"):
                    s["rps"] = (100000 if s["run"] == 1 else rate) if best_sample else rate
            rows = gate.evaluate(samples)
            self.assertEqual(9, sum(r["passed"] for r in rows))
            ping = next(r for r in rows if (r["workload"], r["pipeline"]) == ("ping", 1))
            self.assertEqual(gate_state, ping["gate"])
            self.assertEqual(resolved_loss, ping["failed"])
            self.assertEqual(not resolved_loss, gate.gate_passed(rows))

    def test_incomplete_duplicate_nonfinite_and_boolean_samples_fail(self):
        for mutate in (lambda s: s.pop(), lambda s: s.__setitem__(-1, s[0]),
                       lambda s: s[0].update(run=4)):
            samples = self.samples()
            mutate(samples)
            with self.assertRaises(ValueError): gate.evaluate(samples)
        for value in (True, 0, -1, float("nan"), float("inf")):
            samples = self.samples()
            samples[0]["rps"] = value
            with self.assertRaises(ValueError): gate.evaluate(samples)

    def generator_fixture(self, directory, workload="set-nx-existing", rate=101, **changes):
        directory.mkdir(parents=True, exist_ok=True)
        argv = gate.generator_argv("/official", 1234, workload, 16, None, [0, 1, 2, 3])
        result = dict(argv=argv, exit_code=0, wall_seconds=10.1, **changes)
        gate.save(directory / "command.json", result)
        (directory / "stdout.log").write_text(csv_record(workload, rate))
        (directory / "stderr.log").write_text("")
        return argv

    def test_official_csv_exact_command_errors_timeout_warnings_and_metrics(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            args = self.generator_fixture(root)
            self.assertEqual(101, gate.read_generator(root, "set-nx-existing", args)["rps"])
            (root / "stderr.log").write_text("WARNING: Could not fetch server CONFIG\n")
            gate.read_generator(root, "set-nx-existing", args)
            for stderr in ("Error from server: ERR\n", "unknown warning\n"):
                (root / "stderr.log").write_text(stderr)
                with self.assertRaises(ValueError): gate.read_generator(root, "set-nx-existing", args)
            for text in (csv_record("set"), csv_record("set-nx-existing", "nan"),
                         csv_record("set-nx-existing") * 2, "", csv_record("set-nx-existing").replace("0.4", "0.01"),
                         csv_record("set-nx-existing").replace("p95_latency_ms", "p50_latency_ms")):
                self.generator_fixture(root)
                (root / "stdout.log").write_text(text)
                with self.assertRaises(ValueError): gate.read_generator(root, "set-nx-existing", args)
            for changes in ({"exit_code": 1}, {"exit_code": True}, {"timed_out": True}, {"argv": ["false"]}):
                self.generator_fixture(root)
                result = gate.read_json(root / "command.json")
                result.update(changes)
                gate.save(root / "command.json", result)
                with self.assertRaises(ValueError): gate.read_generator(root, "set-nx-existing", args)

    def test_pinned_valkey_9_2_p999_csv_column_and_header_edges(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            args = self.generator_fixture(root)
            (root / "stdout.log").write_text(csv_record("set-nx-existing", p999=.45))
            self.assertEqual(101, gate.read_generator(root, "set-nx-existing", args)["rps"])
            (root / "stdout.log").write_text(csv_record("set-nx-existing", p999=.41))
            gate.read_generator(root, "set-nx-existing", args)
            for bad in (.39, .51, "nan", -1):
                (root / "stdout.log").write_text(csv_record("set-nx-existing", p999=bad))
                with self.assertRaises(ValueError): gate.read_generator(root, "set-nx-existing", args)
            # Unknown, duplicate, reordered or truncated headers stay rejected.
            header = ["test", "rps", "avg_latency_ms", "min_latency_ms", "p50_latency_ms",
                      "p95_latency_ms", "p99_latency_ms", "p999_latency_ms", "max_latency_ms"]
            def text_for(fields):
                out = io.StringIO()
                writer = csv.writer(out)
                writer.writerow(fields)
                values = [" ".join(gate.workload_command("set-nx-existing")), 101, .2, .1, .2, .3, .4, .45, .5]
                writer.writerow(values[:len(fields)])
                return out.getvalue()
            for bad_fields in (
                [f if f != "p999_latency_ms" else "p99_latency_ms" for f in header],
                [f if f != "p999_latency_ms" else "p100_latency_ms" for f in header],
                header[:7] + ["max_latency_ms", "p999_latency_ms"],
                header[:8],
                header + ["extra"],
            ):
                (root / "stdout.log").write_text(text_for(bad_fields))
                with self.assertRaises(ValueError): gate.read_generator(root, "set-nx-existing", args)

    def test_short_old_quantized_samples_and_invalid_durations_cannot_pass(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            for elapsed in (None, True, -.1, .751, 1, 9.999, float("inf"), 181):
                args = self.generator_fixture(root)
                result = gate.read_json(root / "command.json")
                result["wall_seconds"] = elapsed
                if elapsed == float("inf"):
                    # Also reject syntactically valid JSON float overflow.
                    (root / "command.json").write_text('{"wall_seconds": 1e999}')
                else:
                    gate.save(root / "command.json", result)
                with self.subTest(elapsed=elapsed), self.assertRaises((ValueError, KeyError)):
                    gate.read_generator(root, "set-nx-existing", args)
            self.generator_fixture(root)
            self.assertEqual(101, gate.read_generator(root, "set-nx-existing", args)["rps"])

    def test_dataset_checks_all_hit_keys_and_nx_rejection(self):
        client = mock.MagicMock()
        client.__enter__.return_value = client
        client.call.side_effect = [b"PONG", None, gate.VALUE]
        client.batch.return_value = [gate.VALUE] * 128
        with mock.patch.object(gate, "Client", return_value=client):
            self.assertEqual(1024, gate.validate_dataset(1234, "set-nx-existing")["validated_keys"])
        self.assertEqual(8, client.batch.call_count)
        for bad in (None, b"corrupt", gate.REPLACEMENT):
            client.call.side_effect = [b"PONG"]
            client.batch.return_value = [bad] * 128
            with mock.patch.object(gate, "Client", return_value=client), self.assertRaises(ValueError):
                gate.validate_dataset(1234, "set-nx-existing", after=True)
        client.call.side_effect = [b"PONG", b"OK"]
        client.batch.return_value = [gate.VALUE] * 128
        with mock.patch.object(gate, "Client", return_value=client), self.assertRaisesRegex(ValueError, "NX existing"):
            gate.validate_dataset(1234, "set-nx-existing")

    def test_owned_server_is_reaped_on_readiness_affinity_and_load_failure(self):
        for failure in ("readiness", "affinity", "load"):
            with tempfile.TemporaryDirectory() as name:
                proc = mock.Mock(pid=1234)
                proc.poll.return_value = 1 if failure == "readiness" else None
                client = mock.MagicMock()
                client.__enter__.return_value.call.return_value = b"PONG"
                with mock.patch.object(gate.subprocess, "Popen", return_value=proc), \
                     mock.patch.object(gate, "Client", return_value=client), \
                     mock.patch.object(os, "sched_getaffinity", return_value={0} if failure == "affinity" else {0, 1, 2, 3}), \
                     mock.patch.object(gate, "terminate", return_value=0) as terminate:
                    with self.assertRaises(ValueError):
                        with gate.owned_server("/server", "rillcache", [0, 1, 2, 3], Path(name)):
                            raise ValueError("load failed")
                    terminate.assert_called_once_with(proc)
                self.assertTrue(gate.read_json(Path(name) / "server.json")["joined"])

    def cohort_fixture(self, root):
        cpus = [0, 1, 2, 3]
        binaries = {v: "/" + v for v in ("rillcache", "valkey", "generator")}
        manifest = dict(schema_version=gate.SCHEMA_VERSION, complete=True, gate_passed=True, allowed_cpus=cpus,
                        server_cpus=cpus, client_cpus=cpus, runs=gate.RUNS, workloads=gate.WORKLOADS,
                        pipelines=gate.PIPELINES, duration_seconds=10, warmup_requests=8000,
                        **({"bootstrap": dict(resamples=gate.BOOTSTRAP_RESAMPLES, seed=gate.BOOTSTRAP_SEED)}
                           if PAIRED else {}),
                        launch_directory="/original/runner/gate", binaries=binaries,
                        binary_sha256={v: "a" * 64 for v in binaries}, base_source="a" * 40,
                        head_source="b" * 40, candidate_source="c" * 40, order=[], evidence_sha256={})
        for identity in gate.identities():
            w, p, r, v = identity
            name = gate.name_for(*identity)
            directory = root / name
            directory.mkdir()
            server = dict(argv=gate.server_argv(binaries[v], v, 1234, cpus, Path(manifest["launch_directory"]) / name),
                          cpus=cpus, actual_cpus_before=cpus, actual_cpus_after=cpus,
                          pid=47, port=1234, joined=True, exit_before_cleanup=None)
            gate.save(directory / "server.json", server)
            (directory / "server.log").write_text("server log\n")
            validation = {"validated_keys": 0 if w == "ping" else gate.KEYSPACE, "ping": True}
            sample = dict(valid=True, pid=47, port=1234, preload=validation)
            for phase, count in (("warmup", gate.WARMUP), ("measured", None)):
                d = directory / phase
                args = gate.generator_argv(binaries["generator"], 1234, w, p, count, cpus)
                d.mkdir()
                gate.save(d / "command.json", dict(argv=args, exit_code=0, wall_seconds=10.1 if count is None else .1))
                (d / "stdout.log").write_text(csv_record(w, 101 if v == "rillcache" else 100))
                (d / "stderr.log").write_text("")
                sample[phase] = gate.read_generator(d, w, args)
                sample[phase + "_validation"] = validation
            gate.save(directory / "sample.json", sample)
            manifest["order"].append(name)
            manifest["evidence_sha256"].update({f"{name}/{f}": gate.digest(directory / f) for f in gate.RAW_FILES})
        gate.save(root / "manifest.json", manifest)
        (root / "summary.md").write_text(gate.summary(gate.evaluate(self.samples())))
        return manifest

    def test_alternating_repetitions_keep_every_sample_and_balanced_order(self):
        ids = list(gate.identities())
        self.assertGreaterEqual(gate.RUNS, 3)
        self.assertEqual(10 * 2 * gate.RUNS, len(ids))
        self.assertEqual(len(ids), len(set(ids)))
        for workload in gate.WORKLOADS:
            for pipeline in gate.PIPELINES:
                order = [v for w, p, _, v in ids if (w, p) == (workload, pipeline)]
                self.assertEqual(gate.RUNS, order.count("rillcache"))
                self.assertEqual(gate.RUNS, order.count("valkey"))
                firsts = order[0::2]
                self.assertEqual(gate.RUNS, len(firsts))
                for earlier, later in zip(firsts, firsts[1:]):
                    self.assertNotEqual(earlier, later)
                self.assertGreaterEqual(min(firsts.count("rillcache"), firsts.count("valkey")),
                                        gate.RUNS // 2)

    @unittest.skipUnless(PAIRED, "protected base harness has no paired diagnostic yet")
    def test_paired_interval_is_deterministic_and_inconclusive_does_not_fail(self):
        samples = self.samples()
        rows = gate.evaluate(samples)
        self.assertEqual(rows, gate.evaluate(copy.deepcopy(samples)))
        for row in rows:
            paired = row["paired"]
            self.assertEqual(gate.RUNS, paired["runs"])
            self.assertEqual(gate.RUNS, paired["wins"])
            self.assertLessEqual(paired["ci_low"], paired["median_ratio"])
            self.assertLessEqual(paired["median_ratio"], paired["ci_high"])
            self.assertFalse(row["inconclusive"])
            self.assertFalse(row["failed"])
            self.assertEqual("PASS", row["gate"])
        # A row can win three of five paired runs yet tie on whole-cohort
        # medians. Its interval contains 1.0, so it is inconclusive: it is not
        # counted as a win and it must not fail the cohort.
        tied = self.samples()
        for item in tied:
            if (item["workload"], item["pipeline"]) != ("ping", 1):
                continue
            item["rps"] = {1: 100, 2: 120, 3: 120, 4: 100, 5: 100}[item["run"]] if item["variant"] == "rillcache" \
                else {1: 50, 2: 100, 3: 100, 4: 200, 5: 200}[item["run"]]
        tied_rows = gate.evaluate(tied)
        ping = next(r for r in tied_rows if (r["workload"], r["pipeline"]) == ("ping", 1))
        self.assertEqual(3, ping["paired"]["wins"])
        self.assertGreater(ping["paired"]["median_ratio"], 1.0)
        self.assertFalse(ping["passed"])
        self.assertTrue(ping["inconclusive"])
        self.assertFalse(ping["failed"])
        self.assertEqual("INCONCLUSIVE", ping["gate"])
        self.assertTrue(gate.gate_passed(tied_rows))
        # Conversely a row can pass the strict median rule while losing two of
        # the five paired runs; the interval still contains 1.0, so it does not
        # count as a resolved win.
        mixed = self.samples()
        for item in mixed:
            if item["variant"] == "rillcache" and (item["workload"], item["pipeline"]) == ("ping", 1):
                item["rps"] = 120 if item["run"] in (1, 2, 3) else 90
        mixed_rows = gate.evaluate(mixed)
        ping = next(r for r in mixed_rows if (r["workload"], r["pipeline"]) == ("ping", 1))
        self.assertTrue(ping["passed"])
        self.assertTrue(ping["inconclusive"])
        self.assertFalse(ping["failed"])
        self.assertEqual("INCONCLUSIVE", ping["gate"])
        self.assertEqual(3, ping["paired"]["wins"])

    @unittest.skipUnless(PAIRED, "protected base harness has no paired diagnostic yet")
    def test_resolved_loss_fails_while_an_inconclusive_cohort_passes(self):
        loss = self.samples()
        for item in loss:
            if item["variant"] == "rillcache" and (item["workload"], item["pipeline"]) == ("ping", 1):
                item["rps"] = 99
        rows = gate.evaluate(loss)
        ping = next(r for r in rows if (r["workload"], r["pipeline"]) == ("ping", 1))
        self.assertFalse(ping["inconclusive"])
        self.assertTrue(ping["failed"])
        self.assertEqual("FAIL", ping["gate"])
        self.assertFalse(gate.gate_passed(rows))
        self.assertIn("1 resolved loss", gate.summary(rows))

        tied = self.samples()
        for item in tied:
            if (item["workload"], item["pipeline"]) != ("ping", 1):
                continue
            item["rps"] = {1: 100, 2: 120, 3: 120, 4: 100, 5: 100}[item["run"]] if item["variant"] == "rillcache" \
                else {1: 50, 2: 100, 3: 100, 4: 200, 5: 200}[item["run"]]
        rows = gate.evaluate(tied)
        self.assertTrue(gate.gate_passed(rows))
        self.assertIn("1 inconclusive interval", gate.summary(rows))

    @unittest.skipUnless(PAIRED, "protected base harness has no paired diagnostic yet")
    def test_paired_statistics_reject_incomplete_or_invalid_ratios(self):
        for bad in ([1.0] * (gate.RUNS - 1), [1.0] * (gate.RUNS + 1), [1.0, True, 1.0, 1.0, 1.0],
                    [1.0, 0, 1.0, 1.0, 1.0], [1.0, float("nan"), 1.0, 1.0, 1.0],
                    [1.0, float("inf"), 1.0, 1.0, 1.0]):
            with self.subTest(ratios=bad), self.assertRaises(ValueError):
                gate.paired_statistics(bad)

    def test_relocated_cohort_replays_and_corruptions_fail_closed(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            manifest = self.cohort_fixture(root)
            self.assertTrue(all(r["passed"] for r in gate.load_cohort(root)))
            tampers = [("complete", False), ("gate_passed", False), ("server_cpus", [0]),
                       ("runs", True), ("runs", gate.RUNS + 1), ("head_source", "invalid"),
                       ("order", []), ("evidence_sha256", {}), ("schema_version", 1),
                       ("duration_seconds", 1), ("warmup_requests", 1)]
            if PAIRED:
                tampers.append(("bootstrap", {"resamples": 1, "seed": 1}))
            for key, value in tampers:
                bad = copy.deepcopy(manifest)
                bad[key] = value
                gate.save(root / "manifest.json", bad)
                with self.subTest(key=key), self.assertRaises(ValueError): gate.load_cohort(root)
            gate.save(root / "manifest.json", manifest)
            first = root / manifest["order"][0] / "measured/stdout.log"
            original_csv = first.read_bytes()
            first.write_bytes(original_csv + b" ")
            with self.assertRaisesRegex(ValueError, "checksum"): gate.load_cohort(root)
            first.write_bytes(original_csv)
            (root / "summary.md").write_text("fabricated pass")
            with self.assertRaisesRegex(ValueError, "summary"): gate.load_cohort(root)

    def test_check_cli_passes_complete_wins_but_retains_complete_losses_and_fails(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            manifest = self.cohort_fixture(root)
            def check():
                return subprocess.run([sys.executable, str(HARNESS), "--check", str(root)],
                                      capture_output=True, text=True, timeout=15)
            self.assertEqual(0, check().returncode)
            samples = self.samples()
            for item in samples:
                if (item["workload"], item["pipeline"], item["variant"]) == ("ping", 1, "rillcache"):
                    item["rps"] = 99
                    d = root / gate.name_for(item["workload"], item["pipeline"], item["run"], item["variant"])
                    record = gate.read_json(d / "sample.json")
                    for phase in ("warmup", "measured"):
                        (d / phase / "stdout.log").write_text(csv_record("ping", 99))
                        record[phase]["rps"] = 99.0
                    gate.save(d / "sample.json", record)
                    for file in gate.RAW_FILES:
                        manifest["evidence_sha256"][f"{d.name}/{file}"] = gate.digest(d / file)
            manifest["gate_passed"] = False
            gate.save(root / "manifest.json", manifest)
            (root / "summary.md").write_text(gate.summary(gate.evaluate(samples)))
            result = check()
            self.assertEqual(1, result.returncode, result.stderr)
            self.assertIn("FAIL: 9/10", result.stdout.replace("**", ""))
            self.assertTrue(gate.read_json(root / "manifest.json")["complete"])
            (root / "manifest.json").write_text('{"complete": false}')
            self.assertNotEqual(0, check().returncode)

    def test_fewer_than_four_cpus_preserves_incomplete_manifest_without_spawning(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name) / "gate"
            args = [str(HARNESS)]
            for k in ("candidate", "valkey", "generator"):
                args += ["--" + k, "/not-used"]
            for k in ("base-source", "head-source", "candidate-source"):
                args += ["--" + k, "a" * 40]
            args += ["--valkey-version", "9.1.2", "--out", str(root)]
            with mock.patch.object(sys, "argv", args), mock.patch.object(os, "sched_getaffinity", return_value={0, 1}), \
                 mock.patch.object(gate.subprocess, "Popen") as popen:
                with self.assertRaisesRegex(ValueError, "four"):
                    gate.main()
                popen.assert_not_called()
            evidence = gate.read_json(root / "manifest.json")
            self.assertFalse(evidence["complete"])
            self.assertFalse(evidence["gate_passed"])
            with mock.patch.object(sys, "argv", args), self.assertRaisesRegex(ValueError, "already exists"):
                gate.main()

    def test_generator_failure_preserves_invalid_sample_and_cannot_pass(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name) / "sample"
            proc = mock.Mock(pid=47)
            @contextlib.contextmanager
            def server(*_args):
                yield proc, 1234
            def failed_generator(argv, directory, **_kwargs):
                directory.mkdir()
                gate.save(directory / "command.json", dict(argv=argv, exit_code=1))
            with mock.patch.object(gate, "owned_server", server), \
                 mock.patch.object(gate, "validate_dataset", return_value={}), \
                 mock.patch.object(gate, "process_stats", return_value={}), \
                 mock.patch.object(gate, "command", side_effect=failed_generator):
                with self.assertRaisesRegex(ValueError, "load generator failed"):
                    gate.sample({"rillcache": "/server", "generator": "/official"}, "rillcache", "ping", 1,
                                [0, 1, 2, 3], [0, 1, 2, 3], root)
            evidence = gate.read_json(root / "sample.json")
            self.assertFalse(evidence["valid"])
            self.assertNotIn("measured", evidence)

    def test_timeout_cleanup_reaps_owned_process_group(self):
        # Reuse the existing real-process timeout test helper, not a server or benchmark.
        with tempfile.TemporaryDirectory() as name:
            result = gate.command([sys.executable, "-c", "import time; time.sleep(20)"], Path(name), timeout=.03)
            self.assertTrue(result["timed_out"])
            self.assertNotEqual(0, result["exit_code"])


if __name__ == "__main__":
    unittest.main()
