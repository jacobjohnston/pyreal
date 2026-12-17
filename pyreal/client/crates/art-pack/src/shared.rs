//! The arrays a pack's models are drawn from, kept once however many clients open the pack.
//!
//! A client opens a pack and decodes its models as before, then [`share`] writes their arrays to a
//! file in the folder [`keep_in`] names, named by their hash, and maps it. Every client that opens
//! the same pack maps the same file, so the system keeps one copy of the arrays in its file cache
//! instead of one in each client. A file that is there already is checked against its name before
//! it is used; one that is missing or does not match is written whole under another name and then
//! put in place, so no client maps a file while another writes it. Every page is read as the file
//! is checked, so the arrays are in memory from the start, not read as they are drawn.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// The start of every shared file's name.
pub const PREFIX: &str = "pack-arrays-";

/// How far apart, in bytes, the arrays in a file start.
const ALIGN: usize = 16;

/// A file not used for this long is removed when another is shared.
const UNUSED_DAYS: u64 = 30;

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Keep the shared arrays' files in `dir`. Set once, before a pack opens; without it each client
/// keeps its own arrays.
pub fn keep_in(dir: impl Into<PathBuf>) {
    let _ = DIR.set(dir.into());
}

/// The folder [`keep_in`] named.
#[must_use]
pub fn dir() -> Option<&'static Path> {
    DIR.get().map(PathBuf::as_path)
}

/// An array of a model: held by the pack, or part of a shared file.
#[derive(Clone)]
pub struct Shared<T: bytemuck::Pod>(Inner<T>);

#[derive(Clone)]
enum Inner<T> {
    Held(Arc<Vec<T>>),
    Mapped {
        map: Arc<memmap2::Mmap>,
        at: usize,
        len: usize,
    },
}

impl<T: bytemuck::Pod> Shared<T> {
    /// Whether it is read from a shared file.
    #[must_use]
    pub fn is_shared(&self) -> bool {
        matches!(self.0, Inner::Mapped { .. })
    }
}

impl<T: bytemuck::Pod> std::ops::Deref for Shared<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        match &self.0 {
            Inner::Held(v) => v,
            Inner::Mapped { map, at, len } => {
                bytemuck::cast_slice(&map[*at..*at + len * std::mem::size_of::<T>()])
            }
        }
    }
}

impl<T: bytemuck::Pod> From<Vec<T>> for Shared<T> {
    fn from(v: Vec<T>) -> Self {
        Self(Inner::Held(Arc::new(v)))
    }
}

impl<T: bytemuck::Pod> Default for Shared<T> {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl<T: bytemuck::Pod + PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: bytemuck::Pod> std::fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {} of {}",
            self.len(),
            if self.is_shared() { "shared" } else { "held" },
            std::any::type_name::<T>()
        )
    }
}

/// An array [`share`] can put in a shared file.
pub trait Array {
    /// Its bytes.
    fn bytes(&self) -> &[u8];
    /// Read it from `map` at byte `at` from now on.
    fn read_from(&mut self, map: &Arc<memmap2::Mmap>, at: usize);
}

impl<T: bytemuck::Pod> Array for Shared<T> {
    fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(self)
    }

    fn read_from(&mut self, map: &Arc<memmap2::Mmap>, at: usize) {
        let len = self.len();
        self.0 = Inner::Mapped {
            map: Arc::clone(map),
            at,
            len,
        };
    }
}

/// What [`share`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sharing {
    /// The file the arrays are read from.
    pub file: PathBuf,
    /// Its length.
    pub bytes: u64,
    /// Whether this client wrote it, rather than finding it there.
    pub written: bool,
}

