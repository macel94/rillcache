#![forbid(unsafe_code)]

/// Reviewed exceptions: rustls, Mio (used internally by Tokio), Tokio and
/// core_affinity with their required transitive crates. Any other package fails.
const ALLOWED: &[&str] = &[
    "bytes",
    "cc",
    "cfg-if",
    "core_affinity",
    "errno",
    "find-msvc-tools",
    "getrandom",
    "hermit-abi",
    "libc",
    "mio",
    "num_cpus",
    "once_cell",
    "pin-project-lite",
    "rillcache",
    "ring",
    "rustls",
    "rustls-pki-types",
    "rustls-webpki",
    "shlex",
    "signal-hook-registry",
    "socket2",
    "subtle",
    "tokio",
    "untrusted",
    "winapi",
    "winapi-i686-pc-windows-gnu",
    "winapi-x86_64-pc-windows-gnu",
    "wasi",
    "windows-link",
    "windows-sys",
    "windows-targets",
    "windows_aarch64_gnullvm",
    "windows_aarch64_msvc",
    "windows_i686_gnu",
    "windows_i686_gnullvm",
    "windows_i686_msvc",
    "windows_x86_64_gnu",
    "windows_x86_64_gnullvm",
    "windows_x86_64_msvc",
    "zeroize",
];

#[test]
fn only_reviewed_tls_runtime_affinity_and_transitive_crates_are_allowed() {
    let output = std::process::Command::new(env!("CARGO"))
        .args([
            "tree",
            "--locked",
            "--offline",
            "--all-features",
            "--target",
            "all",
            "--edges",
            "all",
            "--prefix",
            "none",
        ])
        .output()
        .expect("Cargo must be available to enforce the dependency policy");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout).unwrap();
    let packages: Vec<_> = tree
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert!(
        packages.iter().any(|line| line.starts_with("rillcache v")),
        "missing project package:\n{tree}"
    );
    for line in packages {
        let name = line.split_whitespace().next().unwrap_or_default();
        assert!(
            ALLOWED.contains(&name),
            "external dependency outside the reviewed runtime/TLS/affinity exceptions: {line}\n{tree}"
        );
    }
}

/// The reviewed rustls hold is a documented, expiring exception, not silent lag.
///
/// The decision record (issue #968) chooses `rustls 0.23.47` with the ring
/// provider while upstream deprecated the only public ring provider
/// constructor. This test keeps the pin, the record, the freshness exception and
/// the review date honest, and rejects a deprecation suppression.
#[test]
fn rustls_provider_hold_is_pinned_recorded_and_expiring() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let cargo = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let rustls_line = cargo
        .lines()
        .find(|line| line.starts_with("rustls = "))
        .expect("Cargo.toml declares the rustls dependency");
    assert!(
        rustls_line.contains("version = \"=0.23.47\""),
        "the reviewed rustls pin must stay exact: {rustls_line}"
    );
    assert!(
        rustls_line.contains("\"ring\""),
        "the reviewed rustls provider is ring: {rustls_line}"
    );
    assert!(
        rustls_line.contains("default-features = false"),
        "rustls must not pull an implicit provider through default features: {rustls_line}"
    );

    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
    let mut lines = lock.lines();
    let mut locked = None;
    while let Some(line) = lines.next() {
        if line == "name = \"rustls\"" {
            let version = lines.next().unwrap_or_default();
            locked = version
                .strip_prefix("version = \"")
                .and_then(|rest| rest.strip_suffix('"'))
                .map(str::to_owned);
            break;
        }
    }
    assert_eq!(
        locked.as_deref(),
        Some("0.23.47"),
        "Cargo.lock must lock the reviewed rustls pin"
    );

    let record_path = root.join("docs/security/rustls-crypto-provider.md");
    let record = std::fs::read_to_string(&record_path)
        .expect("the rustls provider decision record must exist");
    assert!(
        record.contains("rustls 0.23.47"),
        "record must name the pin"
    );
    assert!(
        record.contains("rustls::crypto::ring::default_provider()"),
        "record must name the provider constructor"
    );
    assert!(
        record.contains("Option A") && record.contains("hold `rustls 0.23.47`"),
        "record must state the chosen hold option"
    );
    let review = record
        .lines()
        .find_map(|line| line.trim().strip_prefix("- **Review date:** "))
        .expect("the record states a review date")
        .trim()
        .to_owned();
    assert_eq!(review.len(), 10, "review date must be YYYY-MM-DD: {review}");

    let freshness = std::fs::read_to_string(root.join("scripts/dependency_freshness.py"))
        .expect("the freshness report is part of the tree");
    assert!(
        freshness.contains("\"pin\": \"0.23.47\""),
        "the freshness report must carry the accepted rustls pin"
    );
    assert!(
        freshness.contains(&format!("\"review\": \"{review}\"")),
        "the freshness exception and the record must agree on the review date"
    );

    // The hold expires: an overdue review date fails the offline suite until the
    // record, the exception and the pin are revisited together.
    let days = days_since_epoch(&review);
    let now_days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| (elapsed.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    assert!(
        days > now_days,
        "the rustls 0.23.47 hold review date {review} has passed; re-decide the \
         provider hold in docs/security/rustls-crypto-provider.md, \
         scripts/dependency_freshness.py and tests/policy.rs"
    );

    // No deprecation suppression may keep the pin moving silently.
    let mut stack = vec![root.join("src")];
    while let Some(directory) = stack.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|value| value.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(
                !text.contains("allow(deprecated)")
                    && !text.contains("expect(deprecated)")
                    && !text.contains("allow(deprecated,"),
                "{} suppresses a deprecation; the rustls provider hold permits no \
                 suppression",
                path.display()
            );
        }
    }
}

/// Days since 1970-01-01 for an ISO `YYYY-MM-DD` date (proleptic Gregorian).
fn days_since_epoch(date: &str) -> i64 {
    let mut parts = date.split('-');
    let year: i64 = parts.next().unwrap().parse().unwrap();
    let month: i64 = parts.next().unwrap().parse().unwrap();
    let day: i64 = parts.next().unwrap().parse().unwrap();
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
