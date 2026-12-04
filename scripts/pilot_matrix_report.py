#!/usr/bin/env python3
"""Validate and render the standalone .NET pilot matrix (issue #872).

Unlike the full pilot-host report, this input is the dedicated matrix JSON
collected independently from the gate/soak. The historical matrix predates
candidate binary/source identity fields, so source and host metadata come from
the linked issue record. The managed runner now adds those identities for future
matrices. This report never turns a complete run into an acceptance pass.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import re
import sys
from pathlib import Path
from statistics import median

LABELS = ("rillcache", "redis", "valkey")
SIZES = (1024, 16384)
INFLIGHT = (1, 16)
EXPECTED_PINS = {
    "sdk": "10.0.404",
    "packages": {
        "StackExchange.Redis": "3.4.35",
        "Microsoft.Extensions.Caching.StackExchangeRedis": "10.0.15",
    },
}
EXPECTED_DECLARED = {
    "connections": 32,
    "inflight": [1, 16],
    "keys": 10_000,
    "read_ratio": 0.8,
    "run_seconds": 900,
    "runs": 3,
    "ttl_seconds": 300,
    "value_bytes": [1024, 16384],
    "warmup_seconds": 300,
}
SHA256 = re.compile(r"[0-9a-f]{64}\Z")
SOURCE_SHA = re.compile(r"[0-9a-f]{40}\Z")


class EvidenceError(ValueError):
    """The matrix is incomplete, inconsistent or outside the declared scope."""


def load_matrix(path: Path) -> tuple[dict, str]:
    try:
        raw = path.read_bytes()
        data = json.loads(raw)
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        raise EvidenceError(f"cannot read matrix JSON: {error}") from error
    return validate_matrix(data), hashlib.sha256(raw).hexdigest()


def validate_matrix(data: dict) -> dict:
    if not isinstance(data, dict):
        raise EvidenceError("matrix root must be a JSON object")
    if data.get("issue") != 872 or data.get("managed") is not True or data.get("smoke") is not False:
        raise EvidenceError("expected issue 872's complete managed, non-smoke matrix")
    if data.get("declared") != EXPECTED_DECLARED:
        raise EvidenceError("declared matrix parameters do not match the #872 acceptance scope")
    pins = data.get("pins")
    if (not isinstance(pins, dict) or not isinstance(pins.get("sdk"), dict)
            or pins["sdk"].get("version") != EXPECTED_PINS["sdk"]
            or pins.get("packages") != EXPECTED_PINS["packages"]):
        raise EvidenceError("client SDK/package pins do not match the #872 matrix scope")
    for field in ("client_sha256", "tls_pinned_by_sha256"):
        if not isinstance(data.get(field), str) or not SHA256.fullmatch(data[field]):
            raise EvidenceError(f"{field} must be a full lowercase SHA-256")
    candidate_sha = data.get("candidate_binary_sha256")
    if candidate_sha is not None and (
        not isinstance(candidate_sha, str) or not SHA256.fullmatch(candidate_sha)
    ):
        raise EvidenceError("candidate binary SHA-256 must be 64 lowercase hexadecimal characters")
    source_sha = data.get("candidate_source_sha")
    if source_sha is not None and (
        not isinstance(source_sha, str) or not SOURCE_SHA.fullmatch(source_sha)
    ):
        raise EvidenceError("candidate source SHA must be a full lowercase 40-character commit")
    if "candidate_source_dirty" in data and not isinstance(data["candidate_source_dirty"], bool):
        raise EvidenceError("candidate_source_dirty must be a boolean")
    records = data.get("records")
    expected = {(label, size, inflight) for label in LABELS for size in SIZES for inflight in INFLIGHT}
    if not isinstance(records, list) or len(records) != len(expected):
        raise EvidenceError(f"expected exactly {len(expected)} matrix cohorts")
    seen: set[tuple[str, int, int]] = set()
    for index, record in enumerate(records):
        if not isinstance(record, dict):
            raise EvidenceError(f"cohort {index} must be an object")
        key = (record.get("label"), record.get("value_bytes"), record.get("inflight"))
        if key not in expected or key in seen:
            raise EvidenceError(f"unexpected or duplicate cohort {key!r}")
        seen.add(key)
        if record.get("connections") != 32 or record.get("keys") != 10_000:
            raise EvidenceError(f"cohort {key!r} has mismatched connection/key counts")
        if record.get("read_ratio") != 0.8 or record.get("ttl_seconds") != 300:
            raise EvidenceError(f"cohort {key!r} has mismatched workload parameters")
        if record.get("warmup_seconds") != 300 or record.get("run_seconds") != 900:
            raise EvidenceError(f"cohort {key!r} has mismatched timers")
        if record.get("tls") is not True or record.get("smoke") is not False:
            raise EvidenceError(f"cohort {key!r} is not a full TLS measurement")
        if (record.get("clean") is not True or type(record.get("warmup_errors")) is not int
                or record["warmup_errors"] != 0):
            raise EvidenceError(f"cohort {key!r} did not complete cleanly")
        runs = record.get("runs")
        if not isinstance(runs, list) or len(runs) != 3:
            raise EvidenceError(f"cohort {key!r} must retain all three runs")
        if not all(isinstance(run, dict) for run in runs):
            raise EvidenceError(f"cohort {key!r} contains a malformed run")
        if any(type(run.get("run")) is not int for run in runs):
            raise EvidenceError(f"cohort {key!r} has malformed run numbers")
        if [run.get("run") for run in runs] != [1, 2, 3]:
            raise EvidenceError(f"cohort {key!r} has missing, duplicated or unordered run numbers")
        for run in runs:
            errors = run.get("errors")
            hit_rate = run.get("hit_rate")
            if (type(errors) is not int or errors != 0
                    or not isinstance(hit_rate, (int, float)) or isinstance(hit_rate, bool)
                    or hit_rate != 1):
                raise EvidenceError(f"cohort {key!r} contains errors or a non-100% hit rate")
            operations = run.get("operations")
            if not isinstance(operations, int) or isinstance(operations, bool) or operations <= 0:
                raise EvidenceError(f"cohort {key!r} contains an invalid operation count")
            seconds = run.get("seconds")
            if (not isinstance(seconds, (int, float)) or isinstance(seconds, bool)
                    or not math.isfinite(seconds) or seconds < 899.99):
                raise EvidenceError(f"cohort {key!r} has a short or invalid measured run")
            for field in ("operations_per_second", "p50_us", "p95_us", "p99_us", "p999_us"):
                value = run.get(field)
                if (not isinstance(value, (int, float)) or isinstance(value, bool)
                        or not math.isfinite(value) or value <= 0):
                    raise EvidenceError(f"cohort {key!r} run {run['run']} has invalid {field}")
            percentiles = [run[field] for field in ("p50_us", "p95_us", "p99_us", "p999_us")]
            if percentiles != sorted(percentiles):
                raise EvidenceError(f"cohort {key!r} has unordered latency percentiles")
            for field in ("server_rss_bytes", "server_cgroup_bytes"):
                value = run.get(field)
                if not isinstance(value, int) or isinstance(value, bool) or value <= 0:
                    raise EvidenceError(f"cohort {key!r} run {run['run']} lacks {field}")
    if seen != expected:
        raise EvidenceError(f"matrix lacks cohorts: {sorted(expected - seen)}")
    for record in records:
        row_sha = record.get("candidate_binary_sha256")
        if record["label"] == "rillcache" and candidate_sha is not None:
            if row_sha != candidate_sha:
                raise EvidenceError("Rillcache cohort binary SHA-256 differs from matrix candidate identity")
        elif row_sha is not None:
            raise EvidenceError("candidate binary identity is only valid on Rillcache cohorts")
    return data


def load_matrix_from_data(data: dict) -> dict:
    """Validate already-decoded JSON for unit tests and controlled callers."""
    return validate_matrix(data)


def render(data: dict, matrix_sha256: str, *, source_sha: str, source_url: str,
           host: str, location: str) -> str:
    if not SOURCE_SHA.fullmatch(source_sha):
        raise EvidenceError("source SHA must be a full lowercase 40-character commit")
    recorded_source_sha = data.get("candidate_source_sha")
    if recorded_source_sha is not None and recorded_source_sha != source_sha:
        raise EvidenceError("reported source SHA differs from the matrix's recorded candidate source")
    if not SHA256.fullmatch(matrix_sha256):
        raise EvidenceError("matrix digest must be a full lowercase SHA-256")
    records = {(r["label"], r["value_bytes"], r["inflight"]): r for r in data["records"]}
    if data.get("candidate_binary_sha256"):
        candidate_provenance_note = (
            f"This matrix records candidate binary SHA-256 `{data['candidate_binary_sha256']}` "
            f"from source `{source_sha}` (worktree dirty: "
            f"`{str(data.get('candidate_source_dirty', 'not recorded')).lower()}`). "
            "This improves matrix traceability but does not bind the candidate to a "
            "separate soak unless both artifact hashes are compared."
        )
    else:
        candidate_provenance_note = (
            "The source SHA is recorded in the linked issue update, not embedded in the "
            "matrix JSON. The soak source (`97faf4c3c75bd8c7a63e732532f1cc5ea0046638`) "
            "and matrix source differ; their tree diff contains only diagnostic docs, "
            "scripts, tests and generated OpenWiki pages, with no Rust or Cargo build-input "
            "changes. Still, the matrix JSON does not record the launched server binary's "
            "SHA-256, so it cannot prove that the matrix binary equals the separately hashed "
            "soak binary. Preserve that missing artifact binding; do not infer an exact "
            "candidate pass from matching application source files alone."
        )
    lines = [
        "# Dedicated .NET TLS pilot matrix — issue #872",
        "",
        "Generated from the retained matrix JSON by `scripts/pilot_matrix_report.py`;",
        "the report contains every cohort median and run, not a selected sample.",
        "",
        "## Identity and scope",
        "",
        "| Field | Value |",
        "| --- | --- |",
        f"| Reported source commit | `{source_sha}` (see [source record]({source_url})) |",
        f"| Candidate source worktree dirty | `{str(data.get('candidate_source_dirty', 'not recorded')).lower()}` |",
        (
            f"| Candidate binary SHA-256 | `{data['candidate_binary_sha256']}` |"
            if data.get("candidate_binary_sha256")
            else "| Candidate binary SHA-256 | **Not recorded in the matrix JSON** |"
        ),
        f"| Dedicated host | {host}, `{location}` |",
        f"| Matrix JSON SHA-256 | `{matrix_sha256}` |",
        f"| Managed / smoke | `{str(data['managed']).lower()}` / `{str(data['smoke']).lower()}` |",
        f"| Client SDK | .NET {data['pins']['sdk']['version']} |",
        f"| Client assembly SHA-256 | `{data['client_sha256']}` |",
        f"| Client packages | StackExchange.Redis {data['pins']['packages']['StackExchange.Redis']}; Microsoft.Extensions.Caching.StackExchangeRedis {data['pins']['packages']['Microsoft.Extensions.Caching.StackExchangeRedis']} |",
        "| Reference servers | Redis 8.10.2 and Valkey 9.1.2 (as recorded in the source issue update) |",
        f"| TLS certificate fingerprint | `{data['tls_pinned_by_sha256']}` |",
        "| Declared workload | 32 connections; 10,000 keys; 80/20 reads/writes; 300 s TTL; 1 KiB and 16 KiB values; P1/P16; 300 s warmup; 3 × 900 s |",
        "",
        candidate_provenance_note,
        "",
        "## Cohort results",
        "",
        "All 12 cohorts completed with three approximately 900-second runs, clean server exits,",
        "zero warmup/client errors and a 100% hit rate. Values below are medians",
        "across the three retained runs. This records measurements; it does not",
        "declare a qualification pass.",
        "",
        "| Value bytes | In flight | Server | Median ops/s | Median p99 µs | Run ops/s | Run p99 µs | RSS range bytes | Cgroup range bytes |",
        "| ---: | ---: | --- | ---: | ---: | --- | --- | --- | --- |",
    ]
    for size in SIZES:
        for inflight in INFLIGHT:
            for label in LABELS:
                record = records[(label, size, inflight)]
                runs = record["runs"]
                rates = [run["operations_per_second"] for run in runs]
                tails = [run["p99_us"] for run in runs]
                rss = [run["server_rss_bytes"] for run in runs]
                cgroup = [run["server_cgroup_bytes"] for run in runs]
                lines.append(
                    f"| {size} | {inflight} | {label} | {median(rates):.0f} | {median(tails):.0f} | "
                    f"{' / '.join(f'{value:.0f}' for value in rates)} | {' / '.join(map(str, tails))} | "
                    f"{min(rss)}–{max(rss)} | {min(cgroup)}–{max(cgroup)} |"
                )
    lower_than_both = []
    for size in SIZES:
        for inflight in INFLIGHT:
            rate = lambda label: median(
                run["operations_per_second"]
                for run in records[(label, size, inflight)]["runs"]
            )
            if rate("rillcache") < rate("redis") and rate("rillcache") < rate("valkey"):
                lower_than_both.append(f"{size} bytes/P{inflight}")
    p16_tails = []
    for size in SIZES:
        tails = {
            label: median(run["p99_us"] for run in records[(label, size, 16)]["runs"])
            for label in LABELS
        }
        p16_tails.append(
            f"{size} bytes: Rillcache {tails['rillcache'] / 1000:g} ms, "
            f"Redis {tails['redis'] / 1000:g} ms, Valkey {tails['valkey'] / 1000:g} ms"
        )
    lines += [
        "",
        "## Acceptance interpretation",
        "",
        "- This matrix tests 32 connections only; it does not assess whether the",
        "  original 8-to-32 throughput cliff persists. At 32 connections, Rillcache's",
        "  median throughput was below both TLS references in",
        f"  {len(lower_than_both)}/4 size/in-flight cohorts: "
        + (", ".join(lower_than_both) if lower_than_both else "none"),
        "- P16 median p99 by payload size: " + "; ".join(p16_tails) + ".",
        "- The separate 8/16/32 sweep reports p99 about 4× mixed-process plaintext.",
        "  No tail-overhead threshold was agreed before those measurements.",
        "- Therefore this is complete measurement evidence, **not an acceptance pass**.",
        "  The pilot remains unqualified pending a candidate-bound matrix/soak",
        "  identity, the tail-latency decision/remediation, and the remaining review,",
        "  support, release-identity and go/no-go records.",
        "",
    ]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--matrix", type=Path, required=True, help="complete matrix JSON")
    parser.add_argument("--source-sha", required=True, help="full source commit recorded with the run")
    parser.add_argument("--source-url", required=True, help="URL for the source-identity record")
    parser.add_argument("--host", required=True, help="recorded host type")
    parser.add_argument("--location", required=True, help="recorded host location")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        data, digest = load_matrix(args.matrix)
        report = render(data, digest, source_sha=args.source_sha, source_url=args.source_url,
                        host=args.host, location=args.location)
    except (EvidenceError, KeyError, TypeError) as error:
        print(f"pilot matrix evidence invalid: {error}", file=sys.stderr)
        return 2
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(report, encoding="utf-8")
    print(f"wrote {args.out} from matrix SHA-256 {digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
