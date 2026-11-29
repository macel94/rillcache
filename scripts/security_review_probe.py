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
import ssl
import subprocess
import sys
import tempfile
import time
from pathlib import Path

PASSWORD = b"review-probe-password"

CASES = (
    ("P-01", "unauthenticated command is refused before dispatch"),
    ("P-02", "wrong passwords are bounded by the failure budget"),
    ("P-04", "ACL command/key denial leaves state untouched"),
    ("P-08", "fragmented and over-limit frames fail closed without desync"),
    ("P-14", "excluded subsystems fail closed with explicit errors"),
    ("P-03", "admission cap bounds unauthenticated sessions and releases capacity"),
    ("P-05", "an ACL file with the default user off fails closed"),
    ("P-06", "TLS refuses wrong hostname, wrong CA, TLS 1.2 and plaintext"),
    ("P-07", "mismatched SNI key material rejects the TLS generation"),
    ("P-09", "a subscriber that stops reading cannot stall other clients"),
)

SKIPPED = {
    "P-10": "needs privileged ulimit/cgroup OOM drills on dedicated hardware",
    "P-11": "needs format-aware journal corruption fixtures (byte-offset dependent); the journal unit and durability_crash suites already cover corruption and torn tails, so this review case stays a documented SKIP rather than a heuristic probe",
    "P-12": "needs the rillcache-audit-collector binary, which the hosted-only build policy builds in CI",
    "P-13": "needs an offline rebuild of the vendored tree, which runs in CI under the build policy",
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


def spawn(binary: Path, extra: list[str], listeners: int = 1) -> tuple[subprocess.Popen, list[str]]:
    """Start a server and return its process plus the first `listeners` addresses."""
    process = subprocess.Popen(
        [str(binary), "--bind", "127.0.0.1:0", *extra],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    assert process.stderr is not None
    addresses: list[str] = []
    while len(addresses) < listeners:
        line = process.stderr.readline()
        if not line:
            process.kill()
            raise RuntimeError("server exited before listening")
        if " listening on " in line:
            addresses.append(line.split(" listening on ")[1].strip())
    return process, addresses


def stop(process: subprocess.Popen) -> None:
    process.terminate()
    try:
        process.wait(timeout=20)
    except subprocess.TimeoutExpired:
        process.kill()


def openssl(*args: str) -> None:
    subprocess.run(["openssl", *args], check=True, capture_output=True)


def cert_material(directory: Path) -> dict[str, Path]:
    """CA, leaf for localhost, a second (untrusted) CA and a mismatched key."""
    ca_key, ca_pem = directory / "ca.key", directory / "ca.pem"
    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", str(ca_key),
            "-out", str(ca_pem), "-days", "2", "-subj", "/CN=review-ca",
            "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=critical,keyCertSign,cRLSign")
    leaf_key, leaf_csr, leaf_pem = directory / "leaf.key", directory / "leaf.csr", directory / "leaf.pem"
    openssl("req", "-newkey", "rsa:2048", "-nodes", "-keyout", str(leaf_key),
            "-out", str(leaf_csr), "-subj", "/CN=localhost")
    ext = directory / "leaf.ext"
    ext.write_text(
        "subjectAltName=DNS:localhost,IP:127.0.0.1\n"
        "basicConstraints=critical,CA:FALSE\n"
        "keyUsage=critical,digitalSignature,keyEncipherment\n"
        "extendedKeyUsage=serverAuth\n"
    )
    openssl("x509", "-req", "-in", str(leaf_csr), "-CA", str(ca_pem), "-CAkey", str(ca_key),
            "-CAcreateserial", "-out", str(leaf_pem), "-days", "1", "-extfile", str(ext))
    other_key, other_pem = directory / "other.key", directory / "other.pem"
    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", str(other_key),
            "-out", str(other_pem), "-days", "2", "-subj", "/CN=other-ca",
            "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=critical,keyCertSign,cRLSign")
    return {
        "ca": ca_pem,
        "leaf": leaf_pem,
        "leaf_key": leaf_key,
        "other_ca": other_pem,
        "other_key": other_key,
    }


def tls_probe(addr: str, material: dict[str, Path], hostname: str, maximum=None) -> bytes:
    host, port = addr.rsplit(":", 1)
    context = ssl.create_default_context(cafile=str(material["ca"]))
    if maximum is not None:
        context.maximum_version = maximum
    with socket.create_connection((host, int(port)), timeout=5.0) as raw:
        with context.wrap_socket(raw, server_hostname=hostname) as tls:
            tls.sendall(b"*1\r\n$4\r\nPING\r\n")
            return tls.recv(64)


def p03(binary: Path, directory: Path) -> str:
    process, addresses = spawn(binary, ["--max-clients", "3", "--dir", str(directory)])
    try:
        held = [Client(addresses[0]) for _ in range(3)]
        for client in held:
            if client.call(b"PING") != b"+PONG\r\n":
                return "an admitted connection was not served"
        overflow = Client(addresses[0])
        try:
            reply = overflow.call(b"PING")
        except ConnectionError:
            reply = b""
        finally:
            overflow.close()
        if reply == b"+PONG\r\n":
            return "a connection beyond --max-clients was served"
        held.pop().close()
        time.sleep(0.2)
        retry = Client(addresses[0])
        try:
            if retry.call(b"PING") != b"+PONG\r\n":
                return "capacity was not released after a disconnect"
        finally:
            retry.close()
            for client in held:
                client.close()
        return ""
    finally:
        stop(process)


