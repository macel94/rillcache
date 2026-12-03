"""Offline checks for the #897 dedicated diagnostic; never opens a socket."""

import argparse
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('probe', Path(__file__).with_name('tls-897-probe.py'))
probe = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(probe)


class SweepTests(unittest.TestCase):
    def test_schedule_balances_each_mode_and_count_over_repetitions(self):
        schedule = list(probe.schedule())
        self.assertEqual(len(schedule), 27)
        self.assertEqual(len(set(schedule)), 27)
        for n in probe.COUNTS:
            first_modes = [next(mode for rep, count, mode in schedule if rep == r and count == n)
                           for r in (1, 2, 3)]
            self.assertEqual(set(first_modes), set(probe.MODES))

    def test_rejects_short_run_rejected_clients_and_bad_payload(self):
        label, address = 'r1-tls', '127.0.0.1:1234'
        run = dict(run=1, operations=100, errors=0, seconds=44.9999,
                   operations_per_second=100 / 44.9999, p99_us=1024)
        record = dict(label=label, server=address, connections=32, tls=True, keys=10000,
                      value_bytes=1024, read_ratio=0.8, ttl_seconds=300, inflight=1,
                      warmup_seconds=15, run_seconds=45, clean=True, runs=[run])
        delta = dict(rejected_connections=0)
        self.assertEqual(probe.validate(record, label, address, 32, True, delta), run)
        for invalid, stats in ((dict(record, runs=[dict(run, seconds=5)]), delta),
                               (dict(record, tls=False), delta), (record, dict(rejected_connections=1)),
                               (dict(record, runs=[dict(run, operations_per_second=float('inf'))]), delta)):
            with self.subTest(invalid=invalid, stats=stats), self.assertRaises(ValueError):
                probe.validate(invalid, label, address, 32, True, stats)

    def test_medians_use_every_run_and_reject_duplicate_cells(self):
        rows = [dict(repetition=r, n=n, mode=mode,
                     operations_per_second=r * (100 if mode == 'tls' else 200),
                     p99_us=r * (40 if mode == 'tls' else 10)) for r, n, mode in probe.schedule()]
        summary = probe.group_results(rows)
        self.assertEqual(summary[2]['tls_vs_mixed-plain'], dict(operations_per_second=0.5, p99_us=4))
        with self.assertRaises(ValueError):
            probe.group_results(rows + rows[:1])
        with self.assertRaises(ValueError):
            probe.group_results(rows[1:])

    def test_missing_inputs_and_existing_output_fail_before_measuring(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            server, client, dotnet = (root / name for name in ('server', 'client', 'dotnet'))
            for path in (server, client, dotnet):
                path.write_bytes(b'x')
            dotnet.chmod(0o755)
            output = root / 'output'
            output.mkdir()
            args = argparse.Namespace(candidate=server, assembly=client, output=output,
                                      source='a' * 40, dotnet=str(dotnet),
                                      binary_sha256=probe.sha256(server),
                                      assembly_sha256=probe.sha256(client))
            with patch.object(probe, 'measure') as measure:
                with self.assertRaises(SystemExit) as raised:
                    probe.dedicated(args)
                measure.assert_not_called()
            self.assertIn('already exists', str(raised.exception))
            args.output = root / 'fresh'
            args.candidate = root / 'absent'
            with self.assertRaises(SystemExit):
                probe.dedicated(args)

    def test_failed_rows_remain_in_manifest_and_never_look_complete(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            server, client, output, dotnet = (
                root / name for name in ('server', 'client', 'output', 'dotnet'))
            server.write_bytes(b'server')
            client.write_bytes(b'client')
            dotnet.write_bytes(b'dotnet')
            args = argparse.Namespace(candidate=server, assembly=client, output=output, source='a' * 40,
                                      dotnet=str(dotnet), binary_sha256=probe.sha256(server),
                                      assembly_sha256=probe.sha256(client))
            results = [(dict(operations_per_second=100, p99_us=1000), {})] * 26 + [OSError('late failure')]
            with (patch.object(probe.subprocess, 'check_output', side_effect=['10.0.404', 'hardware']),
                  patch.object(probe, 'measure', side_effect=results) as measure,
                  self.assertRaises(SystemExit)):
                probe.dedicated(args)
            self.assertEqual(measure.call_count, 27)
            report = json.loads((output / 'manifest.json').read_text())
            self.assertFalse(report['complete'])
            self.assertEqual(len(report['results']), 26)
            self.assertEqual(len(report['failures']), 1)
            self.assertNotIn('medians', report)


if __name__ == '__main__':
    unittest.main()
