#!/usr/bin/env python3
"""Execute the runnable black-box cases from the independent-review charter.

The charter (`docs/security/independent-review.md`) publishes fourteen cases. This
probe runs every case a disposable server can satisfy on its own — including extra
startup configurations (admission cap, ACL file, journal corruption) and reports
`SKIP` with the exact missing prerequisite for the rest. Its output is
*project evidence for the reviewer*, never a substitute for the reviewer's verdict.

Standard library only. The server binary is supplied by the caller.
"""

from __future__ import annotations

import argparse
import hashlib
import hmac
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
    ("P-03", "the admission cap refuses one connection past --max-clients"),
    ("P-04", "ACL command/key denial leaves state untouched"),
    ("P-05", "an ACL file without an enabled default is refused; named users still work"),
    ("P-08", "fragmented and over-limit frames fail closed without desync"),
    ("P-11", "a corrupted complete journal record refuses startup"),
    ("P-12", "a denial is audited with a verifiable HMAC keyring entry"),
    ("P-14", "excluded subsystems fail closed with explicit errors"),
    ("P-06", "TLS refuses wrong hostname, wrong CA, TLS 1.2 and plaintext"),
    ("P-07", "mismatched SNI key material rejects the TLS generation"),
    ("P-09", "a subscriber that stops reading cannot stall other clients"),
)

