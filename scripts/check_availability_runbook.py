#!/usr/bin/env python3
"""Check the single-node availability contract and runbook against the code.

The contract in ``docs/availability.md`` and the procedure in
``docs/runbooks/single-node-recovery.md`` make executable promises: flags that
must exist, fsync policies that define the recovery point, and drills that must
be runnable. This checker fails when those drift away from the binary, the journal
implementation or the drill harness, and it enforces the structural sections that
make the statement honest.

It is a local review aid: ``cargo test`` runs ``scripts/test_check_availability_runbook.py``,
which calls :func:`check`.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

CONTRACT = Path("docs/availability.md")
RUNBOOK = Path("docs/runbooks/single-node-recovery.md")
MAIN_SOURCE = Path("src/main.rs")
BACKUP_SOURCE = Path("src/bin/rillcache-backup.rs")
JOURNAL_SOURCE = Path("src/engine/journal.rs")
DRILL_SOURCE = Path("scripts/availability_drills.py")

# Flags that belong to the surrounding operator tools, not to the server binaries.
TOOL_FLAGS = {
    "--binary",
    "--backup",
    "--image",
    "--json",
    "--only",
    "--format",
    "--output-dir",
}

FLAG_RE = re.compile(r"`(--[a-z0-9][a-z0-9-]*)`")
FENCED_RE = re.compile(r"```[^\n]*\n(.*?)```", re.S)
LINK_RE = re.compile(r"\]\(([^)\s]+)\)")
POLICY_RE = re.compile(r'"([a-z]+)"\s*=>\s*Some\(Self::')
DRILLS_RE = re.compile(r"DRILLS = \(\n(.*?)\n\)", re.S)
IMAGE_DRILL_RE = re.compile(r'IMAGE_DRILL = "([a-z0-9-]+)"')
COMMAND_RE = re.compile(r"(?:^|\s)(?:rillcache-backup|rillcache|/rillcache)(?=\s|$)")

REQUIRED_CONTRACT_SECTIONS = {
    "operator duties": r"## What the operator must provide",
    "durable local volume": r"Durable local volume",
    "single writer": r"Single writer",
    "restart policy": r"Restart policy",
    "health routing": r"Health routing",
    "backup cadence": r"Backup cadence and retention",
    "recovery point objective": r"## Recovery point objective \(acknowledged writes\)",
    "recovery time objective": r"## Recovery time objective",
    "rto formula": r"RTO ≈ process start",
    "not guaranteed": r"## What is not guaranteed",
    "automatic failover excluded": r"Automatic failover",
    "drill matrix": r"## Drill matrix and cadence",
    "skip is not a pass": r"`SKIP` never counts as a pass",
    "drift checker referenced": r"scripts/check_availability_runbook\.py",
    "evidence record": r"docs/acceptance/|acceptance/single-node-availability",
}

REQUIRED_RUNBOOK_SECTIONS = {
    "pinned digest": r"@sha256:",
    "revision label": r"org\.opencontainers\.image\.revision",
    "process crash": r"Scenario 1: process crash",
    "host loss": r"Scenario 2: host loss",
    "torn journal tail": r"Scenario 3: torn journal tail",
    "disk full": r"Scenario 4: disk full",
    "occupied destination": r"Scenario 5: restore into an occupied destination",
    "abort conditions": r"Abort ",
    "drill record": r"Recording the drill result",
    "no promotion": r"No promotion, election, fencing",
}


def code_flags(root: Path) -> set[str]:
    flags: set[str] = set()
    for source in (MAIN_SOURCE, BACKUP_SOURCE):
        text = (root / source).read_text(encoding="utf-8")
        flags.update(re.findall(r'"(--[a-z0-9][a-z0-9-]*)"', text))
    return flags


def fsync_policies(root: Path) -> set[str]:
    text = (root / JOURNAL_SOURCE).read_text(encoding="utf-8")
    start = text.find("impl FsyncPolicy")
    if start == -1:
        return set()
    return set(POLICY_RE.findall(text[start : start + 1200]))


def drill_names(root: Path) -> set[str]:
    text = (root / DRILL_SOURCE).read_text(encoding="utf-8")
    block = DRILLS_RE.search(text)
    if block is None:
        return set()
    names = set(re.findall(r'"([a-z0-9-]+)"', block.group(1)))
    image = IMAGE_DRILL_RE.search(text)
    if image is not None:
        names.add(image.group(1))
    return names


def relative_links(text: str) -> list[str]:
    links = []
    for target in LINK_RE.findall(text):
        if target.startswith(("http://", "https://", "mailto:", "#")):
            continue
        links.append(target.split("#", 1)[0].split("?", 1)[0])
    return [link for link in links if link]


def check_links(root: Path, path: Path, errors: list[str]) -> None:
    text = path.read_text(encoding="utf-8")
    for link in relative_links(text):
        if not (path.parent / link).resolve().is_file():
            errors.append(f"{path.relative_to(root)}: link does not resolve: {link}")


def check_flags(root: Path, path: Path, known: set[str], errors: list[str]) -> None:
    text = path.read_text(encoding="utf-8")
    seen = set(FLAG_RE.findall(text))
    for block in FENCED_RE.findall(text):
        for line in block.splitlines():
            if "python3" in line:
                continue
            # Only flags that follow an actual server/backup-binary command word;
            # container-runtime flags before the image belong to podman.
            command = COMMAND_RE.search(line)
            if command is None:
                continue
            seen.update(re.findall(r"(--[a-z0-9][a-z0-9-]*)", line[command.start() :]))
    for flag in sorted(seen):
        if flag in TOOL_FLAGS:
            continue
        if flag not in known:
            errors.append(
                f"{path.relative_to(root)}: documents {flag}, which no server or "
                "backup-binary option parser accepts"
            )


def check_policies(root: Path, errors: list[str]) -> None:
    text = (root / CONTRACT).read_text(encoding="utf-8")
    section = text.split("## Recovery point objective", 1)
    if len(section) != 2:
        errors.append(f"{CONTRACT}: missing recovery point objective section")
        return
    body = section[1].split("\n## ", 1)[0]
    # Skip the table header and its separator: the first cell there names the
    # policy option, not a policy value.
    rows = [line for line in body.splitlines() if line.startswith("|")]
    documented = set()
    for line in rows[2:]:
        match = re.match(r"^\|\s*`([a-z]+)`\s*\|", line)
        if match:
            documented.add(match.group(1))
    implemented = fsync_policies(root)
    if not implemented:
        errors.append(f"{JOURNAL_SOURCE}: no fsync policies could be parsed")
        return
    for policy in sorted(implemented - documented):
        errors.append(
            f"{CONTRACT}: fsync policy {policy!r} exists in code but has no RPO row"
        )
    for policy in sorted(documented - implemented):
        errors.append(
            f"{CONTRACT}: documents fsync policy {policy!r}, which the journal does not parse"
        )


def check_drills(root: Path, errors: list[str]) -> None:
    known = drill_names(root)
    if not known:
        errors.append(f"{DRILL_SOURCE}: no drill names could be parsed")
        return
    text = (root / CONTRACT).read_text(encoding="utf-8")
    section = text.split("## Drill matrix and cadence", 1)
    if len(section) != 2:
        errors.append(f"{CONTRACT}: missing drill matrix section")
        return
    matrix = section[1].split("\n## ", 1)[0]
    referenced: set[str] = set()
    for line in matrix.splitlines():
        if not line.startswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if len(cells) < 3:
            continue
        match = re.fullmatch(r"`([a-z0-9-]+)`", cells[1])
        if match:
            referenced.add(match.group(1))
    if not referenced:
        errors.append(f"{CONTRACT}: the drill matrix lists no named drills")
    for name in sorted(referenced - known):
        errors.append(
            f"{CONTRACT}: references drill {name!r}, which {DRILL_SOURCE} does not define"
        )
    for name in sorted(known - referenced):
        errors.append(
            f"{CONTRACT}: drill {name!r} exists in {DRILL_SOURCE} but is not in the matrix"
        )


def check_sections(root: Path, errors: list[str]) -> None:
    contract = (root / CONTRACT).read_text(encoding="utf-8")
    runbook = (root / RUNBOOK).read_text(encoding="utf-8")
    for name, pattern in REQUIRED_CONTRACT_SECTIONS.items():
        if re.search(pattern, contract) is None:
            errors.append(f"{CONTRACT}: missing contract requirement: {name}")
    for name, pattern in REQUIRED_RUNBOOK_SECTIONS.items():
        if re.search(pattern, runbook) is None:
            errors.append(f"{RUNBOOK}: missing runbook requirement: {name}")


def check(root: str | Path = ".") -> list[str]:
    """Return human-readable errors; an empty list means success."""
    root = Path(root).resolve()
    errors: list[str] = []
    for path in (CONTRACT, RUNBOOK, MAIN_SOURCE, BACKUP_SOURCE, JOURNAL_SOURCE, DRILL_SOURCE):
        if not (root / path).is_file():
            errors.append(f"missing required file: {path}")
    if errors:
        return errors
    known = code_flags(root)
    for path in (CONTRACT, RUNBOOK):
        check_flags(root, root / path, known, errors)
        check_links(root, root / path, errors)
    check_policies(root, errors)
    check_drills(root, errors)
    check_sections(root, errors)
    return errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=".", help="repository root (default: current directory)")
    args = parser.parse_args(argv)
    errors = check(args.root)
    if errors:
        for error in errors:
            print(f"FAIL: {error}", file=sys.stderr)
        print(f"{len(errors)} availability runbook problem(s) found", file=sys.stderr)
        return 1
    print(
        "OK: availability contract and recovery runbook match the implemented flags, "
        "fsync policies and drills, and every local link resolves"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
