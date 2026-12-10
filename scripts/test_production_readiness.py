import re
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest

from production_readiness import AREAS, CHECKLIST, ROOT, evidence_citations, inspect, inventory, main, missing_evidence


def checklist() -> str:
    lines = ["**Status: NOT PRODUCTION READY.**"]
    for index, area in enumerate(AREAS, 1):
        lines.append(f"## {index}. Area {area}")
        lines.append(f"- [{' ' if index < 4 else 'x'}] **{area}1. Example.** [P{(index - 1) % 3}]")
    return "\n".join(lines)


class ProductionReadinessTests(unittest.TestCase):
    def fixture(self, source: str) -> Path:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        (root / CHECKLIST.parent).mkdir()
        (root / CHECKLIST).write_text(source, encoding="utf-8")
        (root / "README.md").write_text(f"[Checklist]({CHECKLIST})\n", encoding="utf-8")
        (root / "docs/README.md").write_text(f"[Checklist]({CHECKLIST.name})\n", encoding="utf-8")
        return root

    def test_checkout_integrity(self):
        _, gaps = inspect(ROOT)
        self.assertTrue(gaps)

    def test_real_checklist_has_exactly_one_gate_summary(self):
        source = (ROOT / CHECKLIST).read_text(encoding="utf-8")
        self.assertEqual(source.count("| Gate | State | Open items |"), 1)

    def test_report_distinguishes_blockers_and_followups(self):
        root = self.fixture(checklist())
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(main(["--json"], root), 1)
        report = json.loads(out.getvalue())
        self.assertEqual([g["id"] for g in report["blockers"]], ["C1", "D1"])
        self.assertEqual([g["id"] for g in report["open_followups"]], ["A1"])
        self.assertFalse(report["release_evidence_verified"])
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(main(["--check"], root), 0)

    def test_reports_invalid_document_and_missing_entry_link(self):
        root = self.fixture(checklist())
        (root / "docs/README.md").write_text("[Wrong path](missing.md)\n", encoding="utf-8")
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            self.assertEqual(main([], root), 2)
        self.assertIn("docs/README.md: missing direct link", err.getvalue())

    def test_rejects_malformed_duplicate_and_incomplete_inventory(self):
        valid = checklist()
        row = "- [ ] **C1. Example.** [P0]"
        for broken in (
            valid.replace(row, ""),
            valid.replace(row, f"{row}\n{row}"),
            valid.replace("[P0]", "[P3]"),
            valid.replace("**C1.", "**D7."),
        ):
            with self.subTest(broken=broken), self.assertRaises(ValueError):
                inventory(broken)


    def test_rejects_a_gap_item_glued_onto_the_previous_paragraph(self):
        # A merge has repeatedly produced "<text>.- [ ] **O3. ..." which parses as
        # prose and silently removes the item from the inventory.
        text = checklist().replace(
            "- [ ] **C1. ",
            "preceding paragraph text.- [ ] **C1. ",
        )
        with self.assertRaisesRegex(ValueError, "glued"):
            inventory(text)

    def test_rejects_a_gap_in_an_area_sequence(self):
        # Deleting a middle item must fail even when the remaining ids parse.
        text = re.sub(
            r"(?m)^- \[ \] \*\*C1\..*$",
            lambda match: match.group(0) + "\n- [ ] **C3. Skipped two.** [P0]",
            checklist(),
            count=1,
        )
        with self.assertRaisesRegex(ValueError, "not contiguous"):
            inventory(text)

    def test_rejects_ready_assertion_with_blockers(self):
        with self.assertRaisesRegex(ValueError, "contradicts open P0/P1"):
            inventory(checklist().replace("NOT PRODUCTION READY", "PRODUCTION READY"))

    def test_empty_blocker_list_never_verifies_release_evidence(self):
        root = self.fixture(checklist().replace("- [ ]", "- [x]"))
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(main(["--json"], root), 1)
        report = json.loads(out.getvalue())
        self.assertEqual(report["blockers"], [])
        self.assertFalse(report["release_evidence_verified"])


if __name__ == "__main__":
    unittest.main()


class EvidenceCitationTests(unittest.TestCase):
    """A checked item may only cite evidence a reader can open."""

    EXTRA = "\n- [x] **V2. Wrong path.** [P2]\n  Evidence: `tests/missing.rs`.\n"

    def setUp(self):
        self.entry = tempfile.TemporaryDirectory()
        self.addCleanup(self.entry.cleanup)
        root = Path(self.entry.name)
        (root / "docs").mkdir()
        (root / "tests").mkdir()
        (root / "tests" / "present.rs").write_text("#[test] fn a_test() {}\n")
        (root / "README.md").write_text("[gaps](docs/production-readiness-gaps.md)\n")
        (root / "docs" / "README.md").write_text("[gaps](production-readiness-gaps.md)\n")
        source = checklist() + self.EXTRA
        self.source = source
        self.root = root
        (root / "docs" / "production-readiness-gaps.md").write_text(source)

    def test_closed_items_cite_existing_files_only(self):
        self.assertEqual(missing_evidence(self.root, self.source), [("V2", "tests/missing.rs")])

    def test_open_items_may_name_a_future_file(self):
        citations = evidence_citations(self.source.replace("- [x] **V2.", "- [ ] **V2."))
        self.assertNotIn(("V2", "tests/missing.rs"), citations)

    def test_a_test_name_only_validates_its_file(self):
        citations = evidence_citations("- [x] **A1. Example.** [P1]\n  `tests/present.rs::a_test`\n")
        self.assertIn(("A1", "tests/present.rs"), citations)

    def test_check_alone_tolerates_a_partial_tree(self):
        # Release fixtures reuse the canonical checklist inside a partial tree; the
        # structural check must keep working there. Evidence is opt-in.
        status, gaps = inspect(self.root)
        self.assertEqual(status, "NOT PRODUCTION READY")
        self.assertTrue(gaps)

    def test_check_evidence_refuses_unopenable_evidence(self):
        with self.assertRaises(ValueError) as error:
            inspect(self.root, evidence=True)
        self.assertIn("V2 -> tests/missing.rs", str(error.exception))

    def test_placeholders_are_not_treated_as_paths(self):
        source = self.source.replace("tests/missing.rs", "tests/<case>.rs")
        self.assertEqual(missing_evidence(self.root, source), [])

    def test_real_checklist_has_no_unopenable_evidence(self):
        source = (ROOT / CHECKLIST).read_text(encoding="utf-8")
        self.assertEqual(missing_evidence(ROOT, source), [])
