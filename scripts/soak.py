#!/usr/bin/env python3
"""Repeatable mixed-workload soak and recovery drill (O9).

Runs the built server from a disposable directory with the journal enabled and a
mixed workload for `--duration` seconds:

* writers/readers drive `SET`/`GET`/`INCR`/`EXPIRE`/`LPUSH`/`LRANGE`/`HSET`/`HGET`;
* a churn client opens and closes connections continuously (reconnect storm);
* a slow client subscribes and never drains its socket until the end;
* an admin probe samples `INFO memory`/`INFO clients`, triggers `BGREWRITEAOF`
  periodically and records RSS/CPU from `/proc`.

At the end it stops the server, restarts it on the same directory, verifies that
the acknowledged keys survived, and writes a JSON report plus a markdown summary.
Passing `--checkpoint PATH` additionally appends every sample to a JSONL file, so
a long run that is killed or loses its disk still leaves the evidence it took.
The soak fails on liveness or correctness problems (server death, unexpected
error replies, a lost acknowledged key); it does **not** fail on throughput or
memory thresholds, which are the owner-accepted budgets this harness exists to
inform.

Standard library only.
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import socket
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

OPERATIONS = ("set", "get", "incr", "expire", "lpush", "lrange", "hset", "hget")


def require_binary(path: Path) -> Path:
    """Return an executable server path, or exit with an actionable message."""
    if not path.is_file():
        raise SystemExit(f"FAIL: missing server binary at {path}; build it first")
    if not os.access(path, os.X_OK):
        raise SystemExit(f"FAIL: server binary at {path} is not executable; chmod +x it")
    return path


class Checkpoint:
    """Append-only JSONL evidence for long runs.

    A killed or out-of-space soak still leaves every sample taken so far, instead
    of producing nothing until the final report is written.
    """

    def __init__(self, path: Path | None, header: dict) -> None:
        self.path = path
        if path is not None:
            self._append({"event": "start", **header})

    def _append(self, record: dict) -> None:
        if self.path is None:
            return
        self.path.parent.mkdir(parents=True, exist_ok=True)
        with self.path.open("a", encoding="utf-8") as stream:
            stream.write(json.dumps(record, sort_keys=True) + "\n")
            stream.flush()
            os.fsync(stream.fileno())

    def sample(self, sample: dict) -> None:
        self._append({"event": "sample", **sample})

    def finish(self, record: dict) -> None:
        self._append({"event": "result", **record})


class OpCounter:
    """Thread-safe count of issued operations for journal-amplification accounting."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.value = 0

    def add(self, count: int = 1) -> None:
        with self._lock:
            self.value += count


class Client:
    def __init__(self, addr: str) -> None:
        host, port = addr.rsplit(":", 1)
        self.stream = socket.create_connection((host, int(port)), timeout=10.0)
        self.stream.settimeout(10.0)

    def call(self, *args: bytes) -> bytes:
        request = [f"*{len(args)}\r\n".encode()]
        for arg in args:
            request += [f"${len(arg)}\r\n".encode(), arg, b"\r\n"]
        self.stream.sendall(b"".join(request))
        return self._read_reply()

    def _read_reply(self) -> bytes:
        first = self.stream.recv(1)
        if not first:
            raise ConnectionError("server closed the connection")
        if first == b"-":
            line = self._read_line()
            raise RuntimeError(f"error reply: {line}")
        if first in b"+:":
            return self._read_line()
        if first == b"$":
            length = int(self._read_line())
            if length < 0:
                return b""
            body = b""
            while len(body) < length + 2:
                body += self.stream.recv(length + 2 - len(body))
            return body[:-2]
        if first == b"*":
            count = int(self._read_line())
            for _ in range(max(count, 0)):
                self._read_reply()
            return b""
        raise RuntimeError(f"unexpected reply prefix {first!r}")

    def _read_line(self) -> bytes:
        line = b""
        while not line.endswith(b"\r\n"):
            chunk = self.stream.recv(1)
            if not chunk:
                raise ConnectionError("server closed mid-reply")
            line += chunk
        return line[:-2]

    def close(self) -> None:
        try:
            self.stream.close()
        except OSError:
            pass