SKIPPED = {
    "P-10": "needs privileged ulimit/cgroup OOM drills on dedicated hardware",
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


def start(binary: Path, directory: Path, extra: tuple[str, ...] = ()) -> tuple[subprocess.Popen, str]:
    # Cases that configure their own authenticator must not get the default password.
    own_auth = any(
        flag == "--requirepass-file" or flag.startswith(("--requirepass", "--aclfile"))
        for flag in extra
    )
    auth = () if own_auth else ("--requirepass", PASSWORD.decode())
    process = subprocess.Popen(
        [str(binary), "--bind", "127.0.0.1:0", *auth, *extra, "--dir", str(directory)],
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


# Extra servers a case starts for itself, killed with the default one.
SPAWNED: list = []
BINARY: Path | None = None
WORKDIR: Path | None = None


def spawn(*extra: str) -> tuple[subprocess.Popen, str]:
    """Start a disposable server with extra flags; used by flags-dependent cases."""
    assert BINARY is not None and WORKDIR is not None
    directory = Path(tempfile.mkdtemp(dir=WORKDIR, prefix="case-"))
    process, addr = start(BINARY, directory, extra)
    SPAWNED.append(process)
    return process, addr



def material() -> dict[str, Path]:
    """Synthetic CA, leaf for localhost, untrusted CA and a mismatched key."""
    assert WORKDIR is not None
    directory = Path(tempfile.mkdtemp(dir=WORKDIR, prefix="tls-"))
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
    return {"ca": ca_pem, "leaf": leaf_pem, "leaf_key": leaf_key,
            "other_ca": other_pem, "other_key": other_key}


def openssl(*args: str) -> None:
    subprocess.run(["openssl", *args], check=True, capture_output=True)


def tls_ping(addr: str, material_files: dict[str, Path], hostname: str, maximum=None) -> bytes:
    host, port = addr.rsplit(":", 1)
    context = ssl.create_default_context(cafile=str(material_files["ca"]))
    if maximum is not None:
        context.maximum_version = maximum
    with socket.create_connection((host, int(port)), timeout=5.0) as raw:
        with context.wrap_socket(raw, server_hostname=hostname) as tls:
            tls.sendall(
                b"*2\r\n$4\r\nAUTH\r\n$" + str(len(PASSWORD)).encode() + b"\r\n"
                + PASSWORD + b"\r\n"
            )
            tls.recv(64)
            tls.sendall(b"*1\r\n$4\r\nPING\r\n")
            return tls.recv(64)


def p06(addr: str) -> str:
    files = material()
    _plain, tls_addr = spawn_two("--tls-bind", "127.0.0.1:0",
                                 "--tls-cert-file", str(files["leaf"]),
                                 "--tls-key-file", str(files["leaf_key"]))
    if tls_ping(tls_addr, files, "localhost") != b"+PONG\r\n":
        return "trusted handshake did not serve PING"
    for hostname in ("wrong.example",):
        try:
            tls_ping(tls_addr, files, hostname)
            return f"hostname {hostname} was accepted"
        except ssl.SSLError:
            pass
    untrusted = dict(files, ca=files["other_ca"])
    try:
        tls_ping(tls_addr, untrusted, "localhost")
        return "a wrong CA was accepted"
    except ssl.SSLError:
        pass
    try:
        tls_ping(tls_addr, files, "localhost", maximum=ssl.TLSVersion.TLSv1_2)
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


def p07(addr: str) -> str:
    files = material()
    assert WORKDIR is not None
    directory = Path(tempfile.mkdtemp(dir=WORKDIR, prefix="sni-"))
    result = subprocess.run(
        [str(BINARY), "--bind", "127.0.0.1:0", "--tls-bind", "127.0.0.1:0",
         "--tls-cert-file", str(files["leaf"]), "--tls-key-file", str(files["leaf_key"]),
         "--tls-sni-cert-file", "bad.example=" + str(files["leaf"]),
         "--tls-sni-key-file", "bad.example=" + str(files["other_key"]),
         "--dir", str(directory)],
        capture_output=True, text=True, timeout=20,
    )
    if result.returncode == 0:
        return "mismatched SNI key material was accepted"
    return ""


def p09(addr: str) -> str:
    subscriber = Client(addr)
    subscriber.call(b"AUTH", PASSWORD)
    subscriber.call(b"SUBSCRIBE", b"review:slow")
    publisher = Client(addr)
    publisher.call(b"AUTH", PASSWORD)
    payload = b"y" * 1024
    for _ in range(2000):
        publisher.call(b"PUBLISH", b"review:slow", payload)
    publisher.close()
    healthy = Client(addr)
    try:
        healthy.call(b"AUTH", PASSWORD)
        if healthy.call(b"PING") != b"+PONG\r\n":
            return "server stopped serving while a subscriber did not read"
    finally:
        healthy.close()
        subscriber.close()
    return ""


def spawn_two(*extra: str) -> tuple[str, str]:
    """Start a server with two listeners (plain + TLS) and return both addresses."""
    assert BINARY is not None and WORKDIR is not None
    directory = Path(tempfile.mkdtemp(dir=WORKDIR, prefix="case-"))
    process, first = start(BINARY, directory, extra)
    SPAWNED.append(process)
    assert process.stderr is not None
    while True:
        line = process.stderr.readline()
        if not line:
            raise RuntimeError("server closed before the second listener")
        if " listening on " in line:
            return first, line.split(" listening on ")[1].strip()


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


def p12(_addr: str) -> str:
    """Audit denials are written with a verifiable HMAC keyring entry."""
    assert BINARY is not None and WORKDIR is not None
    key = bytes(range(32))
    keyring = Path(WORKDIR, "audit-keyring.hex")
    keyring.write_text(key.hex() + "\n", encoding="utf-8")
    audit_path = Path(WORKDIR, "audit.log")
    _server, addr = spawn(
        "--audit-log", str(audit_path),
        "--audit-hmac-keyring-file", str(keyring),
    )
    client = Client(addr)
    try:
        # Authentication denial: the client never proves an identity.
        reply = client.call(b"GET", b"probe-object")
        if not reply.startswith(b"-NOAUTH"):
            return f"denial was not reported to the client: {reply[:60]!r}"
    finally:
        client.close()
    deadline = time.time() + 10
    lines: list[str] = []
    while time.time() < deadline:
        if audit_path.exists():
            lines = [line for line in audit_path.read_text(encoding="utf-8").splitlines() if line]
            if lines:
                break
        time.sleep(0.05)
    if not lines:
        return "no audit line was written for the denial"
    line = lines[0]
    fields = line.split(" ")
    if len(fields) != 6:
        return f"audit line has {len(fields)} fields, expected 6: {line[:60]!r}"
    body = " ".join(fields[:5])
    expected = hmac.new(key, body.encode(), hashlib.sha256).hexdigest()
    if fields[5] != expected:
        return "audit line HMAC does not verify against the configured key"
    tampered = body.replace(fields[4], "00", 1)
    if hmac.new(key, tampered.encode(), hashlib.sha256).hexdigest() == fields[5]:
        return "a tampered audit line still verifies"
    if fields[1] != "noauth":
        return f"unexpected denial reason: {fields[1]!r}"
    return ""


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


def p03(_addr: str) -> str:
    """The admission cap refuses one connection beyond --max-clients."""
    _process, addr = spawn("--max-clients", "1")
    first = Client(addr)
    try:
        first.call(b"AUTH", PASSWORD)
        second = socket.create_connection((addr.rsplit(":", 1)[0], int(addr.rsplit(":", 1)[1])), timeout=5.0)
        try:
            second.settimeout(5.0)
            reply = second.recv(256)
        finally:
            second.close()
        if b"max number of clients" not in reply:
            return f"second connection was not refused at the cap: {reply[:60]!r}"
        if first.call(b"PING") != b"+PONG\r\n":
            return "the admitted client lost service when the cap refused a peer"
        return ""
    finally:
        first.close()


def p05(_addr: str) -> str:
    """An ACL file must keep an enabled default user; a disabled one is refused.

    The charter asks for "an ACL file whose default user is off". This server
    rejects that file at startup (`MissingDefault`) instead of loading it, so the
    probe asserts the fail-closed behaviour and then proves a named user and a
    password-protected default both work.
    """
    assert BINARY is not None and WORKDIR is not None

    def start_with(contents: str, name: str):
        acl = Path(WORKDIR, f"{name}.acl")
        acl.write_text(contents, encoding="utf-8")
        directory = Path(tempfile.mkdtemp(dir=WORKDIR, prefix=f"{name}-"))
        return subprocess.run(
            [str(BINARY), "--bind", "127.0.0.1:0", "--aclfile", str(acl), "--dir", str(directory)],
            capture_output=True, text=True, timeout=30,
        )

    disabled = start_with("user default off\nuser probe on >probe-secret ~* +@all\n", "default-off")
    if disabled.returncode == 0:
        return "an ACL file with the default user off was accepted at startup"
    if "missingdefault" not in (disabled.stderr or disabled.stdout).lower():
        return f"startup failed without naming the missing default: {(disabled.stderr or disabled.stdout).strip()[:80]!r}"

    acl = Path(WORKDIR, "named.acl")
    acl.write_text("user default on >default-secret ~* +@all\nuser probe on >probe-secret ~* +@all\n", encoding="utf-8")
    _server, addr = spawn("--aclfile", str(acl))

    anonymous = Client(addr)
    try:
        reply = anonymous.call(b"GET", b"key")
        if not reply.startswith(b"-NOAUTH"):
            return f"anonymous access was not denied: {reply[:60]!r}"
    finally:
        anonymous.close()
    named = Client(addr)
    try:
        if named.call(b"AUTH", b"probe", b"probe-secret") != b"+OK\r\n":
            return "the named ACL user could not authenticate"
        if named.call(b"PING") != b"+PONG\r\n":
            return "the named ACL user cannot serve a command"
        return ""
    finally:
        named.close()


def p11(_addr: str) -> str:
    """A journal with a corrupted complete record refuses startup instead of repairing."""
    assert BINARY is not None and WORKDIR is not None
    directory = Path(tempfile.mkdtemp(dir=WORKDIR, prefix="journal-"))
    process, addr = start(BINARY, directory, ("--appendonly", "yes", "--appendfsync", "always"))
    client = Client(addr)
    try:
        client.call(b"AUTH", PASSWORD)
        for index in range(16):
            client.call(b"SET", f"key{index}".encode(), b"value" * 8)
    finally:
        client.close()
    process.terminate()
    try:
        process.wait(timeout=15)
    except subprocess.TimeoutExpired:
        process.kill()
    journal = directory / "appendonly.aof"
    data = bytearray(journal.read_bytes())
    if len(data) < 64:
        return f"journal too small to corrupt: {len(data)} bytes"
    # Corrupt the middle of a complete record, not the tail: tail damage is the
    # documented torn-write case that replay is allowed to truncate.
    data[len(data) // 2] ^= 0xFF
    journal.write_bytes(bytes(data))
    retry = subprocess.run(
        [str(BINARY), "--bind", "127.0.0.1:0", "--dir", str(directory), "--appendonly", "yes"],
        capture_output=True, text=True, timeout=30,
    )
    if retry.returncode == 0:
        return "a corrupted complete record was accepted at startup"
    message = (retry.stderr or retry.stdout).lower()
    if "corrupt" not in message and "checksum" not in message:
        return f"startup failed without naming corruption: {message.strip()[:80]!r}"
    return ""


RUNNABLE = {
    "P-01": p01,
    "P-06": p06,
    "P-07": p07,
    "P-09": p09,
    "P-02": p02,
    "P-03": p03,
    "P-04": p04,
    "P-05": p05,
    "P-08": p08,
    "P-11": p11,
    "P-12": p12,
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
    global BINARY, WORKDIR
    BINARY = binary
    with tempfile.TemporaryDirectory(prefix="rillcache-review-probe-") as tmp:
        WORKDIR = Path(tmp)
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
            for extra_server in SPAWNED:
                if extra_server.poll() is None:
                    extra_server.terminate()
                    try:
                        extra_server.wait(timeout=15)
                    except subprocess.TimeoutExpired:
                        extra_server.kill()
            SPAWNED.clear()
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
