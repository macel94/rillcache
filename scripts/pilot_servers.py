#!/usr/bin/env python3
"""Start the candidate and pinned references for the pilot TLS benchmark (issue #872).

One private, persistence-disabled instance per server on explicit ports, all with
the committed disposable fixture chain and TLS 1.3:

* rillcache  — native `--tls-bind` listener, `--appendonly no`;
* Redis      — `tls-port` with `port 0`, `save ""`, `appendonly no`;
* Valkey     — the same shape.

The pinned reference sources are built by the repository without TLS
(`BUILD_TLS=yes` is not used by `make competitors`), so a reference that answers
without TLS support is reported with the exact rebuild command instead of being
silently benchmarked in plaintext. The rebuild uses the same pinned source
archives and checksums from `benchmarks/targets.mk`.

Usage:
    python3 scripts/pilot_servers.py --work /tmp/pilot-tls
    python3 scripts/pilot_servers.py --work /tmp/pilot-tls --stop
"""

from __future__ import annotations

import argparse
from contextlib import contextmanager
import json
import re
import socket
import ssl
import subprocess
import sys
import time
from pathlib import Path

from upstream import common

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "tests/fixtures/tls"
CHAIN = FIXTURES / "server.crt"
KEY = FIXTURES / "server.key"
CA = FIXTURES / "ca.crt"


def references() -> dict[str, Path]:
    versions = {}
    for line in (ROOT / "benchmarks/targets.mk").read_text(encoding="utf-8").splitlines():
        if line.startswith("REDIS_VERSION"):
            versions["redis"] = line.split(":=", 1)[1].strip()
        elif line.startswith("VALKEY_VERSION"):
            versions["valkey"] = line.split(":=", 1)[1].strip()
    return {
        "redis": ROOT / f"target/competitors/redis-{versions['redis']}/src/redis-server",
        "valkey": ROOT / f"target/competitors/valkey-{versions['valkey']}/src/valkey-server",
    }


