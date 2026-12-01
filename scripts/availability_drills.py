#!/usr/bin/env python3
"""Measured single-node availability drills (readiness story #867).

Every drill starts the real binary in an isolated disposable directory, injects
one availability fault through a supported control (``SIGKILL``, byte
truncation, the offline backup tool, a published container image) and records
what the runbook in ``docs/runbooks/single-node-recovery.md`` claims. A drill
prints ``SKIP`` with the exact missing privilege instead of pretending the path
was exercised, and every result states what it does **not** prove.

Two limits are deliberate and are repeated in the runbook:

* A ``SIGKILL`` on the same host keeps the page cache, so it demonstrates the
  contiguous-prefix recovery property and the ``appendfsync always`` guarantee,
  not the host/power-loss loss window of ``everysec``/``no``.
* A ``SKIP`` never becomes a pass: the availability contract states which drills
  the release candidate must execute on real hardware before a claim is made.

Usage:
    python3 scripts/availability_drills.py --binary target/release/rillcache
    python3 scripts/availability_drills.py --binary ... --backup target/release/rillcache-backup
    python3 scripts/availability_drills.py --binary ... --only crash-always --json
    python3 scripts/availability_drills.py --image ghcr.io/macel94/rillcache@sha256:... \\
        --backup target/release/rillcache-backup
"""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from incident_drills import (  # noqa: E402 - sibling offline operator tool
    DrillError,
    DrillSkipped,
    Server,
    encode,
    read_reply,
)

DRILLS = (
    "restart-rto",
    "crash-always",
    "crash-prefix-everysec",
    "crash-prefix-no",
    "journal-truncation-tail",
    "backup-live-refusal",
    "restore-occupied",
    "host-loss-restore",
)
IMAGE_DRILL = "published-image-crash-rto"
KEYS = 200


def millis(seconds: float) -> float:
    return round(seconds * 1000.0, 1)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def journal_for(directory: Path) -> Path:
    journals = sorted(directory.glob("*.aof"))
    if not journals:
        raise DrillError(f"no journal file was created in {directory}")
    return journals[0]


def seed(server: Server, count: int, prefix: str = "k") -> int:
    for index in range(count):
        if server.command("SET", f"{prefix}{index}", str(index)) != b"+OK\r\n":
            raise DrillError("seed write was not acknowledged")
    return count


def survivors(server: Server) -> int:
    reply = server.command("DBSIZE")
    if not reply.startswith(b":"):
        raise DrillError(f"unexpected DBSIZE reply: {reply!r}")
    return int(reply[1:].strip() or b"0")


def lookup(server: Server, key: str) -> bytes | None:
    """Return the bulk value, or None for a nil reply (missing key)."""
    reply = server.command("GET", key)
    return None if reply == b"$-1\r\n" else reply


def crash(server: Server) -> None:
    """SIGKILL without unwinding, destructors or a journal flush."""
    server.process.kill()
    server.process.wait(timeout=10)


def run_cli(command: list[str]) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(command, capture_output=True, timeout=120, check=False)


def drill_restart_rto(binary: Path, work: Path) -> dict:
    data = work / "data"
    data.mkdir()
    server = Server(binary, data, ["--appendonly", "yes", "--appendfsync", "always"])
    try:
        total = seed(server, KEYS)
    finally:
        server.stop()
    t0 = time.monotonic()
    restarted = Server(binary, data, ["--appendonly", "yes", "--appendfsync", "always"])
    rto = time.monotonic() - t0
    try:
        recovered = survivors(restarted)
        if recovered != total:
            raise DrillError(f"orderly restart lost acknowledged keys: {recovered}/{total}")
        if restarted.command("GET", "k0") != b"$1\r\n0\r\n":
            raise DrillError("the first acknowledged value did not survive the restart")
    finally:
        restarted.stop()
    journal = journal_for(data)
    return {
        "fault": "orderly stop, then start again on the same journal",
        "rto_ms": millis(rto),
        "journal_bytes": journal.stat().st_size,
        "keys": total,
        "recovered": recovered,
        "rpo_acked_lost": 0,
        "does_not_prove": (
            "a bounded RTO for a larger journal or slower storage: replay throughput "
            "is measured on this host only, and start-up also includes process "
            "initialisation"
        ),
    }


