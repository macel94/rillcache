#!/usr/bin/env python3
"""Provision a disposable dedicated-CPU pilot benchmark host.

The command creates exactly one labelled Hetzner Cloud server, waits for the
cloud-init run to publish a sentinel, copies the evidence directory back and
destroys the server. It is deliberately a thin client: all benchmark logic is in
the cloud-init recipe and repository scripts, and no secret is placed in argv.

Examples:
    scripts/pilot_host.py run --commit "$(git rev-parse HEAD)" --profile standard
    scripts/pilot_host.py run --commit HEAD --dry-run
    scripts/pilot_host.py cleanup --label rillcache-pilot-abc123

Token: HCLOUD_TOKEN in the environment, or --token-file PATH. The token is
exported only to the hcloud child process.
"""

import argparse
import datetime
import json
import os
import re
import shlex
import signal
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RECIPE = ROOT / "ci/pilot-host.cloud-init.yaml"
DEFAULT_EVIDENCE = ROOT / "target/pilot-evidence"
LABEL_KEY = "rillcache-pilot"
RUN_LABEL = "run"
DEFAULT_SERVER_TYPE = "ccx33"
DEFAULT_IMAGE = "ubuntu-24.04"
DEFAULT_LOCATION = "nbg1"
DEFAULT_MAX_LIFETIME = 75 * 60
WAIT_POLL_SECONDS = 10
MAX_EVIDENCE_BYTES = 512 * 1024 * 1024
PROFILES = ("smoke", "standard", "extended")


class PilotError(RuntimeError):
    pass


def parse_duration(value: str) -> int:
    match = re.fullmatch(r"\s*(\d+)\s*([smh]?)\s*", value)
    if match is None:
        raise argparse.ArgumentTypeError("duration must be seconds or use s/m/h")
    amount = int(match[1])
    unit = match[2] or "s"
    seconds = amount * {"s": 1, "m": 60, "h": 3600}[unit]
    if seconds < 60 or seconds > 24 * 3600:
        raise argparse.ArgumentTypeError("duration must be between 1 minute and 24 hours")
    return seconds


def validate_label(value: str) -> str:
    if not re.fullmatch(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?", value):
        raise argparse.ArgumentTypeError(
            "label must be 1..63 lowercase letters, digits or hyphens and cannot start/end with a hyphen"
        )
    return value


def read_token(path: Path | None) -> str:
    if path is not None:
        try:
            token = path.read_text().strip()
        except OSError as error:
            raise PilotError(f"cannot read token file {path}: {error}") from error
        if not token:
            raise PilotError("token file is empty")
        return token
    token = os.environ.get("HCLOUD_TOKEN", "").strip()
    if not token:
        raise PilotError("set HCLOUD_TOKEN or pass --token-file")
    return token


def render_recipe(commit: str, label: str, profile: str, lifetime: int) -> str:
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise PilotError("--commit must be a full 40-hex commit")
    if profile not in PROFILES:
        raise PilotError(f"unknown profile {profile!r}; use {', '.join(PROFILES)}")
    text = RECIPE.read_text()
    replacements = {
        "__COMMIT__": commit,
        "__LABEL__": label,
        "__PROFILE__": profile,
        "__MAX_LIFETIME_SECONDS__": str(lifetime),
    }
    for placeholder, value in replacements.items():
        if placeholder not in text:
            raise PilotError(f"recipe is missing {placeholder}")
        text = text.replace(placeholder, value)
    if "__" in re.sub(r"\$\{[^}]+\}", "", text):
        raise PilotError("recipe still contains an unrecognised placeholder")
    return text


def command_display(argv: list[str]) -> str:
    return " ".join(shlex.quote(part) for part in argv)


class Hcloud:
    def __init__(self, token: str, *, dry_run: bool = False):
        self.token = token
        self.dry_run = dry_run
        self.actions: list[list[str]] = [["hcloud", "version"]]

    def run(self, argv: list[str], *, capture: bool = True) -> str:
        self.actions.append(["hcloud", *argv])
        if self.dry_run:
            return ""
        environment = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": os.environ.get("HOME", "/root"),
            "LC_ALL": "C",
            "HCLOUD_TOKEN": self.token,
        }
        result = subprocess.run(
            ["hcloud", *argv],
            check=False,
            capture_output=capture,
            text=True,
            env=environment,
        )
        if result.returncode != 0:
            detail = (result.stderr or result.stdout or "").strip()
            raise PilotError(f"hcloud {' '.join(argv[:2])} failed: {detail[:400]}")
        return result.stdout if capture else ""

    def create(self, *, name: str, server_type: str, image: str, location: str,
               ssh_key: str, user_data: Path) -> str:
        argv = [
            "server", "create", "--name", name,
            "--type", server_type, "--image", image, "--location", location,
            "--label", f"{LABEL_KEY}=1", "--label", f"{RUN_LABEL}={name}",
            "--user-data-from-file", str(user_data),
        ]
        if ssh_key:
            argv += ["--ssh-key", ssh_key]
        argv += ["--output", "json"]
        output = self.run(argv)
        if self.dry_run:
            return "203.0.113.10"
        try:
            payload = json.loads(output)
            return payload["server"]["public_net"]["ipv4"]["ip"]
        except (KeyError, TypeError, ValueError) as error:
            raise PilotError("hcloud create response has no public IPv4 address") from error

    def destroy(self, name: str) -> None:
        self.run(["server", "delete", name])

    def find(self, label: str | None) -> list[str]:
        selector = f"{LABEL_KEY}=1"
        if label:
            selector += f",{RUN_LABEL}={label}"
        output = self.run(["server", "list", "-l", selector, "-o", "json"])
        if self.dry_run:
            return []
        try:
            payload = json.loads(output)
        except ValueError as error:
            raise PilotError("hcloud server list returned invalid JSON") from error
        return [server["name"] for server in payload if isinstance(server, dict) and server.get("name")]


