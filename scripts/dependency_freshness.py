#!/usr/bin/env python3
"""Read-only Cargo.lock freshness report for the vendored/offline build.

Dependabot cannot regenerate ``vendor/`` for the required ``--locked --offline``
build, so a lock-only Cargo PR cannot pass.  This script queries crates.io for
the current registry packages and reports lagging or yanked versions.  It never
changes ``Cargo.lock`` or ``vendor/`` and never needs a write credential.

``--check`` exits non-zero for a yanked locked version (an actionable
supply-chain issue) and for a stale accepted hold.  ``--strict`` also exits
non-zero for a lagging version; expected transitive pins such as ``wasi`` are
therefore visible without making a weekly scheduled run permanently red.  A
reviewed hold (``ACCEPTED_PINS``, e.g. ``rustls``) reports ``ACCEPTED`` instead
of ``BEHIND`` and never fails ``--strict``, but it fails ``--check`` when the
lock no longer matches the accepted pin or its review date has passed.  Network
failure exits 2.
"""

from __future__ import annotations

import argparse
import datetime
import json
import re
import sys
import time
import tomllib
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
USER_AGENT = "rillcache-dependency-freshness/1.0 (+https://github.com/macel94/rillcache)"
API = "https://crates.io/api/v1/crates"

# Reviewed holds: a crate intentionally pinned below the latest registry release
# for a recorded reason. ``pin`` must match Cargo.lock exactly; the hold fails
# ``--check`` once the lock drifts from it or ``review`` passes. The matching
# decision record is listed in the reason so the exception is auditable.
ACCEPTED_PINS: dict[str, dict[str, str]] = {
    "rustls": {
        "pin": "0.23.47",
        "review": "2027-03-15",
        "issue": "968",
        "reason": (
            "ring CryptoProvider hold: 0.23.48 deprecated the only public ring "
            "provider constructor (no post-quantum support) and 0.23.49 deprecated "
            "the implicit-provider builders, so moving the pin needs an owner "
            "provider decision (docs/security/rustls-crypto-provider.md)"
        ),
    },
}


def accepted_for(name: str) -> dict[str, str] | None:
    return ACCEPTED_PINS.get(name)


def review_overdue(review: str, today: datetime.date | None = None) -> bool:
    """True when an accepted hold's review date is today or already past."""
    today = today or datetime.date.today()
    return datetime.date.fromisoformat(review) <= today


def version_key(value: str) -> tuple[int, ...]:
    """Return a stable numeric comparison key for the versions in Cargo.lock."""
    value = value.split("+", 1)[0].split("-", 1)[0]
    parts = []
    for part in value.split("."):
        match = re.match(r"\d+", part)
        parts.append(int(match.group()) if match else 0)
    while len(parts) < 3:
        parts.append(0)
    return tuple(parts[:3])


def evaluate(current: str, latest: str | None, yanked: bool,
             accepted: dict[str, str] | None = None) -> str:
    if yanked:
        return "YANKED"
    if accepted is not None and accepted.get("pin") == current:
        return "ACCEPTED"
    if latest is None:
        return "UNKNOWN"
    if version_key(current) < version_key(latest):
        return "BEHIND"
    return "current"


def locked_packages(path: Path) -> list[dict]:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    packages = []
    for package in data.get("package", []):
        if package.get("source") != REGISTRY:
            continue
        packages.append({"name": package["name"], "version": package["version"]})
    return sorted(packages, key=lambda item: item["name"])


def fetch_json(url: str, *, timeout: float = 20.0, attempts: int = 4) -> dict:
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    for attempt in range(attempts):
        try:
            with urllib.request.urlopen(request, timeout=timeout) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            if error.code not in (429, 500, 502, 503, 504) or attempt + 1 == attempts:
                raise
        except urllib.error.URLError:
            if attempt + 1 == attempts:
                raise
        time.sleep(2 ** attempt)
    raise RuntimeError("unreachable")


def fetch_latest(name: str, timeout: float = 20.0) -> tuple[str | None, bool, set[str]]:
    data = fetch_json(f"{API}/{name}", timeout=timeout)
    crate = data["crate"]
    latest = crate.get("max_stable_version") or crate.get("newest_version")
    versions = {item["num"]: bool(item.get("yanked")) for item in data.get("versions", [])}
    return latest, versions.get(latest or "", False), set(versions)


def collect(lock: Path, *, delay: float = 1.0) -> list[dict]:
    rows = []
    for package in locked_packages(lock):
        latest, latest_yanked, versions = fetch_latest(package["name"])
        # The current version's yank flag comes from the same response; a yanked
        # non-latest release still matters for the lock.
        current_yanked = latest_yanked if latest == package["version"] else False
        if latest and latest != package["version"]:
            # Ask for the current release only when it is not the one already
            # described by the crate endpoint.
            try:
                current_yanked = bool(
                    fetch_json(f"{API}/{package['name']}/{package['version']}").get("yanked")
                )
            except urllib.error.HTTPError as error:
                if error.code != 404:
                    raise
        status = evaluate(package["version"], latest, current_yanked,
                          accepted_for(package["name"]))
        rows.append({
            "name": package["name"],
            "locked": package["version"],
            "latest": latest,
            "status": status,
            "yanked": current_yanked,
        })
        if delay:
            time.sleep(delay)
    return rows