def _crash_prefix(binary: Path, work: Path, policy: str, require_zero_loss: bool) -> dict:
    data = work / "data"
    data.mkdir()
    server = Server(binary, data, ["--appendonly", "yes", "--appendfsync", policy])
    total = 0
    try:
        total = seed(server, KEYS, prefix="a")
    finally:
        crash(server)
    restarted_at = time.monotonic()
    restarted = Server(binary, data, ["--appendonly", "yes", "--appendfsync", policy])
    rto = time.monotonic() - restarted_at
    try:
        recovered = survivors(restarted)
        if recovered > total:
            raise DrillError(f"recovery reported more keys ({recovered}) than were acknowledged ({total})")
        if recovered and lookup(restarted, f"a{recovered - 1}") is None:
            raise DrillError("recovered keys are not a contiguous prefix of the write order")
        if recovered < total and lookup(restarted, f"a{recovered}") is not None:
            raise DrillError("recovery has a gap: a later key survived while an earlier one was lost")
        if require_zero_loss and recovered != total:
            raise DrillError(f"appendfsync always lost {total - recovered} acknowledged writes")
    finally:
        restarted.stop()
    journal = journal_for(data)
    return {
        "fault": "SIGKILL during the write stream, then restart on the same host",
        "fsync_policy": policy,
        "rto_ms": millis(rto),
        "journal_bytes": journal.stat().st_size,
        "keys": total,
        "recovered": recovered,
        "rpo_acked_lost": total - recovered,
        "contiguous_prefix": True,
        "does_not_prove": (
            "the host/power-loss loss window: SIGKILL keeps the page cache, so only "
            "appendfsync always makes a durability claim here. The everysec window "
            "and no guarantee are stated by policy and require host-loss evidence"
        )
        if not require_zero_loss
        else (
            "power loss, storage-cache lies or a device that acknowledges an fsync "
            "before writing it"
        ),
    }


def drill_crash_always(binary: Path, work: Path) -> dict:
    return _crash_prefix(binary, work, "always", require_zero_loss=True)


def drill_crash_prefix_everysec(binary: Path, work: Path) -> dict:
    return _crash_prefix(binary, work, "everysec", require_zero_loss=False)


def drill_crash_prefix_no(binary: Path, work: Path) -> dict:
    return _crash_prefix(binary, work, "no", require_zero_loss=False)


def drill_journal_truncation_tail(binary: Path, work: Path) -> dict:
    data = work / "data"
    data.mkdir()
    server = Server(binary, data, ["--appendonly", "yes", "--appendfsync", "always"])
    try:
        total = seed(server, 20, prefix="t")
    finally:
        server.stop()
    journal = journal_for(data)
    intact = journal.read_bytes()
    journal.write_bytes(intact[:-3])
    restarted_at = time.monotonic()
    restarted = Server(binary, data, ["--appendonly", "yes", "--appendfsync", "always"])
    rto = time.monotonic() - restarted_at
    try:
        recovered = survivors(restarted)
        if not 0 < recovered < total:
            raise DrillError(
                f"a torn final transaction should be discarded, not replayed or fatal: {recovered}/{total}"
            )
        if lookup(restarted, f"t{recovered}") is not None:
            raise DrillError("a key from the discarded tail was replayed")
    finally:
        restarted.stop()
    repaired = journal.stat().st_size
    journal.write_bytes(intact)
    return {
        "fault": "last three journal bytes removed (torn final transaction)",
        "rto_ms": millis(rto),
        "keys": total,
        "recovered": recovered,
        "rpo_acked_lost": total - recovered,
        "journal_bytes_after_recovery": repaired,
        "recovery_rule": "startup truncated the incomplete final transaction and served the complete prefix",
        "does_not_prove": (
            "recovery when the only copy is damaged beyond the torn tail: that needs "
            "a verified archive restore, which host-loss-restore exercises separately"
        ),
    }


