#![forbid(unsafe_code)]

//! CLI health probe presenting a client certificate to real mTLS listeners:
//! trusted, missing and untrusted identities, wrong server name, mapped ACL
//! user plus AUTH, and unchanged one-way TLS and plaintext probes.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use rillcache::{Config, Server, ServerHandle};

/// SHA-256 of `tests/fixtures/tls/client.crt` (DER), as used by native_tls.rs.
const CLIENT_FINGERPRINT: [u8; 32] = [
    0xc2, 0x51, 0x50, 0xac, 0x12, 0x67, 0xbf, 0x09, 0xe7, 0x54, 0xf1, 0xc1, 0xcc, 0xbd, 0x78, 0x3c,
    0x6a, 0x49, 0xaa, 0xaa, 0xb4, 0xc6, 0x6f, 0xe1, 0xf0, 0xb2, 0xe2, 0x17, 0x8b, 0xdd, 0x8e, 0x0c,
];
const PROBE_SECRET: &str = "test-only-mtls-probe-secret";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tls")
        .join(name)
}

fn workers() -> Option<usize> {
    match std::env::var("RILLCACHE_TEST_THREADS").as_deref() {
        Ok("0") | Err(_) => None,
        Ok("1") => Some(1),
        Ok("4") => Some(4),
        Ok(value) => panic!("invalid test worker mode {value}"),
    }
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rillcache-healthcheck-mtls-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn tls_server(client_ca: Option<PathBuf>, directory: &Path, acl: Option<PathBuf>) -> ServerHandle {
    let mapped = client_ca.is_some() && acl.is_some();
    Server::bind(Config {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        tls_bind_addr: Some("127.0.0.1:0".parse().unwrap()),
        tls_cert_file: Some(fixture("server.crt")),
        tls_key_file: Some(fixture("server.key")),
        tls_client_ca_file: client_ca,
        tls_client_cert_users: if mapped {
            std::collections::BTreeMap::from([(CLIENT_FINGERPRINT, b"cert-probe".to_vec())])
        } else {
            std::collections::BTreeMap::new()
        },
        aclfile: acl,
        appendonly: true,
        dir: directory.to_owned(),
        worker_threads: workers(),
        ..Config::default()
    })
    .unwrap()
    .spawn()
    .unwrap()
}

#[derive(Default)]
struct Probe<'a> {
    ca_file: Option<&'a str>,
    identity: Option<(&'a str, &'a str)>,
    server_name: Option<&'a str>,
    password_file: Option<&'a Path>,
    require_aof: bool,
    tls: bool,
}

fn run(address: &str, probe: Probe<'_>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rillcache"));
    command.args(["--healthcheck", address]);
    if probe.tls {
        command
            .arg("--healthcheck-tls-ca-file")
            .arg(fixture(probe.ca_file.unwrap_or("ca.crt")));
    }
    if let Some((certificate, key)) = probe.identity {
        command
            .arg("--healthcheck-tls-cert-file")
            .arg(fixture(certificate))
            .arg("--healthcheck-tls-key-file")
            .arg(fixture(key));
    }
    if let Some(name) = probe.server_name {
        command.args(["--healthcheck-server-name", name]);
    }
    if let Some(password) = probe.password_file {
        command
            .args(["--healthcheck-user", "probe", "--healthcheck-password-file"])
            .arg(password);
    }
    if probe.require_aof {
        command.arg("--healthcheck-require-aof");
    }
    command.output().unwrap()
}

fn assert_exit(output: &Output, code: i32, label: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{label}: {stderr}");
    assert!(output.stdout.is_empty(), "{label}");
    if code == 0 {
        assert!(stderr.is_empty(), "{label}: {stderr}");
    }
    assert!(!stderr.contains(PROBE_SECRET), "{label}: {stderr}");
    assert!(!stderr.contains("PRIVATE KEY"), "{label}: {stderr}");
}

fn assert_failure(output: &Output, reason: &str, label: &str) {
    assert_exit(output, 1, label);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(reason),
        "{label}: expected {reason:?} in {stderr}"
    );
}

const CLIENT: Option<(&str, &str)> = Some(("client.crt", "client.key"));

