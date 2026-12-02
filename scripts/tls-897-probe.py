#!/usr/bin/env python3
"""Measure #897 on an existing host; never provisions hardware or sets a threshold."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import socket
import ssl
import statistics
import subprocess
import sys
import time


ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'evidence'
CERT = ROOT / 'tests/fixtures/tls/server.crt'
KEY = CERT.with_suffix('.key')
FINGERPRINT = hashlib.sha256(ssl.PEM_cert_to_DER_cert(CERT.read_text())).hexdigest()
CLIENT = ROOT / 'benchmarks/dotnet-pilot/bin/Release/net10.0/PilotChecks.dll'
MODES = ('plain-only', 'mixed-plain', 'tls')
COUNTS = (8, 16, 32)


def addresses(process, log, mixed):
    until = time.monotonic() + 10
    while process.poll() is None and time.monotonic() < until:
        ports = re.findall(r'listening on 127\.0\.0\.1:(\d+)', log.read_text())
        if len(ports) == 1 + mixed:
            return list(map(int, ports))
        time.sleep(0.02)
    raise RuntimeError(f'server failed startup: {log.read_text()}')


def info(control):
    control.write(b'*2\r\n$4\r\nINFO\r\n$5\r\nstats\r\n')
    control.flush()
    header = control.readline()
    if not header.startswith(b'$'):
        raise ValueError(f'bad INFO reply: {header!r}')
    data = control.read(int(header[1:]) + 2).decode('ascii')
    return {name: int(value) for name, value in re.findall(r'^(\w+):(\d+)\r?$', data, re.M)}


def measure(dotnet, label, n, binary, mode, *, output=OUT, assembly=CLIENT, expect_clean_stop=True):
    prefix = output / f'{label}-{n}'
    log = prefix.with_suffix('.server.log')
    mixed = mode != 'plain-only'
    tls = mode == 'tls'
    args = [str(binary), '--bind', '127.0.0.1:0', '--appendonly', 'no', '--max-clients', '512']
    if mixed:
        args += ['--tls-bind', '127.0.0.1:0', '--tls-cert-file', str(CERT), '--tls-key-file', str(KEY)]
    with log.open('wb') as stream, subprocess.Popen(args, stdout=stream, stderr=stream) as server:
        try:
            ports = addresses(server, log, mixed)
            with socket.create_connection(('127.0.0.1', ports[0]), timeout=5) as sock, sock.makefile('rwb') as control:
                samples = [dict(elapsed_seconds=0, **info(control))]
                address = f'127.0.0.1:{ports[int(tls)]}'
                cmd = [dotnet, str(assembly), '--benchmark', '--server', address,
                       '--label', label, '--connections', str(n), '--inflight', '1',
                       '--keys', '10000', '--value-bytes', '1024', '--ttl-seconds', '300',
                       '--warmup-seconds', '15', '--run-seconds', '45', '--runs', '1',
                       '--out', str(prefix.with_suffix('.json'))]
                if tls:
                    cmd += ['--tls-cert-fingerprint', FINGERPRINT]
                start = time.monotonic()
                with prefix.with_suffix('.client.log').open('wb') as client_log, subprocess.Popen(
                    cmd, stdout=client_log, stderr=subprocess.STDOUT,
                ) as client:
                    try:
                        while client.poll() is None:
                            try:
                                client.wait(timeout=5)
                            except subprocess.TimeoutExpired:
                                elapsed = time.monotonic() - start
                                if elapsed > 90:
                                    raise RuntimeError('client exceeded row deadline')
                                sample = dict(elapsed_seconds=elapsed, **info(control))
                                samples.append(sample)
                                with prefix.with_suffix('.samples.jsonl').open('a') as trace:
                                    trace.write(json.dumps(sample) + '\n')
                        samples.append(dict(elapsed_seconds=time.monotonic() - start, **info(control)))
                    finally:
                        if client.poll() is None:
                            client.kill()
                            client.wait()
                delta = {key: samples[-1][key] - samples[0][key] for key in ('total_connections_received', 'total_commands_processed', 'rejected_connections')}
                prefix.with_suffix('.meta.json').write_text(json.dumps({'argv': cmd, 'server_argv': args, 'exit': client.returncode, 'stats_delta': delta, 'samples': samples}, indent=2) + '\n')
                if client.returncode:
                    raise RuntimeError(f'client exit {client.returncode}')
                record = json.loads(prefix.with_suffix('.json').read_text())
                run = validate(record, label, address, n, tls, delta)
                print(label, n, f"{run['operations_per_second']:.0f} op/s", f"p99={run['p99_us']} us", delta, flush=True)
        finally:
            unexpected_exit = server.poll() is not None
            if not unexpected_exit:
                server.terminate()
            forced = False
            try:
                server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
                forced = True
            prefix.with_suffix('.exit').write_text(json.dumps({
                'returncode': server.returncode, 'forced': forced, 'exited_during_row': unexpected_exit,
            }) + '\n')
            if unexpected_exit or (expect_clean_stop and (forced or server.returncode)):
                raise RuntimeError(f'server did not shut down cleanly; see {log}')
    return run, delta


def validate(record, label, address, n, tls, delta):
    expected = dict(label=label, server=address, connections=n, tls=tls, keys=10000,
                    value_bytes=1024, read_ratio=0.8, ttl_seconds=300, inflight=1,
                    warmup_seconds=15, run_seconds=45, clean=True)
    if any(record.get(key) != value for key, value in expected.items()):
        raise ValueError(f'{label}: mismatched parameters or unclean client outcome')
    if len(record['runs']) != 1 or delta['rejected_connections'] != 0:
        raise ValueError(f'{label}: incomplete run or admission rejections')
    run = record['runs'][0]
    if (run['run'] != 1 or run['operations'] <= 0 or run['errors'] != 0
            or not math.isfinite(run['seconds']) or run['seconds'] < 44.990
            or not math.isfinite(run['operations_per_second']) or run['operations_per_second'] <= 0
            or not math.isfinite(run['p99_us']) or run['p99_us'] <= 0):
        raise ValueError(f'{label}: invalid measured result')
    return run


def hosted(dotnet):
    failures = []
    rows = [(8, 'base'), (8, 'candidate'), (16, 'candidate'), (16, 'base'),
            (32, 'base'), (32, 'candidate'), (32, 'candidate'), (32, 'base')]
    for index, (n, binary) in enumerate(rows, start=1):
        try:
            measure(dotnet, f'r{index}-{binary}-tls', n, OUT / 'binaries' / binary, 'tls',
                    expect_clean_stop=binary != 'base')
        except (OSError, KeyError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
            print(binary, n, repr(error), file=sys.stderr, flush=True)
            failures.append((index, n, binary))
    if failures:
        raise SystemExit(f'failed rows: {failures}')


def schedule():
    for repetition in range(3):
        counts = COUNTS[repetition:] + COUNTS[:repetition]
        for n in counts:
            for mode in MODES[repetition:] + MODES[:repetition]:
                yield repetition + 1, n, mode


def write_json(path, data):
    path.write_text(json.dumps(data, indent=2, allow_nan=False) + '\n')


def sha256(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def dedicated(args):
    candidate = args.candidate.resolve(strict=True)
    assembly = args.assembly.resolve(strict=True)
    if sha256(candidate) != args.binary_sha256 or sha256(assembly) != args.assembly_sha256:
        raise ValueError('server or client hash differs from the frozen build')
    sdk = subprocess.check_output([args.dotnet, '--version'], text=True, timeout=30).strip()
    if sdk != '10.0.404':
        raise ValueError(f'expected .NET SDK 10.0.404, got {sdk}')
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    plan = list(schedule())
    state = dict(complete=False, source=args.source, candidate=str(candidate), binary_sha256=args.binary_sha256,
                 assembly=str(assembly), assembly_sha256=args.assembly_sha256, sdk=sdk,
                 certificate_sha256=FINGERPRINT, host=socket.gethostname(), cpu_affinity=sorted(os.sched_getaffinity(0)),
                 plan=plan, results=[], failures=[])
    write_json(output / 'manifest.json', state)
    (output / 'environment.txt').write_text(subprocess.check_output(['lscpu'], text=True, timeout=30)
                                            + '\n' + ' '.join(os.uname()) + '\n')
    for repetition, n, mode in plan:
        label = f'r{repetition}-{mode}'
        if sha256(candidate) != args.binary_sha256 or sha256(assembly) != args.assembly_sha256:
            state['failures'].append(dict(label=label, n=n, error='binary or assembly changed'))
            write_json(output / 'manifest.json', state)
            break
        try:
            run, delta = measure(args.dotnet, label, n, candidate, mode, output=output, assembly=assembly)
            state['results'].append(dict(repetition=repetition, n=n, mode=mode, **run, stats_delta=delta))
        except (OSError, KeyError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
            state['failures'].append(dict(label=label, n=n, error=repr(error)))
            print(label, n, repr(error), file=sys.stderr, flush=True)
        write_json(output / 'manifest.json', state)
    if state['failures'] or len(state['results']) != len(plan):
        raise SystemExit('incomplete sweep; retain the manifest and raw logs')
    state['medians'] = group_results(state['results'])
    state['complete'] = True
    write_json(output / 'manifest.json', state)


def group_results(rows):
    summary = []
    for n in COUNTS:
        cell = {'multiplexers': n}
        for mode in MODES:
            matched = [row for row in rows if row['n'] == n and row['mode'] == mode]
            if sorted(row['repetition'] for row in matched) != [1, 2, 3]:
                raise ValueError(f'missing or duplicate repetitions: {n} {mode}')
            cell[mode] = {field: statistics.median(row[field] for row in matched)
                          for field in ('operations_per_second', 'p99_us')}
        for mode in ('plain-only', 'mixed-plain'):
            cell[f'tls_vs_{mode}'] = {field: cell['tls'][field] / cell[mode][field]
                                      for field in ('operations_per_second', 'p99_us')}
        summary.append(cell)
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('dotnet', help='path to the pinned dotnet executable')
    parser.add_argument('--candidate', type=Path, help='existing, frozen release binary for the 27-row sweep')
    parser.add_argument('--binary-sha256')
    parser.add_argument('--assembly-sha256')
    parser.add_argument('--assembly', type=Path, default=CLIENT)
    parser.add_argument('--source', help='full Git commit used to build the candidate')
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    if args.candidate is None:
        if any((args.binary_sha256, args.assembly_sha256, args.source, args.output)):
            parser.error('dedicated sweep arguments require --candidate')
        hosted(args.dotnet)
        return
    if (not args.output or not re.fullmatch(r'[0-9a-f]{40}', args.source or '')
            or not all(re.fullmatch(r'[0-9a-f]{64}', value or '')
                       for value in (args.binary_sha256, args.assembly_sha256))):
        parser.error('dedicated sweep requires --output, --source and both SHA-256 hashes')
    dedicated(args)


if __name__ == '__main__':
    main()
