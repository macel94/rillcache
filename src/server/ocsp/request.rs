//! Bounded OCSP request construction for the configured leaf/issuer pair.
//!
//! Only the native path is built here: an unsigned RFC 6960 `OCSPRequest` that
//! identifies exactly one certificate with a SHA-256 `CertID`. There is no
//! nonce (the responder replay window is accepted and freshness is enforced on
//! the response), no requestor name and no extensions, so the request stays a
//! fixed, bounded DER document that an operator-configured responder can answer.
//!
//! The request never derives a responder URL from the certificate: the operator
//! configures the exact endpoint, which keeps "do not fetch arbitrary URLs" true
//! by construction.

use rustls::crypto::CryptoProvider;
use rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256;
use rustls::pki_types::CertificateDer;

use super::authentication::certificate;
use super::{TAG_INTEGER, TAG_OCTET_STRING, TAG_OID, TAG_SEQUENCE};

/// `id-sha256`: 2.16.840.1.101.3.4.2.1.
const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
const TAG_NULL: u8 = 0x05;

/// Build the DER `OCSPRequest` for the served leaf and its issuer.
///
/// The chain must be the configured PEM chain: leaf first, issuer second. An
/// absent, self-signed or mismatched issuer is rejected before any request is
/// produced, so a fetched response can never be validated against a key that did
/// not sign the leaf.
pub(crate) fn build(
    chain: &[CertificateDer<'_>],
    provider: &CryptoProvider,
) -> Result<Vec<u8>, String> {
    let [leaf, issuer, ..] = chain else {
        return Err(
            "OCSP fetching requires the leaf followed by its issuer in the PEM chain".into(),
        );
    };
    if leaf == issuer {
        return Err("OCSP fetching requires a distinct issuer certificate".into());
    }
    let leaf = certificate(leaf.as_ref())?;
    let issuer = certificate(issuer.as_ref())?;
    if leaf.issuer != issuer.subject || !issuer.verifies(provider, &leaf.signed) {
        return Err("OCSP issuer in the configured chain did not sign the served leaf".into());
    }

    let hash = TLS13_AES_128_GCM_SHA256
        .tls13()
        .expect("fixed TLS 1.3 cipher suite")
        .common
        .hash_provider;
    let issuer_name_hash = hash.hash(leaf.issuer);
    let issuer_key_hash = hash.hash(issuer.key);

    let algorithm = sequence(&[tlv(TAG_OID, OID_SHA256), tlv(TAG_NULL, &[])]);
    let cert_id = sequence(&[
        algorithm,
        tlv(TAG_OCTET_STRING, issuer_name_hash.as_ref()),
        tlv(TAG_OCTET_STRING, issuer_key_hash.as_ref()),
        tlv(TAG_INTEGER, leaf.serial),
    ]);
    let request = sequence(&[cert_id]);
    let request_list = sequence(&[request]);
    let tbs_request = sequence(&[request_list]);
    Ok(sequence(&[tbs_request]))
}

fn sequence(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut content = Vec::new();
    for part in parts {
        content.extend_from_slice(part);
    }
    tlv(TAG_SEQUENCE, &content)
}

fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() + 6);
    out.push(tag);
    let length = content.len();
    if length < 0x80 {
        out.push(length as u8);
    } else {
        let bytes = length.to_be_bytes();
        let skip = bytes.iter().take_while(|byte| **byte == 0).count();
        let significant = &bytes[skip..];
        out.push(0x80 | significant.len() as u8);
        out.extend_from_slice(significant);
    }
    out.extend_from_slice(content);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::ocsp::Reader;
    use rustls::pki_types::pem::PemObject;
    use std::path::{Path, PathBuf};

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/tls")
            .join(name)
    }

    fn chain(leaf: &str, issuer: &str) -> Vec<CertificateDer<'static>> {
        let mut certs = Vec::new();
        for name in [leaf, issuer] {
            let pem = std::fs::read(fixture(name)).expect("fixture readable");
            certs.extend(
                CertificateDer::pem_slice_iter(&pem)
                    .collect::<Result<Vec<_>, _>>()
                    .expect("valid PEM chain"),
            );
        }
        certs
    }

    fn provider() -> CryptoProvider {
        rustls::crypto::ring::default_provider()
    }

    fn sha256(bytes: &[u8]) -> Vec<u8> {
        TLS13_AES_128_GCM_SHA256
            .tls13()
            .expect("fixed suite")
            .common
            .hash_provider
            .hash(bytes)
            .as_ref()
            .to_vec()
    }

    #[test]
    fn request_identifies_the_served_leaf_and_issuer() {
        let certs = chain("server.crt", "ca.crt");
        let request = build(&certs, &provider()).expect("request is built");
        let leaf = certificate(certs[0].as_ref()).expect("leaf parses");
        let issuer = certificate(certs[1].as_ref()).expect("issuer parses");

        // OCSPRequest -> tbsRequest -> requestList -> Request -> CertID.
        let mut outer = Reader::new(&request, "OCSPRequest");
        let content = outer.value(TAG_SEQUENCE).expect("OCSPRequest sequence");
        outer.finish().expect("no trailing bytes");
        let mut tbs = Reader::new(content, "TBSRequest");
        let tbs = tbs.value(TAG_SEQUENCE).expect("TBSRequest sequence");
        let mut tbs_fields = Reader::new(tbs, "TBSRequest fields");
        let list = tbs_fields
            .value(TAG_SEQUENCE)
            .expect("requestList sequence");
        tbs_fields.finish().expect("no TBSRequest extensions");
        let mut list = Reader::new(list, "requestList");
        let request = list.value(TAG_SEQUENCE).expect("Request sequence");
        list.finish().expect("exactly one request");
        let mut request = Reader::new(request, "Request");
        let cert_id = request.value(TAG_SEQUENCE).expect("CertID sequence");
        request.finish().expect("no singleRequestExtensions");

        let mut id = Reader::new(cert_id, "CertID");
        let algorithm = id.value(TAG_SEQUENCE).expect("digest AlgorithmIdentifier");
        let mut algorithm = Reader::new(algorithm, "AlgorithmIdentifier");
        assert_eq!(algorithm.value(TAG_OID), Some(OID_SHA256));
        assert_eq!(algorithm.value(TAG_NULL), Some(&[][..]));
        algorithm.finish().expect("no digest parameters");
        assert_eq!(
            id.value(TAG_OCTET_STRING),
            Some(sha256(leaf.issuer).as_slice()),
            "issuer name hash must be SHA-256 over the leaf's issuer name"
        );
        assert_eq!(
            id.value(TAG_OCTET_STRING),
            Some(sha256(issuer.key).as_slice()),
            "issuer key hash must be SHA-256 over the issuer's public key bit string"
        );
        assert_eq!(id.value(TAG_INTEGER), Some(leaf.serial));
        id.finish().expect("no extra CertID fields");
    }

    #[test]
    fn request_is_accepted_by_a_real_ocsp_implementation() {
        let request = build(&chain("server.crt", "ca.crt"), &provider()).expect("request is built");
        let path = std::env::temp_dir().join(format!(
            "rillcache-ocsp-request-{}-{:?}.der",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, &request).expect("write request");
        let output = std::process::Command::new("openssl")
            .args(["ocsp", "-reqin"])
            .arg(&path)
            .args(["-req_text", "-noverify"])
            .output();
        let _ = std::fs::remove_file(&path);
        let Ok(output) = output else {
            eprintln!("SKIP: openssl is not available to parse the request");
            return;
        };
        assert!(
            output.status.success(),
            "openssl rejected the request: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains("OCSP Request") && text.contains("Serial Number"),
            "openssl did not describe an OCSP request: {text}"
        );
        assert!(
            !text.contains("Nonce"),
            "the request must not claim a nonce it does not send"
        );
    }

    #[test]
    fn request_requires_a_distinct_issuer() {
        let certs = chain("server.crt", "alternate.crt");
        let error = build(&certs, &provider()).expect_err("mismatched issuer is rejected");
        assert!(
            error.contains("did not sign"),
            "unexpected rejection: {error}"
        );
        assert!(!error.is_empty());
        // The single-certificate chain has no issuer at all.
        let single = vec![certs[0].clone()];
        assert!(build(&single, &provider()).is_err());
    }
}
