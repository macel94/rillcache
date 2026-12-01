#!/usr/bin/env python3
"""Negative and positive controls for scripts/check_acceptance.py (V3).

Each case writes a temporary registry and asserts the checker's exit code, so a
regression that accepts an unresolved security finding, loses a valid human
acceptance route, or silently accepts a malformed row fails this test instead.

Standard library only.
"""

from __future__ import annotations

import importlib.util
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
CHECKER = ROOT / "scripts" / "check_acceptance.py"
CANDIDATE = "d19c37cc9b0bb5398b8356d05576f78a73fdbc3c"
HEADER = ("candidate\tscope\treviewer\treviewer_kind\tevidence\t"
          "review_scope\tfindings\tsigned_at\tstate\n")


def load_checker():
    spec = importlib.util.spec_from_file_location("check_acceptance", CHECKER)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


FINDINGS_HEADER = ("id\tscope\tsummary\tseverity\tdisposition\t"
                   "retest_evidence\tstatus\n")
FINDINGS = (
    "F-001\tsecurity\topen security review\thigh\t-\t-\topen\n"
    "F-002\trecovery\tclosed retest\tmedium\tFixed in the parser.\t"
    "docs/persistence.md\tclosed\n"
)
CLOSED_FINDINGS = FINDINGS.replace(
    "high\t-\t-\topen", "high\tRetested the reviewed control.\tdocs/security/threat-model.md\tclosed"
)
DARROW = "-"


def run(rows: str, require_all: bool = False, findings: str = FINDINGS,
        candidate: str | None = None) -> list[str]:
    module = load_checker()
    directory = tempfile.mkdtemp()
    path = os.path.join(directory, "signoffs.tsv")
    with open(path, "w", encoding="utf-8") as handle:
        handle.write(HEADER + rows)
    with open(os.path.join(directory, "findings.tsv"), "w", encoding="utf-8") as handle:
        handle.write(FINDINGS_HEADER + findings)
    try:
        return module.check(path, str(ROOT), require_all, expected_candidate=candidate)
    finally:
        shutil.rmtree(directory)


def row(scope: str, reviewer: str, kind: str, evidence: str, date: str, state: str,
        review_scope: str = "Reviewed the declared scope at this candidate.",
        findings: str = DARROW) -> str:
    return (f"{CANDIDATE}\t{scope}\t{reviewer}\t{kind}\t{evidence}\t"
            f"{review_scope}\t{findings}\t{date}\t{state}\n")


def case(name: str, rows: str, expected_problems: int, require_all: bool = False) -> None:
    problems = run(rows, require_all)
    if len(problems) != expected_problems:
        print(f"FAIL {name}: expected {expected_problems} problem(s), got {problems}")
        raise SystemExit(1)
    print(f"PASS {name} ({expected_problems} problem(s))")


def signed_rows(candidate: str, security_kind: str = "independent") -> str:
    return "".join(
        row(scope, "Synthetic reviewer", security_kind if scope == "security" else "maintainer",
            "docs/production-readiness-gaps.md", "2026-11-29", "signed").replace(CANDIDATE, candidate)
        for scope in ("profile", "performance", "recovery", "release", "security")
    )


