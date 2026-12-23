//! The art pack a world's server serves: its status document names it as
//! `"art_pack":{"path":"/art-pack","bytes":<size>,"sha256":"<hex>"}`, the path on the status's own
//! address (Empyrean's `server.art_pack_path`). The client keeps it in the per-user cache, one
//! folder for each server (`art-packs/<host>-<port>`), the file named by its hash, and fetches it
//! again only when the size or hash the status names changes. One past [`SILENT`](crate::served_pack::SILENT) is
//! fetched only once the player says yes. A pack past [`LARGEST`](crate::served_pack::LARGEST) or
//! [`OPENS`](crate::served_pack::OPENS), or a download that is not the size and hash named, is refused with a line in the log, and the world
//! is drawn with the base pack alone. The host draws it over the base pack for that world only,
//! as a pack other than the built-in one, so it gives creatures nothing.

use std::io::{Read as _, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest, Sha256};

/// The largest art pack fetched without asking the player.
pub const SILENT: u64 = 512 << 20;

/// The largest art pack a world may serve.
pub const LARGEST: u64 = 4 << 30;

/// The largest packed art pack that opens, a limit of its file format: a larger one is not
/// fetched.
pub const OPENS: u64 = 2 << 30;

/// A way to fetch a URL's bytes into a writer, at most the given count (more is an error), given
/// by the host.
pub type FetchBytes = Arc<dyn Fn(&str, u64, &mut dyn Write) -> Result<(), String> + Send + Sync>;

/// The art pack a world's status names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedPack {
    pub url: String,
    pub bytes: u64,
    /// Its SHA-256, lowercase hex.
    pub sha256: String,
}

/// Where a world's art pack stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PackState {
    /// Its status is being read, or its pack fetched.
    #[default]
    Asking,
    /// Its pack is past [`SILENT`], and the player is asked whether to fetch it.
    Offered(ServedPack),
    /// The player said yes, and the pack is being fetched.
    Fetching,
    /// It serves none.
    None,
    /// Checked and kept at `path`.
    Ready { path: PathBuf, sha256: String },
    /// Refused, and why.
    Refused(String),
}

/// The art pack of the world last started, by its server's address ([`crate::world_overlay::address_key`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorldPack {
    pub world: String,
    pub state: PackState,
}

/// The art pack `status`, the status document read from `status_url`, names: `None` when it
/// names none, or names it as anything but a path on the status's own address with a size and a
/// SHA-256.
#[must_use]
pub fn offer(status_url: &str, status: &str) -> Option<ServedPack> {
    let origin = crate::published::origin(status_url)?;
    let v: serde_json::Value = serde_json::from_str(status).ok()?;
    let pack = v.get("art_pack")?;
    let path = pack.get("path")?.as_str().filter(|p| {
        p.starts_with('/')
            && !p.starts_with("//")
            && !p.contains(|c: char| c == '\\' || c.is_whitespace() || c.is_control())
    })?;
    let sha256 = pack.get("sha256")?.as_str().filter(|h| {
        h.len() == 64
            && h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })?;
    Some(ServedPack {
        url: format!("{origin}{path}"),
        bytes: pack.get("bytes")?.as_u64()?,
        sha256: sha256.to_owned(),
    })
}

/// The folder in the per-user cache `cache` that keeps the art pack of the server at `host`:`port`.
#[must_use]
pub fn folder(cache: &Path, host: &str, port: u32) -> PathBuf {
    cache
        .join("art-packs")
        .join(crate::world_overlay::folder_name(host, port))
}

