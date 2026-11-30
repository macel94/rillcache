#!/usr/bin/env python3
"""Regression tests for the owner-only provisioning preflight."""
import os
from pathlib import Path
import tempfile
import unittest

from check_owner_only_paths import check


@unittest.skipUnless(os.name == "posix", "Unix permission bits are required")
class OwnerOnlyPreflightTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)
        self.config = self.root / "rillcache.conf"
        self.data = self.root / "data"
        self.staging = self.root / "restore"
        self.config.write_text("config-version 1\n")
        self.data.mkdir()
        self.staging.mkdir()
        for path, mode in ((self.config, 0o600), (self.data, 0o700), (self.staging, 0o700)):
            path.chmod(mode)

    def tearDown(self):
        self.temporary.cleanup()

    def test_owner_only_config_data_and_staging_pass(self):
        self.assertEqual([], check(self.config, self.data, self.staging, ("*.aof", "*.aof.lock")))

    def test_group_or_other_permissions_are_rejected(self):
        for path, mode in ((self.config, 0o640), (self.data, 0o750), (self.staging, 0o704)):
            with self.subTest(path=path.name, mode=oct(mode)):
                path.chmod(mode)
                problems = check(self.config, self.data, self.staging, ("*.aof",))
                self.assertTrue(any(path.name in item for item in problems), problems)
                path.chmod(0o700 if path.is_dir() else 0o600)

    def test_existing_journal_and_lock_must_be_owner_only(self):
        journals = []
        for name in ("appendonly.aof", "appendonly.aof.lock"):
            journal = self.data / name
            journal.write_text("fixture")
            journal.chmod(0o600)
            journals.append(journal)
        self.assertEqual([], check(self.config, self.data, None, ("*.aof", "*.aof.lock")))
        for journal in journals:
            journal.chmod(0o644)
            problems = check(self.config, self.data, None, ("*.aof", "*.aof.lock"))
            self.assertTrue(any(journal.name in item for item in problems), problems)
            journal.chmod(0o600)

    def test_symlink_and_staging_aliasing_are_rejected(self):
        link = self.root / "config-link"
        link.symlink_to(self.config)
        self.assertTrue(any("symlink" in item for item in check(link, self.data, None, ("*.aof",))))
        problems = check(self.config, self.data, self.data, ("*.aof",))
        self.assertTrue(any("live data directory" in item for item in problems), problems)


if __name__ == "__main__":
    unittest.main()