def drill_backup_live_refusal(binary: Path, backup: Path, work: Path) -> dict:
    data = work / "data"
    data.mkdir()
    archive = work / "live.rcb"
    server = Server(binary, data, ["--appendonly", "yes", "--appendfsync", "always"])
    try:
        seed(server, 5)
        result = run_cli(
            [str(backup), "create", "--dir", str(data), "--output", str(archive)]
        )
        if result.returncode == 0 or archive.exists():
            raise DrillError("an online backup against a live writer was published")
    finally:
        server.stop()
    return {
        "fault": "offline backup attempted while a writer holds the journal lock",
        "observed": result.stderr.decode(errors="replace").strip()[:200],
        "recovery": "stop the server (or take the archive from a stopped copy) and retry",
        "does_not_prove": (
            "online backup or point-in-time recovery: both are excluded from the profile"
        ),
    }


def drill_restore_occupied(binary: Path, backup: Path, work: Path) -> dict:
    source = work / "source"
    source.mkdir()
    server = Server(binary, source, ["--appendonly", "yes", "--appendfsync", "always"])
    try:
        total = seed(server, 10, prefix="o")
    finally:
        server.stop()
    archive = work / "occupied.rcb"
    created = run_cli(
        [str(backup), "create", "--dir", str(source), "--output", str(archive)]
    )
    if created.returncode != 0:
        raise DrillError(f"archive creation failed: {created.stderr.decode(errors='replace')[:200]}")
    target = work / "target"
    target.mkdir()
    occupied = target / "appendonly.aof"
    occupied.write_bytes(b"existing journal that must not be replaced\n")
    before = sha256(occupied)
    result = run_cli(
        [str(backup), "restore", "--input", str(archive), "--dir", str(target)]
    )
    if result.returncode == 0:
        raise DrillError("restore overwrote an occupied destination")
    after = sha256(occupied)
    if before != after:
        raise DrillError("failed restore modified the occupied destination")
    return {
        "fault": "restore into a directory that already holds a journal",
        "observed": result.stderr.decode(errors="replace").strip()[:200],
        "recovery": "choose an empty destination directory; nothing was overwritten",
        "keys": total,
        "does_not_prove": (
            "restore into a non-empty but journal-free directory, which is accepted "
            "by design and is not an overwrite"
        ),
    }


def drill_host_loss_restore(binary: Path, backup: Path, work: Path) -> dict:
    source = work / "source"
    source.mkdir()
    server = Server(binary, source, ["--appendonly", "yes", "--appendfsync", "always"])
    try:
        total = seed(server, KEYS, prefix="h")
    finally:
        server.stop()
    archive = work / "host-loss.rcb"
    created = run_cli(
        [str(backup), "create", "--dir", str(source), "--output", str(archive)]
    )
    if created.returncode != 0:
        raise DrillError(f"archive creation failed: {created.stderr.decode(errors='replace')[:200]}")
    verified = run_cli([str(backup), "verify", "--input", str(archive)])
    if verified.returncode != 0:
        raise DrillError(f"archive verification failed: {verified.stderr.decode(errors='replace')[:200]}")
    destination = work / "clean-host"
    destination.mkdir()
    started = time.monotonic()
    restored = run_cli(
        [str(backup), "restore", "--input", str(archive), "--dir", str(destination)]
    )
    if restored.returncode != 0:
        raise DrillError(f"restore failed: {restored.stderr.decode(errors='replace')[:200]}")
    restarted = Server(binary, destination, ["--appendonly", "yes", "--appendfsync", "always"])
    rto = time.monotonic() - started
    try:
        recovered = survivors(restarted)
        if recovered != total:
            raise DrillError(f"restored instance served {recovered}/{total} keys")
        if restarted.command("GET", "h0") != b"$1\r\n0\r\n":
            raise DrillError("restored data did not return the first value")
    finally:
        restarted.stop()
    return {
        "fault": "source host assumed lost; recovery is the newest verified archive",
        "rto_ms": millis(rto),
        "archive_bytes": archive.stat().st_size,
        "keys": total,
        "recovered": recovered,
        "recovery": "archive, verify, restore into an empty directory, start, validate, then route traffic",
        "does_not_prove": (
            "off-host archive storage, retention of older points, transfer time between "
            "hosts, or a service-level objective: RTO here is restore plus start-up on "
            "this host and dataset"
        ),
    }


def podman(*args: str) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(["podman", *args], capture_output=True, timeout=300, check=False)


