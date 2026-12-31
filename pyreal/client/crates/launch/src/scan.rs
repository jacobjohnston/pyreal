//! Finding the data files Pyreal plays in one folder and the folders inside it.
//!
//! The folders are read by several threads, nearest first, [`DEPTH`] deep at most. A file with a
//! data file's name is read for its iterations; one whose size is a known file's is then told from
//! the others by its [`fingerprint`]. The scan ends at its time limit whatever a disk is doing, and
//! keeps what it found by then.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pyreal_primitives::DataId;

use crate::dat::{ContainerEra, DatError};
use crate::datset::{
    classicdereth_of, read_file, set_of, unlisted_of, DatFileState, DatRole, DatSet, SetKind,
    CLASSIC_FILES,
};

/// How many folders deep a scan goes under the folder it is given.
pub const DEPTH: usize = 10;

/// The longest a scan takes.
pub const LIMIT: Duration = Duration::from_secs(5);

/// The sets of data files Pyreal plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Release {
    EndOfRetail,
    February2005,
    ClassicDereth,
    RetailCd,
}

impl Release {
    pub const ALL: [Release; 4] = [
        Release::EndOfRetail,
        Release::February2005,
        Release::ClassicDereth,
        Release::RetailCd,
    ];

    /// The id its set is kept under.
    #[must_use]
    pub fn set_id(self) -> &'static str {
        match self {
            Release::EndOfRetail => "eor",
            Release::February2005 => "classic",
            Release::ClassicDereth => crate::datset::CLASSICDERETH_SET,
            Release::RetailCd => "original",
        }
    }
}

/// How a set's files compare with the ones Pyreal knows, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Match {
    /// The files as they were released.
    Exact,
    /// The time ran out before the files' contents were compared.
    Unchecked,
    /// Another version of the release, by its number.
    Version(&'static str),
    /// Files changed since their release.
    Changed,
}

/// A set found, and how many folders hold one like it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub set: DatSet,
    pub matched: Match,
    pub copies: usize,
}

/// What a scan has found so far of one release.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Row {
    pub found: Option<Found>,
    /// Its files are being compared now.
    pub checking: bool,
    /// Why the files nearest to being it are not, in words.
    pub trouble: Option<String>,
}

/// A scan as it stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scan {
    pub root: PathBuf,
    pub folders: usize,
    pub files: usize,
    /// In the order of [`Release::ALL`].
    pub rows: [Row; 4],
    /// The best set of each of the listed worlds' own files, which no row tells of.
    pub unlisted: Vec<DatSet>,
    pub done: bool,
    /// It ended at its time limit, with folders or files left.
    pub late: bool,
}

impl Scan {
    #[must_use]
    pub fn row(&self, release: Release) -> &Row {
        &self.rows[release as usize]
    }
}

/// A file as released: whose, which, its size, its [`fingerprint`], and the version it is of when
/// that is not the one servers use.
struct Known {
    release: Release,
    role: DatRole,
    size: u64,
    print: &'static str,
    version: Option<&'static str>,
}

const fn known(release: Release, role: DatRole, size: u64, print: &'static str) -> Known {
    Known {
        release,
        role,
        size,
        print,
        version: None,
    }
}

const KNOWN: [Known; 11] = [
    known(
        Release::EndOfRetail,
        DatRole::Portal,
        926_941_184,
        "e0770a7982c08ecd5aa2694502a68063",
    ),
    known(
        Release::EndOfRetail,
        DatRole::Cell,
        348_127_232,
        "6a44e0819d31c0b261f3144fff5d6b04",
    ),
    known(
        Release::EndOfRetail,
        DatRole::Local,
        1_048_576,
        "9554d69aebad99cb785e89967463e363",
    ),
    known(
        Release::EndOfRetail,
        DatRole::Highres,
        133_169_152,
        "89319805be78431a1caefe2247100320",
    ),
    known(
        Release::February2005,
        DatRole::Portal,
        285_212_672,
        "530b2e91f2c0181a6006c5702e2e7950",
    ),
    known(
        Release::February2005,
        DatRole::Cell,
        207_618_048,
        "bb5b2c9fdad883d80d7a4b33bd720a92",
    ),
    known(
        Release::ClassicDereth,
        DatRole::Portal,
        926_941_184,
        "b1985c3800999f8e434acbbc5a72b2a6",
    ),
    known(
        Release::ClassicDereth,
        DatRole::Cell,
        255_745_536,
        "bb8672e884118263df3162619f7879ae",
    ),
    Known {
        version: Some("1.1"),
        ..known(
            Release::ClassicDereth,
            DatRole::Portal,
            926_941_184,
            "b629691c03480d7bd1fb77923b63502e",
        )
    },
    known(
        Release::RetailCd,
        DatRole::Portal,
        99_614_720,
        "d315d6b3d583057a7ffe61d7de2d27ea",
    ),
    known(
        Release::RetailCd,
        DatRole::Cell,
        45_088_768,
        "ba97f536d5679d5dfb404d40887de07d",
    ),
];

