#!/usr/bin/env python3
"""Branch-only advisory #897 reproduction. No throughput threshold or cloud rental."""

import hashlib
import json
from pathlib import Path
import re
import socket
import ssl
import subprocess
import sys
import time


OUT = Path('evidence')
CERT = Path('tests/fixtures/tls/server.crt')
KEY = CERT.with_suffix('.key')
FINGERPRINT = hashlib.sha256(ssl.PEM_cert_to_DER_cert(CERT.read_text())).hexdigest()
CLIENT = Path('benchmarks/dotnet-pilot/bin/Release/net10.0/PilotChecks.dll')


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


def measure(dotnet, label, n, idle_ms):
    prefix = OUT / f'{label}-{n}'
    log = prefix.with_suffix('.server.log')
    mixed = not label.endswith('plain-only')
    tls = label.endswith('-tls')
    args = ['target/release/rillcache', '--bind', '127.0.0.1:0', '--appendonly', 'no', '--max-clients', '512',
            '--idle-timeout-ms', str(idle_ms)]
    if mixed:
        args += ['--tls-bind', '127.0.0.1:0', '--tls-cert-file', str(CERT), '--tls-key-file', str(KEY)]
    with log.open('wb') as stream, subprocess.Popen(args, stdout=stream, stderr=stream) as server:
        try:
            ports = addresses(server, log, mixed)
            with socket.create_connection(('127.0.0.1', ports[0]), timeout=5) as sock, sock.makefile('rwb') as control:
                samples = [dict(elapsed_seconds=0, **info(control))]
                cmd = [dotnet, str(CLIENT), '--benchmark', '--server', f'127.0.0.1:{ports[int(tls)]}',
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
                run = json.loads(prefix.with_suffix('.json').read_text())['runs'][0]
                print(label, n, f"{run['operations_per_second']:.0f} op/s", f"p99={run['p99_us']} us", delta, flush=True)
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()
                    raise


def main():
    failures = []
    rows = [('tls', 8, 30000), ('tls', 8, 120000), ('tls', 32, 120000),
            ('tls', 32, 30000), ('mixed-plain', 32, 30000), ('mixed-plain', 32, 120000),
            ('tls', 32, 30000), ('tls', 32, 120000)]
    for index, (label, n, idle_ms) in enumerate(rows, start=1):
        try:
            measure(sys.argv[1], f'r{index}-idle{idle_ms}-{label}', n, idle_ms)
        except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
            print(label, n, repr(error), file=sys.stderr, flush=True)
            failures.append((index, label, n, idle_ms))
    if failures:
        raise SystemExit(f'failed rows: {failures}')


if __name__ == '__main__':
    main()