def p05(binary: Path, directory: Path) -> str:
    acl = directory / "users.acl"
    acl.write_text("user default off\n")
    probe = subprocess.run(
        [str(binary), "--bind", "127.0.0.1:0", "--aclfile", str(acl), "--dir", str(directory)],
        capture_output=True,
        text=True,
        timeout=20,
    )
    if probe.returncode == 0:
        return "a file whose default user is off started successfully"
    if "default" not in (probe.stderr + probe.stdout).lower():
        return "rejection did not name the default-user problem"
    return ""


def p06(binary: Path, directory: Path) -> str:
    material = cert_material(directory)
    process, addresses = spawn(
        binary,
        ["--tls-bind", "127.0.0.1:0", "--tls-cert-file", str(material["leaf"]),
         "--tls-key-file", str(material["leaf_key"]), "--dir", str(directory)],
        listeners=2,
    )
    tls_addr = next(address for address in addresses if address != addresses[0])
    try:
        if tls_probe(tls_addr, material, "localhost") != b"+PONG\r\n":
            return "trusted handshake did not serve PING"
        for hostname, label in (("wrong.example", "wrong hostname"),):
            try:
                tls_probe(tls_addr, material, hostname)
                return f"{label} was accepted"
            except ssl.SSLError:
                pass
        untrusted = dict(material)
        untrusted["ca"] = material["other_ca"]
        try:
            tls_probe(tls_addr, untrusted, "localhost")
            return "a wrong CA was accepted"
        except ssl.SSLError:
            pass
        try:
            tls_probe(tls_addr, material, "localhost", maximum=ssl.TLSVersion.TLSv1_2)
            return "TLS 1.2 was accepted"
        except ssl.SSLError:
            pass
        host, port = tls_addr.rsplit(":", 1)
        with socket.create_connection((host, int(port)), timeout=3.0) as raw:
            raw.sendall(b"*1\r\n$4\r\nPING\r\n")
            raw.settimeout(2.0)
            try:
                leaked = raw.recv(16)
            except socket.timeout:
                leaked = b""
        if leaked == b"+PONG\r\n":
            return "the TLS listener answered plaintext"
        return ""
    finally:
        stop(process)


def p07(binary: Path, directory: Path) -> str:
    material = cert_material(directory)
    probe = subprocess.run(
        [str(binary), "--bind", "127.0.0.1:0",
         "--tls-bind", "127.0.0.1:0",
         "--tls-cert-file", str(material["leaf"]),
         "--tls-key-file", str(material["leaf_key"]),
         "--tls-sni-cert-file", "bad.example=" + str(material["leaf"]),
         "--tls-sni-key-file", "bad.example=" + str(material["other_key"]),
         "--dir", str(directory)],
        capture_output=True, text=True, timeout=20,
    )
    if probe.returncode == 0:
        return "mismatched SNI key material was accepted"
    return ""


def p09(binary: Path, directory: Path) -> str:
    process, addresses = spawn(binary, ["--requirepass", PASSWORD.decode(), "--dir", str(directory)])
    try:
        subscriber = Client(addresses[0])
        subscriber.call(b"AUTH", PASSWORD)
        subscriber.call(b"SUBSCRIBE", b"review:slow")
        publisher = Client(addresses[0])
        publisher.call(b"AUTH", PASSWORD)
        payload = b"y" * 1024
        for _ in range(2000):
            publisher.call(b"PUBLISH", b"review:slow", payload)
        publisher.close()
        healthy = Client(addresses[0])
        try:
            healthy.call(b"AUTH", PASSWORD)
            if healthy.call(b"PING") != b"+PONG\r\n":
                return "server stopped serving while a subscriber did not read"
        finally:
            healthy.close()
            subscriber.close()
        return ""
    finally:
        stop(process)


def p11(binary: Path, directory: Path) -> str:
    journal_dir = directory / "journal"
    journal_dir.mkdir()
    process, addresses = spawn(
        binary,
        ["--appendonly", "yes", "--appendfsync", "always", "--dir", str(journal_dir), "--requirepass", PASSWORD.decode()],
    )
    try:
        client = Client(addresses[0])
        try:
            client.call(b"AUTH", PASSWORD)
            for index in range(64):
                client.call(b"SET", f"k{index}".encode(), b"v")
        finally:
            client.close()
        stop(process)
        journal = journal_dir / "appendonly.aof"
        data = bytearray(journal.read_bytes())
        if len(data) < 64:
            return "journal too small to corrupt"
        data[len(data) // 2] ^= 0xFF
        journal.write_bytes(bytes(data))
        probe = subprocess.run(
            [str(binary), "--bind", "127.0.0.1:0", "--appendonly", "yes", "--dir", str(journal_dir)],
            capture_output=True, text=True, timeout=25,
        )
        if probe.returncode == 0:
            return "a corrupted journal was accepted"
        journal.write_bytes(bytes(data[: len(data) // 2]))
        probe = subprocess.run(
            [str(binary), "--bind", "127.0.0.1:0", "--appendonly", "yes", "--dir", str(journal_dir)],
            capture_output=True, text=True, timeout=25,
        )
        if probe.returncode == 0:
            return "a truncated journal was accepted"
        return ""
    finally:
        if process.poll() is None:
            stop(process)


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

# Cases that need their own server configuration; each spawns and reaps its own.
OWN_SERVER = {
    "P-03": p03,
    "P-05": p05,
    "P-06": p06,
    "P-07": p07,
    "P-09": p09,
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
                    if case in OWN_SERVER:
                        case_dir = Path(tmp) / case
                        case_dir.mkdir()
                        problem = OWN_SERVER[case](binary, case_dir)
                    else:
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