/// Has `arrays` read from the shared file of their bytes in `dir`, writing it first where it is
/// missing or does not match its name. Nothing changes on an error. `None` when they hold nothing.
///
/// # Errors
/// The file could not be written or read.
pub fn share(arrays: &mut [&mut dyn Array], dir: &Path) -> Result<Option<Sharing>, String> {
    let mut at = 0;
    let places: Vec<usize> = arrays
        .iter()
        .map(|a| {
            let place = at;
            at = (at + a.bytes().len()).next_multiple_of(ALIGN);
            place
        })
        .collect();
    let total = at;
    if total == 0 {
        return Ok(None);
    }
    let lengths: Vec<usize> = arrays.iter().map(|a| a.bytes().len()).collect();
    let want = hash(arrays.iter().map(|a| a.bytes()));
    let name = format!("{PREFIX}{}.bin", &want.to_hex()[..32]);
    let file = dir.join(&name);
    let (map, written) = match checked(&file, &places, &lengths, total, &want) {
        Some(map) => (map, false),
        None => {
            // A file of this name that does not match is damaged: it is written again.
            if file.exists() {
                let _ = std::fs::remove_file(&file);
            }
            let ours = write(dir, &name, total, arrays.iter().map(|a| a.bytes()))?;
            let map = checked(&file, &places, &lengths, total, &want).ok_or_else(|| {
                format!("{}: the file written does not read back", file.display())
            })?;
            (map, ours)
        }
    };
    let map = Arc::new(map);
    for (a, place) in arrays.iter_mut().zip(&places) {
        a.read_from(&map, *place);
    }
    touch(&file);
    prune(dir, &name);
    Ok(Some(Sharing {
        file,
        bytes: total as u64,
        written,
    }))
}

/// The hash a file of `parts` is named by: each part's length, then its bytes.
fn hash<'a>(parts: impl Iterator<Item = &'a [u8]>) -> blake3::Hash {
    let mut h = blake3::Hasher::new();
    h.update(b"pyreal pack arrays 1");
    for p in parts {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize()
}

/// The file at `file`, mapped, when it is `total` bytes long and holds arrays of `lengths` at
/// `places` whose hash is `want`. Every page is read on the way.
fn checked(
    file: &Path,
    places: &[usize],
    lengths: &[usize],
    total: usize,
    want: &blake3::Hash,
) -> Option<memmap2::Mmap> {
    let f = std::fs::File::open(file).ok()?;
    if f.metadata().ok()?.len() != total as u64 {
        return None;
    }
    let map = map(&f).ok()?;
    let parts: Option<Vec<&[u8]>> = places
        .iter()
        .zip(lengths)
        .map(|(&at, &len)| map.get(at..at + len))
        .collect();
    (hash(parts?.into_iter()) == *want).then_some(map)
}

/// Writes `parts`, each started on [`ALIGN`], to `name` in `dir`: whole under a name of this
/// client's first, then linked in place unless another client put the same file there first, so
/// clients started together all map one file. Whether this client's was put in place.
fn write<'a>(
    dir: &Path,
    name: &str,
    total: usize,
    parts: impl Iterator<Item = &'a [u8]>,
) -> Result<bool, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", dir.join(name).display());
    std::fs::create_dir_all(dir).map_err(fail)?;
    static WRITES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let partial = dir.join(format!("{name}.{}-{n}.tmp", std::process::id()));
    let made = (|| -> std::io::Result<bool> {
        let mut out = std::io::BufWriter::new(std::fs::File::create(&partial)?);
        let mut at = 0;
        let pad = [0u8; ALIGN];
        for p in parts {
            out.write_all(p)?;
            at += p.len();
            let next = at.next_multiple_of(ALIGN);
            out.write_all(&pad[..next - at])?;
            at = next;
        }
        debug_assert_eq!(at, total);
        out.into_inner()
            .map_err(std::io::IntoInnerError::into_error)?
            .sync_all()?;
        match std::fs::hard_link(&partial, dir.join(name)) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            // A folder that holds no links: put in place by a rename.
            Err(_) => std::fs::rename(&partial, dir.join(name)).map(|()| true),
        }
    })();
    let _ = std::fs::remove_file(&partial);
    made.map_err(fail)
}

/// The file mapped for reading.
#[allow(unsafe_code)]
fn map(file: &std::fs::File) -> std::io::Result<memmap2::Mmap> {
    // SAFETY: a shared file is only put in place whole, by a rename, and never written after, so
    // its bytes do not change under the map; they are checked against its name before use.
    unsafe { memmap2::Mmap::map(file) }
}

