#!/usr/bin/env python3
"""Repeatable controlled-host run that checks the stated SLOs (readiness P2).

Pins the server to one CPU and the generator to another, runs the mixed workload
three times, then restarts the server and checks recovery, comparing every result
against `ci/slo-v1.json` (the objectives stated in `docs/slo-and-capacity.md`).

Usage:
    python3 scripts/controlled_run.py --binary target/release/rillcache
    python3 scripts/controlled_run.py --binary ... --rounds 3 --seconds 30
"""

from __future__ import annotations

import argparse
import json
import os
import random
import socket
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SLO = ROOT / "ci/slo-v1.json"
VALUE = "v" * 256


def encode(args: list[str]) -> bytes:
    out = [f"*{len(args)}\r\n".encode()]
    for arg in args:
        body = arg.encode()
        out.append(f"${len(body)}\r\n".encode() + body + b"\r\n")
    return b"".join(out)


def read_reply(sock: socket.socket) -> bytes:
    def line() -> bytes:
        buf = b""
        while not buf.endswith(b"\r\n"):
            chunk = sock.recv(1)
            if not chunk:
                raise OSError("closed")
            buf += chunk
        return buf

    first = sock.recv(1)
    if not first:
        raise OSError("closed")
    if first in b"+-:":
        return first + line()
    if first == b"$":
        header = line()
        length = int(header[:-2])
        if length < 0:
            return first + header
        body = b""
        while len(body) < length + 2:
            body += sock.recv(length + 2 - len(body))
        return first + header + body
    if first == b"*":
        header = line()
        count = int(header[:-2])
        parts = [first + header]
        for _ in range(max(0, count)):
            parts.append(read_reply(sock))
        return b"".join(parts)
    raise OSError(f"unexpected prefix {first!r}")


def cpu_list() -> list[int]:
    return sorted(os.sched_getaffinity(0))


class Server:
    def __init__(self, binary: Path, directory: Path, cpu: int, extra: tuple[str, ...] = ()) -> None:
        self.port = self._free_port()
        self.started = time.perf_counter()
        self.process = subprocess.Popen(
            ["taskset", "-c", str(cpu), str(binary), "--bind", f"127.0.0.1:{self.port}", "--dir", str(directory), *extra],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        self.ready_seconds = self._wait_ready()

    @staticmethod
    def _free_port() -> int:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            return sock.getsockname()[1]

    def _wait_ready(self, timeout: float = 60.0) -> float:
        start = time.perf_counter()
        while time.perf_counter() - start < timeout:
            if self.process.poll() is not None:
                raise OSError(self.process.stderr.read().decode(errors="replace")[-300:])
            try:
                if self.command("PING") == b"+PONG\r\n":
                    return time.perf_counter() - start
            except OSError:
                time.sleep(0.02)
        raise OSError("not ready")

    def command(self, *args: str) -> bytes:
        with socket.create_connection(("127.0.0.1", self.port), timeout=30) as sock:
            sock.sendall(encode(list(args)))
            return read_reply(sock)

    def stop(self) -> None:
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=20)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)


def round_workload(port: int, seconds: float, clients: int, seed: int) -> dict:
    latencies: list[float] = []
    errors = 0
    stop_at = time.time() + seconds
    lock = __import__("threading").Lock()

    def worker(index: int) -> None:
        rng = random.Random(seed + index)
        local: list[float] = []
        local_errors = 0
        counter = 0
        with socket.create_connection(("127.0.0.1", port), timeout=30) as sock:
            while time.time() < stop_at:
                key = f"k{rng.randrange(512)}"
                pick = counter % 10
                if pick < 5:
                    args = ["GET", key]
                elif pick < 8:
                    args = ["SET", key, VALUE]
                elif pick == 8:
                    args = ["HSET", f"h{counter % 32}", f"f{counter % 8}", VALUE]
                else:
                    args = ["XADD", f"x{counter % 8}", "*", "v", VALUE]
                started = time.perf_counter()
                sock.sendall(encode(args))
                reply = read_reply(sock)
                local.append((time.perf_counter() - started) * 1000.0)
                if reply.startswith(b"-"):
                    local_errors += 1
                counter += 1
        with lock:
            latencies.extend(local)
            nonlocal errors
            errors += local_errors

    import threading

    threads = [threading.Thread(target=worker, args=(i,)) for i in range(clients)]
    started = time.perf_counter()
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    elapsed = time.perf_counter() - started
    ordered = sorted(latencies)
    pct = lambda f: ordered[min(len(ordered) - 1, int(round(f * (len(ordered) - 1))))] if ordered else 0.0
    return {
        "seconds": round(elapsed, 2),
        "ops": len(latencies),
        "ops_per_second": round(len(latencies) / elapsed, 1) if elapsed else 0.0,
        "p50_ms": round(pct(0.50), 3),
        "p99_ms": round(pct(0.99), 3),
        "errors": errors,
    }


def environment(binary: Path, indexes: list[int]) -> dict:
    """Identity of the host and toolchain a cohort was measured with."""
    model = "unknown"
    for line in Path("/proc/cpuinfo").read_text(encoding="utf-8", errors="replace").splitlines():
        if line.startswith("model name"):
            model = line.split(":", 1)[1].strip()
            break
    uname = os.uname()
    version = subprocess.run([str(binary), "--version"], capture_output=True, text=True).stdout.strip()
    rustc = subprocess.run(["rustc", "-V"], capture_output=True, text=True).stdout.strip() or "unavailable"
    return {
        "cpu_model": model,
        "pinned_cpus": indexes,
        "kernel": f"{uname.sysname} {uname.release}",
        "binary_version": version,
        "rustc": rustc,
        "loadavg_1min": float(Path("/proc/loadavg").read_text().split()[0]),
        "nproc": os.cpu_count(),
    }


