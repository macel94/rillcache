#!/usr/bin/env python3
"""Drive the declared .NET cache-adapter benchmark matrix for the pilot (issue #872).

Runs `benchmarks/dotnet-pilot --benchmark` for the configurations the umbrella
story declares — 10,000 keys, 80% reads, 1 KiB and 16 KiB values, a 300-second
TTL, 32 connections, 1 and 16 in-flight operations per connection, TLS on and
persistence off, with a five-minute warm-up and three fifteen-minute runs — and
records one JSON file per configuration plus a combined matrix.

The driver never shrinks a declared parameter silently: `--smoke` is required for
short validation runs and stamps the result as non-evidence.

Usage (after building the release candidate and the pinned TLS references):
    python3 scripts/dotnet_benchmark.py --managed --output target/pilot-matrix
"""

from __future__ import annotations

import argparse
from contextlib import nullcontext
import json
import math
import re
import subprocess
import sys
from pathlib import Path

import dotnet_pilot
import pilot_servers
from upstream import common

ROOT = Path(__file__).resolve().parents[1]
PROJECT = ROOT / "benchmarks/dotnet-pilot"
ASSEMBLY = PROJECT / "bin/Release/net10.0/PilotChecks.dll"

DECLARED = {
    "keys": 10_000,
    "read_ratio": 0.8,
    "ttl_seconds": 300,
    "connections": 32,
    "warmup_seconds": 300,
    "run_seconds": 900,
    "runs": 3,
    "value_bytes": (1024, 16_384),
    "inflight": (1, 16),
}


def configurations(smoke: bool) -> list[dict]:
    settings = dict(DECLARED)
    value_sizes = settings.pop("value_bytes")
    inflight_values = settings.pop("inflight")
    if smoke:
        settings.update(
            warmup_seconds=3,
            run_seconds=5,
            runs=2,
            keys=2000,
            connections=8,
        )
    return [
        {"value_bytes": value_bytes, "inflight": inflight, **settings}
        for value_bytes in value_sizes
        for inflight in inflight_values
    ]


def run_configuration(
    dotnet: Path, label: str, server: str, tls_fingerprint: str | None, config: dict,
    output: Path, server_pid: int | None, smoke: bool,
    candidate_binary_sha256: str | None = None,
) -> dict:
    command = [
        str(dotnet),
        str(ASSEMBLY),
        "--benchmark",
        "--label",
        label,
        "--server",
        server,
        "--connections",
        str(config["connections"]),
        "--inflight",
        str(config["inflight"]),
        "--keys",
        str(config["keys"]),
        "--value-bytes",
        str(config["value_bytes"]),
        "--read-ratio",
        str(config["read_ratio"]),
        "--ttl-seconds",
        str(config["ttl_seconds"]),
        "--warmup-seconds",
        str(config["warmup_seconds"]),
        "--run-seconds",
        str(config["run_seconds"]),
        "--runs",
        str(config["runs"]),
        "--out",
        str(output),
    ]
    if tls_fingerprint:
        command.extend(["--tls-cert-fingerprint", tls_fingerprint])
    if server_pid is not None:
        command.extend(["--server-pid", str(server_pid)])
    # The per-cell directory retains the command, exit, stderr and server log even
    # if the client fails or returns only some of the declared repetitions.
    result = common.command(command, output.with_suffix(""), timeout=7200)
    if result["exit_code"] or result.get("timed_out"):
        raise RuntimeError(f"client failed; see {output.with_suffix('')}")
    record = json.loads(output.read_text(encoding="utf-8"))
    validate_record(record, config, label, server, tls_fingerprint is not None, server_pid)
    record["smoke"] = smoke
    if label == "rillcache" and candidate_binary_sha256:
        record["candidate_binary_sha256"] = candidate_binary_sha256
    common.save(output, record)
    return record


def validate_record(record: dict, config: dict, label: str, server: str, tls: bool, server_pid: int | None) -> None:
    expected = {key: value for key, value in config.items() if key != "runs"}
    expected.update(label=label, server=server, tls=tls, clean=True, server_pid=server_pid, warmup_errors=0)
    if any(key not in record or record[key] != value for key, value in expected.items()):
        raise ValueError(f"{label}: benchmark identity, parameters or outcome differ from the request")
    runs = record["runs"]
    if len(runs) != config["runs"]:
        raise ValueError(f"{label}: incomplete repetitions")
    # The client's millisecond cancellation timer and high-resolution stopwatch
    # can differ by a few ticks. Do not mistake rounding for a shortened cell.
    minimum_seconds = config["run_seconds"] - 0.010
    for number, run in enumerate(runs, 1):
        if (run["run"] != number or run["errors"] != 0 or run["operations"] <= 0
                or not math.isfinite(run["seconds"]) or run["seconds"] < minimum_seconds
                or not math.isfinite(run["operations_per_second"]) or run["operations_per_second"] <= 0
                or not 0 <= run["hit_rate"] <= 1):
            raise ValueError(f"{label}: invalid repetition {number}")
        rss = run.get("server_rss_bytes")
        if server_pid is not None and (not isinstance(rss, int) or rss <= 0):
            raise ValueError(f"{label}: no owned server RSS at repetition {number}")


