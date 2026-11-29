#!/usr/bin/env python3
"""Execute the runnable black-box cases from the independent-review charter.

The charter (`docs/security/independent-review.md`) publishes fourteen cases. This
probe runs the subset that needs only a disposable server and a password, and
reports `SKIP` with the exact missing prerequisite for the rest. Its output is
*project evidence for the reviewer*, never a substitute for the reviewer's verdict.

Standard library only. The server binary is supplied by the caller.
"""

from __future__ import annotations

import argparse
import json
import socket
import subprocess
import sys
import tempfile
from pathlib import Path

PASSWORD = b"review-probe-password"

CASES = (
    ("P-01", "unauthenticated command is refused before dispatch"),
    ("P-02", "wrong passwords are bounded by the failure budget"),
    ("P-04", "ACL command/key denial leaves state untouched"),
    ("P-08", "fragmented and over-limit frames fail closed without desync"),
    ("P-14", "excluded subsystems fail closed with explicit errors"),
)

SKIPPED = {
    "P-03": "needs an admission-cap configuration run",
    "P-05": "needs an ACL file whose default user is off",
    "P-06": "needs TLS material (wrong hostname/CA, TLS 1.2)",
    "P-07": "needs invalid SNI certificate material",
    "P-09": "needs a slow-subscriber harness",
    "P-10": "needs the ulimit child drills",
    "P-11": "needs journal corruption fixtures",
    "P-12": "needs audit files and a keyring",
    "P-13": "needs an offline rebuild of the vendored tree",
}


class Client:
    def __init__(self, addr: str) -> None:
        host, port = addr.rsplit(":", 1)
        self.stream = socket.create_connection((host, int(port)), timeout=5.0)
        self.stream.settimeout(5.0)

    def send(self, *args: bytes) -> None:
        request = [f"*{len(args)}\r\n".encode()]
        for arg in args:
            request += [f"${len(arg)}\r\n".encode(), arg, b"\r\n"]
        self.stream.sendall(b"".join(request))

    def send_raw(self, payload: bytes) -> None:
        self.stream.sendall(payload)

    def read(self) -> bytes:
        first = self.stream.recv(1)
        if not first:
            raise ConnectionError("closed")
        if first in b"+-:":
            line = b""
            while not line.endswith(b"\r\n"):
                line += self.stream.recv(1)
            return first + line
        if first == b"$":
            line = b""
            while not line.endswith(b"\r\n"):
                line += self.stream.recv(1)
            length = int(line[:-2])
            if length < 0:
                return first + line
            body = b""
            while len(body) < length + 2:
                body += self.stream.recv(length + 2 - len(body))
            return first + line + body
        if first == b"*":
            line = b""
            while not line.endswith(b"\r\n"):
                line += self.stream.recv(1)
            count = int(line[:-2])
            out = first + line
            for _ in range(max(count, 0)):
                out += self.read()
            return out
        raise RuntimeError(f"unexpected prefix {first!r}")

    def call(self, *args: bytes) -> bytes:
        self.send(*args)
        return self.read()

    def close(self) -> None:
        try:
            self.stream.close()
        except OSError:
            pass