def stable_cutter_controls() -> None:
    with tempfile.TemporaryDirectory() as directory:
        outside = pathlib.Path(directory)
        root = outside / "candidate"
        for folder in ("scripts", "docs/acceptance", "docs/releases"):
            (root / folder).mkdir(parents=True)
        for name in ("cut-release.sh", "production_readiness.py", "check_acceptance.py"):
            shutil.copyfile(ROOT / "scripts" / name, root / "scripts" / name)
        for path in ("README.md", "docs/README.md"):
            shutil.copyfile(ROOT / path, root / path)
        checklist = root / "docs/production-readiness-gaps.md"
        source = (ROOT / "docs/production-readiness-gaps.md").read_text(encoding="utf-8")
        checklist.write_text("\n".join(
            line.replace("- [ ]", "- [x]", 1) if line.startswith("- [ ] **") else line
            for line in source.replace("NOT PRODUCTION READY", "PRODUCTION READY", 1).splitlines()
        ) + "\n", encoding="utf-8")
        (root / "docs/acceptance/findings.tsv").write_text(FINDINGS_HEADER, encoding="utf-8")
        (root / "Cargo.toml").write_text('[package]\nversion = "1.0.0"\n', encoding="utf-8")
        (root / "CHANGELOG.md").write_text("# 1.0.0\n", encoding="utf-8")
        (root / "docs/releases/v1.0.0.md").write_text(
            "Synthetic fixture: support window, compatibility, rollback\n", encoding="utf-8")

        def git(*args):
            return subprocess.check_output(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                                            "-c", "commit.gpgsign=false", *args], cwd=root, text=True).strip()

        git("init", "-q")
        git("add", ".")
        git("commit", "-qm", "synthetic release candidate")
        head = git("rev-parse", "HEAD")
        registry = outside / "signoffs.tsv"

        def cut(*extra):
            return subprocess.run(["bash", str(root / "scripts/cut-release.sh"), "--version", "1.0.0", *extra],
                                  cwd=outside, text=True, capture_output=True, timeout=10)

        for rows in (signed_rows(CANDIDATE), signed_rows(head).replace("security\tSynthetic reviewer", "security\t-")):
            registry.write_text(HEADER + rows, encoding="utf-8")
            denied = cut("--acceptance-registry", str(registry))
            assert denied.returncode == 1 and "FAIL  all required scopes signed" in denied.stdout, denied.stdout
        assert cut().returncode == 1
        for kind in ("independent", "maintainer"):
            registry.write_text(HEADER + signed_rows(head, kind), encoding="utf-8")
            approved = cut("--acceptance-registry", str(registry))
            assert approved.returncode == 0 and "validation only" in approved.stdout, approved.stdout + approved.stderr
        assert git("tag", "--list") == "", "validation must not tag"
        unready = checklist.read_text(encoding="utf-8").replace(
            "**Status: PRODUCTION READY.**", "**Status: NOT PRODUCTION READY.**", 1)
        checklist.write_text(unready, encoding="utf-8")
        denied = cut("--acceptance-registry", str(registry))
        assert denied.returncode == 1 and "FAIL  production-ready checklist" in denied.stdout, denied.stdout
        assert "FAIL  stable candidate checkout is clean" in denied.stdout, denied.stdout
    print("PASS stable release refuses unsigned, stale, unready or dirty candidates; exact accepted fixture validates")