/// The file `offer` is kept as in `folder`.
#[must_use]
pub fn kept_file(folder: &Path, offer: &ServedPack) -> PathBuf {
    folder.join(format!("{}.dat", &offer.sha256[..16]))
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// A file's SHA-256, read a part at a time.
fn file_sha256(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut part = vec![0; 1 << 20];
    loop {
        match file.read(&mut part)? {
            0 => return Ok(hex(hash)),
            n => hash.update(&part[..n]),
        }
    }
}

/// A download written to its file, counted and hashed on the way.
struct Download {
    file: std::fs::File,
    bytes: u64,
    hash: Sha256,
}

impl Write for Download {
    fn write(&mut self, part: &[u8]) -> std::io::Result<usize> {
        let n = self.file.write(part)?;
        self.bytes += n as u64;
        self.hash.update(&part[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// Why `offer` is not fetched at all: it is past [`LARGEST`] or [`OPENS`].
#[must_use]
pub fn too_large(offer: &ServedPack) -> Option<String> {
    let mb = offer.bytes >> 20;
    if offer.bytes > LARGEST {
        Some(format!(
            "it is {mb} MB, and a world's art pack may be at most {} MB",
            LARGEST >> 20
        ))
    } else if offer.bytes > OPENS {
        Some(format!(
            "it is {mb} MB, and an art pack's file holds at most {} MB",
            OPENS >> 20
        ))
    } else {
        None
    }
}

/// The file `offer` is kept as in `folder`, when it is there with the size and hash named.
#[must_use]
pub fn kept(offer: &ServedPack, folder: &Path) -> Option<PathBuf> {
    let file = kept_file(folder, offer);
    let whole = std::fs::metadata(&file).ok()?.len() == offer.bytes
        && file_sha256(&file).ok()? == offer.sha256;
    whole.then_some(file)
}

/// The question put to the player before `offer` is fetched.
#[must_use]
pub fn question(offer: &ServedPack) -> String {
    format!(
        "This world offers an art pack of {} MB. Do you want to download it? You can keep playing \
         while it downloads.",
        offer.bytes.div_ceil(1 << 20)
    )
}

/// `offer` kept in `folder`: the file already there when it is the size and hash named, else
/// fetched with `fetch`, checked, and kept in place of any other this server served.
///
/// # Errors
/// Why the pack is refused, as the log says it.
pub fn obtain(offer: &ServedPack, folder: &Path, fetch: &FetchBytes) -> Result<PathBuf, String> {
    if let Some(why) = too_large(offer) {
        return Err(why);
    }
    if let Some(file) = kept(offer, folder) {
        return Ok(file);
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    drop_stale_downloads(folder);
    let kept = kept_file(folder, offer);
    // Each client's own, so two fetching the same pack at once don't write one file.
    let part = folder.join(format!("download-{}.part", std::process::id()));
    let fetched = fetch_to(offer, &part, fetch).and_then(|()| {
        std::fs::rename(&part, &kept).map_err(|e| format!("{}: {e}", kept.display()))
    });
    if let Err(e) = fetched {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    // The packs this server served before; one still open stays until next time.
    if let Ok(entries) = std::fs::read_dir(folder) {
        for e in entries.filter_map(Result::ok) {
            let p = e.path();
            if p != kept && p.extension().is_some_and(|x| x == "dat") {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    Ok(kept)
}

/// `offer` fetched to the file `part`, and checked.
fn fetch_to(offer: &ServedPack, part: &Path, fetch: &FetchBytes) -> Result<(), String> {
    let mut out = Download {
        file: std::fs::File::create(part).map_err(|e| format!("{}: {e}", part.display()))?,
        bytes: 0,
        hash: Sha256::new(),
    };
    fetch(&offer.url, offer.bytes, &mut out)?;
    if out.bytes != offer.bytes {
        return Err(format!(
            "{} sent {} bytes, and the world's status named {}",
            offer.url, out.bytes, offer.bytes
        ));
    }
    if hex(out.hash) != offer.sha256 {
        return Err(format!(
            "what {} sent is not the pack the world's status named",
            offer.url
        ));
    }
    Ok(())
}

/// Remove the downloads in `folder` a client left unfinished a day ago or more.
fn drop_stale_downloads(folder: &Path) {
    const DAY: std::time::Duration = std::time::Duration::from_secs(86_400);
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let stale = e.path().extension().is_some_and(|x| x == "part")
            && e.metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > DAY));
        if stale {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn sha256_hex(bytes: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(bytes);
        hex(h)
    }

    const STATUS: &str = "http://127.0.0.1:9100/status";

    fn status(pack: &str) -> String {
        format!(r#"{{"world_name":"W","places":"/places","art_pack":{pack}}}"#)
    }

    fn named(bytes: &[u8]) -> String {
        format!(
            r#"{{"path":"/art-pack","bytes":{},"sha256":"{}"}}"#,
            bytes.len(),
            sha256_hex(bytes)
        )
    }

    #[test]
    fn the_status_names_the_pack_on_its_own_address_with_its_size_and_hash() {
        let got = offer(STATUS, &status(&named(b"pack"))).expect("named");
        assert_eq!(got.url, "http://127.0.0.1:9100/art-pack");
        assert_eq!(got.bytes, 4);
        assert_eq!(got.sha256, sha256_hex(b"pack"));
        assert_eq!(offer(STATUS, &status("null")), None);
        assert_eq!(offer(STATUS, r#"{"world_name":"W"}"#), None);
        let elsewhere = named(b"pack").replace("/art-pack", "//elsewhere.example/x");
        assert_eq!(offer(STATUS, &status(&elsewhere)), None);
        let unhashed = named(b"pack").replace(&sha256_hex(b"pack"), "abc");
        assert_eq!(offer(STATUS, &status(&unhashed)), None);
        assert_eq!(offer("file:///status", &status(&named(b"pack"))), None);
    }

    fn scratch(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("pyreal-served-pack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn server(body: &'static [u8]) -> (FetchBytes, Arc<Mutex<u32>>) {
        let asked = Arc::new(Mutex::new(0));
        let a = Arc::clone(&asked);
        let fetch: FetchBytes = Arc::new(move |_url: &str, most: u64, out: &mut dyn Write| {
            *a.lock().unwrap() += 1;
            if body.len() as u64 > most {
                return Err("larger than named".to_owned());
            }
            out.write_all(body).map_err(|e| e.to_string())
        });
        (fetch, asked)
    }

    #[test]
    fn a_pack_is_fetched_once_and_again_only_when_it_changes() {
        let dir = scratch("once");
        let (fetch, asked) = server(b"one");
        let one = offer(STATUS, &status(&named(b"one"))).unwrap();
        let path = obtain(&one, &dir, &fetch).expect("taken");
        assert_eq!(std::fs::read(&path).unwrap(), b"one");
        assert_eq!(obtain(&one, &dir, &fetch).unwrap(), path);
        assert_eq!(*asked.lock().unwrap(), 1, "kept, not fetched again");
        let (fetch, asked) = server(b"two!");
        let two = offer(STATUS, &status(&named(b"two!"))).unwrap();
        let again = obtain(&two, &dir, &fetch).expect("taken");
        assert_eq!(*asked.lock().unwrap(), 1);
        assert_ne!(again, path);
        assert!(!path.exists(), "the old pack is gone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pack_not_as_named_or_too_large_is_refused_and_nothing_kept() {
        let dir = scratch("refused");
        let (fetch, _) = server(b"tampered");
        let mut one = offer(STATUS, &status(&named(b"original"))).unwrap();
        let e = obtain(&one, &dir, &fetch).unwrap_err();
        assert!(e.contains("is not the pack"), "{e}");
        one.bytes = 3;
        assert!(obtain(&one, &dir, &fetch).is_err(), "longer than named");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing kept");
        let _ = std::fs::remove_dir_all(&dir);
        let (fetch, asked) = server(b"any");
        for (bytes, most) in [
            (LARGEST + 1, "at most 4096 MB"),
            (OPENS + 1, "at most 2048 MB"),
        ] {
            one.bytes = bytes;
            let e = obtain(&one, &dir, &fetch).unwrap_err();
            assert!(e.contains(most), "{e}");
        }
        assert_eq!(*asked.lock().unwrap(), 0, "never fetched");
    }

    #[test]
    fn each_server_keeps_its_own_pack() {
        let cache = Path::new("/cache");
        assert_ne!(
            folder(cache, "127.0.0.1", 9000),
            folder(cache, "127.0.0.1", 9010)
        );
        assert_eq!(
            folder(cache, "127.0.0.1", 9000),
            Path::new("/cache/art-packs/127.0.0.1-9000")
        );
    }
}
