#!/usr/bin/env python3
"""Run the .NET pilot client-conformance harness against one or more servers (issue #872).

Both required client libraries are exercised by `benchmarks/dotnet-pilot`:
StackExchange.Redis directly and Microsoft.Extensions.Caching.StackExchangeRedis
as the hash-backed distributed cache adapter.

The harness is an external test client, never a server dependency. The SDK and
package versions are pinned in `ci/pilot-dotnet-pins.json`; when the pinned SDK is
not present the runner prints the exact download and verification steps and exits
with a skip instead of pretending the client matrix ran.

Usage:
    python3 scripts/dotnet_pilot.py --server rillcache=127.0.0.1:6379
    python3 scripts/dotnet_pilot.py --server candidate=127.0.0.1:6379 \\
        --server redis=127.0.0.1:16380 --require-parity --json target/dotnet-pilot.json
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PINS = ROOT / "ci/pilot-dotnet-pins.json"
PROJECT = ROOT / "benchmarks/dotnet-pilot"
ASSEMBLY = PROJECT / "bin/Release/net10.0/PilotChecks.dll"


def pins() -> dict:
    return json.loads(PINS.read_text(encoding="utf-8"))


def find_dotnet() -> Path | None:
    environment = os.environ.get("DOTNET_ROOT")
    candidates = [Path(environment) / "dotnet"] if environment else []
    candidates.append(Path("/root/.cache/pilot-dotnet/sdk/dotnet"))
    for candidate in candidates:
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate
    found = shutil.which("dotnet")
    return Path(found) if found else None


def skip_reason() -> str:
    spec = pins()["sdk"]
    return (
        f"the pinned .NET SDK {spec['version']} is not installed; download "
        f"{spec['url']} and verify sha512 {spec['sha512']}, extract it to "
        "/root/.cache/pilot-dotnet/sdk (or set DOTNET_ROOT), then re-run"
    )


def run(command: list[str], *, capture: bool = False, check: bool = True):
    return subprocess.run(
        command,
        cwd=PROJECT if capture else ROOT,
        capture_output=capture,
        text=True,
        timeout=900,
        check=check,
    )


def build(dotnet: Path, restore: bool) -> None:
    command = [str(dotnet), "build", "-c", "Release"]
    if not restore:
        command.append("--no-restore")
    result = run(command, capture=True, check=False)
    if result.returncode != 0:
        raise RuntimeError(
            "the .NET harness did not build (NuGet restore needs network access "
            f"the first time):\n{result.stdout[-2000:]}\n{result.stderr[-2000:]}"
        )


def certificate_fingerprint(path: Path) -> str:
    output = subprocess.run(
        ["openssl", "x509", "-in", str(path), "-noout", "-fingerprint", "-sha256"],
        capture_output=True,
        text=True,
        timeout=60,
        check=True,
    ).stdout.strip()
    return output.split("=", 1)[1].replace(":", "").lower()


def execute(dotnet: Path, label: str, server: str, fingerprint: str | None) -> dict:
    command = [str(dotnet), str(ASSEMBLY), "--server", server, "--label", label]
    if fingerprint is not None:
        command.extend(["--tls-cert-fingerprint", fingerprint])
    result = run(
        command,
        capture=True,
        check=False,
    )
    try:
        report = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(
            f"{label} produced no harness report ({error}); stderr:\n{result.stderr[-2000:]}"
        ) from error
    report["exit_code"] = result.returncode
    report["stderr"] = result.stderr.strip()[-2000:]
    return report


def summarize(reports: list[dict], require_parity: bool) -> tuple[str, int]:
    """Return the markdown summary and the process exit code."""
    lines = ["| Check | " + " | ".join(report["label"] for report in reports) + " |"]
    lines.append("| --- | " + " | ".join("---" for _ in reports) + " |")
    names = [check["Name"] for check in reports[0]["checks"]]
    for name in names:
        cells = []
        for report in reports:
            match = next(
                (check for check in report["checks"] if check["Name"] == name), None
            )
            cells.append("pass" if match and match["Passed"] else "FAIL")
        lines.append(f"| {name} | " + " | ".join(cells) + " |")
    candidate = reports[0]
    failed = 0 if candidate["passed"] else 1
    lines.append("")
    lines.append(
        f"Candidate `{candidate['label']}`: "
        + ("all checks pass" if candidate["passed"] else "FAILED checks above")
    )
    for report in reports:
        details = [
            f"{check['Name']}: {check['Detail']}"
            for check in report["checks"]
            if not check["Passed"] or check["Name"] in (
                "empty_value_distinct_from_missing",
            )
        ]
        for detail in details:
            lines.append(f"- `{report['label']}` {detail}")
    if require_parity:
        for report in reports[1:]:
            for check in report["checks"]:
                counterpart = next(
                    (item for item in candidate["checks"] if item["Name"] == check["Name"]),
                    None,
                )
                if check["Passed"] != (counterpart and counterpart["Passed"]):
                    failed += 1
                    lines.append(
                        f"- parity mismatch on `{check['Name']}`: "
                        f"{report['label']}={check['Passed']} candidate="
                        f"{counterpart['Passed'] if counterpart else 'missing'}"
                    )
    return "\n".join(lines) + "\n", failed


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--server",
        action="append",
        required=True,
        metavar="LABEL=HOST:PORT",
        help="server under test; the first one is the candidate",
    )
    parser.add_argument("--no-restore", action="store_true", help="skip the NuGet restore step")
    parser.add_argument(
        "--server-cert",
        type=Path,
        default=None,
        help="served certificate to pin by SHA-256 when the servers expose TLS",
    )
    parser.add_argument("--require-parity", action="store_true")
    parser.add_argument("--json", type=Path, default=None)
    args = parser.parse_args(argv)

    targets = []
    for entry in args.server:
        label, _, address = entry.partition("=")
        if not label or not address:
            parser.error(f"--server expects LABEL=HOST:PORT, got {entry!r}")
        targets.append((label, address))

    dotnet = find_dotnet()
    if dotnet is None:
        print(f"SKIP: {skip_reason()}")
        return 0
    try:
        build(dotnet, restore=not args.no_restore)
        fingerprint = (
            certificate_fingerprint(args.server_cert) if args.server_cert is not None else None
        )
        reports = [
            execute(dotnet, label, address, fingerprint) for label, address in targets
        ]
    except (RuntimeError, subprocess.SubprocessError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1
    summary, failed = summarize(reports, args.require_parity)
    print(summary, end="")
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps({"pins": pins(), "servers": reports}, indent=2) + "\n")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