def main() -> int:
    base = (
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed")
        + row("performance", "-", "maintainer", "docs/benchmark-reports.md", "-", "withheld")
        + row("recovery", "-", "maintainer", "docs/persistence.md", "-", "withheld")
        + row("release", "Reviewer A", "maintainer", "docs/production-readiness-gaps.md", "2026-11-27", "signed")
        + row("security", "-", "independent", "docs/release-acceptance.md", "-", "unassigned")
    )

    case("valid registry with open scopes passes plain mode", base, 0)
    case("release mode refuses while scopes are open", base, 1, require_all=True)

    maintainer_signed = base.replace(
        row("security", "-", "independent", "docs/release-acceptance.md", "-", "unassigned"),
        row("security", "Reviewer A", "maintainer", "docs/release-acceptance.md", "2026-11-27", "signed"),
    )
    assert run(maintainer_signed) == ["line 6: finding 'F-001' is still open"]
    assert run(maintainer_signed, findings=CLOSED_FINDINGS) == []
    print("PASS maintainer security acceptance requires closed findings even if its row omits them")

    missing_evidence = base.replace(
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
        row("profile", "Reviewer A", "maintainer", "docs/does-not-exist.md", "2026-11-27", "signed"),
    )
    case("signed row with missing evidence is rejected", missing_evidence, 1)

    bad_candidate = base.replace(
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
        "abc123\tprofile\tReviewer A\tmaintainer\tdocs/compatibility.md\tReviewed scope.\t-\t2026-11-27\tsigned\n",
    )
    case("abbreviated candidate SHA is rejected", bad_candidate, 1)

    unnamed = base.replace(
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
        row("profile", "tbd", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
    )
    case("placeholder reviewer is rejected", unnamed, 1)

    bad_date = base.replace(
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "27.11.2026", "signed"),
    )
    case("non-ISO sign-off date is rejected", bad_date, 1)

    missing_scope = base.replace(
        row("release", "Reviewer A", "maintainer", "docs/production-readiness-gaps.md", "2026-11-27", "signed"), ""
    )
    # Two independent problems: the missing scope row, plus the still-open scopes.
    case("release mode rejects a registry without a scope row", missing_scope, 2, require_all=True)

    blank_scope = base.replace(
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed",
            review_scope="-"),
    )
    case("signed row without a review scope is rejected", blank_scope, 1)

    open_finding = base.replace(
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed",
            findings="F-001"),
    )
    case("signed row referencing an open finding is rejected", open_finding, 1)

    unknown_finding = base.replace(
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed",
            findings="F-999"),
    )
    case("signed row referencing an unknown finding is rejected", unknown_finding, 1)

    closed_without_retest = base.replace(
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed"),
        row("profile", "Reviewer A", "maintainer", "docs/compatibility.md", "2026-11-27", "signed",
            findings="F-002"),
    )
    case("closed finding with retest evidence is accepted", closed_without_retest, 0)

    bad_retest = base
    problems = run(bad_retest, findings=FINDINGS.replace("docs/persistence.md", "docs/missing.md"))
    if len(problems) != 1:
        print(f"FAIL closed finding with missing retest evidence: {problems}")
        raise SystemExit(1)
    print("PASS closed finding with missing retest evidence (1 problem(s))")

    exact = signed_rows(CANDIDATE)
    assert run(exact, candidate=CANDIDATE, findings=CLOSED_FINDINGS) == []
    assert run(exact, candidate=CANDIDATE) == ["line 6: finding 'F-001' is still open"]
    assert run(signed_rows(CANDIDATE, "maintainer"), candidate=CANDIDATE, findings=CLOSED_FINDINGS) == []
    automated = run(signed_rows(CANDIDATE, "automated"), candidate=CANDIDATE, findings=CLOSED_FINDINGS)
    assert any("unknown reviewer_kind 'automated'" in problem for problem in automated)
    assert run(exact, candidate="a" * 40) == ["no registry row for scope(s): profile, security, performance, recovery, release"]
    assert any("duplicate scope" in problem for problem in run(exact + exact, candidate=CANDIDATE, findings=CLOSED_FINDINGS))
    stable_cutter_controls()
    # The sign-off packet lists every unsigned scope with a ready-to-edit row.
    module = load_checker()
    # Build the fixture instead of reading the live registry: once every scope is
    # signed for a candidate there is no packet to request, and this control must
    # still prove that unsigned scopes are listed with a ready-to-edit row.
    import tempfile

    with tempfile.TemporaryDirectory() as tmp:
        registry = pathlib.Path(tmp, "signoffs.tsv")
        findings = pathlib.Path(tmp, "findings.tsv")
        findings.write_text(CLOSED_FINDINGS, encoding="utf-8")
        rows = [module.HEADER]
        for scope in ("profile", "release"):
            rows.append([CANDIDATE, scope, "Reviewer", "maintainer", "docs/x.md", "scope", "-", "2026-11-27", "signed"])
        for scope, finding in (("security", "F-001"), ("performance", "F-002"), ("recovery", "F-003")):
            rows.append([CANDIDATE, scope, "-", "maintainer", "docs/x.md", "-", finding, "-", "unassigned"])
        registry.write_text("\n".join("\t".join(row) for row in rows) + "\n", encoding="utf-8")
        packet = "\n".join(module.request(str(registry), str(findings)))
    for scope in ("security", "performance", "recovery"):
        assert f"## {scope} (" in packet, packet
        assert f"\t{scope}\t<reviewer>\t" in packet, packet
    security_packet = packet.split("## security (", 1)[1].split("\n## ", 1)[0]
    assert "reviewer kind\tmaintainer or independent reviewer" in security_packet
    assert "candidate note" in packet
    for scope in ("profile", "release"):
        assert f"## {scope} " not in packet, "signed scopes must not be requested"
    print("PASS sign-off packet covers every unsigned scope")

    print("all acceptance-registry controls passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
