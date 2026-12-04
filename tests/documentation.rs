#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use rillcache::protocol::encode_request;
use rillcache::{Config, Server};

#[test]
fn onboarding_pages_links_and_logo_assets_pass_offline_checks() {
    let output = Command::new("python3")
        .arg("scripts/test_onboarding.py")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the existing offline policy checks");
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn advisory_comparison_harness_passes_offline_checks() {
    let output = Command::new("python3")
        .arg("scripts/test_advisory_comparison.py")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the existing offline policy checks");
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn pilot_qualification_scripts_pass_their_offline_checks() {
    let scripts = [
        "scripts/test_check_soak_thresholds.py",
        "scripts/test_pilot_report.py",
        "scripts/test_pilot_matrix_report.py",
    ];
    for script in scripts {
        let output = Command::new("python3")
            .arg(script)
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .output()
            .expect("Python 3 is required by the existing offline policy checks");
        assert!(
            output.status.success(),
            "{script}\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn availability_contract_and_recovery_runbook_match_the_implemented_bounds() {
    let output = Command::new("python3")
        .arg("scripts/test_check_availability_runbook.py")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the existing offline policy checks");
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn readme_ping_set_get_example_works_without_configuration() {
    let server = Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap();
    let mut stream = TcpStream::connect(server.local_addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let cases: &[(&[&[u8]], &[u8])] = &[
        (&[b"PING"], b"+PONG\r\n"),
        (&[b"SET", b"greeting", b"hello"], b"+OK\r\n"),
        (&[b"GET", b"greeting"], b"$5\r\nhello\r\n"),
    ];
    for (args, expected) in cases {
        let mut request = Vec::new();
        encode_request(args, &mut request);
        stream.write_all(&request).unwrap();
        let mut actual = vec![0; expected.len()];
        stream.read_exact(&mut actual).unwrap();
        assert_eq!(actual.as_slice(), *expected);
    }
    drop(stream);
    server.shutdown().unwrap();
}

/// V5: the canonical readiness inventory, its status line and its entry-point
/// links must be checked by a command that runs in the required CI graph, not
/// only from an operator shell.
#[test]
fn canonical_readiness_inventory_and_links_are_checked_in_ci() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let check = Command::new("python3")
        .args([
            "scripts/production_readiness.py",
            "--check",
            "--check-evidence",
        ])
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the offline readiness check");
    assert!(
        check.status.success(),
        "readiness inventory check failed:\n{}\n{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    let output = String::from_utf8_lossy(&check.stdout);
    assert!(
        output.contains("Readiness documents valid"),
        "unexpected readiness output: {output}"
    );

    // The regression suite for missing links, invalid inventory data and status
    // drift must also run here, otherwise a broken check could pass itself.
    let unit = Command::new("python3")
        .arg("-m")
        .arg("unittest")
        .arg("test_production_readiness")
        .current_dir(manifest.join("scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the readiness regression tests");
    assert!(
        unit.status.success(),
        "readiness regression tests failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}

/// V5: the canonical not-ready status and the required entry-point links must be
/// visible from the public entry points, not only from the checklist itself.
#[test]
fn public_entry_points_link_the_canonical_checklist_with_an_explicit_status() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let checklist = std::fs::read_to_string(manifest.join("docs/production-readiness-gaps.md"))
        .expect("canonical checklist");
    assert!(
        checklist.starts_with("# Production readiness gaps"),
        "canonical checklist heading changed"
    );
    assert!(
        checklist.lines().any(|line| matches!(
            line,
            "**Status: NOT PRODUCTION READY.**" | "**Status: PRODUCTION READY.**"
        )),
        "the canonical file must state readiness explicitly (the inventory checks its validity)"
    );
    for entry in ["README.md", "docs/README.md"] {
        let text = std::fs::read_to_string(manifest.join(entry)).expect("entry point");
        assert!(
            text.contains("production-readiness-gaps.md"),
            "{entry} must link the canonical readiness checklist"
        );
    }
}

/// L2: the release contract is published and mechanically enforced, and every
/// still-open P0 checklist item is accepted in the release notes rather than
/// disappearing between the checklist and the notes.
#[test]
fn release_lifecycle_contract_is_published_and_enforced() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lifecycle = std::fs::read_to_string(manifest.join("docs/release-lifecycle.md"))
        .expect("published release contract");
    for section in [
        "Semantic Versioning",
        "Support window",
        "Deprecation process",
        "Upgrade expectations",
        "Release gates",
    ] {
        assert!(
            lifecycle.contains(section),
            "release contract is missing {section}"
        );
    }

    let script = manifest.join("scripts/cut-release.sh");
    let contents = std::fs::read_to_string(&script).expect("release gate script");
    assert!(
        contents.contains("refusing to release") && contents.contains("--publish"),
        "cut-release.sh must refuse failed gates and require an explicit publish flag"
    );

    let notes = std::fs::read_to_string(manifest.join("docs/releases/v0.1.0.md"))
        .expect("versioned release notes");
    for section in [
        "Candidate",
        "Compatibility profile",
        "Migration",
        "Rollback",
        "Support window",
    ] {
        assert!(
            notes.contains(section),
            "release notes are missing {section}"
        );
    }

    let checklist = std::fs::read_to_string(manifest.join("docs/production-readiness-gaps.md"))
        .expect("canonical checklist");
    let mut open_p0 = Vec::new();
    for line in checklist.lines() {
        if !line.starts_with("- [ ] **") || !line.contains("[P0]") {
            continue;
        }
        let rest = line.trim_start_matches("- [ ] **");
        if let Some((id, _)) = rest.split_once('.') {
            open_p0.push(id.to_string());
        }
    }
    if env!("CARGO_PKG_VERSION_MAJOR") == "0" {
        for id in &open_p0 {
            assert!(
                notes.contains(&format!("`{id}`")),
                "open P0 item {id} is not accepted in the experimental release notes"
            );
        }
    } else if env!("CARGO_PKG_VERSION_PRE").is_empty() {
        assert!(
            open_p0.is_empty(),
            "a stable release must have no open P0 gaps"
        );
    } else {
        let version = env!("CARGO_PKG_VERSION").split_once('-').unwrap().0;
        let candidate =
            std::fs::read_to_string(manifest.join(format!("docs/releases/v{version}.md")))
                .expect("unpublished candidate notes");
        assert!(candidate.contains("UNPUBLISHED"));
        assert!(candidate.contains(env!("CARGO_PKG_VERSION")));
        for id in &open_p0 {
            assert!(
                candidate.contains(&format!("`{id}`")),
                "open P0 item {id} must remain visible during candidate preparation"
            );
        }
    }
}

/// V3: the acceptance registry parses, its controls pass, and the checker refuses
/// an incomplete candidate or a security sign-off with open security findings.
#[test]
fn production_acceptance_registry_is_machine_checked() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("python3")
        .arg("scripts/test_check_acceptance.py")
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the acceptance-registry controls");
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let registry = std::fs::read_to_string(manifest.join("docs/acceptance/signoffs.tsv"))
        .expect("acceptance registry");
    let header = registry.lines().next().unwrap_or_default();
    assert_eq!(
        header,
        "candidate\tscope\treviewer\treviewer_kind\tevidence\treview_scope\tfindings\tsigned_at\tstate",
        "registry header changed"
    );
    for scope in ["profile", "security", "performance", "recovery", "release"] {
        assert!(
            registry
                .lines()
                .any(|line| line.split('\t').nth(1) == Some(scope)),
            "registry has no row for scope {scope}"
        );
    }
    let doc = std::fs::read_to_string(manifest.join("docs/release-acceptance.md"))
        .expect("acceptance process documentation");
    assert!(
        doc.lines().any(|line| line.starts_with("| `security` |")
            && line.ends_with("maintainer or independent reviewer |")),
        "security scope must name both human review routes"
    );
    assert!(
        doc.contains("Maintainer acceptance is not independent review"),
        "maintainer acceptance must not claim independence"
    );
}

/// V7: every required merge gate is mapped to the property it proves, and the map
/// explicitly states the production properties no merge gate covers. The checker
/// and its regression suite run here, so the mapping cannot silently drift from
/// `.github/pr-workflow-gates.json` or start claiming a production pass.
#[test]
fn merge_gates_are_mapped_to_the_properties_they_prove() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let check = Command::new("python3")
        .arg("scripts/check_gate_scope.py")
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the offline gate-scope check");
    assert!(
        check.status.success(),
        "gate scope check failed:\n{}\n{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(
        String::from_utf8_lossy(&check.stdout).contains("Gate scope valid"),
        "unexpected gate scope output: {}",
        String::from_utf8_lossy(&check.stdout)
    );

    let unit = Command::new("python3")
        .args(["-m", "unittest", "test_check_gate_scope"])
        .current_dir(manifest.join("scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the gate-scope regression tests");
    assert!(
        unit.status.success(),
        "gate scope regression tests failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}

/// L4: release notes are checked against the candidate's real state, so they
/// cannot drift from the open P0 inventory, stop naming the exercised drills, or
/// reference evidence paths that do not exist. The checker's own regression suite
/// runs here too, otherwise a broken checker could pass itself.
#[test]
fn release_notes_track_the_candidate_and_its_exercised_drills() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let check = Command::new("python3")
        .arg("scripts/check_release_notes.py")
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the offline release-notes check");
    assert!(
        check.status.success(),
        "release notes check failed:\n{}\n{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(
        String::from_utf8_lossy(&check.stdout).contains("Release notes valid"),
        "unexpected release notes output: {}",
        String::from_utf8_lossy(&check.stdout)
    );

    let unit = Command::new("python3")
        .args(["-m", "unittest", "test_check_release_notes"])
        .current_dir(manifest.join("scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the release-notes regression tests");
    assert!(
        unit.status.success(),
        "release notes regression tests failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}

/// L7: GHCR packages start private, so publishing must fail closed until a
/// maintainer records an anonymous, digest-pinned pull for both tested platforms.
/// The record cross-links the released versions, and the same checker runs in the
/// release gate with `--require-public`.
#[test]
fn package_visibility_is_recorded_and_gated_before_publish() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let check = Command::new("python3")
        .args(["scripts/check_package_visibility.py", "--check"])
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the offline package-visibility check");
    assert!(
        check.status.success(),
        "package visibility check failed:\n{}\n{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(
        String::from_utf8_lossy(&check.stdout).contains("Package visibility record valid"),
        "unexpected package visibility output: {}",
        String::from_utf8_lossy(&check.stdout)
    );

    let release = std::fs::read_to_string(manifest.join("scripts/cut-release.sh"))
        .expect("release gate script");
    assert!(
        release.contains("check_package_visibility.py") && release.contains("--require-public"),
        "cut-release.sh must fail closed on unverified package visibility"
    );

    let unit = Command::new("python3")
        .args(["-m", "unittest", "test_check_package_visibility"])
        .current_dir(manifest.join("scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the package-visibility regression tests");
    assert!(
        unit.status.success(),
        "package visibility regression tests failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}

/// P7: the published version matrix and load model are tied to the pinned files.
/// The checker fails when a pinned upstream or client version drifts, when the page
/// names an unpinned entry, when an exercising workflow is missing, or when the
/// retained limits (single hardware generation, no saturation model, competitors
/// are not gates) are dropped.
#[test]
fn published_version_matrix_matches_the_pinned_files() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let check = Command::new("python3")
        .arg("scripts/check_compat_matrix.py")
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the offline compatibility-matrix check");
    assert!(
        check.status.success(),
        "compatibility matrix check failed:\n{}\n{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(
        String::from_utf8_lossy(&check.stdout).contains("Compatibility matrix valid"),
        "unexpected compatibility matrix output: {}",
        String::from_utf8_lossy(&check.stdout)
    );

    let unit = Command::new("python3")
        .args(["-m", "unittest", "test_check_compat_matrix"])
        .current_dir(manifest.join("scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the compatibility-matrix regression tests");
    assert!(
        unit.status.success(),
        "compatibility matrix regression tests failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}

/// S1: the threat model, review scope, findings log and sign-off registry are
/// machine-checked in the required CI graph.
#[test]
fn security_review_registry_scope_and_signoff_are_checked_in_ci() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let check = Command::new("python3")
        .args(["scripts/security_review.py", "--check"])
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the offline security review check");
    assert!(
        check.status.success(),
        "security review registry check failed:\n{}\n{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    let output = String::from_utf8_lossy(&check.stdout);
    assert!(
        output.contains("Security review registry valid"),
        "unexpected security review output: {output}"
    );

    // The regression suite must run here as well, otherwise a broken checker
    // could pass itself and the registry would silently become an attestation.
    let unit = Command::new("python3")
        .args(["-m", "unittest", "test_security_review"])
        .current_dir(manifest.join("scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the security review regression tests");
    assert!(
        unit.status.success(),
        "security review regression tests failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}

/// V2: the differential corpus must carry machine-checked coverage accounting
/// against the advertised command surface. The script fails closed on drift, a
/// missing file or a corpus command that the matrix does not advertise, and its
/// own controls run here so the accounting cannot silently rot.
#[test]
fn differential_corpus_coverage_is_machine_checked() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let check = Command::new("python3")
        .arg("scripts/check_corpus_coverage.py")
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the differential-coverage check");
    assert!(
        check.status.success(),
        "differential corpus coverage drifted:\n{}\n{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    let unit = Command::new("python3")
        .arg("scripts/test_check_corpus_coverage.py")
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the differential-coverage controls");
    assert!(
        unit.status.success(),
        "differential coverage controls failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}

/// L8: a clean rebuild must reproduce the release binary, and the release path
/// must gate publishing on that comparison instead of asserting it.
#[test]
fn release_binary_reproducibility_is_checked_before_publishing() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let release = std::fs::read_to_string(manifest.join("scripts/cut-release.sh"))
        .expect("release gate script");
    assert!(
        release.contains("reproducible_build.py") && release.contains("--self-check"),
        "cut-release.sh must verify a clean rebuild before publishing"
    );

    let docs = std::fs::read_to_string(manifest.join("docs/build-reproducibility.md"))
        .expect("build reproducibility documentation");
    for phrase in ["--remap-path-prefix", "1.100.0", "Container image digests"] {
        assert!(
            docs.contains(phrase),
            "docs/build-reproducibility.md must state {phrase}"
        );
    }

    let unit = Command::new("python3")
        .args(["-m", "unittest", "test_reproducible_build"])
        .current_dir(manifest.join("scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the reproducible-build regression tests");
    assert!(
        unit.status.success(),
        "reproducible-build regression tests failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}

/// #870: every stated SLO is measured in a committed cohort or explicitly
/// unvalidated, and any cohort carries the host, compiler, load and spread.
#[test]
fn slo_evidence_is_linked_or_marked_unvalidated() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let check = Command::new("python3")
        .arg("scripts/check_slo_baseline.py")
        .current_dir(manifest)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the SLO evidence check");
    assert!(
        check.status.success(),
        "SLO evidence check failed:\n{}\n{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(
        String::from_utf8_lossy(&check.stdout).contains("SLO evidence valid"),
        "unexpected SLO evidence output: {}",
        String::from_utf8_lossy(&check.stdout)
    );

    let unit = Command::new("python3")
        .args(["-m", "unittest", "test_check_slo_baseline"])
        .current_dir(manifest.join("scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("Python 3 is required by the SLO evidence regression tests");
    assert!(
        unit.status.success(),
        "SLO evidence regression tests failed:\n{}\n{}",
        String::from_utf8_lossy(&unit.stdout),
        String::from_utf8_lossy(&unit.stderr)
    );
}
