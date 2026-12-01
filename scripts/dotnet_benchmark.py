#!/usr/bin/env python3
"""Drive the declared .NET cache-adapter benchmark matrix for the pilot (issue #872).

Runs `benchmarks/dotnet-pilot --benchmark` for the configurations the umbrella
story declares — 10,000 keys, 80% reads, 1 KiB and 16 KiB values, a 300-second
TTL, 32 connections, 1 and 16 in-flight operations per connection, TLS on and
persistence off, with a five-minute warm-up and three fifteen-minute runs — and
records one JSON file per configuration plus a combined matrix.

The driver never shrinks a declared parameter silently: `--smoke` is required for
short validation runs and stamps the result as non-evidence.

Usage:
    python3 scripts/dotnet_benchmark.py --server rillcache=127.0.0.1:6380 \\
        --ca-cert tests/fixtures/tls/ca.crt --server-cert tests/fixtures/tls/server.crt \\
        --output /root/perf-evidence/pilot-benchmark
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROJECT = ROOT / "benchmarks/dotnet-pilot"
ASSEMBLY = PROJECT / "bin/Release/net10.0/PilotChecks.dll"

spec = importlib.util.spec_from_file_location("dotnet_pilot", ROOT / "scripts/dotnet_pilot.py")
dotnet_pilot = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dotnet_pilot)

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


def fingerprint(certificate: Path) -> str:
    output = subprocess.run(
        ["openssl", "x509", "-in", str(certificate), "-noout", "-fingerprint", "-sha256"],
        capture_output=True,
        text=True,
        timeout=60,
        check=True,
    ).stdout.strip()
    return output.split("=", 1)[1].replace(":", "").lower()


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
    dotnet: Path, label: str, server: str, tls_fingerprint: str | None, config: dict, output: Path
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
    result = subprocess.run(command, capture_output=True, text=True, timeout=7200, check=False)
    if result.returncode != 0:
        raise RuntimeError(
            f"{label} value={config['value_bytes']} inflight={config['inflight']} failed "
            f"(exit {result.returncode}):\n{result.stdout[-1500:]}\n{result.stderr[-1500:]}"
        )
    return json.loads(output.read_text(encoding="utf-8"))


def summarize(records: list[dict], smoke: bool) -> str:
    lines = [
        "| Server | Value bytes | In flight | Run | ops/s | p50 µs | p95 µs | p99 µs | p999 µs | errors | hit rate | RSS bytes |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for record in records:
        for run in record["runs"]:
            lines.append(
                f"| {record['label']} | {record['value_bytes']} | {record['inflight']} | "
                f"{run['run']} | {run['operations_per_second']:.0f} | {run['p50_us']} | "
                f"{run['p95_us']} | {run['p99_us']} | {run['p999_us']} | {run['errors']} | "
                f"{run['hit_rate']:.3f} | {run['rss_bytes']} |"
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
    parser.add_argument("--server", action="append", required=True, metavar="LABEL=HOST:PORT")
    parser.add_argument("--ca-cert", type=Path, default=None, help="trust root for the TLS run")
    parser.add_argument("--server-cert", type=Path, default=None, help="served certificate to pin")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--smoke", action="store_true", help="short validation run, not evidence")
    args = parser.parse_args(argv)

    targets = []
    for entry in args.server:
        label, _, address = entry.partition("=")
        if not label or not address:
            parser.error(f"--server expects LABEL=HOST:PORT, got {entry!r}")
        targets.append((label, address))

    tls_fingerprint = None
    if args.server_cert is not None:
        tls_fingerprint = fingerprint(args.server_cert)
    if args.ca_cert is not None and tls_fingerprint is None:
        parser.error("--ca-cert needs --server-cert so the server identity can be pinned")

    dotnet = dotnet_pilot.find_dotnet()
    if dotnet is None:
        print(f"SKIP: {dotnet_pilot.skip_reason()}")
        return 0
    try:
        dotnet_pilot.build(dotnet, restore=True)
    except RuntimeError as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1

    args.output.mkdir(parents=True, exist_ok=True)
    records: list[dict] = []
    try:
        for label, server in targets:
            for config in configurations(args.smoke):
                name = f"{label}-v{config['value_bytes']}-p{config['inflight']}"
                path = args.output / f"{name}.json"
                print(f"running {name}", file=sys.stderr)
                records.append(
                    run_configuration(dotnet, label, server, tls_fingerprint, config, path)
                )
    except (RuntimeError, subprocess.SubprocessError, json.JSONDecodeError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1

    payload = {
        "issue": 872,
        "declared": DECLARED,
        "smoke": args.smoke,
        "tls_pinned_by_sha256": tls_fingerprint,
        "pins": dotnet_pilot.pins(),
        "records": records,
    }
    (args.output / "matrix.json").write_text(json.dumps(payload, indent=2) + "\n")
    summary = summarize(records, args.smoke)
    (args.output / "matrix.md").write_text(summary)
    print(summary, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