def wait_tls(port: int, timeout: float = 15.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = subprocess.run(
            [
                "openssl",
                "s_client",
                "-connect",
                f"127.0.0.1:{port}",
                "-servername",
                "localhost",
                "-CAfile",
                str(CA),
                "-brief",
            ],
            input="",
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        if "Verification: OK" in result.stdout + result.stderr:
            return True
        time.sleep(0.2)
    return False


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def server_config(path: Path, port: int, work: Path) -> None:
    path.write_text(
        "\n".join(
            [
                "port 0",
                f"tls-port {port}",
                "bind 127.0.0.1",
                f"tls-cert-file {json.dumps(str(work / 'chain.pem'), ensure_ascii=False)}",
                f"tls-key-file {json.dumps(str(KEY), ensure_ascii=False)}",
                f"tls-ca-cert-file {json.dumps(str(CA), ensure_ascii=False)}",
                "tls-auth-clients no",
                "tls-protocols TLSv1.3",
                "maxclients 512",
                'save ""',
                "appendonly no",
                'logfile ""',
                "",
            ]
        ),
        encoding="utf-8",
    )


def tls_ping(port: int) -> None:
    context = ssl.create_default_context(cafile=str(CA))
    context.minimum_version = ssl.TLSVersion.TLSv1_3
    with socket.create_connection(("127.0.0.1", port), timeout=1) as tcp:
        with context.wrap_socket(tcp, server_hostname="localhost") as tls:
            with tls.makefile("rb") as reply:
                tls.sendall(common.resp_command("PING"))
                if common.read_reply(reply) != b"PONG":
                    raise ValueError("unexpected TLS readiness reply")


@contextmanager
def managed_server(
    label: str, candidate: Path, work: Path, expected_candidate_sha256: str | None = None
):
    """One clean, joined server per matrix row, with its identity and logs."""
    work.mkdir(parents=True, exist_ok=False)
    chain = work / "chain.pem"
    chain.write_bytes(CHAIN.read_bytes() + CA.read_bytes())
    if label == "rillcache":
        # The 10k × 16 KiB data set exceeds the normal 64 MiB payload cap.
        binary = candidate.resolve(strict=True)
        binary_sha256 = common.digest(binary)
        if expected_candidate_sha256 and binary_sha256 != expected_candidate_sha256:
            raise RuntimeError("candidate binary changed after matrix identity was recorded")
        port = 0  # Read the kernel-assigned TLS port from our child's log.
        argv = [str(binary), "--bind", "127.0.0.1:0", "--tls-bind", "127.0.0.1:0",
                "--tls-cert-file", str(chain), "--tls-key-file", str(KEY),
                "--appendonly", "no", "--max-clients", "512", "--max-data-bytes", "268435456"]
    else:
        binary = references()[label].resolve(strict=True)
        port = free_port()
        config = work / "server.conf"
        server_config(config, port, work)
        argv = [str(binary), str(config)]
    log = work / "server.log"
    metadata = {"argv": argv, "binary_sha256": common.digest(binary), "tls": "1.3", "persistence": False}
    common.save(work / "server.json", metadata)
    with log.open("wb") as stream:
        process = subprocess.Popen(argv, cwd=work, stdout=stream, stderr=subprocess.STDOUT, start_new_session=True)
        try:
            metadata["pid"] = process.pid
            until = time.monotonic() + 15
            last_error = None
            while time.monotonic() < until:
                if process.poll() is not None:
                    raise RuntimeError(f"{label} exited with {process.returncode}; see {log}")
                if not port:
                    match = re.search(rb"rillcache TLS 1\.3 listening on 127\.0\.0\.1:(\d+)\n", log.read_bytes())
                    if match:
                        port = int(match[1])
                if port:
                    try:
                        tls_ping(port)
                        break
                    except (OSError, ValueError, RuntimeError) as error:
                        last_error = error
                time.sleep(0.05)
            else:
                raise RuntimeError(f"{label} TLS readiness deadline expired; see {log}") from last_error
            metadata["port"] = port
            yield f"127.0.0.1:{port}", process.pid
            if process.poll() is not None:
                raise RuntimeError(f"{label} exited during measurement; see {log}")
        finally:
            metadata["exit_before_cleanup"] = process.poll()
            metadata["exit_after_cleanup"] = common.terminate(process)
            common.save(work / "server.json", metadata)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", type=Path, default=Path("/tmp/pilot-tls"))
    parser.add_argument("--candidate", type=Path, default=ROOT / "target/release/rillcache")
    parser.add_argument("--stop", action="store_true")
    args = parser.parse_args(argv)

    state_file = args.work / "servers.json"
    if args.stop:
        if not state_file.is_file():
            print("nothing to stop")
            return 0
        state = json.loads(state_file.read_text(encoding="utf-8"))
        for entry in state["servers"]:
            pid = entry["pid"]
            try:
                Path(f"/proc/{pid}").exists() and subprocess.run(
                    ["kill", str(pid)], check=False
                )
            except OSError:
                pass
        state_file.unlink()
        print("stopped")
        return 0

    args.work.mkdir(parents=True, exist_ok=True)
    chain = args.work / "chain.pem"
    chain.write_bytes(CHAIN.read_bytes() + CA.read_bytes())
    redis_conf = args.work / "redis.conf"
    valkey_conf = args.work / "valkey.conf"
    ports = {"rillcache": free_port(), "redis": free_port(), "valkey": free_port()}
    server_config(redis_conf, ports["redis"], args.work)
    server_config(valkey_conf, ports["valkey"], args.work)

    pinned = references()
    commands = {
        "rillcache": [
            str(args.candidate),
            "--bind",
            "127.0.0.1:0",
            "--tls-bind",
            f"127.0.0.1:{ports['rillcache']}",
            "--tls-cert-file",
            str(chain),
            "--tls-key-file",
            str(KEY),
            "--appendonly",
            "no",
            # The adapter benchmark opens one physical connection per client and
            # StackExchange.Redis may add a second, so the default 128-client cap
            # is too close to a 32-connection run.
            "--max-clients",
            "512",
        ],
        "redis": [str(pinned["redis"]), str(redis_conf)],
        "valkey": [str(pinned["valkey"]), str(valkey_conf)],
    }

    servers = []
    for label, command in commands.items():
        if not Path(command[0]).is_file():
            print(f"error: missing {label} binary at {command[0]}; run `make competitors`", file=sys.stderr)
            return 2
        log = args.work / f"{label}.log"
        with log.open("w") as output:
            process = subprocess.Popen(command, stdout=output, stderr=output)
        if not wait_tls(ports[label]):
            process.kill()
            hint = ""
            if label != "rillcache":
                source = Path(command[0]).parents[1]
                hint = (
                    f"\nrebuild the pinned source with TLS support:\n"
                    f"  apt-get install -y libssl-dev\n"
                    f"  make -C {source} BUILD_TLS=yes"
                )
            print(
                f"error: {label} did not serve TLS on port {ports[label]}; log: {log}{hint}",
                file=sys.stderr,
            )
            return 1
        servers.append({"label": label, "port": ports[label], "pid": process.pid})

    state_file.write_text(json.dumps({"servers": servers}, indent=2) + "\n", encoding="utf-8")
    for entry in servers:
        print(f"ready {entry['label']} 127.0.0.1:{entry['port']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