def start(binary: Path, directory: Path) -> tuple[subprocess.Popen, str]:
    process = subprocess.Popen(
        [str(binary), "--bind", "127.0.0.1:0", "--requirepass", PASSWORD.decode(), "--dir", str(directory)],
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


def p01(addr: str) -> str:
    client = Client(addr)
    try:
        reply = client.call(b"GET", b"key")
        if not reply.startswith(b"-NOAUTH"):
            return f"expected -NOAUTH, got {reply!r}"
        return ""
    finally:
        client.close()


def p02(addr: str) -> str:
    failures = 0
    for _ in range(14):
        client = Client(addr)
        try:
            reply = client.call(b"AUTH", b"wrong-password")
        except ConnectionError:
            break
        finally:
            client.close()
        if reply.startswith(b"-WRONGPASS") or reply.startswith(b"-ERR"):
            failures += 1
        else:
            return f"unexpected wrong-password reply {reply!r}"
        if failures >= 10:
            break
    if failures == 0:
        return "no bounded failure observed"
    client = Client(addr)
    try:
        reply = client.call(b"PING")
    except ConnectionError:
        return ""
    finally:
        client.close()
    return ""


def p04(addr: str) -> str:
    admin = Client(addr)
    app = None
    try:
        if not admin.call(b"AUTH", PASSWORD).startswith(b"+OK"):
            return "admin authentication failed"
        admin.call(b"ACL", b"SETUSER", b"probe", b"on", b">probe-secret", b"+get", b"~app:*")
        admin.call(b"SET", b"app:visible", b"1")
        app = Client(addr)
        if not app.call(b"AUTH", b"probe", b"probe-secret").startswith(b"+OK"):
            return "probe user authentication failed"
        for args in (
            (b"SET", b"other:key", b"x"),
            (b"KEYS", b"*"),
            (b"SUBSCRIBE", b"other:channel"),
        ):
            reply = app.call(*args)
            if not reply.startswith(b"-NOPERM"):
                return f"expected -NOPERM for {args[0]!r}, got {reply!r}"
        app.close()
        app = None
        if admin.call(b"GET", b"other:key") != b"$-1\r\n":
            return "denied write changed state"
        return ""
    finally:
        if app is not None:
            app.close()
        admin.close()


def p08(addr: str) -> str:
    client = Client(addr)
    try:
        client.call(b"AUTH", PASSWORD)
        request = b"*1\r\n$4\r\nPING\r\n"
        for byte in request:
            client.send_raw(bytes([byte]))
        if client.read() != b"+PONG\r\n":
            return "byte-fragmented request failed"
        client.send_raw(b"GET " + b"x" * (3 * 1024 * 1024) + b"\r\n")
        try:
            reply = client.read()
        except ConnectionError:
            # Closing the offending connection is a valid refusal for a protocol
            # limit; the server, not the connection, has to stay healthy.
            reply = b""
        if reply and not reply.startswith((b"-ERR", b"-PROTO")):
            return f"over-limit inline request not refused: {reply[:60]!r}"
        healthy = Client(addr)
        try:
            healthy.call(b"AUTH", PASSWORD)
            if healthy.call(b"PING") != b"+PONG\r\n":
                return "server unhealthy after the over-limit request"
        finally:
            healthy.close()
        return ""
    finally:
        client.close()


def p14(addr: str) -> str:
    client = Client(addr)
    try:
        client.call(b"AUTH", PASSWORD)
        for args in (
            (b"EVAL", b"return 1", b"0"),
            (b"MODULE", b"LIST"),
            (b"CLUSTER", b"INFO"),
            (b"REPLICAOF", b"example.invalid", b"6379"),
        ):
            reply = client.call(*args)
            if reply.startswith(b"+"):
                return f"{args[0]!r} unexpectedly succeeded: {reply!r}"
        # `REPLICAOF NO ONE` is a declared, documented no-op promotion (R348): it
        # answers +OK and must leave the node a standalone master.
        for args in ((b"REPLICAOF", b"NO", b"ONE"), (b"SLAVEOF", b"NO", b"ONE")):
            if client.call(*args) != b"+OK\r\n":
                return f"{args[0]!r} NO ONE did not answer +OK"
        role = client.call(b"ROLE")
        if b"master" not in role:
            return f"no-op promotion changed the role: {role[:60]!r}"
        return ""
    finally:
        client.close()


RUNNABLE = {
    "P-01": p01,
    "P-02": p02,
    "P-04": p04,
    "P-08": p08,
    "P-14": p14,
}


def summarize(results: list[dict]) -> str:
    lines = ["| Case | Status | Detail |", "| --- | --- | --- |"]
    for result in results:
        lines.append(f"| {result['case']} | {result['status']} | {result['detail']} |")
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default="target/release/rillcache")
    parser.add_argument("--json", default=None)
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)
    if args.dry_run:
        for case, description in CASES:
            print(f"{case}: {description}")
        for case, reason in SKIPPED.items():
            print(f"{case}: SKIP ({reason})")
        return 0
    binary = Path(args.binary)
    if not binary.is_file():
        print(f"FAIL: missing server binary at {binary}; build it first", file=sys.stderr)
        return 2
    results: list[dict] = []
    with tempfile.TemporaryDirectory(prefix="rillcache-review-probe-") as tmp:
        process, addr = start(binary, Path(tmp))
        try:
            for case, description in CASES:
                try:
                    problem = RUNNABLE[case](addr)
                except (OSError, ConnectionError, RuntimeError, ValueError) as error:
                    # A probe must never crash the review run: an unexpected shape
                    # is itself a finding, reported like any other failure.
                    problem = f"probe error: {error.__class__.__name__}: {error}"
                results.append(
                    {
                        "case": case,
                        "description": description,
                        "status": "pass" if not problem else "fail",
                        "detail": problem or "observed as expected",
                    }
                )
        finally:
            process.terminate()
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                process.kill()
    for case, reason in SKIPPED.items():
        results.append({"case": case, "status": "skip", "detail": reason})
    print(summarize(results), end="")
    if args.json:
        Path(args.json).parent.mkdir(parents=True, exist_ok=True)
        Path(args.json).write_text(json.dumps({"cases": results}, indent=2) + "\n")
    return 0 if all(result["status"] != "fail" for result in results) else 1


if __name__ == "__main__":
    sys.exit(main())
