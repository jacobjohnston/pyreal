//! The manifest a server publishes at `<base>/manifest`, and the record at `<base>/rec/<ID>`.
//!
//! ```text
//! AC-OVERLAY 1
//! PATCH <version> <length> <sha256> <signature>       (optional; skipped here)
//! <ID hex8> <version> <iteration> <length> <sha256>   (one per record)
//! END <number of record lines>
//! ```
//!
//! A record is `u16 flags (0)`, `u16 version`, `u32 iteration`, little endian, then its bytes as a
//! data file stores them. `<length>` counts those bytes alone, and `<sha256>` is of the header and
//! the bytes together.
//!
//! A line whose first word is neither eight hex digits, `PATCH` nor `END` is one this reader does
//! not know, and is passed over, so the format can grow.

use sha2::{Digest, Sha256};

/// The manifest's first line.
pub const HEADER: &str = "AC-OVERLAY 1";
/// The most bytes a manifest may be.
pub const MOST_MANIFEST_BYTES: usize = 4 << 20;
/// The most records a manifest may list.
pub const MOST_RECORDS: usize = 65_536;
/// The most bytes one record may hold, its header aside.
pub const MOST_RECORD_BYTES: u32 = 8 << 20;
/// The bytes of a record's header.
pub const HEADER_BYTES: usize = 8;

/// One record a manifest lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    pub version: u16,
    pub iteration: u32,
    /// The record's bytes, its header aside.
    pub length: u32,
    /// Of the header and the bytes together.
    pub sha256: [u8; 32],
}

impl Entry {
    /// The bytes `<base>/rec/<ID>` answers with: the header and the record.
    #[must_use]
    pub fn body_bytes(&self) -> u64 {
        u64::from(self.length) + HEADER_BYTES as u64
    }
}

/// A manifest, read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Manifest {
    /// The records, ascending by id.
    pub records: Vec<Entry>,
    /// The ids listed that no world record may have (0xFFFF0001 and the like), left out of
    /// [`Self::records`].
    pub reserved: Vec<u32>,
    /// Whether it offers the patch's own code. Nothing here acts on it.
    pub offers_patch: bool,
}

/// Why a manifest is refused whole.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("it is {0} bytes, more than a manifest may be")]
    TooLarge(usize),
    #[error("it is not an overlay manifest")]
    NotManifest,
    #[error("line {0} does not read as a record")]
    BadLine(usize),
    #[error("record {0:08X} carries no SHA-256")]
    NoHash(u32),
    #[error("record {0:08X} is {1} bytes, more than a record may be")]
    RecordTooLarge(u32, u32),
    #[error("it lists more than {MOST_RECORDS} records")]
    TooManyRecords,
    #[error("it lists record {0:08X} twice")]
    Twice(u32),
    #[error("it has no END line: it was cut off")]
    NoEnd,
    #[error("END says {said} records and {listed} are listed: it was cut off or damaged")]
    EndMismatch { said: u64, listed: u64 },
    #[error("text follows its END line")]
    AfterEnd,
}

/// Whether `id` is one no world record may have: none, or a data file's own records
/// (`0xFFFF0001` and above it).
#[must_use]
pub fn is_reserved(id: u32) -> bool {
    id == 0 || id >= 0xFFFF_0000
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// `text` as exactly `N` bytes of hex.
pub(crate) fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let b = text.as_bytes();
    if b.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (byte, pair) in out.iter_mut().zip(b.as_chunks::<2>().0) {
        *byte = (hex_digit(pair[0])? << 4) | hex_digit(pair[1])?;
    }
    Some(out)
}