/// The tables read whole into a portal file's [`fingerprint`]: character creation, secondary
/// attributes, skills, spells, spell components and experience.
const TABLES: [u32; 6] = [
    0x0E00_0002,
    0x0E00_0003,
    0x0E00_0004,
    0x0E00_000E,
    0x0E00_000F,
    0x0E00_0018,
];

/// What a data file holds, in 32 hex digits: a hash of every record's id and size and of the
/// [`TABLES`]. It takes the file's directory alone, so it is quick however large the file, and two
/// copies with the same records in another order are the same.
///
/// # Errors
/// [`DatError`] for a file that does not read.
pub fn fingerprint(path: &Path) -> Result<String, DatError> {
    let dat = pyreal_dat::DatFile::open(path)?;
    let mut hash = blake3::Hasher::new();
    let mut records = Vec::new();
    for (id, entry) in dat.iter_entries() {
        if id != pyreal_dat::ITERATION_LIST {
            records.extend_from_slice(&id.raw().to_le_bytes());
            records.extend_from_slice(&entry.size.to_le_bytes());
        }
    }
    hash.update(&records);
    for table in TABLES {
        match dat.read(DataId(table)) {
            Ok(bytes) => {
                hash.update(&bytes);
            }
            Err(DatError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    let mut hex = hash.finalize().to_hex().to_string();
    hex.truncate(32);
    Ok(hex)
}

/// The closest folder that holds all of `sets`. Where that is a whole drive, the player's home
/// folder or one above it, or there is none, the first of `sets`.
#[must_use]
pub fn common_folder(sets: &[PathBuf]) -> Option<PathBuf> {
    common_folder_under(sets, std::env::home_dir().as_deref())
}

fn common_folder_under(sets: &[PathBuf], home: Option<&Path>) -> Option<PathBuf> {
    let (first, rest) = sets.split_first()?;
    let mut common = first.clone();
    for set in rest {
        while !set.starts_with(&common) {
            if !common.pop() {
                return Some(first.clone());
            }
        }
    }
    let drive = common.parent().is_none()
        || common == Path::new("/Volumes")
        || common.parent() == Some(Path::new("/Volumes"));
    let wide = drive || home.is_some_and(|h| h.starts_with(&common));
    if wide && !sets.contains(&common) {
        return Some(first.clone());
    }
    Some(common)
}

/// Which layout and file a name is a data file's of, and the name the client opens it by.
fn named(name: &str) -> Option<(ContainerEra, DatRole, String)> {
    for (role, file) in CLASSIC_FILES {
        if name.eq_ignore_ascii_case(file) {
            return Some((ContainerEra::Classic, role, file.to_owned()));
        }
    }
    for role in DatRole::ALL {
        if name.eq_ignore_ascii_case(role.file_name()) {
            return Some((ContainerEra::Modern, role, role.file_name().to_owned()));
        }
    }
    let local = name.starts_with("client_local_") && name.ends_with(".dat");
    local.then(|| (ContainerEra::Modern, DatRole::Local, name.to_owned()))
}

enum Job {
    Folder(PathBuf, usize),
    File(PathBuf, ContainerEra, DatRole),
}

enum Heard {
    Folder,
    /// A file's reading, and whether its contents are being compared next.
    Read(PathBuf, ContainerEra, DatFileState, bool),
    /// A file's fingerprint; none when it did not read.
    Print(PathBuf, Option<String>),
    /// Nothing is left to do.
    End,
}

/// The work left, and how much of it is being done.
#[derive(Default)]
struct Work {
    jobs: VecDeque<Job>,
    doing: usize,
    /// The folders reached through a link, each read once however many links lead there.
    linked: HashSet<PathBuf>,
    stop: bool,
}

#[derive(Default)]
struct Crew {
    work: Mutex<Work>,
    more: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Crew {
    fn run(&self, tell: &mpsc::Sender<Heard>) {
        loop {
            let job = {
                let mut work = lock(&self.work);
                loop {
                    if work.stop {
                        return;
                    }
                    if let Some(job) = work.jobs.pop_front() {
                        work.doing += 1;
                        break job;
                    }
                    work = self.more.wait(work).unwrap_or_else(PoisonError::into_inner);
                }
            };
            match job {
                Job::Folder(path, depth) => {
                    self.read_folder(&path, depth);
                    let _ = tell.send(Heard::Folder);
                }
                Job::File(path, era, role) => read_named(path, era, role, tell),
            }
            let mut work = lock(&self.work);
            work.doing -= 1;
            if work.doing == 0 && work.jobs.is_empty() {
                work.stop = true;
                drop(work);
                self.more.notify_all();
                let _ = tell.send(Heard::End);
            }
        }
    }

    /// Put the data files in `path` first in line, and the folders in it last.
    fn read_folder(&self, path: &Path, depth: usize) {
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let at = entry.path();
            let folder = kind.is_dir() || (kind.is_symlink() && at.is_dir());
            if folder {
                if depth < DEPTH {
                    folders.push((at, kind.is_symlink()));
                }
                continue;
            }
            let Some((era, role, file)) = entry.file_name().to_str().and_then(named) else {
                continue;
            };
            files.push(Job::File(path.join(file), era, role));
        }
        // Outside the lock: a link is followed on the disk.
        let folders: Vec<(PathBuf, Option<PathBuf>)> = folders
            .into_iter()
            .map(|(at, link)| {
                let real = link.then(|| at.canonicalize().ok()).flatten();
                (at, real)
            })
            .collect();
        let mut work = lock(&self.work);
        for file in files {
            work.jobs.push_front(file);
        }
        for (at, real) in folders {
            if real.is_none_or(|real| work.linked.insert(real)) {
                work.jobs.push_back(Job::Folder(at, depth + 1));
            }
        }
        drop(work);
        self.more.notify_all();
    }
}

/// Read a file's iterations, then its fingerprint when its size is a known file's. The local file
/// is small and was saved in more than one size, so its size is not asked.
fn read_named(path: PathBuf, era: ContainerEra, role: DatRole, tell: &mpsc::Sender<Heard>) {
    let Some(state) = read_file(&path, role, era) else {
        return;
    };
    let compare = state.error.is_none()
        && (role == DatRole::Local
            || KNOWN
                .iter()
                .any(|k| k.role == role && k.size == state.size && layout(k.release) == era));
    let _ = tell.send(Heard::Read(path.clone(), era, state, compare));
    if compare {
        let print = fingerprint(&path).ok();
        let _ = tell.send(Heard::Print(path, print));
    }
}

fn layout(release: Release) -> ContainerEra {
    match release {
        Release::EndOfRetail | Release::ClassicDereth => ContainerEra::Modern,
        Release::February2005 | Release::RetailCd => ContainerEra::Classic,
    }
}

/// How far a file's comparison has come.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Print {
    Waiting,
    Of(String),
    /// Not a size or a file Pyreal knows.
    Unknown,
}

/// The files read, by the folder and layout each is of.
type Folders = BTreeMap<(PathBuf, ContainerEraKey), Vec<(DatFileState, Print)>>;

/// [`ContainerEra`] as a map's key: whether the files are the later ones.
type ContainerEraKey = bool;

/// Start a scan of `root` on threads of its own, what it finds shown in the scan returned as it
/// goes. The folders in `first` (the ones in use) are read before any other.
#[must_use]
pub fn start(root: &Path, first: &[PathBuf], limit: Duration) -> Arc<Mutex<Scan>> {
    let scan = Arc::new(Mutex::new(Scan {
        root: root.to_path_buf(),
        ..Scan::default()
    }));
    let (shown, root, first) = (Arc::clone(&scan), root.to_path_buf(), first.to_vec());
    std::thread::spawn(move || run(&shown, &root, &first, limit));
    scan
}

fn run(shown: &Mutex<Scan>, root: &Path, first: &[PathBuf], limit: Duration) {
    let until = Instant::now() + limit;
    let crew = Arc::new(Crew::default());
    {
        let mut work = lock(&crew.work);
        // No deeper than itself: the folders inside one are read in their turn.
        for at in first.iter().filter(|at| at.as_path() != root) {
            work.jobs.push_back(Job::Folder(at.clone(), DEPTH));
        }
        work.jobs.push_back(Job::Folder(root.to_path_buf(), 0));
    }
    let (tell, heard) = mpsc::channel();
    let hands = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
    for _ in 0..hands {
        // Left to end on their own: one waiting on a slow disk must not hold the scan.
        let (crew, tell) = (Arc::clone(&crew), tell.clone());
        std::thread::spawn(move || crew.run(&tell));
    }
    drop(tell);
    let mut folders = Folders::new();
    let mut late = true;
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        match heard.recv_timeout(left) {
            Ok(Heard::Folder) => {
                lock(shown).folders += 1;
                continue;
            }
            Ok(Heard::Read(path, era, state, compare)) => {
                let print = if compare {
                    Print::Waiting
                } else {
                    Print::Unknown
                };
                note_file(&mut folders, &path, era, state, print);
            }
            Ok(Heard::Print(path, print)) => note_print(&mut folders, &path, print),
            Ok(Heard::End) => {
                late = false;
                break;
            }
            Err(_) => break,
        }
        let rows = judge(&folders, first);
        let unlisted = unlisted(&folders, first);
        let mut scan = lock(shown);
        scan.files = folders.values().map(Vec::len).sum();
        scan.rows = rows;
        scan.unlisted = unlisted;
    }
    let mut work = lock(&crew.work);
    work.stop = true;
    work.jobs.clear();
    drop(work);
    crew.more.notify_all();
    let mut scan = lock(shown);
    for row in &mut scan.rows {
        row.checking = false;
    }
    scan.late = late;
    scan.done = true;
}

fn note_file(
    folders: &mut Folders,
    path: &Path,
    era: ContainerEra,
    state: DatFileState,
    print: Print,
) {
    let Some(at) = path.parent() else {
        return;
    };
    let files = folders
        .entry((at.to_path_buf(), era == ContainerEra::Modern))
        .or_default();
    // A folder in use is read twice: once first, once in its turn.
    match files
        .iter_mut()
        .find(|(f, _)| f.file_name == state.file_name)
    {
        Some(had) if had.1 == Print::Waiting || had.0 != state => *had = (state, print),
        Some(_) => {}
        None => files.push((state, print)),
    }
}

fn note_print(folders: &mut Folders, path: &Path, print: Option<String>) {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let Some(at) = path.parent() else {
        return;
    };
    for modern in [true, false] {
        let had = folders
            .get_mut(&(at.to_path_buf(), modern))
            .and_then(|files| files.iter_mut().find(|(f, _)| f.file_name == name));
        if let Some(had) = had {
            had.1 = print.map_or(Print::Unknown, Print::Of);
            return;
        }
    }
}

/// The best set of each release among the folders read so far.
fn judge(folders: &Folders, first: &[PathBuf]) -> [Row; 4] {
    let mut rows: [Row; 4] = Default::default();
    let mut ranks: [Option<(Match, usize, usize)>; 4] = [None; 4];
    let mut seen = HashSet::new();
    for ((at, modern), read) in folders {
        if unlisted_id(*modern, read).is_some() {
            continue;
        }
        let (release, set) = set_in(at, *modern, read);
        let row = &mut rows[release as usize];
        let set = match set {
            Ok(set) => set,
            Err(why) => {
                row.trouble.get_or_insert(why);
                continue;
            }
        };
        // One folder reached by a link and without it is one copy.
        let real = at.canonicalize().unwrap_or_else(|_| at.clone());
        if !seen.insert((real, *modern)) {
            continue;
        }
        let matched = compare(release, read);
        row.checking |= matched == Match::Unchecked;
        let rank = (
            matched,
            first.iter().position(|f| f == at).unwrap_or(first.len()),
            at.components().count(),
        );
        let copies = row.found.as_ref().map_or(0, |f| f.copies) + 1;
        let best = &mut ranks[release as usize];
        if best.is_none_or(|b| rank < b) {
            *best = Some(rank);
            row.found = Some(Found {
                set,
                matched,
                copies,
            });
        } else if let Some(found) = &mut row.found {
            found.copies = copies;
        }
    }
    for row in &mut rows {
        if row.found.is_some() {
            row.trouble = None;
        }
    }
    rows
}

/// The id of the listed worlds' own files, which no row tells of, that those `read` in a folder are,
/// as far as they are read.
fn unlisted_id(modern: bool, read: &[(DatFileState, Print)]) -> Option<&'static str> {
    let count = |role| {
        let file = read.iter().find(|(f, _)| f.role == role);
        file.and_then(|(f, _)| f.iterations)
    };
    let (portal, cell) = (count(DatRole::Portal), count(DatRole::Cell));
    if !modern || (portal, cell) == (None, None) {
        return None;
    }
    let of = |want: Option<(u32, u32)>, have: Option<u32>| {
        have.is_none_or(|n| want.is_some_and(|(lo, hi)| (lo..=hi).contains(&n)))
    };
    pyreal_primitives::era::UNLISTED_DATS
        .iter()
        .find(|(_, d)| of(d.portal, portal) && of(d.cell, cell))
        .map(|(id, _)| *id)
}