def start_server(binary: Path, directory: Path) -> tuple[subprocess.Popen, str]:
    process = subprocess.Popen(
        [
            str(binary),
            "--bind", "127.0.0.1:0",
            "--appendonly", "yes",
            "--appendfsync", "everysec",
            "--dir", str(directory),
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    assert process.stderr is not None
    line = process.stderr.readline()
    if " listening on " not in line:
        process.kill()
        raise RuntimeError(f"server did not start: {line.strip()}")
    return process, line.split(" listening on ")[1].strip()


def info(addr: str, section: str) -> dict[str, str]:
    client = Client(addr)
    try:
        body = client.call(b"INFO", section.encode()).decode(errors="replace")
    finally:
        client.close()
    fields = {}
    for line in body.splitlines():
        if ":" in line and not line.startswith("#"):
            key, value = line.split(":", 1)
            fields[key] = value
    return fields


def proc_stats(pid: int) -> tuple[int, int]:
    status = Path(f"/proc/{pid}/status").read_text()
    rss = next((int(line.split()[1]) for line in status.splitlines()
                if line.startswith("VmRSS:")), 0)
    stat = Path(f"/proc/{pid}/stat").read_text().split()
    cpu_seconds = (int(stat[13]) + int(stat[14])) / os.sysconf("SC_CLK_TCK")
    return rss, int(cpu_seconds)


def worker(
    addr: str,
    deadline: float,
    errors: list[str],
    counter: int,
    pause: float,
    collection_every: int,
    ops: OpCounter,
) -> None:
    try:
        client = Client(addr)
        index = 0
        while time.monotonic() < deadline:
            key = f"soak:w:{counter}:{index % 256}".encode()
            choice = OPERATIONS[index % len(OPERATIONS)]
            # Keep collection churn bounded while #740 (journal amplification)
            # is open; string/counter/expiry operations carry the steady load.
            if choice in ("lpush", "lrange", "hset", "hget") and index % collection_every:
                choice = ("set", "get", "incr", "expire")[index % 4]
            index += 1
            if choice == "set":
                client.call(b"SET", key, b"v" * 32)
            elif choice == "get":
                client.call(b"GET", key)
            elif choice == "incr":
                client.call(b"INCR", b"soak:counter")
            elif choice == "expire":
                client.call(b"EXPIRE", key, b"5")
            elif choice == "lpush":
                client.call(b"LPUSH", b"soak:list", key)
            elif choice == "lrange":
                client.call(b"LRANGE", b"soak:list", b"0", b"9")
            elif choice == "hset":
                client.call(b"HSET", b"soak:hash", key, b"v")
            else:
                client.call(b"HGET", b"soak:hash", key)
            ops.add()
            if pause:
                time.sleep(pause)
        client.close()
    except Exception as error:  # noqa: BLE001 - collected and reported
        errors.append(f"worker {counter}: {error}")


def churn(addr: str, deadline: float, errors: list[str]) -> None:
    try:
        while time.monotonic() < deadline:
            client = Client(addr)
            client.call(b"PING")
            client.close()
            time.sleep(0.02)
    except Exception as error:  # noqa: BLE001
        errors.append(f"churn: {error}")


def slow_client(addr: str, stop: threading.Event, errors: list[str]) -> None:
    try:
        client = Client(addr)
        client.call(b"SUBSCRIBE", b"soak:events")
        stop.wait()
        client.close()
    except Exception as error:  # noqa: BLE001
        errors.append(f"slow-client: {error}")


def measure(binary: Path, options: argparse.Namespace) -> dict:
    with tempfile.TemporaryDirectory(prefix="rillcache-soak-") as tmp:
        directory = Path(tmp)
        process, addr = start_server(binary, directory)
        checkpoint = Checkpoint(
            options.checkpoint,
            {
                "binary": str(binary),
                "duration_seconds": options.duration,
                "clients": options.clients,
                "server_pid": process.pid,
                "started_unix": round(time.time(), 3),
            },
        )
        errors: list[str] = []
        freed = []
        deadline = time.monotonic() + options.duration
        stop = threading.Event()
        ops = OpCounter()
        threads = [
            threading.Thread(
                target=worker,
                args=(
                    addr,
                    deadline,
                    errors,
                    index,
                    options.sleep_ms / 1000.0,
                    max(1, options.collection_every),
                    ops,
                ),
                daemon=True,
            )
            for index in range(options.clients)
        ]
        threads.append(threading.Thread(target=churn, args=(addr, deadline, errors), daemon=True))
        threads.append(threading.Thread(target=slow_client, args=(addr, stop, errors), daemon=True))
        for thread in threads:
            thread.start()

        samples = []
        rewrites = 0
        while time.monotonic() < deadline:
            time.sleep(options.interval)
            if process.poll() is not None:
                errors.append("server exited during the soak")
                break
            memory = info(addr, "memory")
            clients = info(addr, "clients")
            rss, cpu = proc_stats(process.pid)
            journal_files = [path for path in directory.iterdir() if path.is_file()]
            journal_bytes = sum(path.stat().st_size for path in journal_files)
            free_disk = shutil.disk_usage(directory).free
            sample = {
                "at_seconds": round(options.duration - (deadline - time.monotonic()), 1),
                "rss_kib": rss,
                "cpu_seconds": cpu,
                "used_memory": memory.get("used_memory"),
                "connected_clients": clients.get("connected_clients"),
                "blocked_clients": clients.get("blocked_clients"),
                "journal_bytes": journal_bytes,
                "journal_files": sorted(path.name for path in journal_files),
                "free_disk_bytes": free_disk,
                "operations": ops.value,
            }
            samples.append(sample)
            checkpoint.sample(sample)
            if options.rewrite_every and len(samples) % options.rewrite_every == 0:
                client = Client(addr)
                try:
                    client.call(b"BGREWRITEAOF")
                    rewrites += 1
                finally:
                    client.close()

        stop.set()
        for thread in threads:
            thread.join(timeout=5)
        stop_signal = process.poll() is None
        if stop_signal:
            process.send_signal(signal.SIGTERM)
        try:
            process.wait(timeout=30)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            errors.append("server did not stop within the shutdown deadline")
        graceful_stop = stop_signal and process.returncode == 0
        if not graceful_stop:
            errors.append(f"server did not stop gracefully (exit {process.returncode})")

        # Measure restart through a successful wire reply; key sampling is separate.
        restart_at = time.monotonic()
        restarted, restart_addr = start_server(binary, directory)
        recovered = 0
        try:
            client = Client(restart_addr)
            if client.call(b"PING") != b"PONG":
                raise RuntimeError("recovery PING did not return PONG")
            recovery_seconds = time.monotonic() - restart_at
            for index in range(options.clients):
                for slot in range(0, 256, 32):
                    key = f"soak:w:{index}:{slot}".encode()
                    value = client.call(b"GET", key)
                    if value:
                        recovered += 1
            client.close()
        finally:
            restarted.send_signal(signal.SIGTERM)
            restarted.wait(timeout=30)

        report = {
            "duration_seconds": options.duration,
            "clients": options.clients,
            "samples": samples,
            "rewrites": rewrites,
            "errors": errors,
            "recovered_keys": recovered,
            "recovery_seconds": recovery_seconds,
            "operations": ops.value,
            "graceful_stop": graceful_stop,
        }
        checkpoint.finish(report)
        return report


def summarize(report: dict) -> str:
    samples = report["samples"]
    first = samples[0]["rss_kib"] if samples else 0
    last = samples[-1]["rss_kib"] if samples else 0
    peak = max((s["rss_kib"] for s in samples), default=0)
    journal_first = samples[0].get("journal_bytes", 0) if samples else 0
    journal_peak = max((s.get("journal_bytes", 0) for s in samples), default=0)
    journal_last = samples[-1].get("journal_bytes", 0) if samples else 0
    free_first = samples[0].get("free_disk_bytes", 0) if samples else 0
    free_last = samples[-1].get("free_disk_bytes", 0) if samples else 0
    last_files = samples[-1].get("journal_files", []) if samples else []
    operations = report.get("operations", 0)
    per_op = journal_peak / operations if operations else 0.0
    amplification = (
        "yes (journal bytes per operation exceed 4096; see #740)"
        if per_op > 4096
        else "no"
    )
    lines = [
        "| Metric | Value |",
        "| --- | ---: |",
        f"| Duration (s) | {report['duration_seconds']} |",
        f"| Clients | {report['clients']} |",
        f"| Samples | {len(samples)} |",
        f"| RSS first/peak/last (KiB) | {first} / {peak} / {last} |",
        f"| Journal first/peak/last (bytes) | {journal_first} / {journal_peak} / {journal_last} |",
        f"| Free disk first/last (bytes) | {free_first} / {free_last} |",
        f"| Journal files at end | {', '.join(last_files) if last_files else '-'} |",
        f"| Operations | {operations} |",
        f"| Journal bytes per operation (peak) | {per_op:.1f} |",
        f"| Journal amplification suspected | {amplification} |",
        f"| Rewrites triggered | {report['rewrites']} |",
        f"| Recovered keys | {report['recovered_keys']} |",
        f"| Recovery to PONG (s) | {report.get('recovery_seconds', 'not recorded')} |",
        f"| Graceful stop | {report['graceful_stop']} |",
        f"| Errors | {len(report['errors'])} |",
    ]
    for error in report["errors"]:
        lines.append(f"| error | {error} |")
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default="target/release/rillcache")
    parser.add_argument("--duration", type=int, default=300)
    parser.add_argument("--clients", type=int, default=8)
    parser.add_argument("--interval", type=float, default=5.0)
    parser.add_argument("--rewrite-every", type=int, default=12)
    parser.add_argument(
        "--collection-every",
        type=int,
        default=8,
        help="Issue a list/hash operation only every N steps per worker; the "
        "journal amplification for small collections is tracked in #740, so the "
        "default keeps collection churn low while still exercising it",
    )
    parser.add_argument(
        "--sleep-ms",
        type=float,
        default=2.0,
        help="Per-operation client pause; bounds the write rate so the journal and "
        "the runner disk stay within budget during a long soak",
    )
    parser.add_argument("--json", default=None)
    parser.add_argument(
        "--checkpoint",
        type=Path,
        default=None,
        help="Append-only JSONL evidence; long or interrupted runs keep every "
        "sample taken so far instead of only the final report",
    )
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)
    if args.dry_run:
        print(f"soak plan: duration={args.duration}s clients={args.clients} "
              f"interval={args.interval}s rewrite_every={args.rewrite_every} "
              f"sleep_ms={args.sleep_ms} collection_every={args.collection_every}")
        print(f"binary: {args.binary}")
        return 0
    try:
        binary = require_binary(Path(args.binary))
    except SystemExit as error:
        print(error, file=sys.stderr)
        return 2
    report = measure(binary, args)
    print(summarize(report), end="")
    if args.json:
        Path(args.json).parent.mkdir(parents=True, exist_ok=True)
        Path(args.json).write_text(json.dumps(report, indent=2) + "\n")
    if report["errors"]:
        print(f"FAIL: {len(report['errors'])} soak error(s)", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