/// `text` as an unsigned decimal number: digits alone.
fn decimal<T: std::str::FromStr>(text: &str) -> Option<T> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl Manifest {
    /// The manifest in `bytes`.
    ///
    /// # Errors
    /// Any [`ManifestError`]: a refused manifest is not used in part.
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        if bytes.len() > MOST_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge(bytes.len()));
        }
        let text = std::str::from_utf8(bytes).map_err(|_| ManifestError::NotManifest)?;
        let mut lines = text.split('\n').map(|l| l.trim_end_matches('\r'));
        if lines.next() != Some(HEADER) {
            return Err(ManifestError::NotManifest);
        }
        let mut out = Self::default();
        let mut listed = 0u64;
        let mut end = None;
        for (n, line) in lines.enumerate() {
            let at = n + 2;
            let mut words = line.split_ascii_whitespace();
            let Some(first) = words.next() else {
                continue;
            };
            if end.is_some() {
                return Err(ManifestError::AfterEnd);
            }
            if first == "END" {
                let said = words.next().and_then(decimal::<u64>);
                end = Some(said.ok_or(ManifestError::BadLine(at))?);
                continue;
            }
            if first == "PATCH" {
                out.offers_patch = true;
                continue;
            }
            let Some(id) = unhex::<4>(first).map(u32::from_be_bytes) else {
                continue;
            };
            let version = words.next().and_then(decimal::<u16>);
            let iteration = words.next().and_then(decimal::<u32>);
            let length = words.next().and_then(decimal::<u32>);
            let (Some(version), Some(iteration), Some(length)) = (version, iteration, length)
            else {
                return Err(ManifestError::BadLine(at));
            };
            let Some(hash) = words.next() else {
                return Err(ManifestError::NoHash(id));
            };
            let sha256 = unhex::<32>(hash).ok_or(ManifestError::BadLine(at))?;
            if words.next().is_some() {
                return Err(ManifestError::BadLine(at));
            }
            if length > MOST_RECORD_BYTES {
                return Err(ManifestError::RecordTooLarge(id, length));
            }
            listed += 1;
            if listed > MOST_RECORDS as u64 {
                return Err(ManifestError::TooManyRecords);
            }
            if is_reserved(id) {
                out.reserved.push(id);
                continue;
            }
            out.records.push(Entry {
                id,
                version,
                iteration,
                length,
                sha256,
            });
        }
        let said = end.ok_or(ManifestError::NoEnd)?;
        if said != listed {
            return Err(ManifestError::EndMismatch { said, listed });
        }
        out.records.sort_by_key(|e| e.id);
        if let Some(pair) = out.records.windows(2).find(|w| w[0].id == w[1].id) {
            return Err(ManifestError::Twice(pair[0].id));
        }
        Ok(out)
    }

    /// The record listed under `id`.
    #[must_use]
    pub fn find(&self, id: u32) -> Option<&Entry> {
        self.records
            .binary_search_by_key(&id, |e| e.id)
            .ok()
            .map(|i| &self.records[i])
    }

    /// The bytes of every record together, headers aside.
    #[must_use]
    pub fn record_bytes(&self) -> u64 {
        self.records.iter().map(|e| u64::from(e.length)).sum()
    }
}

/// A record's header, as `<base>/rec/<ID>` sends it ahead of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordHeader {
    pub version: u16,
    pub iteration: u32,
}

impl RecordHeader {
    /// The header's eight bytes.
    #[must_use]
    pub fn bytes(&self) -> [u8; HEADER_BYTES] {
        let mut out = [0u8; HEADER_BYTES];
        out[2..4].copy_from_slice(&self.version.to_le_bytes());
        out[4..8].copy_from_slice(&self.iteration.to_le_bytes());
        out
    }
}

/// Why a record a server sent is not kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecordError {
    #[error("it is {got} bytes where the manifest names {want}")]
    Length { got: usize, want: u64 },
    #[error("its SHA-256 is not the one the manifest names")]
    Hash,
    #[error("its header sets flags this client does not know ({0:#06X})")]
    Flags(u16),
}

/// The SHA-256 a manifest names for a record with `header` and the bytes `payload`.
#[must_use]
pub fn body_hash(header: RecordHeader, payload: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(header.bytes());
    h.update(payload);
    h.finalize().into()
}

