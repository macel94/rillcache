#!/usr/bin/env python3
"""Advisory comparison of collection, mixed-traffic and deployment workloads.

The protected merge gates measure a narrow surface: PING/SET/GET, two conditional
writes, one key shape and one value size. This script measures the
production-relevant cases those gates do not cover, against pinned Redis, Valkey
and Dragonfly on the same runner, and reports them **separately** from the gates
and from release acceptance.

Design rules:

* Every row names exactly one measured case: its commands, cardinality, payload,
  pipeline depth, client count and durability mode. Rows never imply complete
  command coverage.
* Engines run with matched setup and repeated, rotated rounds. The median is
  reported with the observed round range.
* A capability a reference cannot provide is reported ``not-comparable`` with a
  reason; it is never ranked against a mismatched configuration.
* A row whose reply/state validation fails, or which records errors, is
  ``invalid`` and makes the run exit non-zero. Partial or invalid evidence is
  refused rather than published as a completed comparison.
* Raw JSON and Markdown carry the exact binary digests, reported versions,
  configuration, generator identity and runner identity.

Usage:
    python3 scripts/advisory_comparison.py \
        --rillcache target/release/rillcache \
        --redis target/competitors/redis-8.10.2/src/redis-server \
        --valkey target/competitors/valkey-9.1.2/src/valkey-server \
        --cases collections,mixed --rounds 3 --seconds 5 \
        --json out.json --markdown out.md
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import signal
import socket
import ssl
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Sequence

GENERATOR = "advisory_comparison/1"
SCHEMA = 1
PASSWORD = "advisory-secret"

# Static capability sets. TLS is re-probed at runtime because a reference may be
# built without it even when the engine supports the option.
CAPABILITIES: dict[str, set[str]] = {
    "rillcache": {"acl-auth", "durability"},
    "redis": {"acl-auth", "durability"},
    "valkey": {"acl-auth", "durability"},
    "dragonfly": set(),
}


# ---------------------------------------------------------------------------
# RESP client
# ---------------------------------------------------------------------------


def encode(args: Sequence[str]) -> bytes:
    parts = [f"*{len(args)}\r\n".encode()]
    for arg in args:
        body = arg.encode()
        parts.append(f"${len(body)}\r\n".encode() + body + b"\r\n")
    return b"".join(parts)


class ReplyError(Exception):
    """The server answered with a RESP error."""


class Session:
    def __init__(self, host: str, port: int, tls: bool = False, timeout: float = 5.0):
        raw = socket.create_connection((host, port), timeout=timeout)
        raw.settimeout(timeout)
        if tls:
            context = ssl.create_default_context()
            context.check_hostname = False
            context.verify_mode = ssl.CERT_NONE
            raw = context.wrap_socket(raw, server_hostname="localhost")
        self.sock = raw
        self.buf = b""

    def close(self) -> None:
        try:
            self.sock.close()
        except OSError:
            pass

    def _line(self) -> bytes:
        while b"\r\n" not in self.buf:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise ConnectionError("connection closed")
            self.buf += chunk
        line, self.buf = self.buf.split(b"\r\n", 1)
        return line

    def _bulk(self, header: bytes) -> bytes:
        size = int(header)
        if size < 0:
            return b""
        while len(self.buf) < size + 2:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise ConnectionError("connection closed")
            self.buf += chunk
        value, self.buf = self.buf[:size], self.buf[size + 2 :]
        return value

    def _reply(self):
        line = self._line()
        kind, rest = line[:1], line[1:]
        if kind == b"+":
            return rest.decode()
        if kind == b"-":
            raise ReplyError(rest.decode(errors="replace"))
        if kind == b":":
            return int(rest)
        if kind == b"$":
            return self._bulk(rest)
        if kind == b"*":
            count = int(rest)
            if count < 0:
                return None
            return [self._reply() for _ in range(count)]
        raise ValueError(f"unexpected reply prefix {kind!r}")

    def call(self, *args: str):
        self.sock.sendall(encode(args))
        return self._reply()

    def send_batch(self, commands: Sequence[Sequence[str]]) -> None:
        self.sock.sendall(b"".join(encode(list(command)) for command in commands))

    def read_batch(self, count: int) -> list:
        return [self._reply() for _ in range(count)]

    def batch(self, commands: Sequence[Sequence[str]]) -> list:
        self.send_batch(commands)
        return self.read_batch(len(commands))


# ---------------------------------------------------------------------------
# Case definitions
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Case:
    id: str
    group: str
    description: str
    commands: str
    cardinality: int
    payload: int
    pipeline: int
    clients: int
    requires: tuple[str, ...] = ()
    durability: str = "none"

    def comparability_key(self) -> str:
        return "|".join(
            [
                self.id,
                str(self.cardinality),
                str(self.payload),
                str(self.pipeline),
                str(self.clients),
                self.durability,
            ]
        )


CASES: tuple[Case, ...] = (
    Case("collections/hash/hset", "collections", "HSET one field per call",
         "HSET key field value", 128, 64, 1, 1),
    Case("collections/hash/hget", "collections", "HGET one field per call",
         "HGET key field", 128, 64, 1, 1),
    Case("collections/list/lpush", "collections", "LPUSH one 64-byte element",
         "LPUSH key value", 128, 64, 1, 1),
    Case("collections/set/sadd", "collections", "SADD one 64-byte member",
         "SADD key member", 128, 64, 1, 1),
    Case("collections/zset/zadd", "collections", "ZADD one scored member",
         "ZADD key score member", 128, 64, 1, 1),
    Case("collections/stream/xadd", "collections", "XADD one small entry",
         "XADD key * field value", 128, 64, 1, 1),
    Case("mixed/read-write", "mixed", "80/20 GET/SET, EXPIRE churn and MULTI/EXEC",
         "GET/SET/EXPIRE/MULTI/EXEC", 512, 64, 1, 4),
    Case("deployment/tls-auth", "deployment", "SET/GET over TLS 1.3 with AUTH",
         "AUTH/SET/GET", 128, 64, 1, 1, requires=("tls", "acl-auth")),
    Case("deployment/durability-always", "deployment", "SET with appendfsync always",
         "SET", 64, 64, 1, 1, requires=("durability",), durability="always"),
    Case("deployment/durability-everysec", "deployment", "SET with appendfsync everysec",
         "SET", 64, 64, 1, 1, requires=("durability",), durability="everysec"),
)

CASE_INDEX = {case.id: case for case in CASES}


def select_cases(groups: str) -> list[Case]:
    wanted = {part.strip() for part in groups.split(",") if part.strip()}
    if not wanted:
        raise SystemExit("no cases selected")
    unknown = wanted - {case.group for case in CASES} - {case.id for case in CASES}
    if unknown:
        raise SystemExit(f"unknown case/group: {', '.join(sorted(unknown))}")
    return [case for case in CASES if case.group in wanted or case.id in wanted]


# ---------------------------------------------------------------------------
# Engines
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Engine:
    name: str
    kind: str
    binary: str | None

    def capabilities(self) -> set[str]:
        return CAPABILITIES[self.kind]


def sha256_file(path: str) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def binary_version(path: str) -> str:
    for flag in ("--version", "-v"):
        try:
            result = subprocess.run(
                [path, flag], capture_output=True, text=True, timeout=10
            )
        except (OSError, subprocess.SubprocessError):
            continue
        text = (result.stdout or result.stderr).strip().splitlines()
        if text:
            return text[0][:120]
    return "unknown"


def resolve_binary(path: str | None) -> str | None:
    """Return an absolute binary path so a server started in a temp dir works."""
    return str(Path(path).resolve()) if path else None


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def start_args(engine: Engine, case: Case, port: int, directory: str, tls_port: int | None, certs: "Certs | None") -> list[str]:
    auth = bool(case.requires) or case.durability != "none"
    durability = case.durability != "none"
    if engine.kind == "rillcache":
        args = [engine.binary or "", "--bind", f"127.0.0.1:{port}", "--dir", directory]
        if tls_port is not None and certs is not None:
            args += [
                "--tls-bind",
                f"127.0.0.1:{tls_port}",
                "--tls-cert-file",
                certs.cert,
                "--tls-key-file",
                certs.key,
            ]
    elif engine.kind == "dragonfly":
        args = [
            engine.binary or "",
            f"--port={port}",
            "--bind=127.0.0.1",
            f"--dir={directory}",
            "--dbfilename=none",
        ]
        if tls_port is not None and certs is not None:
            args += [
                f"--tls={tls_port}",
                f"--tls_cert_file={certs.cert}",
                f"--tls_key_file={certs.key}",
            ]
    else:
        args = [
            engine.binary or "",
            "--port",
            str(port),
            "--bind",
            "127.0.0.1",
            "--save",
            "",
            "--dir",
            directory,
        ]
        if tls_port is not None and certs is not None:
            args += [
                "--tls-port",
                str(tls_port),
                "--tls-cert-file",
                certs.cert,
                "--tls-key-file",
                certs.key,
                "--tls-ca-cert-file",
                certs.cert,
                "--tls-auth-clients",
                "no",
            ]
    if auth:
        args += ["--requirepass", PASSWORD]
    if durability:
        args += ["--appendonly", "yes", "--appendfsync", case.durability]
    return args


@dataclass(frozen=True)
class Certs:
    cert: str
    key: str


def make_certs(directory: str) -> Certs | None:
    cert = os.path.join(directory, "cert.pem")
    key = os.path.join(directory, "key.pem")
    try:
        subprocess.run(
            [
                "openssl",
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=localhost",
                "-addext",
                "subjectAltName=DNS:localhost,IP:127.0.0.1",
                "-keyout",
                key,
                "-out",
                cert,
            ],
            check=True,
            capture_output=True,
            timeout=60,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    return Certs(cert=cert, key=key)


class Server:
    def __init__(self, engine: Engine, case: Case, directory: str, certs: Certs | None):
        self.engine = engine
        self.case = case
        self.directory = directory
        self.port = free_port()
        self.tls = "tls" in case.requires
        self.tls_port = free_port() if self.tls else None
        self.certs = certs
        self.process: subprocess.Popen | None = None
        self.log = Path(directory) / "server.log"

    def start(self, timeout: float | None = None) -> None:
        if timeout is None:
            timeout = float(os.environ.get("ADVISORY_STARTUP_TIMEOUT", "20"))
        args = start_args(
            self.engine, self.case, self.port, self.directory, self.tls_port, self.certs
        )
        with self.log.open("wb") as log:
            self.process = subprocess.Popen(
                args, stdout=log, stderr=subprocess.STDOUT, cwd=self.directory
            )
        probe_port = self.tls_port if self.tls else self.port
        deadline = time.time() + timeout
        while time.time() < deadline:
            assert self.process is not None
            if self.process.poll() is not None:
                raise RuntimeError(
                    f"{self.engine.name} exited during startup: {self.tail()}"
                )
            try:
                session = Session("127.0.0.1", probe_port, tls=self.tls, timeout=0.5)
                if self.case.requires:
                    session.call("AUTH", PASSWORD)
                session.call("PING")
                session.close()
                return
            except (OSError, ReplyError, ValueError, ssl.SSLError):
                time.sleep(0.1)
        raise RuntimeError(f"{self.engine.name} did not answer PING: {self.tail()}")

    def tail(self, lines: int = 5) -> str:
        try:
            text = self.log.read_text(errors="replace").strip().splitlines()
        except OSError:
            return ""
        return " | ".join(text[-lines:])[:400]

    def stop(self) -> None:
        if self.process is None:
            return
        if self.process.poll() is None:
            self.process.send_signal(signal.SIGTERM)
            try:
                self.process.wait(timeout=20)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=10)
        self.process = None


def tls_supported(engine: Engine, directory: str) -> tuple[bool, str]:
    """Probe whether this reference build can serve TLS with a local cert."""
    if engine.binary is None:
        return False, "no binary"
    certs = make_certs(directory)
    if certs is None:
        return False, "openssl unavailable for a local probe certificate"
    case = CASE_INDEX["deployment/tls-auth"]
    server = Server(engine, case, directory, certs)
    try:
        server.start()
        return True, ""
    except Exception as error:  # noqa: BLE001 - the reason is recorded
        return False, str(error)[:200]
    finally:
        server.stop()


# ---------------------------------------------------------------------------
# Workloads
# ---------------------------------------------------------------------------


def seed_commands(case: Case) -> list[list[str]]:
    payload = "v" * case.payload
    key = {
        "collections/hash/hset": "advisory:hash",
        "collections/hash/hget": "advisory:hash",
        "collections/list/lpush": "advisory:list",
        "collections/set/sadd": "advisory:set",
        "collections/zset/zadd": "advisory:zset",
        "collections/stream/xadd": "advisory:stream",
        "mixed/read-write": "advisory:mixed",
        "deployment/tls-auth": "advisory:tls",
        "deployment/durability-always": "advisory:durable",
        "deployment/durability-everysec": "advisory:durable",
    }[case.id]
    batch = []
    for slot in range(case.cardinality):
        if case.id.startswith("collections/hash"):
            batch.append(["HSET", key, f"f{slot}", payload])
        elif case.id == "collections/list/lpush":
            batch.append(["LPUSH", key, f"{payload}-{slot}"])
        elif case.id == "collections/set/sadd":
            batch.append(["SADD", key, f"{payload}-{slot}"])
        elif case.id == "collections/zset/zadd":
            batch.append(["ZADD", key, str(slot), f"{payload}-{slot}"])
        elif case.id == "collections/stream/xadd":
            batch.append(["XADD", key, "*", "field", f"{payload}-{slot}"])
        elif case.id == "mixed/read-write":
            batch.append(["SET", f"{key}:k{slot}", payload, "EX", "300"])
        else:
            batch.append(["SET", f"{key}:k{slot}", payload])
    return batch


def op_commands(case: Case) -> list[list[str]]:
    payload = "v" * case.payload
    if case.id == "collections/hash/hset":
        return [["HSET", "advisory:hash", "f{}", payload]]
    if case.id == "collections/hash/hget":
        return [["HGET", "advisory:hash", "f{}"]]
    if case.id == "collections/list/lpush":
        return [["LPUSH", "advisory:list", payload + "-{}"]]
    if case.id == "collections/set/sadd":
        return [["SADD", "advisory:set", payload + "-{}"]]
    if case.id == "collections/zset/zadd":
        return [["ZADD", "advisory:zset", "{}", payload + "-{}"]]
    if case.id == "collections/stream/xadd":
        return [["XADD", "advisory:stream", "*", "field", payload + "-{}"]]
    if case.id == "mixed/read-write":
        return [["GET", "advisory:mixed:k{}"]]
    if case.id == "deployment/tls-auth":
        return [["GET", "advisory:tls:k{}"]]
    return [["SET", "advisory:durable:{}", payload]]


def mixed_batch(next_slot: Callable[[], int]) -> list[list[str]]:
    """80% reads, 20% writes, with TTL churn and one transaction per 20 ops."""
    batch: list[list[str]] = []
    for _ in range(16):
        batch.append(["GET", f"advisory:mixed:k{next_slot() % 512}"])
    batch.append(["SET", f"advisory:mixed:k{next_slot() % 512}", "v" * 64, "EX", "120"])
    batch.append(["EXPIRE", f"advisory:mixed:k{next_slot() % 512}", "300"])
    batch.append(["MULTI"])
    batch.append(["SET", f"advisory:mixed:k{next_slot() % 512}", "v" * 64])
    batch.append(["EXEC"])
    return batch


# Write cases append one unique element per operation, so the final cardinality is
# the seeded cardinality plus every successful write. HGET and HSET keep the seeded
# cardinality because HGET writes nothing and HSET overwrites an existing field.
CARDINALITY_PROBES: dict[str, str] = {
    "collections/hash/hset": "HLEN",
    "collections/hash/hget": "HLEN",
    "collections/list/lpush": "LLEN",
    "collections/set/sadd": "SCARD",
    "collections/zset/zadd": "ZCARD",
    "collections/stream/xadd": "XLEN",
}

# Only these two commands add an element per call. HSET/ZADD/SADD over an
# existing field/member/score overwrite instead, so their cardinality is stable.
APPENDS_EACH_OPERATION = {
    "collections/list/lpush",
    "collections/stream/xadd",
}


def expected_cardinality(case: Case, writes: int) -> int:
    """Return the cardinality an exact reply sequence must leave behind."""
    if case.id in APPENDS_EACH_OPERATION:
        return case.cardinality + writes
    return case.cardinality

VERIFY_KEYS = {
    "collections/hash/hset": "advisory:hash",
    "collections/hash/hget": "advisory:hash",
    "collections/list/lpush": "advisory:list",
    "collections/set/sadd": "advisory:set",
    "collections/zset/zadd": "advisory:zset",
    "collections/stream/xadd": "advisory:stream",
}


def verify_state(session: Session, case: Case, writes: int = 0) -> None:
    if case.id in CARDINALITY_PROBES:
        command = CARDINALITY_PROBES[case.id]
        expected = expected_cardinality(case, writes)
        actual = session.call(command, VERIFY_KEYS[case.id])
        if actual != expected:
            raise AssertionError(f"{command} returned {actual}, expected {expected}")
    if case.id == "mixed/read-write":
        session.call("SET", "advisory:mixed:check", "expected")
        if session.call("GET", "advisory:mixed:check") != b"expected":
            raise AssertionError("mixed validation read did not round-trip")
    if case.id == "deployment/tls-auth":
        session.call("SET", "advisory:tls:check", "expected")
        if session.call("GET", "advisory:tls:check") != b"expected":
            raise AssertionError("TLS validation read did not round-trip")


def measure_case(engine: Engine, case: Case, seconds: float) -> dict:
    workdir = tempfile.mkdtemp(prefix=f"advisory-{engine.name}-")
    certs = make_certs(workdir) if "tls" in case.requires else None
    if "tls" in case.requires and certs is None:
        shutil.rmtree(workdir, ignore_errors=True)
        raise RuntimeError("openssl is required for the TLS case")
    server = Server(engine, case, workdir, certs)
    sessions: list[Session] = []
    try:
        server.start()
        port = server.tls_port if server.tls else server.port
        setup = Session("127.0.0.1", port, tls=server.tls)
        sessions.append(setup)
        if case.requires:
            setup.call("AUTH", PASSWORD)
        for start in range(0, len(seed_commands(case)), 128):
            setup.batch(seed_commands(case)[start : start + 128])
        verify_state(setup, case)

        counters = {"ops": 0, "errors": 0}
        lock = threading.Lock()
        stop = threading.Event()
        slot_holder = [0]

        def next_slot() -> int:
            with lock:
                slot_holder[0] += 1
                return slot_holder[0]

        def worker() -> None:
            session = Session("127.0.0.1", port, tls=server.tls)
            sessions.append(session)
            if case.requires:
                session.call("AUTH", PASSWORD)
            local_ops = 0
            local_errors = 0
            templates = op_commands(case)
            while not stop.is_set():
                if case.id == "mixed/read-write":
                    batch = mixed_batch(next_slot)
                else:
                    batch = []
                    for _ in range(16):
                        for template in templates:
                            # Reuse the seeded slots so writes overwrite an
                            # existing field/member instead of growing the key
                            # without bound.
                            slot = next_slot() % case.cardinality
                            batch.append([part.format(slot) for part in template])
                try:
                    session.send_batch(batch)
                    replies = session.read_batch(len(batch))
                    validate_replies(case, replies)
                    local_ops += len(replies)
                except (ReplyError, AssertionError):
                    # A failed reply invalidates this connection: count it and
                    # reconnect so one error cannot desynchronise the rest of
                    # the round.
                    local_errors += 1
                    session.close()
                    try:
                        session = Session("127.0.0.1", port, tls=server.tls)
                        if case.requires:
                            session.call("AUTH", PASSWORD)
                    except (OSError, ReplyError, ValueError):
                        break
                except (OSError, ConnectionError, ValueError):
                    local_errors += 1
                    break
            with lock:
                counters["ops"] += local_ops
                counters["errors"] += local_errors

        threads = [threading.Thread(target=worker) for _ in range(case.clients)]
        for thread in threads:
            thread.start()
        start = time.perf_counter()
        time.sleep(seconds)
        stop.set()
        for thread in threads:
            thread.join(timeout=30)
        elapsed = time.perf_counter() - start
        verify_state(setup, case, counters["ops"])
        memory = None
        try:
            info = setup.call("INFO", "memory")
            if isinstance(info, bytes):
                for line in info.decode(errors="replace").splitlines():
                    if line.startswith("used_memory:"):
                        memory = int(line.split(":", 1)[1])
        except (ReplyError, ValueError):
            memory = None
        result = {
            "ops_per_second": round(counters["ops"] / elapsed, 2),
            "errors": counters["errors"],
            "elapsed_seconds": round(elapsed, 3),
            "memory_bytes": memory,
        }
        if case.durability != "none":
            result.update(durability_metrics(server, case, setup))
        return result
    finally:
        for session in sessions:
            session.close()
        server.stop()
        shutil.rmtree(workdir, ignore_errors=True)


# Exact reply shape per case. Deriving this from a substring of the command
# documentation is how "HSET ..." was once mistaken for "SET ...".
REPLY_SHAPE: dict[str, str] = {
    "collections/hash/hset": "integer",
    "collections/hash/hget": "bytes",
    "collections/list/lpush": "integer",
    "collections/set/sadd": "integer",
    "collections/zset/zadd": "integer",
    "collections/stream/xadd": "bytes",
    "deployment/tls-auth": "bytes",
    "deployment/durability-always": "ok",
    "deployment/durability-everysec": "ok",
}


def validate_replies(case: Case, replies: list) -> None:
    """Reject a silently wrong workload: every reply must have the exact shape."""
    shape = REPLY_SHAPE.get(case.id, "any")
    for reply in replies:
        if isinstance(reply, ReplyError):
            raise reply
        if shape == "ok" and reply != "OK":
            raise AssertionError(f"unexpected SET reply {reply!r}")
        if shape == "integer" and (not isinstance(reply, int) or reply < 0):
            raise AssertionError(f"unexpected integer reply {reply!r}")
        if shape == "bytes" and not isinstance(reply, bytes):
            raise AssertionError(f"unexpected bulk reply {reply!r}")


def durability_metrics(server: Server, case: Case, session: Session) -> dict:
    """Record journal growth and restart recovery separately from throughput."""
    journal = 0
    for path in Path(server.directory).rglob("*"):
        if path.is_file() and path.name != "server.log":
            journal = max(journal, path.stat().st_size)
    acked = session.call("DBSIZE")
    server.stop()
    restart = time.perf_counter()
    server.start()
    recovered_session = Session(
        "127.0.0.1", server.tls_port or server.port, tls=server.tls
    )
    try:
        if case.requires:
            recovered_session.call("AUTH", PASSWORD)
        recovered = recovered_session.call("DBSIZE")
    finally:
        recovered_session.close()
    return {
        "journal_bytes": journal,
        "acked_keys": acked,
        "recovered_keys": recovered,
        "recovery_seconds": round(time.perf_counter() - restart, 3),
    }


# ---------------------------------------------------------------------------
# Row evaluation
# ---------------------------------------------------------------------------


def evaluate(engine: Engine, case: Case, metrics: dict | None, capabilities: set[str]) -> dict:
    row = {
        "case": case.id,
        "group": case.group,
        "engine": engine.name,
        "commands": case.commands,
        "cardinality": case.cardinality,
        "payload_bytes": case.payload,
        "pipeline": case.pipeline,
        "clients": case.clients,
        "durability": case.durability,
        "comparability_key": case.comparability_key(),
    }
    missing = [cap for cap in case.requires if cap not in capabilities]
    if engine.binary is None:
        row.update(status="not-run", reason="no binary configured for this engine")
        return row
    if missing:
        row.update(
            status="not-comparable",
            reason=f"{engine.kind} cannot provide {', '.join(sorted(missing))} in this configuration",
        )
        return row
    row.update(metrics or {})
    if metrics is None:
        row.update(status="invalid", reason="workload did not complete")
    elif metrics.get("errors"):
        row.update(status="invalid", reason=f"{metrics['errors']} protocol error(s)")
    elif "acked_keys" in metrics and metrics["recovered_keys"] != metrics["acked_keys"]:
        row.update(
            status="invalid",
            reason=f"recovered {metrics['recovered_keys']} of {metrics['acked_keys']} acked keys",
        )
    else:
        row["status"] = "measured"
    return row


def summarise(rows: list[dict], rounds: int) -> list[dict]:
    merged: dict[tuple[str, str], dict] = {}
    for row in rows:
        key = (row["case"], row["engine"])
        entry = merged.setdefault(key, {**row, "samples": []})
        if row.get("ops_per_second") is not None:
            entry["samples"].append(row["ops_per_second"])
        if row["status"] == "invalid":
            entry["status"] = "invalid"
            entry["reason"] = row.get("reason", "")
    out = []
    for entry in merged.values():
        samples = entry.pop("samples")
        entry["rounds"] = samples
        if samples:
            entry["ops_per_second"] = round(statistics.median(samples), 2)
            entry["round_min"] = round(min(samples), 2)
            entry["round_max"] = round(max(samples), 2)
            if entry["status"] == "measured" and len(samples) != rounds:
                entry["status"] = "invalid"
                entry["reason"] = f"only {len(samples)} of {rounds} rounds produced a result"
        else:
            entry.setdefault("ops_per_second", None)
        out.append(entry)
    return out


def rank(rows: list[dict]) -> None:
    groups: dict[str, list[dict]] = {}
    for row in rows:
        if row["status"] == "measured" and row.get("ops_per_second"):
            groups.setdefault(row["comparability_key"], []).append(row)
    for entries in groups.values():
        entries.sort(key=lambda row: row["ops_per_second"], reverse=True)
        best = entries[0]["ops_per_second"]
        for position, row in enumerate(entries, start=1):
            row["rank"] = position
            row["relative_to_best"] = round(row["ops_per_second"] / best, 4)


# ---------------------------------------------------------------------------
# Provenance and rendering
# ---------------------------------------------------------------------------


def provenance(engines: Sequence[Engine]) -> dict:
    entries = {}
    for engine in engines:
        entry = {"kind": engine.kind, "binary": engine.binary}
        if engine.binary:
            entry["sha256"] = sha256_file(engine.binary)
            entry["version"] = binary_version(engine.binary)
        entries[engine.name] = entry
    return {
        "schema": SCHEMA,
        "generator": GENERATOR,
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "protocol": "RESP2",
        "runner": {
            "hostname": socket.gethostname(),
            "platform": platform.platform(),
            "python": platform.python_version(),
            "cpu_count": os.cpu_count(),
            "ci": os.environ.get("GITHUB_RUN_ID", ""),
        },
        "engines": entries,
    }


def render_markdown(document: dict) -> str:
    lines = [
        "# Advisory comparison",
        "",
        "Advisory evidence only: **separate** from the required merge gates and from",
        "release acceptance. It does not prove production readiness.",
        "",
        f"- generator: `{document['generator']}`",
        f"- generated: {document['generated_at']}",
        f"- runner: `{document['runner']['platform']}` ({document['runner']['cpu_count']} CPUs)",
        f"- protocol: {document['protocol']}",
        "",
        "| engine | kind | sha256 | reported version |",
        "| --- | --- | --- | --- |",
    ]
    for name, entry in document["engines"].items():
        lines.append(
            f"| {name} | {entry['kind']} | `{(entry.get('sha256') or '-')[:12]}` | "
            f"{entry.get('version', '-')} |"
        )
    lines += ["", "## Rows", ""]
    lines += [
        "| case | engine | status | ops/s | rounds | rank | note |",
        "| --- | --- | --- | ---: | --- | ---: | --- |",
    ]
    for row in document["rows"]:
        rate = "-" if row.get("ops_per_second") is None else f"{row['ops_per_second']:.2f}"
        spread = (
            "-"
            if row.get("round_min") is None
            else f"{row['round_min']:.0f}–{row['round_max']:.0f} ({len(row.get('rounds', []))})"
        )
        lines.append(
            f"| {row['case']} | {row['engine']} | {row['status']} | {rate} | {spread} | "
            f"{row.get('rank', '-')} | {row.get('reason', '')} |"
        )
    lines += [
        "",
        "## Case scope",
        "",
        "| case | commands | cardinality | payload | pipeline | clients | durability |",
        "| --- | --- | ---: | ---: | ---: | ---: | --- |",
    ]
    seen = {row["case"] for row in document["rows"]}
    for case in CASES:
        if case.id in seen:
            lines.append(
                f"| {case.id} | {case.commands} | {case.cardinality} | {case.payload} | "
                f"{case.pipeline} | {case.clients} | {case.durability} |"
            )
    lines += [
        "",
        "`not-comparable` rows are not ranked: the reference cannot provide the same",
        "capability in this configuration. `invalid` rows fail the run and are never",
        "published as a completed comparison.",
        "",
    ]
    if document.get("failures"):
        lines += ["## Refused evidence", ""]
        lines += [f"- {failure}" for failure in document["failures"]]
        lines.append("")
    return "\n".join(lines)


def run(
    engines: Sequence[Engine], cases: Sequence[Case], rounds: int, seconds: float
) -> dict:
    capabilities = {engine.name: set(engine.capabilities()) for engine in engines}
    notes: list[str] = []
    needs_tls = any("tls" in case.requires for case in cases)
    if needs_tls:
        for engine in engines:
            if engine.binary is None:
                continue
            with tempfile.TemporaryDirectory(prefix="advisory-tls-probe-") as probe:
                ok, reason = tls_supported(engine, probe)
            if ok:
                capabilities[engine.name].add("tls")
            else:
                notes.append(f"{engine.name}: no TLS support ({reason})")
    rows: list[dict] = []
    failures: list[str] = []
    for case in cases:
        for round_index in range(rounds):
            order = list(engines)
            shift = round_index % len(order)
            order = order[shift:] + order[:shift]
            for engine in order:
                missing = [
                    cap for cap in case.requires if cap not in capabilities[engine.name]
                ]
                if engine.binary is None or missing:
                    if round_index == 0:
                        rows.append(evaluate(engine, case, None, capabilities[engine.name]))
                    continue
                try:
                    metrics = measure_case(engine, case, seconds)
                except Exception as error:  # noqa: BLE001 - recorded as invalid evidence
                    failures.append(f"{case.id}/{engine.name}: {error}")
                    metrics = None
                rows.append(evaluate(engine, case, metrics, capabilities[engine.name]))
    document = provenance(engines)
    document["capabilities"] = {name: sorted(caps) for name, caps in capabilities.items()}
    document["notes"] = notes
    document["rows"] = summarise(rows, rounds)
    document["failures"] = failures
    rank(document["rows"])
    return document


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rillcache", required=True)
    parser.add_argument("--redis")
    parser.add_argument("--valkey")
    parser.add_argument("--dragonfly")
    parser.add_argument(
        "--cases",
        default="collections,mixed",
        help="comma separated groups and/or case ids (default collections,mixed)",
    )
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--seconds", type=float, default=5.0)
    parser.add_argument("--json", type=Path)
    parser.add_argument("--markdown", type=Path)
    args = parser.parse_args(argv)

    if args.rounds < 1:
        raise SystemExit("--rounds must be at least 1")
    if args.seconds <= 0:
        raise SystemExit("--seconds must be positive")

    engines = [
        Engine("rillcache", "rillcache", resolve_binary(args.rillcache)),
        Engine("redis", "redis", resolve_binary(args.redis)),
        Engine("valkey", "valkey", resolve_binary(args.valkey)),
        Engine("dragonfly", "dragonfly", resolve_binary(args.dragonfly)),
    ]
    for engine in engines:
        if engine.binary and not Path(engine.binary).is_file():
            raise SystemExit(f"{engine.name} binary not found: {engine.binary}")

    document = run(engines, select_cases(args.cases), args.rounds, args.seconds)
    markdown = render_markdown(document)
    if args.json:
        args.json.write_text(json.dumps(document, indent=2) + "\n")
    if args.markdown:
        args.markdown.write_text(markdown + "\n")
    print(markdown)
    code = exit_code(document)
    if code:
        print(
            "Refusing to publish a completed comparison: "
            f"{code} problem(s) recorded",
            file=sys.stderr,
        )
    return code


def exit_code(document: dict) -> int:
    """Return non-zero when any recorded evidence is invalid or a run failed."""
    invalid = [row for row in document.get("rows", []) if row.get("status") == "invalid"]
    return len(invalid) + len(document.get("failures", []))


if __name__ == "__main__":
    raise SystemExit(main())