/// Marks `file` used now, so [`prune`] keeps it.
fn touch(file: &Path) {
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(file) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

/// Removes the shared files in `dir` other than `keep` that went unused for [`UNUSED_DAYS`], and
/// any left half written a day ago or more.
fn prune(dir: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(PREFIX) || name == keep {
            continue;
        }
        let age = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .map_or(0, |d| d.as_secs() / 86_400);
        let stale = if name.ends_with(".tmp") {
            age >= 1
        } else {
            age >= UNUSED_DAYS
        };
        if stale {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{share, Array, Shared, PREFIX};
    use pyreal_dat::testing::ScratchDir;

    /// A client's arrays: a vertex and an index array of `seed`.
    fn arrays(seed: u32) -> (Shared<f32>, Shared<u32>) {
        let v: Vec<f32> = (0..1000).map(|i| (i + seed) as f32 * 0.5).collect();
        let i: Vec<u32> = (0..999).map(|i| i ^ seed).collect();
        (v.into(), i.into())
    }

    fn shared(a: &mut (Shared<f32>, Shared<u32>), dir: &std::path::Path) -> super::Sharing {
        let mut list: Vec<&mut dyn Array> = vec![&mut a.0, &mut a.1];
        share(&mut list, dir).expect("shared").expect("a file")
    }

    fn files(dir: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("the folder")
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .collect();
        names.sort();
        names
    }

    /// Two clients with the same arrays read them from one file, the first writing it and the
    /// second finding it, each seeing its own arrays unchanged.
    #[test]
    fn two_clients_with_the_same_arrays_read_one_file() {
        let dir = ScratchDir::new("shared-arrays").expect("a scratch folder");
        let (mut a, mut b) = (arrays(7), arrays(7));
        let want = (a.0.to_vec(), a.1.to_vec());
        let first = shared(&mut a, dir.path());
        let second = shared(&mut b, dir.path());
        assert!(first.written && !second.written);
        assert_eq!(first.file, second.file);
        for (v, i) in [&a, &b] {
            assert!(v.is_shared() && i.is_shared());
            assert_eq!((v.to_vec(), i.to_vec()), want);
        }
        assert_eq!(
            files(dir.path()).len(),
            1,
            "one file, no half-written one left"
        );
    }

    /// Other arrays, a pack another client opens, are a file of their own.
    #[test]
    fn other_arrays_are_a_file_of_their_own() {
        let dir = ScratchDir::new("shared-arrays-other").expect("a scratch folder");
        let one = shared(&mut arrays(1), dir.path());
        let two = shared(&mut arrays(2), dir.path());
        assert_ne!(one.file, two.file);
        assert!(files(dir.path()).iter().all(|n| n.starts_with(PREFIX)));
    }

    /// A file whose bytes are not its name's is written again, never read from.
    #[test]
    fn a_damaged_file_is_written_again() {
        let dir = ScratchDir::new("shared-arrays-damaged").expect("a scratch folder");
        let first = shared(&mut arrays(3), dir.path());
        let mut bytes = std::fs::read(&first.file).expect("the file");
        bytes[10] ^= 0xFF;
        std::fs::write(&first.file, &bytes).expect("damaged");
        let mut again = arrays(3);
        let want = again.0.to_vec();
        let second = shared(&mut again, dir.path());
        assert!(second.written, "the damaged file is not used");
        assert_eq!(again.0.to_vec(), want);
    }

    /// Clients that start together and all find no file end up reading the one put in place first.
    #[test]
    fn clients_started_together_read_one_file() {
        let dir = ScratchDir::new("shared-arrays-together").expect("a scratch folder");
        let path = dir.path().to_path_buf();
        let made: Vec<super::Sharing> = std::thread::scope(|s| {
            let runs: Vec<_> = (0..4)
                .map(|_| s.spawn(|| shared(&mut arrays(9), &path)))
                .collect();
            runs.into_iter()
                .map(|r| r.join().expect("a client"))
                .collect()
        });
        assert!(made.iter().all(|m| m.file == made[0].file));
        assert!(
            made.iter().filter(|m| m.written).count() <= 1,
            "one client's file is put in place"
        );
        assert_eq!(files(dir.path()).len(), 1);
    }
}
