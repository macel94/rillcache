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


def measure(dotnet, label, n):
    prefix = OUT / f'{label}-{n}'
    log = prefix.with_suffix('.server.log')
    mixed = not label.endswith('plain-only')
    tls = label.endswith('-tls')
    args = ['target/release/rillcache', '--bind', '127.0.0.1:0', '--appendonly', 'no', '--max-clients', '512']
    if mixed:
        args += ['--tls-bind', '127.0.0.1:0', '--tls-cert-file', str(CERT), '--tls-key-file', str(KEY)]
    with log.open('wb') as stream, subprocess.Popen(args, stdout=stream, stderr=stream) as server:
        try:
            ports = addresses(server, log, mixed)
            with socket.create_connection(('127.0.0.1', ports[0]), timeout=5) as sock, sock.makefile('rwb') as control:
                before = info(control)
                cmd = [dotnet, str(CLIENT), '--benchmark', '--server', f'127.0.0.1:{ports[int(tls)]}',
                       '--label', label, '--connections', str(n), '--inflight', '1',
                       '--keys', '10000', '--value-bytes', '1024', '--ttl-seconds', '300',
                       '--warmup-seconds', '3', '--run-seconds', '8', '--runs', '1',
                       '--output', str(prefix.with_suffix('.json'))]
                if tls:
                    cmd += ['--tls-cert-fingerprint', FINGERPRINT]
                with prefix.with_suffix('.client.log').open('wb') as client_log:
                    result = subprocess.run(cmd, stdout=client_log, stderr=subprocess.STDOUT, timeout=90)
                after = info(control)
                delta = {key: after[key] - before[key] for key in ('total_connections_received', 'total_commands_processed', 'rejected_connections')}
                prefix.with_suffix('.meta.json').write_text(json.dumps({'argv': cmd, 'exit': result.returncode, 'stats_delta': delta}, indent=2) + '\n')
                result.check_returncode()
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
    for repetition, labels in enumerate((('plain-only', 'mixed-plain', 'tls'), ('tls', 'mixed-plain', 'plain-only')), start=1):
        for n in ((8, 16, 32) if repetition == 1 else (32, 16, 8)):
            for label in labels:
                try:
                    measure(sys.argv[1], f'r{repetition}-{label}', n)
                except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
                    print(label, n, repr(error), file=sys.stderr, flush=True)
                    failures.append((repetition, label, n))
    if failures:
        raise SystemExit(f'failed rows: {failures}')


if __name__ == '__main__':
    main()
