#!/usr/bin/env python3
"""Rent, drive and destroy a disposable dedicated-CPU pilot benchmark host (issue #888).

The benchmark recipe lives in `ci/pilot-host-cloud-init.yaml`; this script only
creates one labelled server, waits for its sentinel, pulls the evidence and
destroys it. Everything runs from a laptop or a pipeline with the same command:

    python3 scripts/pilot_host.py run --token-file ~/hetzner.token \\
        --ssh-key rillcache-pilot --commit <sha> --profile matrix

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
DEFAULT_IDENTITY = Path("/root/.ssh/hetzner-pilot_ed25519")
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


def ssh_options(identity: Path | None) -> list[str]:
    options = [
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=no",
        "-o",
        "UserKnownHostsFile=/dev/null",
        "-o",
        "ConnectTimeout=10",
    ]
    if identity is not None:
        options.extend(["-i", str(identity), "-o", "IdentitiesOnly=yes"])
    return options


def wait_for_sentinel(
    *,
    ip: str,
    user: str,
    deadline: float,
    identity: Path | None = None,
    interval: float = 15.0,
) -> bool:
    """Poll for the run sentinel; cheap ssh rather than cloud API calls."""
    ssh = [
        "ssh",
        *ssh_options(identity),
        f"{user}@{ip}",
        f"test -e {SENTINEL}",
    ]
    while time.monotonic() < deadline:
        if subprocess.run(ssh, capture_output=True, check=False).returncode == 0:
            return True
        time.sleep(interval)
    return False


def rsync_ssh(identity: Path | None) -> str:
    return "ssh " + " ".join(ssh_options(identity))


def collect(
    *, ip: str, user: str, destination: Path, identity: Path | None = None
) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    source = f"{user}@{ip}:{EVIDENCE_DIR}/"
    options = ["-az", "--timeout=60", "-e", rsync_ssh(identity)]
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


@dataclass
class RunSettings:
    server_type: str
    location: str
    image: str
    ssh_key: str
    ssh_user: str
    ssh_identity: Path | None
    commit: str
    ref: str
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
        "REF": settings.ref,
        "PROFILE": settings.profile,
        "RUN_ID": name,
        "MAX_LIFETIME_MIN": str(settings.max_lifetime),
    }
    rendered = render(TEMPLATE, values)
    with tempfile.NamedTemporaryFile("w", suffix=".yaml", delete=False) as handle:
        handle.write(rendered)
        user_data = Path(handle.name)
    deadline = time.monotonic() + settings.max_lifetime * 60 - 60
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
            identity=settings.ssh_identity,
        ):
            print("error: the recipe did not finish before --max-lifetime", file=sys.stderr)
            return 1
        collect(
            ip=ip,
            user=settings.ssh_user,
            destination=settings.evidence,
            identity=settings.ssh_identity,
        )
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
    parser.add_argument("--ssh-key", default="rillcache-pilot")
    parser.add_argument("--ssh-user", default=DEFAULT_SSH_USER)
    parser.add_argument(
        "--ssh-identity",
        type=Path,
        default=DEFAULT_IDENTITY,
        help=f"private key used for ssh/rsync (default: {DEFAULT_IDENTITY})",
    )
    parser.add_argument("--repo", default=DEFAULT_REPO)
    parser.add_argument(
        "--ref",
        default="main",
        help="branch to clone on the host (default: main); a commit must be an ancestor of it",
    )
    parser.add_argument(
        "--commit",
        default="",
        help="optional commit to check out after cloning the ref (default: the ref tip)",
    )
    parser.add_argument(
        "--profile", choices=("smoke", "matrix", "gate", "both"), default="matrix"
    )
    parser.add_argument(
        "--max-lifetime",
        type=int,
        default=240,
        help="minutes before both the host and this client give up (default: 240)",
    )
    parser.add_argument("--evidence", type=Path, default=ROOT / "target/pilot-evidence")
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
    if any(character in args.ref for character in (" ", ":", "\t")):
        parser.error("--ref must be a simple branch or tag name")
    if args.commit and any(character in args.commit for character in (" ", ":", "\t")):
        parser.error("--commit must be a single SHA")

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

    identity = args.ssh_identity if args.ssh_identity and args.ssh_identity.is_file() else None
    if identity is None and not args.dry_run:
        print(
            f"warning: {args.ssh_identity} not found; falling back to the ssh agent and ~/.ssh/config",
            file=sys.stderr,
        )
    settings = RunSettings(
        server_type=args.server_type,
        location=args.location,
        image=args.image,
        ssh_key=args.ssh_key,
        ssh_user=args.ssh_user,
        ssh_identity=identity,
        commit=args.commit,
        ref=args.ref,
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
                "REF": settings.ref,
        "REF": settings.ref,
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
        print("would run:", " ".join(command))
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
