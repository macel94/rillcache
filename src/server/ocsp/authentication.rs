//! Narrow issuer-signed OCSP profile, using rustls's existing provider.
//!
//! The first two PEM certificates select the served leaf and its issuer. We
//! verify the leaf signature with that issuer before using its key for OCSP.
//! A certificate bundled by a responder is never an authority input. This is
//! certificate-status binding, not a replacement for client TLS path validation.

use rustls::crypto::CryptoProvider;
use rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256;
use rustls::pki_types::CertificateDer;

use super::{Reader, TAG_CONTEXT_0, TAG_CONTEXT_1, TAG_GENERALIZED_TIME, TAG_INTEGER};
use super::{TAG_OCTET_STRING, TAG_OID, TAG_SEQUENCE};

const TAG_BIT_STRING: u8 = 0x03;
const TAG_NULL: u8 = 0x05;
const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];

pub(super) fn verify(
    basic: &[u8],
    chain: &[CertificateDer<'_>],
    provider: &CryptoProvider,
) -> Result<(), String> {
    let [leaf, issuer, ..] = chain else {
        return Err("OCSP requires the leaf followed by its issuer in the PEM chain".into());
    };
    if leaf == issuer {
        return Err("OCSP requires a distinct issuing certificate".into());
    }
    let leaf = certificate(leaf.as_ref())?;
    let issuer = certificate(issuer.as_ref())?;
    if leaf.issuer != issuer.subject || !issuer.verifies(provider, &leaf.signed) {
        return Err("OCSP issuer in the configured chain did not sign the served leaf".into());
    }

    let mut outer = Reader::new(basic, "BasicOCSPResponse");
    let fields = required(&mut outer, TAG_SEQUENCE, "BasicOCSPResponse")?;
    outer.finish()?;
    let mut fields = Reader::new(fields, "BasicOCSPResponse fields");
    let (signed, data) = signed_sequence(&mut fields)?;
    if fields.peek() == Some(TAG_CONTEXT_0) {
        let certificates = required(&mut fields, TAG_CONTEXT_0, "response certificates")?;
        let mut certificates = Reader::new(certificates, "response certificates");
        required(
            &mut certificates,
            TAG_SEQUENCE,
            "response certificate sequence",
        )?;
        certificates.finish()?;
    }
    fields.finish()?;

    let mut data = Reader::new(data, "signed OCSP ResponseData");
    if data.peek() == Some(TAG_CONTEXT_0) {
        required(&mut data, TAG_CONTEXT_0, "response version")?;
    }
    let responder_name = required(&mut data, TAG_CONTEXT_1, "OCSP responder byName")?;
    if responder_name != issuer.subject {
        return Err("OCSP responder name does not match the configured issuer".into());
    }
    if !issuer.verifies(provider, &signed) {
        return Err("OCSP response signature is not valid for the configured issuer".into());
    }
    required(&mut data, TAG_GENERALIZED_TIME, "producedAt")?;
    let responses = required(&mut data, TAG_SEQUENCE, "responses")?;
    if !data.is_empty() {
        return Err("OCSP response extensions are unsupported; request without a nonce".into());
    }
    let mut responses = Reader::new(responses, "OCSP response list (exactly one entry required)");
    let single = required(&mut responses, TAG_SEQUENCE, "SingleResponse")?;
    responses.finish()?;
    let mut single = Reader::new(single, "SingleResponse");
    bind_cert_id(
        required(&mut single, TAG_SEQUENCE, "CertID")?,
        &leaf,
        &issuer,
    )
}

pub(super) struct Signed<'a> {
    message: &'a [u8],
    algorithm: &'a [u8],
    signature: &'a [u8],
}

fn signed_sequence<'a>(fields: &mut Reader<'a>) -> Result<(Signed<'a>, &'a [u8]), String> {
    let (message, data) = fields
        .encoded_and_value(TAG_SEQUENCE)
        .ok_or("missing signed sequence")?;
    let algorithm = required(fields, TAG_SEQUENCE, "signature algorithm")?;
    let signature = bit_string(fields, "signature")?;
    Ok((
        Signed {
            message,
            algorithm,
            signature,
        },
        data,
    ))
}

pub(super) struct Certificate<'a> {
    pub(super) issuer: &'a [u8],
    pub(super) subject: &'a [u8],
    pub(super) serial: &'a [u8],
    pub(super) key_algorithm: &'a [u8],
    pub(super) key: &'a [u8],
    pub(super) signed: Signed<'a>,
}