def ssh_ready(ip: str, identity: Path | None, *, timeout: int = 10) -> bool:
    argv = ["ssh", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=accept-new",
            "-o", f"ConnectTimeout={timeout}", "-o", "ServerAliveInterval=5"]
    if identity is not None:
        argv += ["-i", str(identity)]
    argv += [f"root@{ip}", "test", "-f", "/var/lib/pilot/DONE"]
    result = subprocess.run(argv, check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return result.returncode == 0


def collect(ip: str, identity: Path | None, output: Path) -> None:
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = output.with_suffix(output.suffix + ".partial")
    if temporary.exists():
        raise PilotError(f"evidence staging path already exists: {temporary}")
    argv = ["scp", "-r", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=accept-new"]
    if identity is not None:
        argv += ["-i", str(identity)]
    argv += [f"root@{ip}:/var/lib/pilot/evidence", str(temporary)]
    result = subprocess.run(argv, check=False, capture_output=True, text=True)
    if result.returncode != 0:
        raise PilotError(f"evidence copy failed: {(result.stderr or '').strip()[:400]}")
    temporary.rename(output)


def run(args: argparse.Namespace) -> int:
    token = "" if args.dry_run else read_token(args.token_file)
    if args.output.exists():
        raise PilotError(f"evidence path already exists: {args.output}")
    if not args.dry_run and not args.ssh_key:
        raise PilotError("--ssh-key is required for a real run so evidence can be collected")
    label = args.label or f"rillcache-pilot-{datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%d%H%M%S')}"
    validate_label(label)
    commit = subprocess.run(["git", "-C", str(ROOT), "rev-parse", args.commit],
                            check=False, capture_output=True, text=True)
    if commit.returncode != 0:
        raise PilotError(f"cannot resolve commit {args.commit!r}: {commit.stderr.strip()}")
    commit_sha = commit.stdout.strip()
    recipe = render_recipe(commit_sha, label, args.profile, args.max_lifetime)
    recipe_path = args.output.parent / f"{label}.cloud-init.yaml"
    recipe_path.parent.mkdir(parents=True, exist_ok=True)
    recipe_path.write_text(recipe)
    hcloud = Hcloud(token, dry_run=args.dry_run)


    ip = hcloud.create(
        name=label,
        server_type=args.server_type,
        image=args.image,
        location=args.location,
        ssh_key=args.ssh_key,
        user_data=recipe_path,
    )
    if args.dry_run:
        print(f"# recipe: {recipe_path}")
        print(f"# commit: {commit_sha} profile={args.profile} lifetime={args.max_lifetime}s")
        for action in hcloud.actions:
            print(command_display(action))
        print(command_display(["ssh", f"root@{ip}", "cat", "/opt/pilot/evidence/summary.md"]))
        print(command_display(["scp", "-r", f"root@{ip}:/var/lib/pilot/evidence", str(args.output)]))
        print(command_display(["hcloud", "server", "delete", label]))
        return 0

    deadline = time.monotonic() + args.max_lifetime
    completed = False
    failure: Exception | None = None
    try:
        while time.monotonic() < deadline:
            if ssh_ready(ip, args.ssh_identity):
                completed = True
                break
            time.sleep(WAIT_POLL_SECONDS)
        if not completed:
            failure = PilotError(f"pilot sentinel not ready within {args.max_lifetime}s")
        else:
            collect(ip, args.ssh_identity, args.output)
    except BaseException as error:  # noqa: BLE001 - always preserve the cleanup path
        failure = error

    keep = failure is not None and args.keep_on_failure
    if keep:
        print(f"kept failed host {label} ({ip}); evidence path {args.output}", file=sys.stderr)
        print(f"cleanup: {Path(sys.argv[0]).name} cleanup --label {label}", file=sys.stderr)
    else:
        try:
            hcloud.destroy(label)
            print(f"destroyed host {label}", file=sys.stderr)
        except BaseException:
            if not isinstance(failure, BaseException):
                raise
    if failure is not None:
        if isinstance(failure, KeyboardInterrupt):
            print("pilot interrupted; host cleanup attempted", file=sys.stderr)
            return 130
        if not isinstance(failure, PilotError):
            raise PilotError(str(failure)) from failure
        raise failure
    print(f"evidence: {args.output}")
    return 0


def cleanup(args: argparse.Namespace) -> int:
    token = "" if args.dry_run else read_token(args.token_file)
    hcloud = Hcloud(token, dry_run=args.dry_run)
    servers = hcloud.find(args.label)
    if args.dry_run:
        for action in hcloud.actions:
            print(command_display(action))
        return 0
    if not servers:
        print("no labelled pilot hosts found")
        return 0
    for name in servers:
        hcloud.destroy(name)
        print(f"destroyed host {name}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--token-file", type=Path, help="read the Hetzner token from this file")
    sub = parser.add_subparsers(dest="action", required=True)

    create = sub.add_parser("run", help="create, run, collect and destroy one pilot host")
    create.add_argument("--commit", default="HEAD")
    create.add_argument("--profile", choices=PROFILES, default="standard")
    create.add_argument("--max-lifetime", type=parse_duration, default=DEFAULT_MAX_LIFETIME)
    create.add_argument("--label", type=validate_label)
    create.add_argument("--server-type", default=DEFAULT_SERVER_TYPE)
    create.add_argument("--image", default=DEFAULT_IMAGE)
    create.add_argument("--location", default=DEFAULT_LOCATION)
    create.add_argument("--ssh-key", default="")
    create.add_argument("--ssh-identity", type=Path)
    create.add_argument("--output", type=Path, default=DEFAULT_EVIDENCE)
    create.add_argument("--keep-on-failure", action="store_true")
    create.add_argument("--dry-run", action="store_true")
    create.set_defaults(func=run)

    remove = sub.add_parser("cleanup", help="destroy labelled pilot hosts")
    remove.add_argument("--label", type=validate_label)
    remove.add_argument("--dry-run", action="store_true")
    remove.set_defaults(func=cleanup)

    def interrupted(_signum, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupted)
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except PilotError as error:
        print(f"pilot_host: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
