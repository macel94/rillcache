#!/usr/bin/env python3
"""Turn a pilot host evidence directory into a committed benchmark record (issue #872).

The pilot host writes raw evidence (environment identity, the protected-gate
cohort, the .NET adapter matrix and the client-parity result). This script turns
that raw evidence into one markdown record, so no number is hand-copied and a
re-run regenerates the same document.

Usage:
    python3 scripts/pilot_report.py --evidence /root/perf-evidence/pilot-both \\
        --out docs/acceptance/pilot-benchmark-<sha>.md --run-cost-eur 2.55

Standard library only.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path


def read(path: Path, default: str = "") -> str:
    try:
        return path.read_text(encoding="utf-8").strip()
    except OSError:
        return default


def environment(evidence: Path) -> dict[str, str]:
    env = evidence / "env"
    return {
        "host": read(env / "cpu-model.txt", "unknown").split(":", 1)[-1].strip(),
        "cpus": read(env / "nproc.txt", "unknown"),
        "kernel": read(env / "uname.txt", "unknown"),
        "started": read(env / "started.txt", "unknown"),
        "finished": read(env / "finished.txt", "unknown"),
        "exit": read(env / "exit.txt", "unknown").splitlines()[0] if (env / "exit.txt").is_file() else "unknown",
        "checkout": read(env / "checked-out.txt", "unknown").splitlines()[0] if (env / "checked-out.txt").is_file() else "unknown",
        "cpupower": read(env / "cpupower.txt", "not recorded").splitlines()[0] if (env / "cpupower.txt").is_file() else "not recorded",
        "binaries": read(env / "binary.sha256", "not recorded"),
    }


def gate_rows(evidence: Path) -> tuple[dict | None, str]:
    path = evidence / "gate" / "manifest.json"
    if not path.is_file():
        return None, ""
    manifest = json.loads(path.read_text(encoding="utf-8"))
    summary = read(evidence / "gate" / "summary.md", "")
    return manifest, summary


def dotnet_rows(evidence: Path) -> list[dict]:
    rows = []
    for path in sorted((evidence / "dotnet").glob("*-v*-p*.json")):
        rows.append(json.loads(path.read_text(encoding="utf-8")))
    return rows


def parity(evidence: Path) -> str:
    text = read(evidence / "dotnet-parity.txt", "")
    if not text:
        return "not recorded"
    if "all checks pass" in text or "| pass |" in text:
        runs = [line for line in text.splitlines() if line.startswith("|")]
        fails = [line for line in runs if "FAIL" in line]
        return "all checks passed on every server" if not fails else f"{len(fails)} failing check(s)"
    return "not recorded"


def render(evidence: Path, cost: str) -> str:
    env = environment(evidence)
    manifest, gate_summary = gate_rows(evidence)
    matrix = dotnet_rows(evidence)
    matrix_status = evidence / "dotnet" / "status.json"
    lines = [
        "# Controlled-host pilot benchmark record",
        "",
        "Generated from raw host evidence by `scripts/pilot_report.py`; every value",
        "below is read from the evidence directory, never transcribed by hand.",
        "",
        "## Candidate and host",
        "",
        "| Field | Value |",
        "| --- | --- |",
        f"| Checked out commit | `{env['checkout']}` |",
        f"| Host CPU | {env['host']} x {env['cpus']} |",
        f"| Kernel | `{env['kernel']}` |",
        f"| Governor request | `{env['cpupower']}` |",
        f"| Started (UTC) | {env['started']} |",
        f"| Finished (UTC) | {env['finished']} |",
        f"| Recipe exit | `{env['exit']}` |",
        f"| Rented cost | {cost} |",
        "",
        "```text",
        env["binaries"] or "binary checksums not recorded",
        "```",
        "",
        "## Protected-gate cohort on this host",
        "",
    ]
    if manifest is None:
        lines += ["The gate cohort was not run in this evidence set.", ""]
    else:
        verdict = "PASS" if manifest.get("gate_passed") else "FAIL"
        lines += [
            f"`scripts/pr-performance-gate.py` produced **{manifest.get('records', 0)} records** "
            f"with outcome **{verdict}**, allowed CPUs `{manifest.get('allowed_cpus')}`, "
            f"Valkey `{manifest.get('valkey_version')}`.",
            "",
            gate_summary.strip() or "summary.md not recorded",
            "",
        ]
    lines += ["## .NET cache-adapter matrix", ""]
    if matrix_status.is_file():
        status = json.loads(matrix_status.read_text(encoding="utf-8"))
        if status.get("smoke") is True:
            lines += ["**Short smoke — not pilot qualification evidence.**", ""]
        elif status.get("complete") is not True:
            lines += ["**Incomplete benchmark — not pilot qualification evidence.**", ""]
        elif status.get("managed") is not True:
            lines += ["**Externally managed endpoints — persistence and server memory not verified by the driver.**", ""]
    elif matrix:
        lines += ["**Legacy records — completeness and smoke status are not verified.**", ""]
    lines += [
        "| Server | Value bytes | In flight | Run | ops/s | p50 µs | p95 µs | p99 µs | p999 µs | errors | hit rate | server RSS bytes | server cgroup bytes |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for record in matrix:
        for run in record["runs"]:
            lines.append(
                f"| {record['label']} | {record['value_bytes']} | {record['inflight']} | {run['run']} | "
                f"{run['operations_per_second']:.0f} | {run['p50_us']} | {run['p95_us']} | "
                f"{run['p99_us']} | {run['p999_us']} | {run['errors']} | {run['hit_rate']:.3f} | "
                f"{run.get('server_rss_bytes') or '—'} | {run.get('server_cgroup_bytes') or '—'} |"
            )
    if not matrix:
        lines.append("| no matrix records | | | | | | | | | | | | |")
    lines += [
        "",
        f"Client parity (StackExchange.Redis + StackExchangeRedis cache adapter): {parity(evidence)}.",
        "",
        "## Limits",
        "",
        "- One rented virtual machine with dedicated vCPUs, not bare metal: the governor",
        "  request is recorded above, but physical topology and SMT siblings are the",
        "  provider's choice, and `cpupower` may be unavailable in a guest.",
        "- The benchmark client and the servers share this host, so absolute latency",
        "  includes client/server CPU contention. All three servers are measured the",
        "  same way, so the comparison is matched; the absolute numbers are not",
        "  portable to another host.",
        "- The managed adapter matrix uses TLS 1.3 and disables persistence. The",
        "  reference servers are rebuilt from pinned archives with `BUILD_TLS=yes`.",
        "  Server RSS is sampled after each run; cgroup memory may include the client",
        "  and other processes and is not server RSS.",
        "- This is evidence for the declared profile, not a service-level objective and",
        "  not a general Redis compatibility claim.",
        "",
    ]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--run-cost-eur", default="not recorded")
    args = parser.parse_args(argv)
    if not args.evidence.is_dir():
        print(f"error: no evidence directory at {args.evidence}", file=sys.stderr)
        return 2
    text = render(args.evidence, args.run_cost_eur)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(text, encoding="utf-8")
    print(f"wrote {args.out} ({len(text.splitlines())} lines)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
