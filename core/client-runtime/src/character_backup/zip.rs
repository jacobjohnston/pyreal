//! A zip archive of one file, deflated, as every system's own archive tool opens it.

use std::io::{self, Write as _};

/// How much is packed between two rests.
const CHUNK: usize = 64 << 10;

/// A zip archive holding `bytes` as `name`, dated `wall` (Unix seconds) in local time. `rest` is
/// called after each [`CHUNK`], for a thread that takes its time.
///
/// # Errors
/// A file too large for a plain zip (4 GiB), or the compressor's own.
pub fn one_file(
    name: &str,
    bytes: &[u8],
    wall: u64,
    rest: &mut dyn FnMut(),
) -> io::Result<Vec<u8>> {
    let mut deflate =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    for chunk in bytes.chunks(CHUNK) {
        deflate.write_all(chunk)?;
        rest();
    }
    let packed = deflate.finish()?;
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    let too_big = || io::Error::new(io::ErrorKind::InvalidInput, "too large for a zip");
    let size = u32::try_from(bytes.len()).map_err(|_| too_big())?;
    let packed_size = u32::try_from(packed.len()).map_err(|_| too_big())?;
    let name_len = u16::try_from(name.len()).map_err(|_| too_big())?;
    let (time, date) = dos_time(wall);

    // Version 2.0, UTF-8 name, deflated.
    let common = |out: &mut Vec<u8>| {
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&time.to_le_bytes());
        out.extend_from_slice(&date.to_le_bytes());
        out.extend_from_slice(&crc.sum().to_le_bytes());
        out.extend_from_slice(&packed_size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    };
    let mut out = Vec::with_capacity(packed.len() + 2 * name.len() + 100);
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    common(&mut out);
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&packed);

    let directory_at = u32::try_from(out.len()).map_err(|_| too_big())?;
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    common(&mut out);
    // No comment, disk 0, no attributes, the file's header at 0.
    out.extend_from_slice(&[0; 10]);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    let directory_len = u32::try_from(out.len()).map_err(|_| too_big())? - directory_at;

    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&directory_len.to_le_bytes());
    out.extend_from_slice(&directory_at.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// MS-DOS time and date of `wall`, local, which a zip dates its files by (1980 at the earliest).
fn dos_time(wall: u64) -> (u16, u16) {
    let secs = i64::try_from(wall).unwrap_or(0);
    let t = pyreal_client_contract::ctime::broken_down(
        secs,
        crate::platform::clock::local_utc_offset_secs(secs),
    );
    if t.year < 1980 {
        return (0, (1 << 5) | 1);
    }
    let part = |v: i64| u16::try_from(v).unwrap_or(0);
    let time = (part(t.hour) << 11) | (part(t.minute) << 5) | (part(t.second) / 2);
    let date = (part(t.year - 1980) << 9) | (part(t.month) << 5) | part(t.day);
    (time, date)
}

/// The one file of an archive [`one_file`] made: its name and bytes.
#[cfg(test)]
pub(crate) fn read_one(zip: &[u8]) -> (String, Vec<u8>) {
    use std::io::Read as _;
    let at = |i: usize| u32::from_le_bytes(zip[i..i + 4].try_into().unwrap());
    let short = |i: usize| usize::from(u16::from_le_bytes(zip[i..i + 2].try_into().unwrap()));
    assert_eq!(at(0), 0x0403_4b50);
    let packed = at(18) as usize;
    let name_len = short(26);
    let name = String::from_utf8(zip[30..30 + name_len].to_vec()).unwrap();
    let data = &zip[30 + name_len..30 + name_len + packed];
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(data)
        .read_to_end(&mut out)
        .unwrap();
    assert_eq!(out.len(), at(22) as usize);
    let mut crc = flate2::Crc::new();
    crc.update(&out);
    assert_eq!(crc.sum(), at(14));
    // The end record, and the directory entry it points to, name the same file.
    let end = zip.len() - 22;
    assert_eq!(at(end), 0x0605_4b50);
    let directory = at(end + 16) as usize;
    assert_eq!(at(directory), 0x0201_4b50);
    assert_eq!(directory + at(end + 12) as usize, end);
    assert_eq!(short(directory + 28), name_len);
    assert_eq!(
        &zip[directory + 46..directory + 46 + name_len],
        name.as_bytes()
    );
    (name, out)
}