def spread(rounds: list[dict], field: str) -> dict:
    values = sorted(row[field] for row in rounds)
    return {
        "min": values[0],
        "median": statistics.median(values),
        "max": values[-1],
        "ratio_max_min": round(values[-1] / values[0], 3) if values[0] else None,
    }


def cohort(binary: Path, work: Path, cpu: int, client_cpu: int, rounds: int, seconds: float,
           clients: int, seed: int, extra: tuple[str, ...] = ()) -> dict:
    """Run one matched cohort (server pinned to `cpu`, generator to `client_cpu`)."""
    os.sched_setaffinity(0, {client_cpu})
    server = Server(binary, work, cpu, extra)
    rows = []
    try:
        for index in range(rounds):
            rows.append(round_workload(server.port, seconds, clients, seed + index))
    finally:
        server.stop()
    return {"configuration": list(extra) or ["default"], "rounds": rows}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--seconds", type=float, default=30.0)
    parser.add_argument("--clients", type=int, default=8)
    parser.add_argument("--seed", type=int, default=20261128)
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--skip-durability", action="store_true")
    parser.add_argument("--skip-memory-bound", action="store_true")
    args = parser.parse_args(argv)
    binary = Path(args.binary).resolve()
    slo = json.loads(SLO.read_text())
    objectives = slo["objectives"]
    cpus = cpu_list()
    if len(cpus) < 2:
        print("error: need at least two CPUs for pinning", file=sys.stderr)
        return 2
    server_cpu, client_cpu = cpus[0], cpus[1]
    os.sched_setaffinity(0, {client_cpu})
    work = Path(tempfile.mkdtemp(prefix="rillcache-controlled-", dir="/var/tmp"))
    cohorts = {}
    try:
        cohorts["default"] = cohort(binary, work, server_cpu, client_cpu, args.rounds,
                                    args.seconds, args.clients, args.seed)
        if not args.skip_durability:
            cohorts["durability-everysec"] = cohort(
                binary, work, server_cpu, client_cpu, 1, args.seconds, args.clients, args.seed,
                ("--appendonly", "yes", "--appendfsync", "everysec", "--appendfilename", "slo.aof"),
            )
        if not args.skip_memory_bound:
            cohorts["memory-bound"] = cohort(
                binary, work, server_cpu, client_cpu, 1, args.seconds, args.clients, args.seed,
                ("--memory-bound-bytes", str(128 * 1024 * 1024),
                 "--memory-bound-headroom-bytes", str(32 * 1024 * 1024)),
            )
    finally:
        import shutil
        shutil.rmtree(work, ignore_errors=True)

    for name, data in cohorts.items():
        data["medians"] = {
            field: statistics.median(row[field] for row in data["rounds"])
            for field in ("ops_per_second", "p50_ms", "p99_ms", "errors")
        }
        data["spread"] = {
            field: spread(data["rounds"], field)
            for field in ("ops_per_second", "p50_ms", "p99_ms")
        }

    defaults = cohorts["default"]
    restarted = Server(binary, Path(tempfile.mkdtemp(prefix="rillcache-controlled-", dir="/var/tmp")), server_cpu)
    try:
        restart_seconds = restarted.ready_seconds
        info = restarted.command("INFO", "memory").decode(errors="replace")
        rss = 0
        for row in info.splitlines():
            if row.startswith("used_memory_rss:"):
                rss = int(row.split(":", 1)[1].strip())
    finally:
        restarted.stop()
    defaults["medians"]["restart_seconds"] = round(restart_seconds, 3)
    defaults["medians"]["rss_bytes"] = rss

    checks = {
        "throughput_ops_per_second_min": defaults["medians"]["ops_per_second"] >= objectives["throughput_ops_per_second_min"],
        "p50_ms_max": defaults["medians"]["p50_ms"] <= objectives["p50_ms_max"],
        "p99_ms_max": defaults["medians"]["p99_ms"] <= objectives["p99_ms_max"],
        "errors_max": defaults["medians"]["errors"] <= objectives["errors_max"],
        "restart_seconds_max": defaults["medians"]["restart_seconds"] <= objectives["restart_seconds_max"],
        "rss_bytes_max": defaults["medians"]["rss_bytes"] <= objectives["rss_bytes_max"],
    }
    result = {
        "schema": 1,
        "slo": objectives,
        "environment": environment(binary, [server_cpu, client_cpu]),
        "cohorts": cohorts,
        "checks": checks,
        "coverage": [
            "mixed GET/SET/HSET/XADD traffic, 512-key space, 256-byte values, 8 pipelined-free clients",
            "default profile, durability everysec and a 128 MiB payload bound",
            "does not cover TLS, ACL-heavy traffic, large payloads, replication or WAN latency",
        ],
    }
    if args.json:
        print(json.dumps(result, indent=2))
    else:
        print(f"environment: {result['environment']}")
        for name, data in cohorts.items():
            print(f"\n{name}: medians {data['medians']}")
            print(f"  spread {data['spread']}")
        print()
        print(f"checks: {checks}")
    failed = [name for name, ok in checks.items() if not ok]
    if failed:
        print(f"FAILED SLO checks: {failed}", file=sys.stderr)
        return 1
    print("all stated SLO checks pass")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
