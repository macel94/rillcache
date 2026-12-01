#!/usr/bin/env python3
"""Tests for the availability contract/runbook drift checker.

``cargo test`` runs this module so a runbook that references a removed flag,
fsync policy or drill fails the offline check suite.
"""

from __future__ import annotations

import importlib.util
import shutil
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "check_availability_runbook", ROOT / "scripts/check_availability_runbook.py"
)
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

FIXTURE_FILES = (
    checker.CONTRACT,
    checker.RUNBOOK,
    checker.MAIN_SOURCE,
    checker.BACKUP_SOURCE,
    checker.JOURNAL_SOURCE,
    checker.DRILL_SOURCE,
)


class AvailabilityRunbookTests(unittest.TestCase):
    def fixture(self) -> Path:
        root = Path(tempfile.mkdtemp(prefix="availability-runbook-"))
        self.addCleanup(shutil.rmtree, root, True)
        for relative in FIXTURE_FILES:
            source = ROOT / relative
            destination = root / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, destination)
        return root

    def test_repository_passes(self):
        self.assertEqual(checker.check(ROOT), [])

    def test_documented_flag_without_an_option_parser_is_rejected(self):
        root = self.fixture()
        contract = root / checker.CONTRACT
        contract.write_text(
            contract.read_text(encoding="utf-8")
            + "\nRestart with `--not-a-real-flag` after a crash.\n",
            encoding="utf-8",
        )
        errors = checker.check(root)
        self.assertTrue(
            any("--not-a-real-flag" in error for error in errors),
            f"the checker accepted an unimplemented flag: {errors}",
        )

    def test_renamed_drill_is_rejected(self):
        root = self.fixture()
        contract = root / checker.CONTRACT
        text = contract.read_text(encoding="utf-8")
        self.assertIn("| `restart-rto` |", text)
        contract.write_text(
            text.replace("| `restart-rto` |", "| `restart-rtoo` |"), encoding="utf-8"
        )
        errors = checker.check(root)
        self.assertTrue(
            any("restart-rtoo" in error for error in errors),
            f"the checker accepted an undefined drill: {errors}",
        )

    def test_documented_fsync_policy_is_rejected_when_the_journal_drops_it(self):
        root = self.fixture()
        journal = root / checker.JOURNAL_SOURCE
        journal.write_text(
            journal.read_text(encoding="utf-8").replace(
                '"everysec" => Some(Self::EverySec),', ""
            ),
            encoding="utf-8",
        )
        errors = checker.check(root)
        self.assertTrue(
            any("everysec" in error for error in errors),
            f"the checker accepted a policy the journal no longer parses: {errors}",
        )

    def test_broken_local_link_is_rejected(self):
        root = self.fixture()
        runbook = root / checker.RUNBOOK
        runbook.write_text(
            runbook.read_text(encoding="utf-8") + "\nSee [the missing page](missing-page.md).\n",
            encoding="utf-8",
        )
        errors = checker.check(root)
        self.assertTrue(
            any("missing-page.md" in error for error in errors),
            f"the checker accepted a broken link: {errors}",
        )


if __name__ == "__main__":
    unittest.main()