/// The best whole set of each of the listed worlds' own files: the latest, then the one in use, then the
/// nearest.
fn unlisted(folders: &Folders, first: &[PathBuf]) -> Vec<DatSet> {
    let mut best: BTreeMap<&str, (_, DatSet)> = BTreeMap::new();
    for ((at, modern), read) in folders {
        let Some(id) = unlisted_id(*modern, read) else {
            continue;
        };
        let Some(set) = unlisted_of(at, id, one_of_each(read)) else {
            continue;
        };
        let rank = (
            std::cmp::Reverse(set.iterations().portal),
            first.iter().position(|f| f == at).unwrap_or(first.len()),
            at.components().count(),
        );
        if best.get(id).is_none_or(|(b, _)| rank < *b) {
            best.insert(id, (rank, set));
        }
    }
    best.into_values().map(|(_, set)| set).collect()
}

/// The files `read` in a folder, one of each role, in the order of [`DatRole::ALL`].
fn one_of_each(read: &[(DatFileState, Print)]) -> Vec<DatFileState> {
    let mut files: Vec<DatFileState> = Vec::new();
    for (file, _) in read {
        // English over any other language's local file, as the client opens it.
        let had = files.iter().position(|f| f.role == file.role);
        match had {
            Some(i) if file.file_name == file.role.file_name() => files[i] = file.clone(),
            Some(_) => {}
            None => files.push(file.clone()),
        }
    }
    files.sort_by_key(|f| DatRole::ALL.iter().position(|r| *r == f.role));
    files
}

