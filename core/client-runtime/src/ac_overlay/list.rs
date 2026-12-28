//! The signed list of servers that publish records, which the patch's project keeps: which game
//! address has an overlay, and the `https://` base it is at.
//!
//! ```text
//! AC-OVERLAY-LIST 1
//! SEQ 12
//! SERVER <host:port> <https base> [name]
//! END <number of SERVER lines>
//! SIG <128 hex digits>
//! ```
//!
//! `SIG` is ECDSA secp256r1 over SHA-256, `r` then `s`, of `"ACOVERLAY-LIST-1\n"` and every byte
//! before the `SIG` line with carriage returns taken out. `SEQ` rises with every edit, and a list
//! is never replaced by one with a lower `SEQ`. A line of a kind this reader does not know is
//! passed over.
//!
//! The list only says where a server's records are. Its key ([`PROJECT_KEY`]) is trusted for
//! nothing else here.

use super::address::Base;
use super::manifest::unhex;

/// The list's first line.
pub const HEADER: &str = "AC-OVERLAY-LIST 1";
/// The most bytes a list may be.
pub const MOST_LIST_BYTES: usize = 256 * 1024;
/// What is signed ahead of the list's own bytes.
const SIGNED_PREFIX: &[u8] = b"ACOVERLAY-LIST-1\n";

/// The project's public key, as an uncompressed secp256r1 point: the patch's `releasekey.h`
/// (fingerprint `e01015e06f07499b`).
pub const PROJECT_KEY: [u8; 65] = [
    0x04, // X
    0x14, 0x13, 0x8d, 0x0a, 0xa6, 0x23, 0xfb, 0x93, 0x76, 0xa4, 0x6b, 0xb4, 0x23, 0x03, 0x34, 0x54,
    0x36, 0x1a, 0xc8, 0x3d, 0x2d, 0xec, 0x4c, 0x63, 0x2b, 0x65, 0x2d, 0x2b, 0xbb, 0x6b, 0xc8, 0xdb,
    // Y
    0xa9, 0x9b, 0x11, 0x82, 0x07, 0xa2, 0xa7, 0x1b, 0xe6, 0x69, 0x9b, 0xf4, 0x68, 0xa7, 0x8d, 0x96,
    0x75, 0xf4, 0x50, 0x8a, 0x97, 0x5d, 0x00, 0x84, 0x1c, 0xe0, 0xea, 0xb9, 0x13, 0xc1, 0xf6, 0xb6,
];

/// The list the project had published when this client was built: what a client that has
/// fetched none goes by.
pub const BUNDLED: &str = "AC-OVERLAY-LIST 1\n\
    SEQ 2026122600\n\
    SERVER 144.217.84.148:9020 https://aelrynth.com/overlay Aelrynth\n\
    SERVER aelrynth.com:9020 https://aelrynth.com/overlay Aelrynth\n\
    END 2\n\
    SIG 719d3f692772cbb3ea92814bd36c7cda58ee4cf79c4d4434a69edd5f358c5fd5\
    d267f20cd1f1842616997dc8cce170d07832edb50c8f80fa030defb21b0c4935\n";

/// [`BUNDLED`], verified with [`PROJECT_KEY`].
#[must_use]
pub fn bundled() -> Option<&'static ServerList> {
    static LIST: std::sync::OnceLock<Option<ServerList>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| verify(BUNDLED.as_bytes(), &PROJECT_KEY).ok())
        .as_ref()
}

/// One server the list names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The game's host, in lower case.
    pub host: String,
    pub port: u16,
    /// Where its records are: always `https://`.
    pub base: Base,
    pub name: String,
}

/// A list whose signature verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerList {
    pub seq: u64,
    pub servers: Vec<Listed>,
}

/// Why a list is not taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    #[error("it is {0} bytes, more than a list may be")]
    TooLarge(usize),
    #[error("it holds a zero byte")]
    ZeroByte,
    #[error("it has no signature line")]
    NoSignature,
    #[error("its signature line does not read")]
    BadSignature,
    #[error("text follows its signature")]
    AfterSignature,
    #[error("its signature does not verify")]
    NotSigned,
    #[error("it is not a list this client reads")]
    NotList,
    #[error("it has no SEQ")]
    NoSeq,
    #[error("END does not match its number of servers")]
    EndMismatch,
}

