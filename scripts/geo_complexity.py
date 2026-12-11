#!/usr/bin/env python3
"""Measure GEOSEARCH/GEORADIUS scan cost at named member counts.

Starts one disposable release server on loopback, populates deterministic geo
keys, and records wall time, matching count and approximate RSS for radius, box
and polygon shapes. This measures the documented linear scan; it does not add a
native index or change command behavior.

Usage:
    python3 scripts/geo_complexity.py --server target/release/rillcache \
        --members 1000,10000,100000 --repetitions 10 \
        --json /tmp/geo.json --markdown /tmp/geo.md
"""

from __future__ import annotations

import argparse
import json
import os
import re
import signal
import socket
import statistics
import subprocess
import sys
import time
from pathlib import Path

LISTEN = re.compile(r"listening on 127\.0\.0\.1:(\d+)")


def command(*arguments: bytes | str) -> bytes:
    parts = [argument.encode() if isinstance(argument, str) else argument for argument in arguments]
    output = [f"*{len(parts)}\r\n".encode()]
    for part in parts:
        output.append(f"${len(part)}\r\n".encode())
        output.append(part)
        output.append(b"\r\n")
    return b"".join(output)


def read_line(stream) -> bytes:
    line = stream.readline()
    if not line:
        raise EOFError("server closed the connection")
    return line


def read_reply(stream):
    line = read_line(stream)
    kind = line[:1]
    if kind in (b"+", b"-", b":"):
        return line[1:-2]
    if kind == b"$":
        size = int(line[1:-2])
        if size < 0:
            return None
        body = stream.read(size + 2)
        if len(body) != size + 2:
            raise EOFError("truncated bulk reply")
        return body[:-2]
    if kind == b"*":
        count = int(line[1:-2])
        if count < 0:
            return None
        return [read_reply(stream) for _ in range(count)]
    raise ValueError(f"unexpected RESP reply: {line!r}")


def rss_bytes(pid: int) -> int | None:
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) * 1024
    except OSError:
        pass
    return None


def point(index: int) -> tuple[str, str]:
    # Deterministic 100 x 1000 grid within roughly +/-10 degrees.
    lon = -10.0 + (index % 1000) / 1000.0 * 20.0
    lat = -10.0 + (index // 1000) / 100.0 * 20.0
    return f"{lon:.6f}", f"{lat:.6f}"


def populate(stream, members: int) -> None:
    key = f"geo:{members}"
    batch = 500
    for start in range(0, members, batch):
        parts = [b"GEOADD", key.encode()]
        for index in range(start, min(start + batch, members)):
            lon, lat = point(index)
            parts.extend([lon.encode(), lat.encode(), f"p{index}".encode()])
        stream.write(command(*parts))
        stream.flush()
        reply = read_reply(stream)
        expected = str((len(parts) - 1) // 3).encode()
        if reply != expected:
            raise RuntimeError(f"GEOADD failed: {reply!r}")


def measured(stream, request: bytes, repetitions: int) -> dict:
    durations = []
    matches = 0
    for _ in range(repetitions):
        start = time.monotonic()
        stream.write(request)
        stream.flush()
        reply = read_reply(stream)
        durations.append(time.monotonic() - start)
        if not isinstance(reply, list):
            raise RuntimeError(f"search failed: {reply!r}")
        matches = len(reply)
    return {
        "median_ms": statistics.median(durations) * 1000.0,
        "max_ms": max(durations) * 1000.0,
        "matches": matches,
        "samples": len(durations),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--server", type=Path, default=Path("target/release/rillcache"))
    parser.add_argument("--members", default="1000,10000,100000")
    parser.add_argument("--repetitions", type=int, default=10)
    parser.add_argument("--json", type=Path)
    parser.add_argument("--markdown", type=Path)
    args = parser.parse_args(argv)
    members = sorted({int(value) for value in args.members.split(",") if value})
    if not members or members[0] < 1 or members[-1] > 1_000_000:
        parser.error("--members must be within 1..1000000")
    log = Path("/tmp/rillcache-geo-complexity.log")
    log.write_text("")
    process = subprocess.Popen(
        [str(args.server), "--bind", "127.0.0.1:0", "--appendonly", "no", "--max-clients", "16"],
        stdout=open(log, "wb"), stderr=subprocess.STDOUT,
    )
    try:
        for _ in range(500):
            match = LISTEN.search(log.read_text())
            if match:
                break
            if process.poll() is not None:
                raise RuntimeError(f"server exited: {log.read_text()}")
            time.sleep(0.02)
        else:
            raise RuntimeError("server startup timeout")
        port = int(match.group(1))
        with socket.create_connection(("127.0.0.1", port), timeout=10) as sock:
            stream = sock.makefile("rwb")
            baseline = rss_bytes(process.pid)
            rows = []
            for count in members:
                populate(stream, count)
                after = rss_bytes(process.pid)
                key = f"geo:{count}".encode()
                requests = {
                    "radius-small-count10": command(b"GEOSEARCH", key, b"FROMLONLAT", b"0", b"0", b"BYRADIUS", b"1", b"km", b"ASC", b"COUNT", b"10"),
                    "radius-all-count10": command(b"GEOSEARCH", key, b"FROMLONLAT", b"0", b"0", b"BYRADIUS", b"20000", b"km", b"ASC", b"COUNT", b"10"),
                    "radius-all-full": command(b"GEOSEARCH", key, b"FROMLONLAT", b"0", b"0", b"BYRADIUS", b"20000", b"km", b"ASC"),
                    "box-all-count10": command(b"GEOSEARCH", key, b"FROMLONLAT", b"0", b"0", b"BYBOX", b"4000", b"4000", b"km", b"ASC", b"COUNT", b"10"),
                    "polygon-all-count10": command(
                        b"GEOSEARCH", key, b"BYPOLYGON", b"4",
                        b"-20", b"-20", b"20", b"-20", b"20", b"20", b"-20", b"20",
                        b"ASC", b"COUNT", b"10",
                    ),
                    "legacy-radius-count10": command(b"GEORADIUS", key, b"0", b"0", b"20000", b"km", b"ASC", b"COUNT", b"10"),
                }
                for name, request in requests.items():
                    row = {"members": count, "shape": name, **measured(stream, request, args.repetitions)}
                    row["rss_bytes"] = after
                    rows.append(row)
                    print(f"{count} {name}: {row['median_ms']:.2f} ms median, {row['matches']} matches", file=sys.stderr)
            stream.close()
    finally:
        process.send_signal(signal.SIGTERM)
        try:
            process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
    report = {
        "server": str(args.server),
        "members": members,
        "repetitions": args.repetitions,
        "rss_baseline_bytes": baseline,
        "rows": rows,
    }
    if args.json:
        args.json.write_text(json.dumps(report, indent=2) + "\n")
    lines = [
        "# GEOSEARCH scan-cost measurement",
        "",
        f"Server: `{args.server}`. Repetitions: {args.repetitions}. Deterministic grid members.",
        "",
        "| Members | Shape | Median ms | Max ms | Matches | RSS bytes |",
        "| ---: | --- | ---: | ---: | ---: | ---: |",
    ]
    for row in rows:
        lines.append(
            f"| {row['members']} | {row['shape']} | {row['median_ms']:.2f} | {row['max_ms']:.2f} | "
            f"{row['matches']} | {row['rss_bytes'] or '—'} |"
        )
    text = "\n".join(lines) + "\n"
    if args.markdown:
        args.markdown.write_text(text)
    print(text, end="")
    return 0


if __name__ == "__main__":
    sys.exit(main())