/// The release the files read in `at` are of, or are nearest to, and their set or why they make
/// none.
fn set_in(
    at: &Path,
    modern: bool,
    read: &[(DatFileState, Print)],
) -> (Release, Result<DatSet, String>) {
    let files = one_of_each(read);
    if modern {
        let count = |role| {
            files
                .iter()
                .find(|f| f.role == role)
                .and_then(|f| f.iterations)
        };
        let own = pyreal_primitives::era::CLASSICDERETH_DATS.admits(
            ContainerEra::Modern,
            count(DatRole::Portal),
            count(DatRole::Cell),
        );
        if own {
            return (Release::ClassicDereth, classicdereth_of(at, files));
        }
        let id = Release::EndOfRetail.set_id();
        return (Release::EndOfRetail, set_of(SetKind::Modern, at, id, files));
    }
    let release = match SetKind::of_pair(&files) {
        SetKind::Original => Release::RetailCd,
        _ => Release::February2005,
    };
    (
        release,
        set_of(SetKind::Classic, at, release.set_id(), files),
    )
}

/// How the files `read` compare with the ones of `release`.
fn compare(release: Release, read: &[(DatFileState, Print)]) -> Match {
    let mut worst = Match::Exact;
    for (file, print) in read {
        // Another language's strings are as good as English.
        if file.role == DatRole::Local && file.file_name != DatRole::Local.file_name() {
            continue;
        }
        let mut of = KNOWN
            .iter()
            // ClassicDereth's local and high-resolution files are the End of Retail ones.
            .filter(|k| k.role == file.role && layout(k.release) == layout(release))
            .filter(|k| {
                k.release == release || matches!(k.role, DatRole::Local | DatRole::Highres)
            });
        let matched = match print {
            Print::Waiting => Match::Unchecked,
            Print::Unknown => Match::Changed,
            Print::Of(print) => match of.find(|k| k.print == print) {
                Some(k) => k.version.map_or(Match::Exact, Match::Version),
                None => Match::Changed,
            },
        };
        worst = worst.max(matched);
    }
    worst
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datset::tests::{fake_set, tmp};
    use crate::datset::Iterations;
    use crate::testing::write_classic_set;

    fn scan(root: &Path, first: &[PathBuf], limit: Duration) -> Scan {
        let shown = Mutex::new(Scan::default());
        run(&shown, root, first, limit);
        shown.into_inner().unwrap()
    }

    fn at(scan: &Scan, release: Release) -> Option<PathBuf> {
        scan.row(release).found.as_ref().map(|f| f.set.path.clone())
    }

    const CLASSICDERETH: Iterations = Iterations {
        portal: Some(2072),
        cell: Some(4),
        local: None,
        highres: None,
    };

    #[test]
    fn a_scan_finds_each_set_in_the_folders_inside() {
        let root = tmp("scan-each");
        fake_set(&root.join("eor"), Iterations::END_OF_RETAIL);
        fake_set(&root.join("a/b/own"), CLASSICDERETH);
        write_classic_set(&root.join("2005"), 2112, 1593);
        write_classic_set(&root.join("a/1999"), 102, 67);
        let s = scan(&root, &[], LIMIT);
        assert!(s.done && !s.late);
        assert_eq!((s.folders, s.files), (7, 10));
        assert_eq!(at(&s, Release::EndOfRetail), Some(root.join("eor")));
        assert_eq!(at(&s, Release::February2005), Some(root.join("2005")));
        assert_eq!(at(&s, Release::ClassicDereth), Some(root.join("a/b/own")));
        assert_eq!(at(&s, Release::RetailCd), Some(root.join("a/1999")));
        for row in &s.rows {
            let found = row.found.as_ref().unwrap();
            assert_eq!((found.matched, found.copies), (Match::Changed, 1));
            assert!(!row.checking && row.trouble.is_none());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Dark Destiny's files are found and no row tells of them, whole or not.
    #[test]
    fn a_world_s_own_files_are_found_without_a_row() {
        let root = tmp("scan-unlisted");
        let own = |portal| Iterations {
            portal: Some(portal),
            cell: Some(10_009),
            local: Some(10_002),
            highres: None,
        };
        let short = Iterations {
            cell: None,
            ..own(10_099)
        };
        fake_set(&root.join("short"), short);
        let s = scan(&root, &[], LIMIT);
        assert!(s.unlisted.is_empty());
        assert_eq!(s.rows, <[Row; 4]>::default(), "and no trouble");
        fake_set(&root.join("a/old"), own(10_084));
        fake_set(&root.join("a/b/new"), own(10_090));
        fake_set(&root.join("eor"), Iterations::END_OF_RETAIL);
        let s = scan(&root, &[root.join("a/old")], LIMIT);
        let found: Vec<_> = s.unlisted.iter().map(|d| (&*d.id, &d.path)).collect();
        assert_eq!(
            found,
            [("dark-destiny", &root.join("a/b/new"))],
            "the latest"
        );
        assert_eq!(at(&s, Release::EndOfRetail), Some(root.join("eor")));
        assert!(s.rows.iter().all(|r| r.trouble.is_none()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_scan_goes_ten_folders_deep_and_no_deeper() {
        let root = tmp("scan-deep");
        let ten = (0..DEPTH).fold(root.clone(), |p, _| p.join("d"));
        write_classic_set(&ten, 2112, 1593);
        write_classic_set(&ten.join("d"), 102, 67);
        let s = scan(&root, &[], LIMIT);
        assert_eq!(at(&s, Release::February2005), Some(ten.clone()));
        assert_eq!(at(&s, Release::RetailCd), None);
        assert!(!s.late);
        // A folder in use is read wherever it is.
        let s = scan(&root, &[ten.join("d")], LIMIT);
        assert_eq!(at(&s, Release::RetailCd), Some(ten.join("d")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn of_two_copies_the_one_in_use_is_kept_then_the_nearest() {
        let root = tmp("scan-copies");
        for d in ["far/away/eor", "near"] {
            fake_set(&root.join(d), Iterations::END_OF_RETAIL);
        }
        let s = scan(&root, &[], LIMIT);
        let found = s.row(Release::EndOfRetail).found.clone().unwrap();
        assert_eq!((found.set.path, found.copies), (root.join("near"), 2));
        let used = root.join("far/away/eor");
        let s = scan(&root, std::slice::from_ref(&used), LIMIT);
        let found = s.row(Release::EndOfRetail).found.clone().unwrap();
        assert_eq!((found.set.path, found.copies), (used, 2));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn files_that_make_no_set_say_why() {
        let root = tmp("scan-trouble");
        fake_set(
            &root.join("eor"),
            Iterations {
                cell: None,
                ..Iterations::END_OF_RETAIL
            },
        );
        write_classic_set(&root.join("2004"), 2020, 1536);
        let s = scan(&root, &[], LIMIT);
        let why = |r: Release| s.row(r).trouble.clone().unwrap_or_default();
        assert!(why(Release::EndOfRetail).contains("client_cell_1.dat"));
        assert!(why(Release::February2005).contains("(portal 2020, cell 1536)"));
        assert!(s.rows.iter().all(|r| r.found.is_none()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_scan_out_of_time_says_so_at_once() {
        let root = tmp("scan-late");
        fake_set(&root.join("eor"), Iterations::END_OF_RETAIL);
        let s = scan(&root, &[], Duration::ZERO);
        assert!(s.done && s.late);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_back_up_ends_and_counts_no_copies() {
        let root = tmp("scan-link");
        fake_set(&root.join("eor"), Iterations::END_OF_RETAIL);
        std::os::unix::fs::symlink(&root, root.join("eor/up")).unwrap();
        let s = scan(&root, &[], LIMIT);
        assert!(!s.late);
        assert_eq!(
            s.row(Release::EndOfRetail).found.as_ref().unwrap().copies,
            1
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_common_folder_is_the_closest_one_and_never_a_whole_drive_or_home() {
        let home = Path::new("/Users/lark");
        let of = |sets: &[&str]| {
            let sets: Vec<PathBuf> = sets.iter().map(PathBuf::from).collect();
            common_folder_under(&sets, Some(home)).map(|p| p.display().to_string())
        };
        assert_eq!(of(&[]), None);
        assert_eq!(of(&["/g/Data/eor"]).unwrap(), "/g/Data/eor");
        assert_eq!(
            of(&["/g/Data/eor", "/g/Data/2005", "/g/Data/more/1999"]).unwrap(),
            "/g/Data"
        );
        assert_eq!(of(&["/g/Data", "/g/Data/2005"]).unwrap(), "/g/Data");
        // `Data2` is no part of `Data`.
        assert_eq!(of(&["/g/Data/eor", "/g/Data2/2005"]).unwrap(), "/g");
        for other in ["/opt/2005", "/Users/lark/2005", "/Users/wren/2005"] {
            assert_eq!(
                of(&["/Users/lark/x/eor", other]).unwrap(),
                "/Users/lark/x/eor"
            );
        }
        assert_eq!(
            of(&["/Volumes/Games/eor", "/Volumes/Games/2005"]).unwrap(),
            "/Volumes/Games/eor"
        );
    }

    /// The real files, where a run has them, are the ones the table knows.
    #[test]
    fn the_retail_files_are_known_exactly() {
        use pyreal_dat::testing;
        for (dir, release) in [
            (
                testing::have_dats().then(testing::dat_dir),
                Release::EndOfRetail,
            ),
            (testing::classic_dat_dir(), Release::February2005),
            (testing::launch_dat_dir(), Release::RetailCd),
        ] {
            let Some(dir) = dir else {
                eprintln!("no {release:?} files: skipped");
                continue;
            };
            let s = scan(&dir, &[], LIMIT);
            let found = s.row(release).found.as_ref();
            assert_eq!(found.map(|f| f.matched), Some(Match::Exact), "{release:?}");
        }
    }
}
