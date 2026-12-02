#!/usr/bin/env python3
"""Rent, drive and destroy a disposable dedicated-CPU pilot benchmark host (issue #888).

The benchmark recipe lives in `ci/pilot-host-cloud-init.yaml`; this script only
creates one labelled server, waits for its sentinel, pulls the evidence and
destroys it. Everything runs from a laptop or a pipeline with the same command:

    python3 scripts/pilot_host.py run --token-file ~/hetzner.token \\
        --ssh-key pilot --commit <sha> --profile matrix

The token is read from `HCLOUD_TOKEN` or `--token-file` and is passed to
`hcloud` through the child environment only, never on a command line. Destruction
happens on success, on failure and on Ctrl-C; `--keep-on-failure` is the only way
to keep a failed host, and it prints the cleanup command for it.

Standard library only.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = ROOT / "ci/pilot-host-cloud-init.yaml"
PLACEHOLDER = re.compile(r"@@([A-Z0-9_]+)@@")
DEFAULT_REPO = "https://github.com/macel94/rillcache"
DEFAULT_SSH_USER = "root"
EVIDENCE_DIR = Path("/var/lib/pilot/evidence")
# Hetzner bills every started hour in full, so a short run pays for minutes nobody
# uses. These are the busy minutes each profile is expected to occupy.
PROFILE_BUSY_MINUTES = {
    "smoke": 15,
    "diagnose": 12,
    "gate": 30,
    "matrix": 600,
    "both": 640,
    "hour": 55,
}
DEFAULT_MINIMUM_BUSY_MINUTES = 50
# Twelve 50-minute cells, plus separately budgeted build, seeding, and
# collection time; "both" adds the existing gate and SLO cohort.
MATRIX_MIN_LIFETIME = {"matrix": 630, "both": 670}
SENTINEL = Path("/var/lib/pilot/DONE")


def read_token(token_file: Path | None) -> str:
    """Return the API token from a file or the environment, never from argv."""
    if token_file is not None:
        try:
            token = token_file.read_text(encoding="utf-8").strip()
        except OSError as error:
            raise SystemExit(f"error: cannot read token file {token_file}: {error}")
        if not token:
            raise SystemExit(f"error: token file {token_file} is empty")
        return token
    token = os.environ.get("HCLOUD_TOKEN", "").strip()
    if not token:
        raise SystemExit(
            "error: no Hetzner token; pass --token-file PATH or set HCLOUD_TOKEN"
        )
    return token


def render(template: Path, values: dict[str, str]) -> str:
    """Substitute every placeholder and refuse to leave one behind."""
    text = template.read_text(encoding="utf-8")
    for key, value in values.items():
        text = text.replace(f"@@{key}@@", value)
    missing = sorted(set(PLACEHOLDER.findall(text)))
    if missing:
        raise ValueError(f"unrendered cloud-init placeholder(s): {', '.join(missing)}")
    return text


def create_arguments(
    *, name: str, server_type: str, location: str, image: str, ssh_key: str, user_data: Path
) -> list[str]:
    return [
        "server",
        "create",
        "--name",
        name,
        "--type",
        server_type,
        "--location",
        location,
        "--image",
        image,
        "--ssh-key",
        ssh_key,
        "--label",
        f"pilot-run={name}",
        "--user-data-from-file",
        str(user_data),
        "--output",
        "json",
    ]


def parse_server(payload: str) -> tuple[str, str]:
    """Return (ip, name) from `hcloud server create --output json`."""
    data = json.loads(payload)
    ip = data["server"]["public_net"]["ipv4"]["ip"]
    return ip, data["server"]["name"]


def base_env(token: str) -> dict[str, str]:
    environment = dict(os.environ)
    environment["HCLOUD_TOKEN"] = token
    return environment


def hcloud(
    arguments: list[str], *, token: str, capture: bool = True, timeout: float = 300
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["hcloud", *arguments],
        capture_output=capture,
        text=True,
        check=False,
        timeout=timeout,
        env=base_env(token),
    )


def server_off(*, token: str, name: str) -> bool:
    """Return true when hcloud reports a terminal powered-off/deleting state."""
    result = hcloud(["server", "describe", name, "--output", "json"], token=token)
    if result.returncode != 0:
        return False
    try:
        status = json.loads(result.stdout)["server"]["status"]
    except (KeyError, TypeError, ValueError):
        return False
    return status in {"off", "deleting"}


def wait_for_sentinel(
    *,
    ip: str,
    user: str,
    deadline: float,
    interval: float = 15.0,
    host_off=lambda: False,
) -> bool:
    """Poll for the run sentinel; cheap ssh rather than cloud API calls."""
    ssh = [
        "ssh",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=no",
        "-o",
        "UserKnownHostsFile=/dev/null",
        "-o",
        "ConnectTimeout=10",
        f"{user}@{ip}",
        f"test -e {SENTINEL}",
    ]
    while time.monotonic() < deadline:
        if subprocess.run(ssh, capture_output=True, check=False).returncode == 0:
            return True
        if host_off():
            print("error: pilot host powered off before writing its sentinel", file=sys.stderr)
            return False
        time.sleep(interval)
    return False


def collect(*, ip: str, user: str, destination: Path) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    source = f"{user}@{ip}:{EVIDENCE_DIR}/"
    options = [
        "-az",
        "--timeout=60",
        "-e",
        "ssh -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null",
    ]
    result = subprocess.run(
        ["rsync", *options, source, str(destination) + "/"], capture_output=True, text=True
    )
    if result.returncode != 0:
        raise RuntimeError(f"evidence collection failed: {result.stderr.strip()[-800:]}")


def destroy(*, token: str, name: str) -> None:
    result = hcloud(["server", "delete", name], token=token)
    if result.returncode != 0:
        print(
            f"warning: delete failed for {name}: {result.stderr.strip()[-400:]}\n"
            f"         retry with: hcloud server delete {name}",
            file=sys.stderr,
        )


def paid_hour_check(profile: str, minimum: int, allow_short: bool) -> str | None:
    """Return a refusal message when the profile cannot fill the paid hour."""
    busy = PROFILE_BUSY_MINUTES.get(profile)
    if busy is None or allow_short or busy >= minimum:
        return None
    return (
        f"refusing to rent for profile {profile!r}: it keeps the host busy for about "
        f"{busy} min, but Hetzner bills every started hour in full, so roughly "
        f"{max(0, 60 - busy)} paid minutes would be unused. Use the 'hour' profile "
        f"(designed to fill the hour), or pass --allow-short-run if the waste is intended."
    )


def utilisation(seconds: float) -> tuple[int, int, float]:
    """Return (used minutes, billed hours, utilisation percent)."""
    used = int(seconds // 60)
    billed_hours = max(1, -(-int(seconds) // 3600))
    return used, billed_hours, (seconds / 3600.0) * 100.0


def report_utilisation(settings: "RunSettings", seconds: float) -> None:
    used, billed_hours, percent = utilisation(seconds)
    print(f"billing: used {used} min of {billed_hours} paid hour(s) ({percent:.0f}% utilisation)")
    minimum = PROFILE_BUSY_MINUTES.get(settings.profile, 0)
    if used < minimum:
        print(
            f"warning: profile {settings.profile!r} finished after {used} min "
            f"(expected about {minimum}); paid time was left unused",
            file=sys.stderr,
        )


def read_exit_status(path: Path) -> int | None:
    """Read the recipe's published status; missing or malformed means failure."""
    try:
        text = path.read_text(encoding="utf-8").strip()
    except OSError:
        return None
    try:
        status = int(text)
    except ValueError:
        return None
    return status if 0 <= status <= 255 else None


