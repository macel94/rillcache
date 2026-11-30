#!/usr/bin/env python3
"""Check owner-only config, data-journal and restore/staging paths before start.

The server validates named secret paths with `--secure-secret-files`, but the
primary `--config` path and existing data-volume contents are operator-owned.
This read-only preflight checks modes/ownership boundaries without reading file
contents or repairing permissions. It is not a security review or a substitute
for `--check-config`.
"""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import stat
import sys


def mode_problem(path: Path, label: str, kind: str) -> list[str]:
    try:
        info = path.lstat()
    except FileNotFoundError:
        return [f"{label} is missing: {path}"]
    except OSError as error:
        return [f"{label} cannot be inspected: {error.strerror}"]
    if stat.S_ISLNK(info.st_mode):
        return [f"{label} must not be a symlink: {path}"]
    if kind == "file" and not stat.S_ISREG(info.st_mode):
        return [f"{label} must be a regular file: {path}"]
    if kind == "dir" and not stat.S_ISDIR(info.st_mode):
        return [f"{label} must be a directory: {path}"]
    if stat.S_IMODE(info.st_mode) & 0o077:
        return [f"{label} must have no group/other permissions: {path}"]
    return []


def check(config: Path, data_dir: Path, staging: Path | None, journal_names: tuple[str, ...]) -> list[str]:
    problems: list[str] = []
    problems += mode_problem(config, "startup config", "file")
    problems += mode_problem(data_dir, "data directory", "dir")
    if staging is not None:
        problems += mode_problem(staging, "restore/staging directory", "dir")
        try:
            if data_dir.exists() and staging.exists() and os.path.samefile(data_dir, staging):
                problems.append("restore/staging directory must not be the live data directory")
        except OSError:
            pass
    for pattern in journal_names:
        for path in data_dir.glob(pattern):
            if path.is_file() or path.is_symlink():
                problems += mode_problem(path, f"existing journal path {path.name}", "file")
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", type=Path, required=True, help="startup --config file")
    parser.add_argument("--data-dir", type=Path, required=True, help="journal/data --dir")
    parser.add_argument("--staging", type=Path, help="isolated restore/staging directory")
    parser.add_argument("--journal-glob", action="append", default=[], help="existing journal glob under --data-dir")
    args = parser.parse_args(argv)
    patterns = tuple(args.journal_glob) or ("*.aof", "*.aof.lock")
    problems = check(args.config, args.data_dir, args.staging, patterns)
    for problem in problems:
        print(f"owner-only preflight: {problem}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
