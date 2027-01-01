//! A release's checksums, and the signature that says they are Pyreal's.
//!
//! The release workflow signs `SHA256SUMS` with a key only it holds, and a client has the key's
//! fingerprint built in, so whoever can change the files on the website or its mirror still can't
//! make a client install anything.
//!
//! The signature is ML-DSA-65 (FIPS 204), which a quantum computer is not expected to forge. Its
//! public half is 1952 bytes, so the signature's file holds the public half and then the
//! signature, and the fingerprint is the public half's SHA-256.

use std::collections::BTreeMap;

use aws_lc_rs::signature::{
    KeyPair, PqdsaKeyPair, UnparsedPublicKey, ML_DSA_65, ML_DSA_65_SIGNING,
};
use sha2::{Digest, Sha256};

use crate::fetch::Web;
use crate::Source;

/// The checksums' file in a release, and its signature's.
pub const SUMS_FILE: &str = "SHA256SUMS";
pub const SIGNATURE_FILE: &str = "SHA256SUMS.sig";

/// The most bytes either may be.
const MOST: u64 = 64 * 1024;

/// The bytes of an ML-DSA-65 public half.
const PUBLIC_BYTES: usize = 1952;

/// A SHA-256, in hex, by file name.
pub type Sums = BTreeMap<String, String>;

/// The checksums of the release `version` from the first place whose signature is right.
pub(crate) fn signed(web: &Web, source: &Source, version: &str) -> Result<Sums, String> {
    let mut failed = Vec::new();
    for base in &source.bases {
        let at = |name: &str| web.small(&format!("{base}/v{version}/{name}"), MOST);
        let got = at(SUMS_FILE).and_then(|sums| {
            verify(&sums, &at(SIGNATURE_FILE)?, &source.key)?;
            Ok(parse(&sums))
        });
        match got {
            Ok(sums) => return Ok(sums),
            Err(e) => failed.push(format!("{base}: {e}")),
        }
    }
    tracing::warn!("the release's checksums: {}", failed.join("; "));
    Err("The release could not be checked. Try again later.".to_owned())
}

/// `SHA256SUMS` as `shasum` writes it: a checksum, two spaces and a name a line.
#[must_use]
pub fn parse(text: &[u8]) -> Sums {
    String::from_utf8_lossy(text)
        .lines()
        .filter_map(|l| l.split_once("  "))
        .filter(|(sum, _)| sum.len() == 64)
        .map(|(sum, name)| (name.to_owned(), sum.to_ascii_lowercase()))
        .collect()
}

/// Check that `signature`, a signature's file, is over `bytes` by the key with the fingerprint
/// `key`.
///
/// # Errors
/// It is not, or either is no such thing.
pub fn verify(bytes: &[u8], signature: &[u8], key: &str) -> Result<(), String> {
    let file = from_hex(&String::from_utf8_lossy(signature)).ok_or("no signature")?;
    let (public, signature) = file
        .split_at_checked(PUBLIC_BYTES)
        .ok_or("the signature is cut short")?;
    if !fingerprint(public).eq_ignore_ascii_case(key.trim()) {
        return Err("the signature is another key's".to_owned());
    }
    UnparsedPublicKey::new(&ML_DSA_65, public)
        .verify(bytes, signature)
        .map_err(|_| "the signature is not Pyreal's".to_owned())
}

/// A new signing key as the release workflow keeps it, in hex, and its fingerprint.
///
/// # Errors
/// The system gave no random numbers.
pub fn new_key() -> Result<(String, String), String> {
    let made = PqdsaKeyPair::generate(&ML_DSA_65_SIGNING)
        .map_err(|_| "the system gave no random numbers")?;
    let doc = made.to_pkcs8v1().map_err(|_| "the key does not write")?;
    let secret = hex(doc.as_ref());
    let key = fingerprint_of(&secret)?;
    Ok((secret, key))
}

fn pair(secret: &str) -> Result<PqdsaKeyPair, String> {
    let bytes = from_hex(secret).ok_or("the signing key is not hex")?;
    PqdsaKeyPair::from_pkcs8(&ML_DSA_65_SIGNING, &bytes)
        .map_err(|e| format!("the signing key does not read: {e}"))
}

fn fingerprint(public: &[u8]) -> String {
    hex(&Sha256::digest(public))
}

/// The fingerprint of the signing key `secret`.
///
/// # Errors
/// `secret` is no such key.
pub fn fingerprint_of(secret: &str) -> Result<String, String> {
    Ok(fingerprint(pair(secret)?.public_key().as_ref()))
}

/// The signature's file for `bytes` signed with `secret`, in hex.
///
/// # Errors
/// `secret` is no such key.
pub fn sign(bytes: &[u8], secret: &str) -> Result<String, String> {
    let pair = pair(secret)?;
    let mut signature = vec![0; pair.algorithm().signature_len()];
    let len = pair
        .sign(bytes, &mut signature)
        .map_err(|_| "the checksums could not be signed")?;
    signature.truncate(len);
    Ok(hex(pair.public_key().as_ref()) + &hex(&signature))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if text.is_empty() || !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}