@dataclass
class RunSettings:
    server_type: str
    location: str
    image: str
    ssh_key: str
    ssh_user: str
    commit: str
    repo: str
    profile: str
    max_lifetime: int
    keep_on_failure: bool
    evidence: Path


def run(settings: RunSettings, token: str) -> int:
    name = f"pilot-{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}-{secrets.token_hex(2)}"
    values = {
        "REPO": settings.repo,
        "COMMIT": settings.commit,
        "PROFILE": settings.profile,
        "RUN_ID": name,
        "MAX_LIFETIME_MIN": str(settings.max_lifetime),
    }
    rendered = render(TEMPLATE, values)
    with tempfile.NamedTemporaryFile("w", suffix=".yaml", delete=False) as handle:
        handle.write(rendered)
        user_data = Path(handle.name)
    deadline = time.monotonic() + settings.max_lifetime * 60 - 60
    started = time.monotonic()
    ip = ""
    succeeded = False
    try:
        print(f"creating {name} ({settings.server_type}, {settings.location})")
        created = hcloud(
            create_arguments(
                name=name,
                server_type=settings.server_type,
                location=settings.location,
                image=settings.image,
                ssh_key=settings.ssh_key,
                user_data=user_data,
            ),
            token=token,
            timeout=600,
        )
        if created.returncode != 0:
            print(f"error: create failed: {created.stderr.strip()[-800:]}", file=sys.stderr)
            return 1
        ip, server_name = parse_server(created.stdout)
        print(f"server {server_name} is up at {ip}; waiting for the recipe")
        if not wait_for_sentinel(
            ip=ip,
            user=settings.ssh_user,
            deadline=deadline,
            host_off=lambda: server_off(token=token, name=name),
        ):
            print("error: the recipe did not finish before --max-lifetime", file=sys.stderr)
            return 1
        collect(ip=ip, user=settings.ssh_user, destination=settings.evidence)
        report_utilisation(settings, time.monotonic() - started)
        status = read_exit_status(settings.evidence / "env/exit.txt")
        if status is None:
            print(
                "error: the pilot recipe did not publish env/exit.txt; treating the run as failed",
                file=sys.stderr,
            )
            return 1
        if status != 0:
            print(
                f"error: the pilot recipe exited with status {status}; evidence is in {settings.evidence}",
                file=sys.stderr,
            )
            return 1
        succeeded = True
        print(f"evidence collected in {settings.evidence}")
        return 0
    finally:
        user_data.unlink(missing_ok=True)
        if ip and (succeeded or not settings.keep_on_failure):
            destroy(token=token, name=name)
            print(f"destroyed {name}")
        elif ip:
            print(
                f"kept {name} because --keep-on-failure was set; remove it with:\n"
                f"  hcloud server delete {name}"
            )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("run", "cleanup"))
    parser.add_argument("--token-file", type=Path, default=None)
    parser.add_argument("--server-type", default="ccx33", help="Hetzner type (default: ccx33)")
    parser.add_argument("--location", default="hel1")
    parser.add_argument("--image", default="ubuntu-24.04")
    parser.add_argument("--ssh-key", default="pilot")
    parser.add_argument("--ssh-user", default=DEFAULT_SSH_USER)
    parser.add_argument("--repo", default=DEFAULT_REPO)
    parser.add_argument("--commit", default="origin/main")
    parser.add_argument(
        "--profile", choices=("matrix", "gate", "both", "hour"), default="hour"
    )
    parser.add_argument(
        "--max-lifetime",
        type=int,
        default=240,
        help="minutes before both the host and this client give up (default: 240)",
    )
    parser.add_argument("--evidence", type=Path, default=ROOT / "target/pilot-evidence")
    parser.add_argument(
        "--minimum-busy-minutes",
        type=int,
        default=DEFAULT_MINIMUM_BUSY_MINUTES,
        help=(
            "refuse a profile that cannot keep the host busy this long "
            f"(default: {DEFAULT_MINIMUM_BUSY_MINUTES}); Hetzner bills full started hours"
        ),
    )
    parser.add_argument(
        "--allow-short-run",
        action="store_true",
        help="rent anyway although the profile uses less than the paid hour",
    )
    parser.add_argument(
        "--keep-on-failure",
        action="store_true",
        help="keep a failed host for debugging (billing continues)",
    )
    parser.add_argument("--label", default=None, help="cleanup: delete every server with this label")
    parser.add_argument("--dry-run", action="store_true", help="render and print, contact nothing")
    args = parser.parse_args(argv)

    if args.max_lifetime < 10:
        parser.error("--max-lifetime must be at least 10 minutes")
    if args.command == "run" and args.max_lifetime < MATRIX_MIN_LIFETIME.get(args.profile, 0):
        parser.error(f"--profile {args.profile} requires --max-lifetime >= {MATRIX_MIN_LIFETIME[args.profile]} minutes")
    if ":" in (args.commit or "") or " " in (args.commit or ""):
        parser.error("--commit must be a single ref or SHA")

    token = ""
    if not args.dry_run:
        token = read_token(args.token_file)

    if args.command == "cleanup":
        if not args.label:
            parser.error("cleanup needs --label pilot-run=<name>")
        if args.dry_run:
            print(f"would run: hcloud server delete -l {args.label}")
            return 0
        result = hcloud(["server", "delete", "-l", args.label, "--yes"], token=token)
        if result.returncode != 0:
            print(f"error: cleanup failed: {result.stderr.strip()[-600:]}", file=sys.stderr)
            return 1
        print(f"deleted servers labelled {args.label}")
        return 0

    refusal = paid_hour_check(args.profile, args.minimum_busy_minutes, args.allow_short_run)
    if refusal is not None:
        print(f"error: {refusal}", file=sys.stderr)
        return 2

    settings = RunSettings(
        server_type=args.server_type,
        location=args.location,
        image=args.image,
        ssh_key=args.ssh_key,
        ssh_user=args.ssh_user,
        commit=args.commit,
        repo=args.repo,
        profile=args.profile,
        max_lifetime=args.max_lifetime,
        keep_on_failure=args.keep_on_failure,
        evidence=args.evidence,
    )
    if args.dry_run:
        rendered = render(
            TEMPLATE,
            {
                "REPO": settings.repo,
                "COMMIT": settings.commit,
                "PROFILE": settings.profile,
                "RUN_ID": "dry-run",
                "MAX_LIFETIME_MIN": str(settings.max_lifetime),
            },
        )
        command = create_arguments(
            name="pilot-dry-run",
            server_type=settings.server_type,
            location=settings.location,
            image=settings.image,
            ssh_key=settings.ssh_key,
            user_data=Path("<rendered cloud-init>"),
        )
        print("cloud-init bytes:", len(rendered))
        print("would run:", " ".join(["hcloud", *command]))
        print("then: wait for", SENTINEL, "and rsync", EVIDENCE_DIR)
        print("finally: hcloud server delete pilot-<run>")
        return 0

    for binary in ("hcloud", "ssh", "rsync"):
        if shutil.which(binary) is None:
            print(f"error: {binary} is required on this machine", file=sys.stderr)
            return 2
    return run(settings, token)


if __name__ == "__main__":
    raise SystemExit(main())