/// What `<base>/rec/<ID>` answered for `entry`, checked: its header and the record's bytes.
///
/// # Errors
/// The body is not the length or the SHA-256 the manifest names, or its header sets flags.
pub fn check_record<'a>(
    entry: &Entry,
    body: &'a [u8],
) -> Result<(RecordHeader, &'a [u8]), RecordError> {
    if body.len() as u64 != entry.body_bytes() {
        return Err(RecordError::Length {
            got: body.len(),
            want: entry.body_bytes(),
        });
    }
    let hash: [u8; 32] = Sha256::digest(body).into();
    if hash != entry.sha256 {
        return Err(RecordError::Hash);
    }
    let (head, payload) = body.split_at(HEADER_BYTES);
    let flags = u16::from_le_bytes([head[0], head[1]]);
    if flags != 0 {
        return Err(RecordError::Flags(flags));
    }
    let header = RecordHeader {
        version: u16::from_le_bytes([head[2], head[3]]),
        iteration: u32::from_le_bytes([head[4], head[5], head[6], head[7]]),
    };
    Ok((header, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(version: u16, iteration: u32, payload: &[u8]) -> Vec<u8> {
        let mut b = RecordHeader { version, iteration }.bytes().to_vec();
        b.extend_from_slice(payload);
        b
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn line(id: u32, payload: &[u8]) -> String {
        let b = body(1, 2079, payload);
        format!(
            "{id:08X} 1 2079 {} {}",
            payload.len(),
            hex(&Sha256::digest(&b))
        )
    }

    fn manifest(lines: &[String]) -> Vec<u8> {
        let mut text = format!("{HEADER}\n");
        for l in lines {
            text.push_str(l);
            text.push('\n');
        }
        text.into_bytes()
    }

    #[test]
    fn a_manifest_reads_its_records_in_id_order() {
        let m = Manifest::parse(&manifest(&[
            line(0x0600_F001, b"two"),
            line(0x0100_F000, b"one"),
            "END 2".into(),
        ]))
        .expect("it reads");
        assert_eq!(
            m.records.iter().map(|e| e.id).collect::<Vec<_>>(),
            [0x0100_F000, 0x0600_F001]
        );
        assert_eq!(m.record_bytes(), 6);
        let e = m.find(0x0600_F001).expect("listed");
        assert_eq!((e.version, e.iteration, e.length), (1, 2079, 3));
        assert_eq!(e.body_bytes(), 11);
        assert!(m.find(0x0600_F002).is_none());
        assert!(!m.offers_patch);
    }

    #[test]
    fn the_patch_line_is_noted_and_nothing_else() {
        let m = Manifest::parse(&manifest(&[
            format!("PATCH 9 178176 {} {}", "ab".repeat(32), "cd".repeat(64)),
            line(0x0100_F000, b"one"),
            "END 1".into(),
        ]))
        .expect("it reads");
        assert!(m.offers_patch);
        assert_eq!(m.records.len(), 1);
    }

    #[test]
    fn crlf_blank_lines_and_unknown_lines_are_passed_over() {
        let text = format!(
            "{HEADER}\r\n\r\nWORLD Somewhere\r\nDEL 04200000 FFFF0000\r\n{}\r\nEND 1\r\n\r\n",
            line(0x0100_F000, b"one")
        );
        let m = Manifest::parse(text.as_bytes()).expect("it reads");
        assert_eq!(m.records.len(), 1);
    }

    #[test]
    fn a_cut_off_manifest_is_refused() {
        let whole = manifest(&[line(0x0100_F000, b"one"), line(0x0100_F001, b"two")]);
        assert_eq!(Manifest::parse(&whole), Err(ManifestError::NoEnd));
        let short = manifest(&[line(0x0100_F000, b"one"), "END 2".into()]);
        assert_eq!(
            Manifest::parse(&short),
            Err(ManifestError::EndMismatch { said: 2, listed: 1 })
        );
        let after = manifest(&["END 0".into(), line(0x0100_F000, b"one")]);
        assert_eq!(Manifest::parse(&after), Err(ManifestError::AfterEnd));
    }

    #[test]
    fn a_record_line_must_read_whole() {
        let no_hash = manifest(&["0100F000 1 2079 3".into(), "END 1".into()]);
        assert_eq!(
            Manifest::parse(&no_hash),
            Err(ManifestError::NoHash(0x0100_F000))
        );
        let short_hash = manifest(&["0100F000 1 2079 3 abcd".into(), "END 1".into()]);
        assert_eq!(Manifest::parse(&short_hash), Err(ManifestError::BadLine(2)));
        let signed = manifest(&[
            format!("0100F000 1 -2079 3 {}", "ab".repeat(32)),
            "END 1".into(),
        ]);
        assert_eq!(Manifest::parse(&signed), Err(ManifestError::BadLine(2)));
        let extra = manifest(&[
            format!("{} more", line(0x0100_F000, b"one")),
            "END 1".into(),
        ]);
        assert_eq!(Manifest::parse(&extra), Err(ManifestError::BadLine(2)));
    }

    #[test]
    fn limits_refuse_the_manifest() {
        let big = manifest(&[
            format!(
                "0100F000 1 2079 {} {}",
                MOST_RECORD_BYTES + 1,
                "ab".repeat(32)
            ),
            "END 1".into(),
        ]);
        assert_eq!(
            Manifest::parse(&big),
            Err(ManifestError::RecordTooLarge(
                0x0100_F000,
                MOST_RECORD_BYTES + 1
            ))
        );
        let twice = manifest(&[
            line(0x0100_F000, b"one"),
            line(0x0100_F000, b"two"),
            "END 2".into(),
        ]);
        assert_eq!(
            Manifest::parse(&twice),
            Err(ManifestError::Twice(0x0100_F000))
        );
        let long = vec![b' '; MOST_MANIFEST_BYTES + 1];
        assert_eq!(
            Manifest::parse(&long),
            Err(ManifestError::TooLarge(MOST_MANIFEST_BYTES + 1))
        );
        assert_eq!(Manifest::parse(b"<html>"), Err(ManifestError::NotManifest));
    }

    #[test]
    fn a_data_files_own_records_are_counted_and_left_out() {
        let m = Manifest::parse(&manifest(&[
            line(0xFFFF_0001, b"iterations"),
            line(0x0100_F000, b"one"),
            "END 2".into(),
        ]))
        .expect("it reads");
        assert_eq!(m.reserved, [0xFFFF_0001]);
        assert_eq!(m.records.len(), 1);
    }

    #[test]
    fn a_record_is_checked_against_its_line() {
        let m = Manifest::parse(&manifest(&[line(0x0100_F000, b"one"), "END 1".into()]))
            .expect("it reads");
        let e = m.records[0];
        let good = body(1, 2079, b"one");
        let (header, payload) = check_record(&e, &good).expect("it is the record");
        assert_eq!((header.version, header.iteration), (1, 2079));
        assert_eq!(payload, b"one");
        assert_eq!(body_hash(header, payload), e.sha256);

        let mut flipped = good.clone();
        flipped[9] ^= 0xFF;
        assert_eq!(check_record(&e, &flipped), Err(RecordError::Hash));
        assert_eq!(
            check_record(&e, &good[..10]),
            Err(RecordError::Length { got: 10, want: 11 })
        );
    }

    #[test]
    fn a_record_whose_header_sets_flags_is_refused() {
        let mut b = body(1, 2079, b"one");
        b[0] = 1;
        let e = Entry {
            id: 0x0100_F000,
            version: 1,
            iteration: 2079,
            length: 3,
            sha256: Sha256::digest(&b).into(),
        };
        assert_eq!(check_record(&e, &b), Err(RecordError::Flags(1)));
    }
}