def stale_holds(rows: list[dict], today: datetime.date | None = None) -> list[str]:
    """Problems with the reviewed holds: lock drift or an expired review date."""
    locked = {row["name"]: row["locked"] for row in rows}
    problems = []
    for name, accepted in sorted(ACCEPTED_PINS.items()):
        if name not in locked:
            problems.append(f"{name}: accepted hold is not in Cargo.lock")
            continue
        if locked[name] != accepted["pin"]:
            problems.append(
                f"{name}: Cargo.lock has {locked[name]} but the accepted hold is "
                f"{accepted['pin']} (issue #{accepted['issue']}); update the hold "
                "and its decision record"
            )
        if review_overdue(accepted["review"], today):
            problems.append(
                f"{name}: accepted hold review date {accepted['review']} has "
                "passed; re-decide the hold (docs/security/rustls-crypto-provider.md)"
            )
    return problems


def render(rows: list[dict]) -> str:
    lines = [
        "| Crate | Locked | Latest | Status |",
        "| --- | ---: | ---: | --- |",
    ]
    for row in rows:
        lines.append(
            f"| {row['name']} | {row['locked']} | {row['latest'] or 'unknown'} | {row['status']} |"
        )
    counts = {}
    for row in rows:
        counts[row["status"]] = counts.get(row["status"], 0) + 1
    lines += [
        "",
        "Summary: " + ", ".join(f"{key}={counts[key]}" for key in sorted(counts)),
        "",
        "YANKED is actionable; BEHIND is reported but only fails with --strict so",
        "expected transitive pins (for example wasi) do not make the weekly run red.",
    ]
    if ACCEPTED_PINS:
        lines += ["", "Accepted holds (reviewed, expiring exceptions):"]
        for name, accepted in sorted(ACCEPTED_PINS.items()):
            lines.append(
                f"- {name} {accepted['pin']} until {accepted['review']} "
                f"(issue #{accepted['issue']}): {accepted['reason']}"
            )
    return "\n".join(lines) + "\n"


def self_test() -> None:
    assert version_key("1.12.2") > version_key("1.12.1")
    assert version_key("0.11.1+wasi-snapshot-preview1") == (0, 11, 1)
    assert version_key("1.0.0-rc.1") == (1, 0, 0)
    assert evaluate("1.2.3", "1.2.4", False) == "BEHIND"
    assert evaluate("1.2.3", "1.2.3", False) == "current"
    assert evaluate("1.2.3", "1.2.4", True) == "YANKED"
    assert evaluate("1.2.3", None, False) == "UNKNOWN"
    hold = {"pin": "1.2.3", "review": "2027-01-01", "issue": "0", "reason": "test"}
    assert evaluate("1.2.3", "1.2.9", False, hold) == "ACCEPTED"
    assert evaluate("1.2.4", "1.2.9", False, hold) == "BEHIND"
    assert evaluate("1.2.3", "1.2.9", True, hold) == "YANKED"
    assert not review_overdue("2027-01-01", datetime.date(2026, 12, 14))
    assert review_overdue("2026-12-14", datetime.date(2026, 12, 14))
    assert review_overdue("2026-12-13", datetime.date(2026, 12, 14))
    assert stale_holds([{"name": "rustls", "locked": "0.23.47", "latest": "0.23.49",
                         "status": "ACCEPTED", "yanked": False}],
                       datetime.date(2026, 12, 14)) == []
    drift = stale_holds([{"name": "rustls", "locked": "0.23.46", "latest": "0.23.49",
                          "status": "ACCEPTED", "yanked": False}],
                        datetime.date(2026, 12, 14))
    assert len(drift) == 1 and "0.23.46" in drift[0] and "0.23.47" in drift[0], drift
    expired = stale_holds([{"name": "rustls", "locked": "0.23.47", "latest": "0.23.49",
                            "status": "ACCEPTED", "yanked": False}],
                          datetime.date(2027, 3, 15))
    assert len(expired) == 1 and "review date" in expired[0], expired
    assert "Accepted holds" in render([
        {"name": "rustls", "locked": "0.23.47", "latest": "0.23.49",
         "status": "ACCEPTED", "yanked": False}
    ])
    assert "| bytes | 1.12.2 | 1.12.2 | current |" in render([
        {"name": "bytes", "locked": "1.12.2", "latest": "1.12.2", "status": "current", "yanked": False}
    ])
    print("dependency_freshness self-test: ok")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock", type=Path, default=ROOT / "Cargo.lock")
    parser.add_argument("--json", type=Path)
    parser.add_argument("--check", action="store_true", help="fail on a yanked locked crate")
    parser.add_argument("--strict", action="store_true", help="also fail on a lagging crate")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)
    if args.self_test:
        self_test()
        return 0
    try:
        rows = collect(args.lock)
    except (OSError, ValueError, KeyError, urllib.error.URLError) as error:
        print(f"dependency freshness: network/query failure: {error}", file=sys.stderr)
        return 2
    report = render(rows)
    print(report, end="")
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps({"source": str(args.lock), "rows": rows}, indent=2) + "\n")
    if args.check or args.strict:
        yanked = [row for row in rows if row["status"] == "YANKED"]
        behind = [row for row in rows if row["status"] == "BEHIND"]
        holds = stale_holds(rows)
        if yanked:
            print("Yanked locked crates: " + ", ".join(row["name"] for row in yanked), file=sys.stderr)
            return 1
        if holds:
            print("Stale accepted holds: " + "; ".join(holds), file=sys.stderr)
            return 1
        if args.strict and behind:
            print("Crates behind latest: " + ", ".join(row["name"] for row in behind), file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
