#!/usr/bin/env python3
"""Verify that a release binary reproduces from a clean tree (L8).

The build is reproducible when two trees of the same commit, materialised at
different paths, produce a byte-identical ``rillcache`` binary. Rust embeds the
build directory in debug metadata and panic locations, so the comparison only
holds with the path prefixes remapped to fixed roots; this script owns that
policy and checks it instead of leaving it to the operator's memory.

Stdlib only, no Cargo dependency at import time.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

SCHEMA = 1
BINARY = "rillcache"
BUILD_ROOT = "/build"
CARGO_ROOT = "/cargo"
RECORD_NAME = "reproducible-build.json"
DEFAULT_TOOLCHAIN_FILE = "rust-toolchain.toml"


def ensure(condition, message):
    if not condition:
        raise ValueError(message)


def digest_bytes(data):
    return hashlib.sha256(data).hexdigest()


def digest_file(path):
    return digest_bytes(Path(path).read_bytes())


def toolchain_from(root):
    """Read the pinned channel from rust-toolchain.toml without a TOML parser."""
    path = Path(root) / DEFAULT_TOOLCHAIN_FILE
    if not path.exists():
        return None
    for line in path.read_text().splitlines():
        line = line.strip()
        if line.startswith("channel"):
            _, _, value = line.partition("=")
            value = value.strip().strip('"').strip("'")
            if value:
                return value
    raise ValueError("rust-toolchain.toml has no channel")


def environment(root, cargo_home=None):
    """The build environment, with path-dependent metadata remapped to fixed roots.

    Anything that varies between two checkouts has to be pinned here: the tree
    path, the Cargo home, incremental caches and a compiler wrapper that may
    inject its own flags.
    """
    tree = str(Path(root).resolve())
    home = str(Path(cargo_home).resolve()) if cargo_home else str((Path.home() / ".cargo").resolve())
    env = {key: value for key, value in os.environ.items()
           if key not in {"RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER",
                          "CARGO_INCREMENTAL", "CARGO_TARGET_DIR", "SOURCE_DATE_EPOCH"}}
    env["RUSTFLAGS"] = f"--remap-path-prefix={tree}={BUILD_ROOT} --remap-path-prefix={home}={CARGO_ROOT}"
    env["CARGO_INCREMENTAL"] = "0"
    return env


def build(tree, target_dir, toolchain):
    env = environment(tree)
    env["CARGO_TARGET_DIR"] = str(Path(target_dir).resolve())
    command = ["cargo"]
    if toolchain:
        command.append(f"+{toolchain}")
    command += ["build", "--release", "--locked", "--offline", "--bin", BINARY]
    completed = subprocess.run(command, cwd=tree, env=env, capture_output=True, text=True)
    if completed.returncode != 0:
        raise SystemExit(f"build failed in {tree}:\n{completed.stdout}\n{completed.stderr}")
    binary = Path(target_dir) / "release" / BINARY
    ensure(binary.is_file(), f"build did not produce {binary}")
    return binary


def export(repo_root, ref, destination):
    """Materialise `ref` without a worktree, so no untracked file can leak in."""
    destination = Path(destination)
    destination.mkdir(parents=True, exist_ok=True)
    archive = subprocess.run(["git", "-C", str(repo_root), "archive", "--format=tar", ref],
                             capture_output=True, check=True)
    with tempfile.TemporaryFile() as handle:
        handle.write(archive.stdout)
        handle.seek(0)
        with tarfile.open(fileobj=handle) as bundle:
            bundle.extractall(destination, filter="data")
    return destination


def compare(first, second, expected=None):
    """Return the shared digest, or raise when the builds disagree."""
    ensure(first == second, f"clean rebuild differs: {first} != {second}")
    if expected is not None:
        ensure(first == expected, f"rebuild {first} does not match recorded {expected}")
    return first


def record_for(commit, toolchain, digest):
    return {
        "schema": SCHEMA,
        "commit": commit,
        "toolchain": toolchain,
        "flags": environment("<tree>")["RUSTFLAGS"],
        "binary": BINARY,
        "binary_sha256": digest,
        "command": f"python3 scripts/reproducible_build.py --record {RECORD_NAME}",
    }


def parse_record(text):
    """Validate a recorded digest strictly enough to gate a release on it."""
    data = json.loads(text)
    ensure(isinstance(data, dict), "record must be an object")
    ensure(data.get("schema") == SCHEMA, "unsupported record schema")
    for field in ("commit", "binary_sha256", "binary"):
        ensure(isinstance(data.get(field), str) and data[field], f"record needs {field}")
    ensure(len(data["binary_sha256"]) == 64 and all(c in "0123456789abcdef" for c in data["binary_sha256"]),
           "record digest is not lowercase sha256")
    ensure(data["binary"] == BINARY, "record is for a different binary")
    ensure(isinstance(data.get("flags"), str) and "--remap-path-prefix" in data["flags"],
           "record does not pin the remap flags")
    return data


def head_commit(repo_root):
    return subprocess.run(["git", "-C", str(repo_root), "rev-parse", "HEAD"],
                          capture_output=True, text=True, check=True).stdout.strip()


def verify(repo_root, ref, workdir, toolchain, expected=None, keep=False):
    workdir = Path(workdir)
    first = build(export(repo_root, ref, workdir / "tree-a"), workdir / "target-a", toolchain)
    second = build(export(repo_root, ref, workdir / "tree-b"), workdir / "target-b", toolchain)
    digest = compare(digest_file(first), digest_file(second), expected)
    if not keep:
        shutil.rmtree(workdir, ignore_errors=True)
    return digest


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ref", default="HEAD", help="commit or ref to build (default HEAD)")
    parser.add_argument("--workdir", default=None, help="scratch directory (default: a temporary one)")
    parser.add_argument("--toolchain", default=None, help="toolchain override (default: rust-toolchain.toml)")
    parser.add_argument("--expect", default=None, help="require this sha256 (a published digest)")
    parser.add_argument("--record", default=None, help="write a digest record to this path")
    parser.add_argument("--verify-record", default=None, help="require the rebuild to match this record")
    parser.add_argument("--self-check", action="store_true",
                        help="release gate: prove two clean builds of --ref are identical")
    parser.add_argument("--keep", action="store_true", help="keep the two trees and targets")
    parser.add_argument("--json", action="store_true", help="print a JSON summary")
    args = parser.parse_args(argv)
    if args.self_check and args.verify_record:
        parser.error("--self-check and --verify-record are different claims")

    repo_root = subprocess.run(["git", "rev-parse", "--show-toplevel"],
                               capture_output=True, text=True, check=True).stdout.strip()
    toolchain = args.toolchain if args.toolchain is not None else toolchain_from(repo_root)
    expected = args.expect
    record = None
    if args.verify_record:
        record = parse_record(Path(args.verify_record).read_text())
        commit = head_commit(repo_root)
        ensure(record["commit"] == commit,
               f"record is for {record['commit'][:12]}, tree is {commit[:12]}")
        if toolchain:
            ensure(record.get("toolchain") in (None, toolchain), "record toolchain does not match the pin")
        expected = record["binary_sha256"]

    workdir = Path(args.workdir) if args.workdir else Path(tempfile.mkdtemp(prefix="repro-"))
    digest = verify(repo_root, args.ref, workdir, toolchain, expected=expected, keep=args.keep)
    commit = head_commit(repo_root)

    if args.record:
        Path(args.record).write_text(json.dumps(record_for(commit, toolchain, digest), indent=2) + "\n")
    if args.json:
        print(json.dumps({"commit": commit, "toolchain": toolchain, "binary_sha256": digest,
                          "reproducible": True}, sort_keys=True))
    else:
        print(f"clean rebuild reproduced {BINARY} {digest} at {commit[:12]} (toolchain {toolchain})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
