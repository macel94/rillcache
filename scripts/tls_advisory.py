#!/usr/bin/env python3
"""Bounded TLS-vs-plaintext advisory using the reply-validating Rust client.

Starts one disposable native server with both listeners, runs the same
``rillcache-bench`` workload over plaintext and TLS in an alternating order, and
records medians, p99, TLS/plain ratios, exact binary/source identity and a
one-direction syscall sample.  The thresholds are deliberately below the
observed 1 KiB and 16 KiB costs: this is a collapse detector, not a parity gate.

Exit 0 when every cohort is valid and above its predeclared ratio, 1 when a
cohort collapses or a run fails (all rows remain in the report), 2 on a harness
error.  No network service other than loopback is used.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_CERT = ROOT / "tests/fixtures/tls/server.crt"
DEFAULT_KEY = ROOT / "tests/fixtures/tls/server.key"
DEFAULT_CA = ROOT / "tests/fixtures/tls/ca.crt"
COHORTS = ((1024, 1), (1024, 16), (16384, 1), (16384, 16))
WORKLOADS = ("set", "get")
# Predeclared collapse thresholds for TLS/plaintext throughput.  The Rust client
# is faster than the .NET pilot on plaintext, so its observed TLS/plain ratios
# are lower; these thresholds detect the historical 8x collapse, not parity.
THRESHOLDS = {1024: 0.15, 16384: 0.15}
REQUESTS = {1: 20_000, 16: 200_000}
LISTEN_RE = re.compile(r"^rillcache (?!TLS 1\.3).* listening on 127\.0\.0\.1:(\d+)", re.M)
TLS_LISTEN_RE = re.compile(r"^rillcache TLS 1\.3 listening on 127\.0\.0\.1:(\d+)", re.M)


def digest(path: Path) -> str | None:
    try:
        return hashlib.sha256(path.read_bytes()).hexdigest()
    except OSError:
        return None


def identity(server: Path, bench: Path) -> dict:
    def output(*args: str) -> str | None:
        try:
            return subprocess.check_output(args, cwd=ROOT, text=True, stderr=subprocess.DEVNULL).strip()
        except (OSError, subprocess.CalledProcessError):
            return None

    return {
        "source_sha": output("git", "rev-parse", "HEAD"),
        "source_dirty": bool(output("git", "status", "--porcelain")),
        "rustc": output("rustc", "--version"),
        "server_sha256": digest(server),
        "bench_sha256": digest(bench),
        "uname": " ".join(platform.uname()),
        "nproc": os.cpu_count(),
        "affinity": sorted(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
    }


def parse_ports(log: Path, timeout: float = 15.0) -> tuple[int, int]:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        text = log.read_text(errors="replace") if log.exists() else ""
        plain = LISTEN_RE.search(text)
        tls = TLS_LISTEN_RE.search(text)
        if plain and tls:
            return int(plain.group(1)), int(tls.group(1))
        time.sleep(0.02)
    raise RuntimeError(f"server did not publish both listeners; log: {log}")


def wait_port(port: int, timeout: float = 15.0) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                return
        except OSError:
            time.sleep(0.02)
    raise RuntimeError(f"port {port} did not accept a connection")


def start_server(
    server: Path, cert: Path, key: Path, log: Path, *, prefix: list[str] | None = None,
    new_session: bool = False,
) -> subprocess.Popen:
    args = [
        str(server),
        "--bind", "127.0.0.1:0",
        "--tls-bind", "127.0.0.1:0",
        "--appendonly", "no",
        "--max-clients", "256",
        "--tls-cert-file", str(cert),
        "--tls-key-file", str(key),
    ]
    command = (prefix or []) + args
    process = subprocess.Popen(
        command, stdout=open(log, "wb"), stderr=subprocess.STDOUT,
        start_new_session=new_session,
    )
    try:
        ports = parse_ports(log)
        wait_port(ports[0])
        wait_port(ports[1])
    except Exception:
        stop(process)
        raise
    return process


def stop(process: subprocess.Popen, timeout: float = 15.0, *, group: bool = False) -> None:
    if process.poll() is not None:
        return
    if group:
        try:
            os.killpg(os.getpgid(process.pid), signal.SIGTERM)
        except OSError:
            process.send_signal(signal.SIGTERM)
    else:
        process.send_signal(signal.SIGTERM)
    try:
        process.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        if group:
            try:
                os.killpg(os.getpgid(process.pid), signal.SIGKILL)
            except OSError:
                process.kill()
        else:
            process.kill()
        process.wait()


def bench_command(
    bench: Path, port: int, *, transport: str, ca: Path, value: int, pipeline: int,
    workload: str, clients: int, requests: int, warmup: int = 100,
) -> list[str]:
    command = [
        str(bench),
        "--addr", f"127.0.0.1:{port}",
        "--label", f"tls-advisory-{transport}",
        "--requests", str(requests),
        "--clients", str(clients),
        "--pipeline", str(pipeline),
        "--keyspace", "1024",
        "--value-size", str(value),
        "--warmup", str(warmup),
        "--runs", "1",
        "--workload", workload,
    ]
    if transport == "tls":
        command += [
            "--tls",
            "--tls-ca-file", str(ca),
            "--tls-server-name", "localhost",
        ]
    return command


def run_bench(command: list[str], timeout: float) -> dict:
    result = subprocess.run(
        command, cwd=ROOT, capture_output=True, text=True, timeout=timeout, check=False,
    )
    if result.returncode != 0:
        raise RuntimeError(f"bench exited {result.returncode}: {result.stderr[-2000:]}")
    payload = json.loads(result.stdout)
    row = payload["results"][0]
    if row["requests"] <= 0 or row["ops_per_second"] <= 0 or row["batch_p99_us"] <= 0:
        raise RuntimeError("bench returned an invalid row")
    return {
        "ops_per_second": float(row["ops_per_second"]),
        "p99_us": float(row["batch_p99_us"]),
        "batches": int(row["batches"]),
        "transport": payload.get("transport"),
    }


def parse_strace(path: Path) -> dict:
    counts = {}
    if not path.exists():
        return counts
    for line in path.read_text(errors="replace").splitlines():
        parts = line.split()
        if len(parts) >= 5 and parts[-1] in ("sendto", "recvfrom"):
            try:
                counts[parts[-1]] = int(parts[3])
            except ValueError:
                continue
    return counts


def syscall_probe(
    server: Path, bench: Path, cert: Path, key: Path, ca: Path, workdir: Path,
    *, clients: int,
) -> dict:
    if shutil.which("strace") is None:
        return {"available": False, "reason": "strace not installed"}
    trace = workdir / "syscalls.strace"
    log = workdir / "syscalls-server.log"
    process = start_server(
        server, cert, key, log, prefix=["strace", "-f", "-c", "-o", str(trace)],
        new_session=True,
    )
    try:
        _, tls = parse_ports(log)
        # SET has no seed phase; 16 KiB/P1 exercises the inbound record path.
        command = bench_command(
            bench, tls, transport="tls", ca=ca, value=16384, pipeline=1,
            workload="set", clients=clients, requests=1000, warmup=0,
        )
        run_bench(command, timeout=90)
    finally:
        stop(process, timeout=20, group=True)
    counts = parse_strace(trace)
    return {
        "available": bool(counts),
        "requests": 1000,
        "sendto_calls": counts.get("sendto"),
        "recvfrom_calls": counts.get("recvfrom"),
        "sendto_per_op": (counts.get("sendto") or 0) / 1000 if counts else None,
        "recvfrom_per_op": (counts.get("recvfrom") or 0) / 1000 if counts else None,
        "note": "SET 16 KiB/P1; includes TLS handshake and startup traffic",
    }


def summarize(rows: list[dict]) -> dict:
    groups: dict[tuple, dict] = {}
    for row in rows:
        key = (row["workload"], row["value"], row["pipeline"])
        groups.setdefault(key, {"plain": [], "tls": []})
        if row.get("ops_per_second"):
            groups[key][row["transport"]].append(row["ops_per_second"])
    summary = []
    for (workload, value, pipeline), values in sorted(groups.items()):
        plain = statistics.median(values["plain"]) if values["plain"] else None
        tls = statistics.median(values["tls"]) if values["tls"] else None
        ratio = (tls / plain) if plain and tls else None
        threshold = THRESHOLDS[value]
        summary.append({
            "workload": workload,
            "value": value,
            "pipeline": pipeline,
            "plain_ops_per_second": plain,
            "tls_ops_per_second": tls,
            "ratio": ratio,
            "threshold": threshold,
            "pass": ratio is not None and ratio >= threshold,
        })
    return {"rows": summary, "passed": all(row["pass"] for row in summary)}


def markdown(identity_data: dict, rows: list[dict], sycalls: dict) -> str:
    summary = summarize(rows)
    lines = [
        "# TLS advisory (bounded)",
        "",
        f"Source `{identity_data.get('source_sha')}`; server `{identity_data.get('server_sha256')}`; "
        f"bench `{identity_data.get('bench_sha256')}`; {identity_data.get('uname')}; "
        f"affinity `{identity_data.get('affinity')}`.",
        "",
        "| Workload | Value | Pipeline | Plain ops/s | TLS ops/s | TLS/plain | Threshold | Result |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |",
    ]
    for row in summary["rows"]:
        lines.append(
            "| {workload} | {value} | {pipeline} | {plain} | {tls} | {ratio} | {threshold} | {result} |".format(
                workload=row["workload"], value=row["value"], pipeline=row["pipeline"],
                plain=f"{row['plain_ops_per_second']:.0f}" if row["plain_ops_per_second"] else "—",
                tls=f"{row['tls_ops_per_second']:.0f}" if row["tls_ops_per_second"] else "—",
                ratio=f"{row['ratio']:.3f}x" if row["ratio"] is not None else "—",
                threshold=f"{row['threshold']:.2f}x",
                result="PASS" if row["pass"] else "COLLAPSE",
            )
        )
    lines += [
        "",
        "Syscall sample: " + json.dumps(sycalls, sort_keys=True),
        "",
        "This is advisory evidence, not a required merge context or a universal TLS",
        "performance claim. Failures and invalid cohorts remain in the JSON artifact.",
    ]
    return "\n".join(lines) + "\n"


def self_test() -> None:
    assert parse_ports.__name__
    assert THRESHOLDS[1024] < 0.50 and THRESHOLDS[16384] < 0.50
    rows = [
        {"workload": "get", "value": 1024, "pipeline": 1, "transport": "plain", "ops_per_second": 100.0},
        {"workload": "get", "value": 1024, "pipeline": 1, "transport": "tls", "ops_per_second": 80.0},
    ]
    result = summarize(rows)
    assert result["passed"] and result["rows"][0]["ratio"] == 0.8
    rows[1]["ops_per_second"] = 10.0
    assert not summarize(rows)["passed"]
    command = bench_command(Path("bench"), 1234, transport="tls", ca=Path("ca"), value=1024, pipeline=1, workload="get", clients=1, requests=1)
    assert "--tls" in command and command[command.index("--tls-ca-file") + 1] == "ca"
    assert "--tls" not in bench_command(Path("bench"), 1234, transport="plain", ca=Path("ca"), value=1024, pipeline=1, workload="get", clients=1, requests=1)
    sample = Path("/tmp/tls-advisory-strace-sample")
    sample.write_text(" 1.00 1.0 1 2000 sendto\n 1.00 1.0 1 1000 recvfrom\n")
    assert parse_strace(sample) == {"sendto": 2000, "recvfrom": 1000}
    sample.unlink()
    print("tls_advisory self-test: ok")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--server", type=Path, default=ROOT / "target/release/rillcache")
    parser.add_argument("--bench", type=Path, default=ROOT / "target/release/rillcache-bench")
    parser.add_argument("--workdir", type=Path, default=Path("/tmp/rillcache-tls-advisory"))
    parser.add_argument("--cert", type=Path, default=DEFAULT_CERT)
    parser.add_argument("--key", type=Path, default=DEFAULT_KEY)
    parser.add_argument("--ca", type=Path, default=DEFAULT_CA)
    parser.add_argument("--clients", type=int, default=32)
    parser.add_argument("--repetitions", type=int, default=2)
    parser.add_argument("--json", type=Path)
    parser.add_argument("--markdown", type=Path)
    parser.add_argument("--no-strace", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)
    if args.self_test:
        self_test()
        return 0
    if not args.server.is_file() or not args.bench.is_file():
        parser.error("--server and --bench must point at built binaries")
    if not args.cert.is_file() or not args.key.is_file() or not args.ca.is_file():
        parser.error("--cert, --key and --ca must exist")
    args.workdir.mkdir(parents=True, exist_ok=True)
    identity_data = identity(args.server, args.bench)
    log = args.workdir / "server.log"
    server = start_server(args.server, args.cert, args.key, log)
    rows: list[dict] = []
    try:
        plain, tls = parse_ports(log)
        for value, pipeline in COHORTS:
            requests = REQUESTS[pipeline]
            for workload in WORKLOADS:
                for repetition in range(args.repetitions):
                    order = ("plain", "tls") if repetition % 2 == 0 else ("tls", "plain")
                    for transport in order:
                        port = tls if transport == "tls" else plain
                        command = bench_command(
                            args.bench, port, transport=transport, ca=args.ca, value=value,
                            pipeline=pipeline, workload=workload, clients=args.clients,
                            requests=requests,
                        )
                        try:
                            measured = run_bench(command, timeout=max(60, requests // 1000))
                            rows.append({"workload": workload, "value": value, "pipeline": pipeline, "transport": transport, **measured})
                        except (OSError, ValueError, RuntimeError, json.JSONDecodeError) as error:
                            rows.append({"workload": workload, "value": value, "pipeline": pipeline, "transport": transport, "error": str(error)})
        sycalls = {"available": False, "reason": "--no-strace"} if args.no_strace else syscall_probe(
            args.server, args.bench, args.cert, args.key, args.ca, args.workdir, clients=max(1, min(10, args.clients))
        )
    finally:
        stop(server)
    summary = summarize(rows)
    report = {"identity": identity_data, "rows": rows, "summary": summary, "syscalls": sycalls}
    if args.json:
        args.json.write_text(json.dumps(report, indent=2) + "\n")
    text = markdown(identity_data, rows, sycalls)
    if args.markdown:
        args.markdown.write_text(text)
    print(text, end="")
    return 0 if summary["passed"] and not any("error" in row for row in rows) else 1


if __name__ == "__main__":
    sys.exit(main())