impl Certificate<'_> {
    pub(super) fn verifies(&self, provider: &CryptoProvider, signed: &Signed<'_>) -> bool {
        provider
            .signature_verification_algorithms
            .all
            .iter()
            .any(|algorithm| {
                algorithm.public_key_alg_id().as_ref() == self.key_algorithm
                    && algorithm.signature_alg_id().as_ref() == signed.algorithm
                    && algorithm
                        .verify_signature(self.key, signed.message, signed.signature)
                        .is_ok()
            })
    }
}

pub(super) fn certificate(bytes: &[u8]) -> Result<Certificate<'_>, String> {
    let mut der = Reader::new(bytes, "X.509 certificate framing");
    let content = required(&mut der, TAG_SEQUENCE, "certificate")?;
    der.finish()?;
    let mut certificate = Reader::new(content, "X.509 certificate");
    let (signed, data) = signed_sequence(&mut certificate)?;
    certificate.finish()?;
    let mut data = Reader::new(data, "TBSCertificate");
    if data.peek() == Some(TAG_CONTEXT_0) {
        required(&mut data, TAG_CONTEXT_0, "certificate version")?;
    }
    let serial = required(&mut data, TAG_INTEGER, "certificate serial")?;
    if !matches!(serial, [first, ..] if first & 0x80 == 0)
        || serial == [0]
        || matches!(serial, [0, next, ..] if next & 0x80 == 0)
    {
        return Err("certificate serial is not a positive DER INTEGER".into());
    }
    if required(&mut data, TAG_SEQUENCE, "signed certificate algorithm")? != signed.algorithm {
        return Err("certificate signature algorithms disagree".into());
    }
    let (issuer, _) = data
        .encoded_and_value(TAG_SEQUENCE)
        .ok_or("missing issuer name")?;
    required(&mut data, TAG_SEQUENCE, "certificate validity")?;
    let (subject, _) = data
        .encoded_and_value(TAG_SEQUENCE)
        .ok_or("missing subject name")?;
    let spki = required(&mut data, TAG_SEQUENCE, "subject public key info")?;
    let mut spki = Reader::new(spki, "subject public key info");
    let key_algorithm = required(&mut spki, TAG_SEQUENCE, "public key algorithm")?;
    let key = bit_string(&mut spki, "subject public key")?;
    spki.finish()?;
    Ok(Certificate {
        issuer,
        subject,
        serial,
        key_algorithm,
        key,
        signed,
    })
}

fn bind_cert_id(
    content: &[u8],
    leaf: &Certificate<'_>,
    issuer: &Certificate<'_>,
) -> Result<(), String> {
    let mut id = Reader::new(content, "CertID");
    let algorithm = required(&mut id, TAG_SEQUENCE, "CertID digest algorithm")?;
    let mut algorithm = Reader::new(algorithm, "CertID digest algorithm");
    if required(&mut algorithm, TAG_OID, "CertID digest OID")? != OID_SHA256 {
        return Err("OCSP CertID must use SHA-256".into());
    }
    if !algorithm.is_empty()
        && !required(&mut algorithm, TAG_NULL, "CertID digest parameters")?.is_empty()
    {
        return Err("invalid OCSP CertID digest parameters".into());
    }
    algorithm.finish()?;
    let issuer_name_hash = required(&mut id, TAG_OCTET_STRING, "CertID issuer name hash")?;
    let issuer_key_hash = required(&mut id, TAG_OCTET_STRING, "CertID issuer key hash")?;
    let serial = required(&mut id, TAG_INTEGER, "CertID serial")?;
    id.finish()?;
    let hash = TLS13_AES_128_GCM_SHA256
        .tls13()
        .expect("fixed TLS 1.3 cipher suite")
        .common
        .hash_provider;
    if issuer_name_hash != hash.hash(leaf.issuer).as_ref()
        || issuer_key_hash != hash.hash(issuer.key).as_ref()
        || serial != leaf.serial
    {
        return Err("OCSP CertID does not identify the served leaf and issuer".into());
    }
    Ok(())
}

fn required<'a>(fields: &mut Reader<'a>, tag: u8, field: &str) -> Result<&'a [u8], String> {
    fields
        .value(tag)
        .ok_or_else(|| format!("invalid or missing {field}"))
}

fn bit_string<'a>(fields: &mut Reader<'a>, field: &str) -> Result<&'a [u8], String> {
    match required(fields, TAG_BIT_STRING, field)?.split_first() {
        Some((&0, bytes)) if !bytes.is_empty() => Ok(bytes),
        _ => Err(format!(
            "{field} must be a nonempty, byte-aligned BIT STRING"
        )),
    }
}
