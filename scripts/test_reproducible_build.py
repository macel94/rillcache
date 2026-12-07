#!/usr/bin/env python3
"""Regression tests for the reproducible-build verifier (readiness L8)."""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import reproducible_build as repro

REPO_ROOT = Path(__file__).resolve().parent.parent
DIGEST = "a" * 64
OTHER = "b" * 64


def record(**overrides):
    data = {
        "schema": 1,
        "commit": "c" * 40,
        "toolchain": repro.toolchain_from(REPO_ROOT),
        "flags": "--remap-path-prefix=/src=/build",
        "binary": "rillcache",
        "binary_sha256": DIGEST,
        "command": "python3 scripts/reproducible_build.py --record reproducible-build.json",
    }
    data.update(overrides)
    return json.dumps(data)


class EnvironmentTests(unittest.TestCase):
    def test_remaps_tree_and_cargo_home_to_fixed_roots(self):
        flags = repro.environment("/some/tree", cargo_home="/some/home")["RUSTFLAGS"]
        self.assertIn(f"--remap-path-prefix=/some/tree={repro.BUILD_ROOT}", flags)
        self.assertIn(f"--remap-path-prefix=/some/home={repro.CARGO_ROOT}", flags)

    def test_drops_operator_flags_that_would_break_the_comparison(self):
        polluted = {
            "RUSTFLAGS": "--emit=asm",
            "CARGO_ENCODED_RUSTFLAGS": "x",
            "RUSTC_WRAPPER": "sccache",
            "CARGO_INCREMENTAL": "1",
            "CARGO_TARGET_DIR": "/tmp/shared",
            "SOURCE_DATE_EPOCH": "1",
        }
        with mock.patch.dict(os.environ, polluted, clear=False):
            env = repro.environment("/tree", cargo_home="/home")
        self.assertEqual(env["CARGO_INCREMENTAL"], "0")
        self.assertNotIn("--emit=asm", env["RUSTFLAGS"])
        self.assertEqual(env["RUSTFLAGS"],
                         "--remap-path-prefix=/tree=/build --remap-path-prefix=/home=/cargo")
        for key in ("CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "CARGO_TARGET_DIR", "SOURCE_DATE_EPOCH"):
            self.assertNotIn(key, env)

    def test_two_different_trees_share_one_remapped_root(self):
        first = repro.environment("/checkout/a", cargo_home="/home")["RUSTFLAGS"]
        second = repro.environment("/checkout/b", cargo_home="/home")["RUSTFLAGS"]
        self.assertNotEqual(first, second)
        self.assertTrue(first.endswith(f"={repro.CARGO_ROOT}"))
        self.assertIn(f"={repro.BUILD_ROOT} ", first)


class ToolchainTests(unittest.TestCase):
    def test_reads_the_pinned_channel(self):
        with tempfile.TemporaryDirectory() as root:
            Path(root, "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.100.0"\n')
            self.assertEqual(repro.toolchain_from(root), "1.100.0")

    def test_rejects_a_pin_without_a_channel(self):
        with tempfile.TemporaryDirectory() as root:
            Path(root, "rust-toolchain.toml").write_text("[toolchain]\nprofile = 'minimal'\n")
            with self.assertRaises(ValueError):
                repro.toolchain_from(root)

    def test_missing_pin_is_not_an_error(self):
        with tempfile.TemporaryDirectory() as root:
            self.assertIsNone(repro.toolchain_from(root))


class ComparisonTests(unittest.TestCase):
    def test_identical_builds_pass(self):
        self.assertEqual(repro.compare(DIGEST, DIGEST), DIGEST)

    def test_divergent_builds_fail(self):
        with self.assertRaises(ValueError):
            repro.compare(DIGEST, OTHER)

    def test_published_digest_must_match(self):
        with self.assertRaises(ValueError):
            repro.compare(DIGEST, DIGEST, OTHER)

    def test_file_digest_is_sha256_of_content(self):
        with tempfile.NamedTemporaryFile() as handle:
            handle.write(b"rillcache")
            handle.flush()
            expected = repro.digest_bytes(b"rillcache")
            self.assertEqual(repro.digest_file(handle.name), expected)
            self.assertEqual(len(expected), 64)


class RecordTests(unittest.TestCase):
    def test_round_trip(self):
        data = repro.parse_record(record())
        self.assertEqual(data["binary_sha256"], DIGEST)

    def test_rejects_uppercase_or_short_digest(self):
        for bad in (DIGEST.upper(), DIGEST[:63], "", "sha256:" + DIGEST):
            with self.assertRaises(ValueError):
                repro.parse_record(record(binary_sha256=bad))

    def test_rejects_unknown_schema_and_binary(self):
        with self.assertRaises(ValueError):
            repro.parse_record(record(schema=2))
        with self.assertRaises(ValueError):
            repro.parse_record(record(binary="other"))

    def test_rejects_a_record_without_remap_flags(self):
        with self.assertRaises(ValueError):
            repro.parse_record(record(flags=""))

    def test_rejects_non_object(self):
        with self.assertRaises(ValueError):
            repro.parse_record("[]")


class VerifyTests(unittest.TestCase):
    def test_verify_builds_two_trees_and_compares_them(self):
        with tempfile.TemporaryDirectory() as workdir, tempfile.TemporaryDirectory() as repo:
            built = []

            def fake_export(root, ref, destination):
                Path(destination).mkdir(parents=True, exist_ok=True)
                return Path(destination)

            def fake_build(tree, target_dir, toolchain):
                Path(target_dir, "release").mkdir(parents=True, exist_ok=True)
                binary = Path(target_dir, "release", "rillcache")
                binary.write_bytes(b"binary")
                built.append(str(tree))
                return binary

            with mock.patch.object(repro, "export", fake_export), \
                    mock.patch.object(repro, "build", fake_build):
                digest = repro.verify(repo, "HEAD", workdir, "1.100.0")
            self.assertEqual(digest, repro.digest_bytes(b"binary"))
            self.assertEqual(len(built), 2)
            self.assertNotEqual(built[0], built[1])

    def test_verify_fails_when_the_rebuild_differs(self):
        with tempfile.TemporaryDirectory() as workdir:
            digests = iter([DIGEST, OTHER])

            def fake_export(root, ref, destination):
                Path(destination).mkdir(parents=True, exist_ok=True)
                return Path(destination)

            def fake_build(tree, target_dir, toolchain):
                binary = Path(target_dir, "release", "rillcache")
                binary.parent.mkdir(parents=True, exist_ok=True)
                binary.write_bytes(next(digests).encode())
                return binary

            with mock.patch.object(repro, "export", fake_export), \
                    mock.patch.object(repro, "build", fake_build):
                with self.assertRaises(ValueError):
                    repro.verify("/repo", "HEAD", workdir, "1.100.0")


class CommandLineTests(unittest.TestCase):
    def run_main(self, argv, **patches):
        with mock.patch.object(repro.subprocess, "run",
                               return_value=subprocess.CompletedProcess([], 0, stdout=f"{REPO_ROOT}\n", stderr="")), \
                mock.patch.object(repro, "head_commit", return_value="c" * 40), \
                mock.patch.object(repro, "verify", **patches):
            return repro.main(argv)

    def test_json_summary_prints_the_digest(self):
        with mock.patch("builtins.print") as printed:
            self.run_main(["--json"], return_value=DIGEST)
        self.assertEqual(json.loads(printed.call_args.args[0])["binary_sha256"], DIGEST)

    def test_record_writes_a_verifiable_file(self):
        with tempfile.TemporaryDirectory() as workdir, mock.patch("builtins.print"):
            target = Path(workdir, "record.json")
            self.run_main(["--record", str(target)], return_value=DIGEST)
            data = repro.parse_record(target.read_text())
            self.assertEqual(data["binary_sha256"], DIGEST)
            self.assertEqual(data["commit"], "c" * 40)

    def test_verify_record_rejects_a_foreign_commit(self):
        with tempfile.TemporaryDirectory() as workdir:
            stale = Path(workdir, "record.json")
            stale.write_text(record(commit="d" * 40))
            with self.assertRaises(ValueError):
                self.run_main(["--verify-record", str(stale)], return_value=DIGEST)

    def test_verify_record_rejects_a_record_for_another_toolchain(self):
        with tempfile.TemporaryDirectory() as workdir:
            path = Path(workdir, "record.json")
            path.write_text(record(toolchain="0.0.0"))
            with mock.patch("builtins.print"):
                with self.assertRaises(ValueError):
                    self.run_main(["--verify-record", str(path)])

    def test_verify_record_requires_the_recorded_digest(self):
        def rebuild(*_args, **kwargs):
            return repro.compare(DIGEST, DIGEST, kwargs.get("expected"))

        with tempfile.TemporaryDirectory() as workdir, mock.patch("builtins.print"):
            good = Path(workdir, "record.json")
            good.write_text(record(commit="c" * 40))
            self.run_main(["--verify-record", str(good)], side_effect=rebuild)
            with self.assertRaises(ValueError):
                self.run_main(["--verify-record", str(good)],
                              side_effect=lambda *a, **k: repro.compare(OTHER, OTHER, k.get("expected")))


class RepositoryContractTests(unittest.TestCase):
    def test_release_path_verifies_a_clean_rebuild(self):
        release = (REPO_ROOT / "scripts" / "cut-release.sh").read_text()
        self.assertIn("reproducible_build.py", release)
        self.assertIn("--self-check", release)

    def test_documentation_records_the_method_and_limits(self):
        docs = (REPO_ROOT / "docs" / "build-reproducibility.md").read_text()
        for phrase in ("--remap-path-prefix", "1.100.1", "does not", "Container"):
            self.assertIn(phrase, docs)

    def test_checklist_item_is_flipped(self):
        checklist = (REPO_ROOT / "docs" / "production-readiness-gaps.md").read_text()
        self.assertIn("- [x] **L8.", checklist)


if __name__ == "__main__":
    unittest.main()