def summarize(records: list[dict], smoke: bool) -> str:
    lines = [
        "| Server | Value bytes | In flight | Run | ops/s | p50 µs | p95 µs | p99 µs | p999 µs | errors | hit rate | server RSS bytes | server cgroup bytes |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for record in records:
        for run in record["runs"]:
            lines.append(
                f"| {record['label']} | {record['value_bytes']} | {record['inflight']} | "
                f"{run['run']} | {run['operations_per_second']:.0f} | {run['p50_us']} | "
                f"{run['p95_us']} | {run['p99_us']} | {run['p999_us']} | {run['errors']} | "
                f"{run['hit_rate']:.3f} | {run.get('server_rss_bytes') or '—'} | "
                f"{run.get('server_cgroup_bytes') or '—'} |"
            )
    if smoke:
        lines.append("")
        lines.append(
            "**Smoke run: shortened durations and reduced connections/keys. "
            "Not pilot evidence.**"
        )
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--server", action="append", metavar="LABEL=HOST:PORT")
    mode.add_argument("--managed", action="store_true", help="start and join each pinned TLS server locally")
    parser.add_argument("--candidate", type=Path, default=ROOT / "target/release/rillcache")
    parser.add_argument("--ca-cert", type=Path, default=None,
                        help="legacy argument; TLS identity is pinned with --server-cert")
    parser.add_argument("--server-cert", type=Path, default=None, help="served certificate to pin")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--smoke", action="store_true", help="short validation run, not evidence")
    args = parser.parse_args(argv)

    targets = {}
    for entry in args.server or []:
        label, _, address = entry.partition("=")
        if not re.fullmatch(r"[A-Za-z0-9_-]+", label) or not address or label in targets:
            parser.error(f"--server expects a unique LABEL=HOST:PORT, got {entry!r}")
        targets[label] = address
    if args.managed:
        if args.server_cert or args.ca_cert:
            parser.error("--managed uses the repository's test certificate and CA")
        targets = dict.fromkeys(("rillcache", "redis", "valkey"))
    elif args.server_cert is None and (args.ca_cert is not None or not args.smoke):
        parser.error("a non-smoke run requires --server-cert to pin TLS")

    dotnet = dotnet_pilot.find_dotnet()
    if dotnet is None:
        print(f"FAIL: {dotnet_pilot.skip_reason()}", file=sys.stderr)
        return 1
    certificate = pilot_servers.CHAIN if args.managed else args.server_cert
    output = args.output.resolve()
    records: list[dict] = []
    candidate_binary_sha256 = None
    candidate_source_sha = None
    candidate_source_dirty = None
    try:
        if args.managed:
            candidate_path = args.candidate.resolve(strict=True)
            candidate_binary_sha256 = common.digest(candidate_path)
            candidate_source_sha = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True, timeout=30
            ).strip()
            candidate_source_dirty = bool(subprocess.check_output(
                ["git", "status", "--porcelain"], cwd=ROOT, text=True, timeout=30
            ).strip())
        output.mkdir(parents=True, exist_ok=False)
        # Mark status before starting the first cell, including partial smokes.
        common.save(output / "status.json", {
            "smoke": args.smoke, "managed": args.managed, "complete": False,
            "candidate_binary_sha256": candidate_binary_sha256,
            "candidate_source_sha": candidate_source_sha,
            "candidate_source_dirty": candidate_source_dirty,
        })
        tls_fingerprint = dotnet_pilot.certificate_fingerprint(certificate) if certificate else None
        sdk = subprocess.check_output([str(dotnet), "--version"], cwd=PROJECT, text=True, timeout=30).strip()
        pins = dotnet_pilot.pins()
        if sdk != pins["sdk"]["version"]:
            raise RuntimeError(f"expected .NET SDK {pins['sdk']['version']}, got {sdk}")
        common.checked([str(dotnet), "restore", "--locked-mode"], output / "restore", cwd=PROJECT)
        dotnet_pilot.build(dotnet, restore=False)
        for label, server in targets.items():
            for config in configurations(args.smoke):
                name = f"{label}-v{config['value_bytes']}-p{config['inflight']}"
                path = output / f"{name}.json"
                print(f"running {name}", file=sys.stderr, flush=True)
                endpoint = (
                    pilot_servers.managed_server(
                        label, args.candidate, output / name / "server",
                        candidate_binary_sha256 if label == "rillcache" else None,
                    )
                    if args.managed else nullcontext((server, None))
                )
                with endpoint as (address, pid):
                    records.append(run_configuration(
                        dotnet, label, address, tls_fingerprint, config, path, pid, args.smoke,
                        candidate_binary_sha256 if label == "rillcache" else None,
                    ))
    except (OSError, KeyError, TypeError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1

    payload = {
        "issue": 872,
        "declared": DECLARED,
        "smoke": args.smoke,
        "managed": args.managed,
        "tls_pinned_by_sha256": tls_fingerprint,
        "client_sha256": common.digest(ASSEMBLY),
        "candidate_binary_sha256": candidate_binary_sha256,
        "candidate_source_sha": candidate_source_sha,
        "candidate_source_dirty": candidate_source_dirty,
        "pins": pins,
        "records": records,
    }
    common.save(output / "matrix.json", payload)
    summary = summarize(records, args.smoke)
    (output / "matrix.md").write_text(summary, encoding="utf-8")
    common.save(output / "status.json", {
        "smoke": args.smoke, "managed": args.managed, "complete": True,
        "candidate_binary_sha256": candidate_binary_sha256,
        "candidate_source_sha": candidate_source_sha,
        "candidate_source_dirty": candidate_source_dirty,
    })
    print(summary, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