def container_port(container: str) -> int:
    result = podman("port", container, "6379/tcp")
    if result.returncode != 0:
        raise DrillError(f"cannot resolve the published port: {result.stderr.decode(errors='replace')[:200]}")
    line = result.stdout.decode().strip().splitlines()[0]
    return int(line.rsplit(":", 1)[1])


def wait_container_healthy(container: str, timeout: float = 30.0) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        result = podman("exec", container, "/rillcache", "--healthcheck", "127.0.0.1:6379")
        if result.returncode == 0:
            return
        time.sleep(0.1)
    raise DrillError("the published image did not become healthy")


def start_container(image: str, data: Path, name: str) -> str:
    result = podman(
        "run",
        "--detach",
        "--rm",
        "--name",
        name,
        "--publish",
        "127.0.0.1::6379",
        "--volume",
        f"{data}:/data",
        image,
        "--appendonly",
        "yes",
        "--appendfsync",
        "always",
        "--dir",
        "/data",
    )
    if result.returncode != 0:
        raise DrillError(f"container start failed: {result.stderr.decode(errors='replace')[:300]}")
    container = result.stdout.decode().strip()
    try:
        wait_container_healthy(container)
    except DrillError:
        podman("rm", "--force", container)
        raise
    return container


class RemoteServer:
    """RESP client bound to a container's published port."""

    def __init__(self, port: int) -> None:
        self.port = port

    def command(self, *args: str) -> bytes:
        with socket.create_connection(("127.0.0.1", self.port), timeout=5) as sock:
            sock.sendall(encode(list(args)))
            return read_reply(sock)