#[test]
fn mtls_probe_presents_a_trusted_identity_and_fails_closed_otherwise() {
    let directory = temp_dir("mapped");
    let acl = directory.join("users.acl");
    let password = directory.join("password");
    std::fs::write(&password, format!("{PROBE_SECRET}\n")).unwrap();
    // The default user can do nothing, so a successful PING proves that the
    // verified certificate selected the mapped ACL user.
    std::fs::write(
        &acl,
        format!(
            "user default on nopass -@all\n\
             user cert-probe on nopass -@all +ping\n\
             user probe on >{PROBE_SECRET} -@all +ping +info|persistence\n"
        ),
    )
    .unwrap();
    let server = tls_server(Some(fixture("ca.crt")), &directory, Some(acl));
    let address = server.tls_local_addr().unwrap().to_string();
    let plain = server.local_addr().to_string();

    let trusted = |server_name, password_file, require_aof| Probe {
        ca_file: None,
        identity: CLIENT,
        server_name,
        password_file,
        require_aof,
        tls: true,
    };
    // Trusted identity mapped to an ACL user, by IP and by explicit name.
    assert_exit(
        &run(&address, trusted(None, None, false)),
        0,
        "mapped by IP",
    );
    assert_exit(
        &run(&address, trusted(Some("localhost"), None, false)),
        0,
        "mapped by name",
    );
    // The mapped user cannot read INFO persistence, so the journal check fails
    // closed; explicit AUTH after mTLS switches to the named probe user.
    assert_failure(
        &run(&address, trusted(None, None, true)),
        "invalid or unhealthy journal status",
        "mapped user denied INFO",
    );
    assert_exit(
        &run(&address, trusted(None, Some(&password), true)),
        0,
        "mTLS plus AUTH and journal check",
    );
    // Server identity and CA verification are preserved with a client certificate.
    assert_failure(
        &run(&address, trusted(Some("wrong.example"), None, false)),
        "not valid for name",
        "wrong server name",
    );
    assert_failure(
        &run(
            &address,
            Probe {
                ca_file: Some("untrusted-ca.crt"),
                identity: CLIENT,
                tls: true,
                ..Probe::default()
            },
        ),
        "UnknownIssuer",
        "wrong server CA",
    );
    // Missing identity: the listener rejects the handshake even with AUTH.
    assert_failure(
        &run(
            &address,
            Probe {
                password_file: Some(&password),
                tls: true,
                ..Probe::default()
            },
        ),
        "CertificateRequired",
        "missing identity",
    );
    // A CA-signed certificate without client-authentication usage is refused.
    assert_failure(
        &run(
            &address,
            Probe {
                identity: Some(("alternate.crt", "alternate.key")),
                tls: true,
                ..Probe::default()
            },
        ),
        "UnsupportedCertificate",
        "identity without clientAuth usage",
    );
    // TLS options never fall back to plaintext.
    assert_failure(
        &run(&plain, trusted(None, None, false)),
        "InvalidContentType",
        "plaintext port with TLS identity",
    );
    // Mismatched or invalid material is an argument error that never connects.
    let mismatch = run(
        &address,
        Probe {
            identity: Some(("client.crt", "alternate.key")),
            tls: true,
            ..Probe::default()
        },
    );
    assert_exit(&mismatch, 2, "mismatched key");
    assert!(
        String::from_utf8_lossy(&mismatch.stderr)
            .contains("healthcheck client certificate and key do not match")
    );
    let partial = Command::new(env!("CARGO_BIN_EXE_rillcache"))
        .args(["--healthcheck", &address, "--healthcheck-tls-ca-file"])
        .arg(fixture("ca.crt"))
        .arg("--healthcheck-tls-cert-file")
        .arg(fixture("client.crt"))
        .output()
        .unwrap();
    assert_exit(&partial, 2, "partial pair");

    server.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn mtls_probe_rejects_an_identity_from_an_untrusted_issuer() {
    let directory = temp_dir("untrusted");
    // This listener trusts only the alt.test certificate as a client root, so
    // client.crt (issued by the test CA) is valid but untrusted here.
    let server = tls_server(Some(fixture("alternate.crt")), &directory, None);
    let address = server.tls_local_addr().unwrap().to_string();
    assert_failure(
        &run(
            &address,
            Probe {
                identity: CLIENT,
                tls: true,
                ..Probe::default()
            },
        ),
        "UnknownCA",
        "untrusted issuer",
    );
    server.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn one_way_tls_and_plaintext_probes_are_unchanged() {
    let directory = temp_dir("one-way");
    let server = tls_server(None, &directory, None);
    let address = server.tls_local_addr().unwrap().to_string();
    let plain = server.local_addr().to_string();
    for (label, identity) in [("without identity", None), ("unrequested identity", CLIENT)] {
        assert_exit(
            &run(
                &address,
                Probe {
                    identity,
                    tls: true,
                    ..Probe::default()
                },
            ),
            0,
            label,
        );
    }
    assert_exit(&run(&plain, Probe::default()), 0, "plaintext");
    server.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(directory);
}