fn find_last(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

/// The list in `bytes`, when `key` (an uncompressed secp256r1 point) signed it.
///
/// # Errors
/// Any [`ListError`]. Nothing of a list that does not verify is used.
pub fn verify(bytes: &[u8], key: &[u8]) -> Result<ServerList, ListError> {
    if bytes.len() > MOST_LIST_BYTES {
        return Err(ListError::TooLarge(bytes.len()));
    }
    if bytes.contains(&0) {
        return Err(ListError::ZeroByte);
    }
    let text: Vec<u8> = bytes.iter().copied().filter(|b| *b != b'\r').collect();
    let at = find_last(&text, b"\nSIG ").ok_or(ListError::NoSignature)?;
    let (signed, rest) = text.split_at(at + 1);
    let rest = &rest[4..];
    let hex = rest.get(..128).ok_or(ListError::BadSignature)?;
    let signature = std::str::from_utf8(hex)
        .ok()
        .and_then(unhex::<64>)
        .ok_or(ListError::BadSignature)?;
    if rest[128..].iter().any(|b| !matches!(b, b' ' | b'\n')) {
        return Err(ListError::AfterSignature);
    }
    let mut message = Vec::with_capacity(SIGNED_PREFIX.len() + signed.len());
    message.extend_from_slice(SIGNED_PREFIX);
    message.extend_from_slice(signed);
    ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(&message, &signature)
        .map_err(|_| ListError::NotSigned)?;

    let signed = String::from_utf8_lossy(signed);
    let mut lines = signed.split('\n');
    if lines.next() != Some(HEADER) {
        return Err(ListError::NotList);
    }
    let (mut seq, mut end, mut count) = (None, None, 0u64);
    let mut servers = Vec::new();
    for line in lines {
        if let Some(n) = line.strip_prefix("SEQ ") {
            seq = n.trim().parse::<u64>().ok();
        } else if let Some(n) = line.strip_prefix("END ") {
            end = n.trim().parse::<u64>().ok();
        } else if let Some(entry) = line.strip_prefix("SERVER ") {
            count += 1;
            servers.extend(listed(entry));
        }
    }
    let seq = seq.filter(|n| *n >= 1).ok_or(ListError::NoSeq)?;
    if end != Some(count) {
        return Err(ListError::EndMismatch);
    }
    Ok(ServerList { seq, servers })
}

/// One `SERVER` line's entry, when it reads: a game address, an `https://` base, a name.
fn listed(entry: &str) -> Option<Listed> {
    let entry = entry.trim_start();
    let (address, rest) = entry.split_once([' ', '\t']).unwrap_or((entry, ""));
    let rest = rest.trim_start();
    let (base, name) = rest.split_once([' ', '\t']).unwrap_or((rest, ""));
    let (host, port) = address.rsplit_once(':')?;
    let port = port.parse::<u16>().ok().filter(|p| *p != 0)?;
    let base = Base::parse(base).ok().filter(Base::is_secure)?;
    // The same host the default base would be asked at: a plain host name.
    Base::at_game_address(host, port).ok()?;
    Some(Listed {
        host: host.to_ascii_lowercase(),
        port,
        base,
        name: name.trim().to_owned(),
    })
}

impl ServerList {
    /// The entry for the game at `host`:`port`, the host compared without regard to case.
    #[must_use]
    pub fn find(&self, host: &str, port: u16) -> Option<&Listed> {
        self.servers
            .iter()
            .find(|s| s.port == port && s.host.eq_ignore_ascii_case(host))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    const PUBLISHED: &str = BUNDLED;

    struct Signer {
        pair: EcdsaKeyPair,
        rng: SystemRandom,
    }

    impl Signer {
        fn new() -> Self {
            let rng = SystemRandom::new();
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
                .expect("a key");
            let pair =
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
                    .expect("the key reads");
            Self { pair, rng }
        }

        fn key(&self) -> Vec<u8> {
            self.pair.public_key().as_ref().to_vec()
        }

        /// `body` (the list up to its `SIG` line), signed.
        fn sign(&self, body: &str) -> String {
            let mut message = SIGNED_PREFIX.to_vec();
            message.extend_from_slice(body.as_bytes());
            let sig = self.pair.sign(&self.rng, &message).expect("a signature");
            let hex: String = sig.as_ref().iter().map(|b| format!("{b:02x}")).collect();
            format!("{body}SIG {hex}\n")
        }
    }

    fn body(seq: u64, servers: &[&str]) -> String {
        let mut text = format!("{HEADER}\nSEQ {seq}\n");
        for s in servers {
            text.push_str(&format!("SERVER {s}\n"));
        }
        text.push_str(&format!("END {}\n", servers.len()));
        text
    }

    #[test]
    fn the_bundled_list_verifies_with_the_projects_key() {
        assert_eq!(bundled().map(|l| l.servers.len()), Some(2));
        let list = verify(PUBLISHED.as_bytes(), &PROJECT_KEY).expect("it verifies");
        assert_eq!(list.seq, 2_026_122_600);
        assert_eq!(list.servers.len(), 2);
        let by_name = list.find("AELRYNTH.com", 9020).expect("listed");
        assert_eq!(by_name.base.url(), "https://aelrynth.com/overlay");
        assert_eq!(by_name.name, "Aelrynth");
        assert_eq!(
            list.find("144.217.84.148", 9020).map(|s| s.base.clone()),
            Some(by_name.base.clone())
        );
        assert!(list.find("aelrynth.com", 9000).is_none());
    }

    #[test]
    fn an_edited_list_does_not_verify() {
        let edited = PUBLISHED.replace("aelrynth.com/overlay", "example.org/overlay");
        assert_eq!(
            verify(edited.as_bytes(), &PROJECT_KEY),
            Err(ListError::NotSigned)
        );
        let other = Signer::new();
        assert_eq!(
            verify(PUBLISHED.as_bytes(), &other.key()),
            Err(ListError::NotSigned)
        );
    }

    #[test]
    fn a_copy_with_crlf_line_ends_still_verifies() {
        let crlf = PUBLISHED.replace('\n', "\r\n");
        assert!(verify(crlf.as_bytes(), &PROJECT_KEY).is_ok());
    }

    #[test]
    fn a_list_that_is_cut_off_or_run_on_is_refused() {
        let cut = &PUBLISHED[..PUBLISHED.len() - 40];
        assert_eq!(
            verify(cut.as_bytes(), &PROJECT_KEY),
            Err(ListError::BadSignature)
        );
        let no_sig = &PUBLISHED[..PUBLISHED.find("SIG ").expect("signed")];
        assert_eq!(
            verify(no_sig.as_bytes(), &PROJECT_KEY),
            Err(ListError::NoSignature)
        );
        let run_on = format!("{PUBLISHED}SERVER a.example.org:9000 https://a.example.org/x\n");
        assert_eq!(
            verify(run_on.as_bytes(), &PROJECT_KEY),
            Err(ListError::AfterSignature)
        );
        let zero = format!("{PUBLISHED}\0");
        assert_eq!(
            verify(zero.as_bytes(), &PROJECT_KEY),
            Err(ListError::ZeroByte)
        );
    }

    #[test]
    fn a_signed_list_must_be_whole() {
        let s = Signer::new();
        let key = s.key();
        let no_seq = format!("{HEADER}\nEND 0\n");
        assert_eq!(
            verify(s.sign(&no_seq).as_bytes(), &key),
            Err(ListError::NoSeq)
        );
        let short =
            format!("{HEADER}\nSEQ 3\nSERVER a.example.org:9000 https://a.example.org/x\nEND 2\n");
        assert_eq!(
            verify(s.sign(&short).as_bytes(), &key),
            Err(ListError::EndMismatch)
        );
        let other = "AC-OVERLAY-LIST 2\nSEQ 3\nEND 0\n";
        assert_eq!(
            verify(s.sign(other).as_bytes(), &key),
            Err(ListError::NotList)
        );
    }

    #[test]
    fn only_entries_with_an_https_base_are_taken_and_unknown_lines_passed_over() {
        let s = Signer::new();
        let text = s.sign(&body(
            7,
            &[
                "Play.Example.org:9000   https://files.example.org/overlay/   A world's name",
                "plain.example.org:9000 http://plain.example.org/overlay Plain",
                "noport.example.org https://noport.example.org/overlay",
                "nobase.example.org:9000",
            ],
        ));
        let text = text.replace("END 4\n", "MIRROR https://mirror.example.org/list\nEND 4\n");
        // The inserted line is not signed: sign the text as it now stands.
        let unsigned = &text[..text.find("SIG ").expect("signed")];
        let list = verify(s.sign(unsigned).as_bytes(), &s.key()).expect("it verifies");
        assert_eq!(list.seq, 7);
        assert_eq!(list.servers.len(), 1);
        let only = list.find("play.example.org", 9000).expect("listed");
        assert_eq!(only.base.url(), "https://files.example.org/overlay");
        assert_eq!(only.name, "A world's name");
    }
}