def drill_published_image(image: str, backup: Path, work: Path) -> dict:
    if shutil.which("podman") is None:
        raise DrillSkipped("podman is not available for the published-image drill")
    inspected = podman("image", "inspect", image)
    if inspected.returncode != 0:
        raise DrillSkipped(
            "the pinned image is not present locally; pull it first: "
            f"podman pull {image}"
        )
    metadata = json.loads(inspected.stdout)[0]
    revision = (metadata.get("Labels") or {}).get("org.opencontainers.image.revision", "unknown")
    digest = metadata.get("Digest", "unknown")
    data = work / "container"
    data.mkdir()
    # The image runs as uid 65532; a fresh directory must be writable by it.
    data.chmod(0o777)
    name = "rillcache-availability-drill"
    container = start_container(image, data, name)
    try:
        port = container_port(container)
        client = RemoteServer(port)
        total = seed(client, KEYS, prefix="c")
        crash_result = podman("kill", "--signal", "KILL", container)
        if crash_result.returncode != 0:
            raise DrillError(f"SIGKILL failed: {crash_result.stderr.decode(errors='replace')[:200]}")
        podman("rm", "--force", container)
        started = time.monotonic()
        container = start_container(image, data, name)
        rto = time.monotonic() - started
        client = RemoteServer(container_port(container))
        recovered = survivors(client)
        if recovered != total:
            raise DrillError(
                f"the published digest lost {total - recovered} acknowledged writes under appendfsync always"
            )
        podman("kill", "--signal", "TERM", container)
        podman("rm", "--force", container)
    finally:
        podman("rm", "--force", container)

    stop = run_cli([str(backup), "create", "--dir", str(data), "--output", str(work / "image.rcb")])
    if stop.returncode != 0:
        raise DrillError(
            "the restored journal could not be archived after the container stopped: "
            f"{stop.stderr.decode(errors='replace')[:200]}"
        )
    verified = run_cli([str(backup), "verify", "--input", str(work / "image.rcb")])
    if verified.returncode != 0:
        raise DrillError(f"archive verification failed: {verified.stderr.decode(errors='replace')[:200]}")
    restored = work / "restored"
    restored.mkdir()
    result = run_cli(
        [str(backup), "restore", "--input", str(work / "image.rcb"), "--dir", str(restored)]
    )
    if result.returncode != 0:
        raise DrillError(f"restore failed: {result.stderr.decode(errors='replace')[:200]}")
    # Hand the restored journal back to the image's runtime user.
    subprocess.run(["chown", "-R", "65532:65532", str(restored)], check=True)
    started = time.monotonic()
    container = start_container(image, restored, name)
    try:
        restore_rto = time.monotonic() - started
        client = RemoteServer(container_port(container))
        restored_keys = survivors(client)
        if restored_keys != total:
            raise DrillError(f"the published digest served {restored_keys}/{total} restored keys")
        podman("kill", "--signal", "TERM", container)
    finally:
        podman("rm", "--force", container)
    return {
        "image": image,
        "image_digest": digest,
        "image_revision": revision,
        "fault": "SIGKILL of the container process, then restart on the same volume",
        "fsync_policy": "always",
        "rto_ms": millis(rto),
        "host_loss_rto_ms": millis(restore_rto),
        "keys": total,
        "recovered": recovered,
        "restored_keys": restored_keys,
        "recovery": "restart the same digest on the volume, or archive/verify/restore onto a clean host",
        "does_not_prove": (
            "host/power loss with everysec or no, image pull time, or a service-level "
            "objective; the archive restore here reuses the same local volume path"
        ),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, help="rillcache release binary")
    parser.add_argument("--backup", type=Path, help="rillcache-backup release binary")
    parser.add_argument("--image", help="published digest for the container drill, e.g. ghcr.io/macel94/rillcache@sha256:...")
    parser.add_argument("--only", choices=DRILLS + (IMAGE_DRILL,))
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    binary = args.binary.resolve() if args.binary else None
    backup = args.backup.resolve() if args.backup else None
    if binary is not None and not binary.exists():
        print(f"error: binary not found: {binary}", file=sys.stderr)
        return 2
    if backup is not None and not backup.exists():
        print(f"error: backup binary not found: {backup}", file=sys.stderr)
        return 2
    needs_binary = args.only is None or args.only in DRILLS
    needs_backup = args.only in (
        "backup-live-refusal",
        "restore-occupied",
        "host-loss-restore",
        IMAGE_DRILL,
    )
    if needs_binary and binary is None:
        print("error: --binary is required for the binary drills", file=sys.stderr)
        return 2
    if needs_backup and backup is None:
        print("error: --backup is required for the archive drills", file=sys.stderr)
        return 2

    selected = [args.only] if args.only else list(DRILLS)
    if args.image is not None and IMAGE_DRILL not in selected:
        selected.append(IMAGE_DRILL)
    elif args.only == IMAGE_DRILL and args.image is None:
        print("error: --image is required for the published-image drill", file=sys.stderr)
        return 2

    runners = {
        "restart-rto": lambda work: drill_restart_rto(binary, work),
        "crash-always": lambda work: drill_crash_always(binary, work),
        "crash-prefix-everysec": lambda work: drill_crash_prefix_everysec(binary, work),
        "crash-prefix-no": lambda work: drill_crash_prefix_no(binary, work),
        "journal-truncation-tail": lambda work: drill_journal_truncation_tail(binary, work),
        "backup-live-refusal": lambda work: drill_backup_live_refusal(binary, backup, work),
        "restore-occupied": lambda work: drill_restore_occupied(binary, backup, work),
        "host-loss-restore": lambda work: drill_host_loss_restore(binary, backup, work),
        IMAGE_DRILL: lambda work: drill_published_image(args.image, backup, work),
    }

    results = {}
    failed = 0
    for name in selected:
        work = Path(tempfile.mkdtemp(prefix=f"rillcache-{name}-"))
        try:
            results[name] = runners[name](work)
            status = "PASS"
        except DrillSkipped as reason:
            results[name] = {"skipped": str(reason)}
            status = "SKIP"
        except DrillError as error:
            results[name] = {"error": str(error)}
            status = "FAIL"
            failed += 1
        finally:
            shutil.rmtree(work, ignore_errors=True)
        if not args.json:
            print(f"{status}  {name}")
    if args.json:
        payload = {
            "target": {
                "binary": str(binary) if binary else None,
                "binary_sha256": sha256(binary) if binary else None,
                "backup_sha256": sha256(backup) if backup else None,
                "host": platform.platform(),
                "python": platform.python_version(),
            },
            "results": results,
        }
        print(json.dumps(payload, indent=2))
    elif failed:
        print(f"{failed} drill(s) failed", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
