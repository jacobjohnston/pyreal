//! Fetching a world's published records while the client runs, and keeping them.
//!
//! A sync runs on threads of its own ([`Syncing::start`]): it reads the manifest, works out what
//! the client lacks, fetches those records a few at a time, checks each against the manifest, and
//! writes it into the published folder. The frame loop only hears about it ([`Syncing::poll`]).
//!
//! **Where they are kept.** One folder for each base address ([`folder_name`]), in it a folder
//! for each generation (`g1`, `g2`, ...) holding overlay containers ([`pyreal_dat::overlay`]) and
//! a copy of the manifest they match, and `current` naming the generation in use.
//!
//! **Records arrive while the world is drawn**, so the files being read are never changed in a way
//! a reader can trip over:
//!
//! - A new record is added to the generation in use. A reader that opened the container earlier
//!   does not know the record and reads the ones it knows where they always were.
//! - A changed or dropped record frees the blocks a reader may still read, so a sync with any of
//!   those copies the containers into the next generation, changes them there, and only then
//!   names it current. The old generation is left alone until nothing reads it.
//! - After each batch the sync stops writing and says so ([`Event::Landed`]). The frame loop lays
//!   the folder over the files again ([`lay`]), or leaves that to a later batch, and answers
//!   ([`Syncing::laid`]); only then does the sync write on. Nothing reads a container's directory
//!   while it is being written.
//!
//! **One writer.** Clients on one world share its folder, and a session may begin while the last
//! one's sync is still ending. A sync holds the folder's lock ([`LOCK_FILE`]) from its manifest's
//! arrival to its end, and another waits for it and then finds its records kept. A client that
//! lays the folder while another's sync holds it lays nothing, and lays it later
//! ([`lay_noting`]). The system lets go of the lock when its holder dies.
//!
//! A sync that cannot finish keeps what it has: the records already kept are still drawn, as the
//! patch draws its cache.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pyreal_dat::overlay::{OverlayDir, OverlayError, OverlayWriter};
use pyreal_dat::{DatError, DatFile, DatKind, ModernDat, RetailDatStore};
use pyreal_primitives::DataId;
use sha2::{Digest, Sha256};

use super::address::Base;
use super::manifest::{
    body_hash, check_record, Entry, Manifest, RecordHeader, HEADER_BYTES, MOST_MANIFEST_BYTES,
};

/// A way to fetch an address's bytes, at most the given count (more is an error), given by the
/// host. It follows no redirect and answers only for a `200`.
pub type FetchBody = Arc<dyn Fn(&str, u64) -> Result<Vec<u8>, String> + Send + Sync>;

/// The most bytes of records a world's manifest may list together.
pub const MOST_TOTAL_BYTES: u64 = 512 << 20;
/// How many records are fetched at once: as many connections as a browser keeps to one host.
const WORKERS: usize = 6;
/// This many fetches failing one after another end the sync.
const MOST_FAILURES_IN_A_ROW: u32 = 5;
/// In a base's folder, the file naming the generation in use.
const CURRENT_FILE: &str = "current";
/// In a generation's folder, the manifest its containers match in full.
const APPLIED_FILE: &str = "applied-manifest";
/// Beside it, how the records were filed among the containers ([`filing`]).
const FILING_FILE: &str = "applied-filing";
/// The rule [`home`] files records by; a change to the rule raises it.
const FILING_RULE: u32 = 2;
/// In a base's folder, the file whose lock says who may write the folder. It is never removed.
const LOCK_FILE: &str = "lock";
/// Beside it, a number that changes whenever what the folder lays does ([`stamp`]).
const STAMP_FILE: &str = "stamp";
/// How often a sync waiting for the folder asks for it again.
const LOCK_POLL: Duration = Duration::from_millis(200);
/// How long a sync waits for the answer to its `hello` before it goes on.
const HELLO_WAIT: Duration = Duration::from_secs(3);
/// The most bytes read of that answer.
const MOST_HELLO_BYTES: u64 = 256;
/// How long a lay waits for a writer to let go before it lays nothing.
const READ_WAIT: Duration = Duration::from_millis(50);

/// The name of the folder that keeps the records published at `base`: its host, and the first
/// eight hex digits of the address's SHA-256, so two game addresses naming one base share it.
#[must_use]
pub fn folder_name(base: &Base) -> String {
    let hash = Sha256::digest(base.url().as_bytes());
    let host: String = base
        .host()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{host}-{}", pyreal_dat::overlay::hex(&hash[..4]))
}

/// The name the containers of the records published at `base` carry.
#[must_use]
pub fn world_key(base: &Base) -> String {
    format!("published at {}", base.url())
}

fn generation(root: &Path) -> u32 {
    std::fs::read_to_string(root.join(CURRENT_FILE))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

fn generation_folder(root: &Path, n: u32) -> PathBuf {
    root.join(format!("g{n}"))
}

/// The folder of the generation in use in `root`, when it has one.
#[must_use]
pub fn current_folder(root: &Path) -> Option<PathBuf> {
    let n = generation(root);
    let dir = generation_folder(root, n);
    (n > 0 && dir.is_dir()).then_some(dir)
}

/// The lock of a base's folder, held: by one writer, or by any number of readers.
#[derive(Debug)]
struct FolderLock(std::fs::File);

impl FolderLock {
    /// Take the lock of `root`, which must be there, without waiting: `None` when another holds
    /// it.
    ///
    /// # Errors
    /// The file cannot be made or locked at all; the folder is then used without a lock.
    fn try_take(root: &Path, shared: bool) -> std::io::Result<Option<Self>> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join(LOCK_FILE))?;
        let taken = if shared {
            file.try_lock_shared()
        } else {
            file.try_lock()
        };
        match taken {
            Ok(()) => Ok(Some(Self(file))),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }
}

impl FolderLock {
    /// Take the lock of `root` with other readers, waiting [`READ_WAIT`] at most for a writer.
    /// `None` where no lock can be had: the folder is read as it was before there was one.
    ///
    /// # Errors
    /// A writer still holds it.
    fn wait_to_read(root: &Path) -> Result<Option<Self>, ()> {
        let began = Instant::now();
        loop {
            match Self::try_take(root, true) {
                Ok(Some(lock)) => return Ok(Some(lock)),
                Ok(None) if began.elapsed() < READ_WAIT => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Ok(None) => return Err(()),
                Err(_) => return Ok(None),
            }
        }
    }
}

impl Drop for FolderLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// What `root` lays, as a number that differs whenever a sync has changed it; 0 before any has.
#[must_use]
pub fn stamp(root: &Path) -> u64 {
    std::fs::read_to_string(root.join(STAMP_FILE))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

/// Whether a sync holds `root` now, so that a lay would read nothing of it.
#[must_use]
pub fn being_written(root: &Path) -> bool {
    root.is_dir() && matches!(FolderLock::try_take(root, true), Ok(None))
}

/// Note that what `root` lays has changed.
fn restamp(root: &Path) -> Result<(), String> {
    static COUNT: AtomicU64 = AtomicU64::new(1);
    let now = crate::platform::clock::system_unix_time().map_or(0, |d| d.as_nanos());
    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: any number that differs from the last will do.
    let mark = (now as u64)
        .wrapping_add(u64::from(std::process::id()) << 40)
        .wrapping_add(COUNT.fetch_add(1, Ordering::Relaxed))
        .max(1);
    write_whole(&root.join(STAMP_FILE), format!("{mark}\n").as_bytes())
}

/// `store` with the records kept in `root` for `base` over its files; with none when the folder
/// keeps none, keeps records made over other files, or is being written by another sync.
#[must_use]
pub fn lay(store: RetailDatStore, root: &Path, base: &Base) -> RetailDatStore {
    lay_noting(store, root, base, false).0
}

/// [`lay`], with the folder's [`stamp`] as it was laid; `None` when a sync held the folder and
/// nothing of it was read, so the caller lays it again later. `handed_over` is for the client
/// whose own sync holds the folder and waits at an [`Event::Landed`].
#[must_use]
pub fn lay_noting(
    store: RetailDatStore,
    root: &Path,
    base: &Base,
    handed_over: bool,
) -> (RetailDatStore, Option<u64>) {
    if !root.is_dir() {
        return (store.without_published(), Some(0));
    }
    let held = if handed_over {
        None
    } else {
        match FolderLock::wait_to_read(root) {
            Ok(lock) => lock,
            Err(()) => {
                tracing::info!(
                    "the published records in {} are being written; they are laid later",
                    root.display()
                );
                return (store.without_published(), None);
            }
        }
    };
    let at = stamp(root);
    let laid = match current_folder(root) {
        Some(dir) => {
            let laid = OverlayDir::new(&dir)
                .and_then(|d| store.clone().with_published(&d, Some(&world_key(base))));
            laid.unwrap_or_else(|e| {
                tracing::warn!(
                    "the published records in {} are left out: {e}",
                    dir.display()
                );
                store.without_published()
            })
        }
        None => store.without_published(),
    };
    drop(held);
    (laid, Some(at))
}

/// What a sync tells the frame loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The manifest is one this client lays, and the server has been told so ([`Job::hello`]):
    /// whether it answered in time.
    Greeted { answered: bool },
    /// The manifest is read: how many records are to be fetched and their bytes, how many are
    /// kept already, and how many kept ones the world no longer publishes.
    Planned {
        fetch: u32,
        bytes: u64,
        kept: u32,
        dropped: u32,
    },
    /// Records were written and the folder is to be laid again. The sync writes nothing more
    /// until [`Syncing::laid`].
    Landed { records: u32 },
    /// The sync has ended.
    Finished(Outcome),
}

/// How a sync ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The world publishes what the folder already keeps.
    UpToDate,
    /// The folder was brought up to the manifest, but for `failed` records that could not be
    /// fetched or were not the ones it names.
    Synced {
        fetched: u32,
        dropped: u32,
        failed: u32,
    },
    /// The sync could not go on; what the folder keeps is as the last [`Event::Landed`] left it.
    Failed(String),
}

/// What a sync works from.
#[derive(Clone)]
pub struct Job {
    pub base: Base,
    /// The base's folder ([`folder_name`]).
    pub root: PathBuf,
    /// The world's files, which the records are laid over. Any layers over them are not read.
    pub store: RetailDatStore,
    pub fetch: FetchBody,
    /// Where the server is told that this address shows its records, if it is to be
    /// ([`super::hello_for`]).
    pub hello: Option<String>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("base", &self.base)
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

/// A sync under way.
#[derive(Debug)]
pub struct Syncing {
    rx: Receiver<Event>,
    ack: SyncSender<()>,
    /// The record bytes fetched so far.
    fetched: Arc<AtomicU64>,
    /// How long the sync writes before it hands a batch over, in milliseconds.
    pace: Arc<AtomicU64>,
    /// Set when this is dropped: the sync asks for no more records and lets go of the folder.
    stop: Arc<AtomicBool>,
    owed: bool,
}

impl Drop for Syncing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Syncing {
    /// Start `job` on a thread of its own, handing a batch over every `pace` at most.
    ///
    /// # Errors
    /// The thread cannot start.
    pub fn start(job: Job, pace: Duration) -> std::io::Result<Self> {
        let (tx, rx) = sync_channel(8);
        let (ack, acked) = sync_channel(1);
        let fetched = Arc::new(AtomicU64::new(0));
        let pace = Arc::new(AtomicU64::new(millis(pace)));
        let stop = Arc::new(AtomicBool::new(false));
        let (count, wait, stopped) = (Arc::clone(&fetched), Arc::clone(&pace), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("published records".to_owned())
            .spawn(move || {
                let mut run = Run {
                    job,
                    tx,
                    acked,
                    fetched: count,
                    pace: wait,
                    stop: stopped,
                };
                let outcome = run.go();
                match &outcome {
                    Outcome::Failed(why) => tracing::warn!(
                        "the published records at {} were not brought up to date: {why}",
                        run.job.base.url()
                    ),
                    other => {
                        tracing::info!("the published records at {}: {other:?}", run.job.base.url())
                    }
                }
                let _ = run.tx.send(Event::Finished(outcome));
            })?;
        Ok(Self {
            rx,
            ack,
            fetched,
            pace,
            stop,
            owed: false,
        })
    }

    /// Whether the sync waits at an [`Event::Landed`] for [`Self::laid`]: it holds the folder
    /// and writes nothing, so this client may lay it ([`lay_noting`]).
    #[must_use]
    pub fn handed_over(&self) -> bool {
        self.owed
    }

    /// What the sync has to say, if anything. After [`Event::Landed`] the caller lays the folder
    /// again and calls [`Self::laid`].
    pub fn poll(&mut self) -> Option<Event> {
        match self.rx.try_recv() {
            Ok(e) => {
                self.owed |= matches!(e, Event::Landed { .. });
                Some(e)
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }

    /// The folder has been laid again after an [`Event::Landed`], or will be at a later one: the
    /// sync writes on.
    pub fn laid(&mut self) {
        if std::mem::take(&mut self.owed) {
            let _ = self.ack.try_send(());
        }
    }

    /// The record bytes fetched so far.
    #[must_use]
    pub fn fetched_bytes(&self) -> u64 {
        self.fetched.load(Ordering::Relaxed)
    }

    /// Hand batches over every `pace` at most from now on.
    pub fn set_pace(&self, pace: Duration) {
        self.pace.store(millis(pace), Ordering::Relaxed);
    }
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn date() -> u32 {
    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: the stored field deliberately keeps the low 32 bits of Unix seconds.
    crate::platform::clock::system_unix_time().map_or(0, |d| d.as_secs() as u32)
}

/// The file each container is made against, as it is on disk, and its name.
type Bases = BTreeMap<ModernDat, (DatFile, String)>;

fn bases(store: &RetailDatStore) -> Bases {
    let mut out = Bases::new();
    for t in ModernDat::ALL {
        let Some(f) = store.target_file(t) else {
            continue;
        };
        // The language file of a set whose portal file holds the strings has no container.
        if t == ModernDat::Local && f.path() == store.portal().path() {
            continue;
        }
        let name = f
            .path()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.insert(t, (f.base(), name));
    }
    out
}

/// How records are filed among the containers of these files: the rule, and the files there are
/// (a record of the high-resolution file is filed elsewhere without it). A folder filed another
/// way is looked over again, record by record.
fn filing(bases: &Bases) -> String {
    let files: Vec<&str> = bases.values().map(|(_, name)| name.as_str()).collect();
    format!("{FILING_RULE} {}\n", files.join(" "))
}

/// The container record `id` belongs in. A manifest names a record by its id alone, and the files
/// share ids: a landblock in column `40`, `41` or `78` and up has the id of a font, a string
/// state or a properties record. So the file that already holds the id says, the file its type
/// names first; and for an id none holds, a cell's or landblock's id outside row `00` is the cell
/// file's, since no portal or language record but two tables has such an id.
fn home(store: &RetailDatStore, bases: &Bases, id: u32) -> Option<ModernDat> {
    let id = DataId(id);
    let holds = |t: ModernDat| {
        bases
            .get(&t)
            .is_some_and(|(f, _)| f.base_entry(id).is_some())
    };
    let typed = pyreal_dat::divine_type_in(store.era(), id)
        .map(|t| t.dat())
        .and_then(|kind| match kind {
            DatKind::Portal if holds(ModernDat::HighRes) => Some(ModernDat::HighRes),
            DatKind::Portal => Some(ModernDat::Portal),
            DatKind::Local => Some(ModernDat::Local),
            _ => None,
        })
        .filter(|t| bases.contains_key(t));
    let cell = pyreal_dat::classify_cell_id(id)
        .map(|_| ModernDat::Cell)
        .filter(|t| bases.contains_key(t));
    let off_row_0 = (id.raw() >> 16) & 0xFF != 0;
    match (typed, cell) {
        (Some(t), _) if holds(t) => Some(t),
        (_, Some(c)) if holds(c) || off_row_0 => Some(c),
        (Some(t), _) => Some(t),
        (None, c) => c,
    }
}

struct Run {
    job: Job,
    tx: SyncSender<Event>,
    acked: Receiver<()>,
    fetched: Arc<AtomicU64>,
    pace: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

/// Why a run ends early.
enum Stop {
    /// Nothing listens to the sync any more: it ends without a word.
    Gone,
    Failed(String),
    /// What the folder keeps cannot be read or written on; fetching it afresh can help.
    Damaged(String),
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// A container's error. The storage failing under it (a full disk, a folder that may not be
/// written) is no fault of the container's; anything else is.
fn container(e: impl Into<OverlayError>) -> Stop {
    use std::io::ErrorKind::{InvalidData, UnexpectedEof};
    let e = e.into();
    let storage = match &e {
        OverlayError::Dat(DatError::Io(io)) => !matches!(io.kind(), UnexpectedEof | InvalidData),
        OverlayError::Dat(DatError::ContainerFull(_)) => true,
        _ => false,
    };
    if storage {
        Stop::Failed(e.to_string())
    } else {
        Stop::Damaged(e.to_string())
    }
}

/// One record fetched and checked, or why it was not had.
type Got = Result<(RecordHeader, Vec<u8>), String>;

/// The open writers of one generation's containers.
struct Writers<'a> {
    dir: OverlayDir,
    bases: &'a Bases,
    key: String,
    open: BTreeMap<ModernDat, OverlayWriter>,
}

impl<'a> Writers<'a> {
    /// The writers of `folder`, each container it holds already opened: one that will not open
    /// is found before any record is asked for.
    fn in_folder(folder: &Path, bases: &'a Bases, key: &str) -> Result<Self, Stop> {
        let mut me = Self {
            dir: OverlayDir::new(folder).map_err(container)?,
            bases,
            key: key.to_owned(),
            open: BTreeMap::new(),
        };
        for t in bases.keys() {
            if me.dir.holds(*t) {
                me.of(*t)?;
            }
        }
        Ok(me)
    }

    fn of(&mut self, target: ModernDat) -> Result<&mut OverlayWriter, Stop> {
        if !self.open.contains_key(&target) {
            let (base, name) = self
                .bases
                .get(&target)
                .ok_or_else(|| format!("no file for {target:?}"))?;
            let w = self
                .dir
                .writer(target, base, name, &self.key, date())
                .map_err(container)?;
            self.open.insert(target, w);
        }
        Ok(self
            .open
            .get_mut(&target)
            .unwrap_or_else(|| unreachable!("just inserted")))
    }

    /// Put a fetched record in its container. Answers whether the container took it: a record
    /// with no bytes or no version is one no data file holds, and is left out.
    fn put(
        &mut self,
        target: ModernDat,
        id: u32,
        got: &(RecordHeader, Vec<u8>),
    ) -> Result<bool, Stop> {
        let (header, payload) = got;
        let put = self.of(target)?.put(
            DataId(id),
            payload,
            header.version,
            header.iteration,
            date(),
        );
        match put {
            Ok(_) => Ok(true),
            Err(
                e @ (DatError::ZeroVersion(_) | DatError::EmptyPayload(_) | DatError::NotFound(_)),
            ) => {
                tracing::warn!("published record {id:08X} is left out: {e}");
                Ok(false)
            }
            Err(e) => Err(container(e)),
        }
    }

    /// Write what is owed and close every container.
    fn close(&mut self) -> Result<(), Stop> {
        for (_, mut w) in std::mem::take(&mut self.open) {
            w.flush(date()).map_err(container)?;
        }
        Ok(())
    }
}

fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let part = path.with_extension("part");
    std::fs::write(&part, bytes)
        .and_then(|()| std::fs::rename(&part, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Remove the generations in `root` other than `n`: one an earlier sync left when a reader still
/// had its files open, or was stopped while making.
fn clear_other_generations(root: &Path, n: u32) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let other = name
            .to_str()
            .and_then(|s| s.strip_prefix('g'))
            .and_then(|k| k.parse::<u32>().ok())
            .is_some_and(|k| k != n);
        if other {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// A generation number no folder in `root` has: one above them all.
fn unused_generation(root: &Path) -> u32 {
    let made = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_prefix('g')?
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    made.max(generation(root)) + 1
}

fn name_current(root: &Path, n: u32) -> Result<(), String> {
    write_whole(&root.join(CURRENT_FILE), format!("{n}\n").as_bytes())?;
    restamp(root)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// What a manifest asks of the folder as it stands.
#[derive(Default)]
struct Plan {
    /// Records the folder lacks.
    add: Vec<(ModernDat, Entry)>,
    /// Records it holds another copy of.
    change: Vec<(ModernDat, Entry)>,
    /// Records it holds that the manifest no longer lists.
    dropped: Vec<(ModernDat, DataId)>,
    /// Containers it holds over a file this world does not read, and how many records are in
    /// them. They go with the generation.
    stray: Vec<ModernDat>,
    strays: u32,
    kept: u32,
    /// Records that belong to no file the world reads.
    homeless: u32,
    /// Records listed with no bytes or no version, which no data file holds.
    empty: u32,
}

impl Run {
    fn go(&mut self) -> Outcome {
        match self.sync() {
            Ok(outcome) => outcome,
            Err(Stop::Gone) => Outcome::Failed("the client stopped listening".to_owned()),
            Err(Stop::Failed(why) | Stop::Damaged(why)) => Outcome::Failed(why),
        }
    }

    fn say(&self, e: Event) -> Result<(), Stop> {
        self.tx.send(e).map_err(|_| Stop::Gone)
    }

    /// Tell the frame loop a batch has landed and wait until it has laid the folder again.
    fn hand_over(&self, records: u32) -> Result<(), Stop> {
        restamp(&self.job.root)?;
        self.say(Event::Landed { records })?;
        self.acked.recv().map_err(|_| Stop::Gone)
    }

    /// Take the folder for writing, waiting while another sync has it: another client's, or the
    /// one a session of this client left ending. `None` where no lock can be had.
    fn hold_folder(&self) -> Result<Option<FolderLock>, Stop> {
        let root = &self.job.root;
        std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
        let mut told = false;
        loop {
            match FolderLock::try_take(root, false) {
                Ok(Some(lock)) => return Ok(Some(lock)),
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(
                        "{} cannot be locked ({e}); the sync goes on without",
                        root.display()
                    );
                    return Ok(None);
                }
            }
            if self.stop.load(Ordering::Relaxed) {
                return Err(Stop::Gone);
            }
            if !std::mem::replace(&mut told, true) {
                tracing::info!(
                    "the published records in {} are being brought up to date by another sync; \
                     this one waits",
                    root.display()
                );
            }
            std::thread::sleep(LOCK_POLL);
        }
    }

    /// What `manifest` asks of generation `n` of the folder (none for 0).
    fn plan(&self, manifest: &Manifest, bases: &Bases, n: u32) -> Result<Plan, Stop> {
        let mut held: BTreeMap<ModernDat, DatFile> = BTreeMap::new();
        let mut applied = BTreeMap::new();
        let mut plan = Plan::default();
        if n > 0 {
            let folder = generation_folder(&self.job.root, n);
            let dir = OverlayDir::new(&folder).map_err(container)?;
            for t in ModernDat::ALL {
                if !dir.holds(t) {
                    continue;
                }
                if bases.contains_key(&t) {
                    held.insert(t, dir.open(t).map_err(container)?);
                } else {
                    plan.stray.push(t);
                    plan.strays += dir.open(t).map_or(0, |f| {
                        let ids = f.base_entries();
                        count(
                            ids.filter(|(id, _)| !pyreal_dat::overlay::is_reserved(*id))
                                .count(),
                        )
                    });
                }
            }
            // The copy of the manifest is there only while the containers match it in full.
            if let Ok(m) = std::fs::read(folder.join(APPLIED_FILE)).map(|b| Manifest::parse(&b)) {
                applied = m
                    .map(|m| m.records)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| (e.id, e))
                    .collect();
            }
        }
        let is_kept = |target: ModernDat, e: &Entry| -> Option<bool> {
            let file = held.get(&target)?;
            let have = file.base_entry(DataId(e.id))?;
            if have.size != e.length {
                return Some(false);
            }
            if applied.get(&e.id) == Some(e) {
                return Some(true);
            }
            let header = RecordHeader {
                version: have.version(),
                iteration: have.iteration,
            };
            let same = file
                .read(DataId(e.id))
                .is_ok_and(|payload| body_hash(header, &payload) == e.sha256);
            Some(same)
        };
        let mut wanted: BTreeSet<(ModernDat, u32)> = BTreeSet::new();
        for e in &manifest.records {
            if e.length == 0 || e.version == 0 {
                plan.empty += 1;
                continue;
            }
            let Some(target) = home(&self.job.store, bases, e.id) else {
                plan.homeless += 1;
                continue;
            };
            wanted.insert((target, e.id));
            match is_kept(target, e) {
                Some(true) => plan.kept += 1,
                Some(false) => plan.change.push((target, *e)),
                None => plan.add.push((target, *e)),
            }
        }
        for (t, file) in &held {
            for (id, _) in file.base_entries() {
                if !pyreal_dat::overlay::is_reserved(id) && !wanted.contains(&(*t, id.raw())) {
                    plan.dropped.push((*t, id));
                }
            }
        }
        Ok(plan)
    }

    fn sync(&mut self) -> Result<Outcome, Stop> {
        let url = self.job.base.url();
        let text = (self.job.fetch)(&self.job.base.manifest_url(), MOST_MANIFEST_BYTES as u64)
            .map_err(|e| format!("its manifest was not had ({e})"))?;
        let manifest =
            Manifest::parse(&text).map_err(|e| format!("its manifest is refused: {e}"))?;
        if manifest.record_bytes() > MOST_TOTAL_BYTES {
            return Err(Stop::Failed(format!(
                "it lists {} MiB of records, more than a world may publish",
                manifest.record_bytes() >> 20
            )));
        }
        self.greet()?;
        // Held to the end of the sync: every read and write of the folder below is this one's.
        let _held = self.hold_folder()?;
        let bases = bases(&self.job.store);
        let key = world_key(&self.job.base);
        let kept = self.kept_generation(&key);
        match self.bring_up(&text, &manifest, &bases, &key, kept) {
            Err(Stop::Damaged(why)) if kept > 0 => {
                tracing::warn!(
                    "the published records kept for {url} cannot be used ({why}); they are \
                     fetched afresh"
                );
                self.bring_up(&text, &manifest, &bases, &key, 0)
            }
            other => other,
        }
    }

    /// The generation whose records a sync builds on: the one in use, when it lies over these
    /// files. 0 for none, or for one that does not: made over other files, or one that cannot
    /// be read.
    fn kept_generation(&self, key: &str) -> u32 {
        let n = generation(&self.job.root);
        let folder = generation_folder(&self.job.root, n);
        if n == 0 || !folder.is_dir() {
            return 0;
        }
        let laid = OverlayDir::new(&folder)
            .and_then(|d| self.job.store.clone().with_published(&d, Some(key)));
        match laid {
            Ok(_) => n,
            Err(e) => {
                tracing::warn!(
                    "the published records in {} do not lie over these files ({e}); they are \
                     fetched afresh",
                    folder.display()
                );
                0
            }
        }
    }

    /// Tell the server this address shows its records, waiting [`HELLO_WAIT`] at most for the
    /// answer: a game port that takes no web request may never give one.
    fn greet(&self) -> Result<(), Stop> {
        let Some(url) = self.job.hello.clone() else {
            return Ok(());
        };
        if self.stop.load(Ordering::Relaxed) {
            return Err(Stop::Gone);
        }
        let (tx, rx) = sync_channel(1);
        let fetch = Arc::clone(&self.job.fetch);
        let asked = std::thread::Builder::new()
            .name("published records hello".to_owned())
            .spawn(move || {
                let _ = tx.send(fetch(&url, MOST_HELLO_BYTES));
            });
        let answer = match asked {
            Ok(_) => rx
                .recv_timeout(HELLO_WAIT)
                .unwrap_or_else(|_| Err("no answer in time".to_owned())),
            Err(e) => Err(e.to_string()),
        };
        if let Err(why) = &answer {
            tracing::warn!("the server was not told that its records are shown here: {why}");
        }
        self.say(Event::Greeted {
            answered: answer.is_ok(),
        })
    }

    /// Bring the folder up to the manifest `text`, building on generation `kept` (on nothing for
    /// 0: every record is then fetched into a generation of its own, and the one in use is left
    /// as it is until that one has records to lay).
    fn bring_up(
        &mut self,
        text: &[u8],
        manifest: &Manifest,
        bases: &Bases,
        key: &str,
        kept: u32,
    ) -> Result<Outcome, Stop> {
        let root = self.job.root.clone();
        let url = self.job.base.url();
        clear_other_generations(&root, generation(&root));
        let filing = filing(bases);
        if kept > 0 {
            let folder = generation_folder(&root, kept);
            let applied = std::fs::read(folder.join(APPLIED_FILE));
            let filed = std::fs::read_to_string(folder.join(FILING_FILE));
            if applied.is_ok_and(|a| a == text) && filed.is_ok_and(|f| f == filing) {
                return Ok(Outcome::UpToDate);
            }
        }
        if !manifest.reserved.is_empty() {
            tracing::warn!(
                "the manifest at {url} lists {} records no world may publish; they are left out",
                manifest.reserved.len()
            );
        }

        let mut plan = self.plan(manifest, bases, kept)?;
        if plan.homeless > 0 {
            tracing::warn!(
                "{} records of the manifest at {url} belong to no file this world reads; they \
                 are left out",
                plan.homeless
            );
        }
        if plan.empty > 0 {
            tracing::warn!(
                "{} records of the manifest at {url} have no bytes or no version; they are left \
                 out",
                plan.empty
            );
        }
        let whole = plan.homeless == 0;
        let dropped = count(plan.dropped.len()) + plan.strays;
        self.say(Event::Planned {
            fetch: count(plan.add.len() + plan.change.len()),
            bytes: plan
                .add
                .iter()
                .chain(&plan.change)
                .map(|(_, e)| u64::from(e.length))
                .sum(),
            kept: plan.kept,
            dropped,
        })?;
        let alters = !plan.change.is_empty() || !plan.dropped.is_empty() || !plan.stray.is_empty();
        if plan.add.is_empty() && !alters {
            // The folder already holds it all: only the copy of the manifest was missing.
            if kept > 0 && whole {
                let folder = generation_folder(&root, kept);
                write_whole(&folder.join(FILING_FILE), filing.as_bytes())?;
                write_whole(&folder.join(APPLIED_FILE), text)?;
            }
            return Ok(Outcome::UpToDate);
        }

        let (mut fetched, mut failed) = (0u32, 0u32);
        let mut n = kept;
        if alters {
            // Changed and dropped records go into the next generation, which nothing reads yet.
            let old = generation_folder(&root, kept);
            n = unused_generation(&root);
            let next = generation_folder(&root, n);
            std::fs::create_dir_all(&next).map_err(|e| e.to_string())?;
            let held = OverlayDir::new(&old).map_err(container)?;
            for t in bases.keys().filter(|t| held.holds(**t)) {
                let path = held.container(*t);
                if let Some(name) = path.file_name() {
                    std::fs::copy(&path, next.join(name)).map_err(|e| e.to_string())?;
                }
            }
            let mut writers = Writers::in_folder(&next, bases, key)?;
            for (t, id) in &plan.dropped {
                writers.of(*t)?.revert(*id).map_err(container)?;
            }
            let ended = self.fetch_each(std::mem::take(&mut plan.change), |t, e, got| {
                match got {
                    Ok(got) => fetched += u32::from(writers.put(t, e.id, &got)?),
                    // The copy kept from before stands in for it.
                    Err(_) => failed += 1,
                }
                Ok(())
            });
            writers.close()?;
            name_current(&root, n)?;
            self.hand_over(fetched + dropped)?;
            // Nothing lays the old generation from here on. A file still open is left for the
            // next sync to clear.
            let _ = std::fs::remove_dir_all(&old);
            ended?;
        } else if kept == 0 {
            n = unused_generation(&root);
            std::fs::create_dir_all(generation_folder(&root, n)).map_err(|e| e.to_string())?;
        }

        // New records are added to the generation in use.
        let folder = generation_folder(&root, n);
        let _ = std::fs::remove_file(folder.join(APPLIED_FILE));
        let mut writers = Writers::in_folder(&folder, bases, key)?;
        let mut named = generation(&root) == n;
        let (mut since, mut last) = (0u32, Instant::now());
        let ended = self.fetch_each(std::mem::take(&mut plan.add), |t, e, got| {
            match got {
                Ok(got) => {
                    let took = u32::from(writers.put(t, e.id, &got)?);
                    fetched += took;
                    since += took;
                }
                Err(_) => failed += 1,
            }
            let due = Duration::from_millis(self.pace.load(Ordering::Relaxed));
            if since > 0 && last.elapsed() >= due {
                writers.close()?;
                if !std::mem::replace(&mut named, true) {
                    name_current(&root, n)?;
                }
                self.hand_over(std::mem::take(&mut since))?;
                last = Instant::now();
            }
            Ok(())
        });
        writers.close()?;
        if since > 0 {
            if !named {
                name_current(&root, n)?;
            }
            self.hand_over(since)?;
        }
        ended?;
        if !named && failed == 0 {
            // Nothing of it was kept, and nothing is owed: the next sync need not ask again.
            name_current(&root, n)?;
        }
        if generation(&root) == n {
            // A generation this one took the place of has no reader left.
            clear_other_generations(&root, n);
            if failed == 0 && whole {
                write_whole(&folder.join(FILING_FILE), filing.as_bytes())?;
                write_whole(&folder.join(APPLIED_FILE), text)?;
            }
        }
        Ok(Outcome::Synced {
            fetched,
            dropped,
            failed,
        })
    }

    /// Fetch and check each of `entries`, a few at a time, and give `each` every one as it comes
    /// with its header and bytes, or why it was not had.
    ///
    /// # Errors
    /// What `each` answers, which ends the fetching, or too many fetches failing in a row.
    fn fetch_each(
        &self,
        entries: Vec<(ModernDat, Entry)>,
        mut each: impl FnMut(ModernDat, Entry, Got) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut left = entries.len();
        let queue = Mutex::new(VecDeque::from(entries));
        let stop = AtomicBool::new(false);
        let (tx, rx) = sync_channel::<(ModernDat, Entry, Got)>(32);
        let (base, fetch) = (&self.job.base, &self.job.fetch);
        std::thread::scope(|scope| {
            for _ in 0..WORKERS {
                let (tx, queue, stop, gone) = (tx.clone(), &queue, &stop, &self.stop);
                scope.spawn(move || loop {
                    if stop.load(Ordering::Relaxed) || gone.load(Ordering::Relaxed) {
                        return;
                    }
                    let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                    let Some((target, entry)) = next else {
                        return;
                    };
                    let got = fetch(&base.record_url(entry.id), entry.body_bytes()).and_then(
                        |mut body| {
                            let header = check_record(&entry, &body).map_err(|e| e.to_string())?.0;
                            body.drain(..HEADER_BYTES);
                            Ok((header, body))
                        },
                    );
                    if tx.send((target, entry, got)).is_err() {
                        return;
                    }
                });
            }
            drop(tx);
            let mut in_a_row = 0u32;
            let mut end = Ok(());
            for (target, entry, got) in &rx {
                if self.stop.load(Ordering::Relaxed) {
                    end = Err(Stop::Gone);
                    break;
                }
                match &got {
                    Ok((_, payload)) => {
                        in_a_row = 0;
                        self.fetched
                            .fetch_add(payload.len() as u64, Ordering::Relaxed);
                    }
                    Err(why) => {
                        in_a_row += 1;
                        tracing::warn!("published record {:08X} is not kept: {why}", entry.id);
                    }
                }
                left -= 1;
                end = each(target, entry, got);
                if end.is_ok() && in_a_row >= MOST_FAILURES_IN_A_ROW {
                    end = Err(Stop::Failed(format!(
                        "{MOST_FAILURES_IN_A_ROW} records in a row could not be fetched"
                    )));
                }
                if end.is_err() {
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
            }
            // A worker waiting to hand a record over sees the other end gone, and goes.
            drop(rx);
            // Workers that were stopped before they asked for the rest left them unfetched.
            if end.is_ok() && left > 0 {
                end = Err(Stop::Gone);
            }
            end
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_dat::container::{CELL_DATFILE, LOCAL_DATFILE, PORTAL_DATFILE};
    use pyreal_dat::write::DatWriter;
    use pyreal_dat::ITERATION_LIST;
    use std::collections::HashMap;

    const RETAIL: u32 = 0x0600_0002;
    const A: u32 = 0x0600_F000;
    const B: u32 = 0x0600_F001;
    const C: u32 = 0x0600_F002;
    const LAND: u32 = 0xA9B4_FFFF;
    /// A landblock in column `40`, whose ids the fonts share.
    const FONT_COLUMN_LAND: u32 = 0x40BF_FFFF;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pyreal-ac-sync-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A small set of world files in `dir`, whose one retail picture reads `retail`.
    fn world_files(dir: &Path, retail: &[u8]) -> RetailDatStore {
        std::fs::create_dir_all(dir).unwrap();
        let make = |name: &str, block: u32, set: u32, subset: u32, records: &[(u32, &[u8])]| {
            let mut w =
                DatWriter::create(&dir.join(name), block, set, subset, 0x400 + block * 64).unwrap();
            let all: Vec<u32> = (1..=10).collect();
            w.save(
                ITERATION_LIST,
                &pyreal_dat::iteration::encode(&all),
                1,
                0,
                1,
            )
            .unwrap();
            for (id, bytes) in records {
                w.save(DataId(*id), bytes, 1, 5, 1).unwrap();
            }
        };
        make(
            ModernDat::Portal.file_name(),
            0x400,
            PORTAL_DATFILE,
            0,
            &[(RETAIL, retail)],
        );
        make(
            ModernDat::Cell.file_name(),
            0x100,
            CELL_DATFILE,
            1,
            &[(LAND, b"retail land"), (FONT_COLUMN_LAND, b"retail land")],
        );
        make(ModernDat::Local.file_name(), 0x400, LOCAL_DATFILE, 1, &[]);
        RetailDatStore::open_dir(dir).unwrap()
    }

    /// A made-up server: what each address answers, and every address asked.
    #[derive(Default)]
    struct Server {
        pages: Mutex<HashMap<String, Vec<u8>>>,
        asked: Mutex<Vec<String>>,
    }

    impl Server {
        fn base() -> Base {
            Base::parse("https://files.example.org/overlay").unwrap()
        }

        /// Publish `records` (id, bytes), each as the manifest then names it.
        fn publish(&self, records: &[(u32, &[u8])]) {
            let all: Vec<_> = records.iter().map(|(id, b)| (*id, 2, 2, *b)).collect();
            self.publish_versions(&all);
        }

        /// Publish `records` (id, the version its manifest line says, the one its header says,
        /// bytes).
        fn publish_versions(&self, records: &[(u32, u16, u16, &[u8])]) {
            let mut pages = self.pages.lock().unwrap();
            pages.clear();
            let mut text = String::from("AC-OVERLAY 1\n");
            for (id, listed, version, payload) in records {
                let header = RecordHeader {
                    version: *version,
                    iteration: 2079,
                };
                let mut body = header.bytes().to_vec();
                body.extend_from_slice(payload);
                let hash = pyreal_dat::overlay::hex(&body_hash(header, payload));
                text.push_str(&format!(
                    "{id:08X} {listed} 2079 {} {hash}\n",
                    payload.len()
                ));
                pages.insert(Self::base().record_url(*id), body);
            }
            text.push_str(&format!("END {}\n", records.len()));
            pages.insert(Self::base().manifest_url(), text.into_bytes());
        }

        fn set(&self, url: String, body: Vec<u8>) {
            self.pages.lock().unwrap().insert(url, body);
        }

        fn fetch(self: &Arc<Self>) -> FetchBody {
            let me = Arc::clone(self);
            Arc::new(move |url: &str, most: u64| {
                me.asked.lock().unwrap().push(url.to_owned());
                let page = me.pages.lock().unwrap().get(url).cloned();
                match page {
                    Some(b) if b.len() as u64 <= most => Ok(b),
                    Some(_) => Err("too long".to_owned()),
                    None => Err("HTTP 404".to_owned()),
                }
            })
        }

        /// The record addresses asked since the last call.
        fn records_asked(&self) -> usize {
            let mut asked = self.asked.lock().unwrap();
            let n = asked.iter().filter(|u| u.contains("/rec/")).count();
            asked.clear();
            n
        }
    }

    /// Run a sync to its end, laying the folder at every batch as the frame loop does.
    fn run(job: &Job, landed: impl FnMut(&RetailDatStore)) -> (Vec<Event>, Outcome) {
        let sync = Syncing::start(job.clone(), Duration::ZERO).unwrap();
        finish(job, sync, landed)
    }

    /// See a started sync to its end, as [`run`] does.
    fn finish(
        job: &Job,
        mut sync: Syncing,
        mut landed: impl FnMut(&RetailDatStore),
    ) -> (Vec<Event>, Outcome) {
        let began = Instant::now();
        let mut events = Vec::new();
        let mut first = true;
        loop {
            assert!(began.elapsed() < Duration::from_secs(30), "the sync hung");
            match sync.poll() {
                Some(Event::Finished(outcome)) => return (events, outcome),
                Some(e) => {
                    if matches!(e, Event::Landed { .. }) {
                        assert!(sync.handed_over());
                        if std::mem::take(&mut first) {
                            // Another client reads nothing of a folder a sync holds.
                            let other = lay_noting(job.store.clone(), &job.root, &job.base, false);
                            assert!(!other.0.has_published() && other.1.is_none());
                        }
                        let (laid, at) = lay_noting(job.store.clone(), &job.root, &job.base, true);
                        assert_eq!(at, Some(stamp(&job.root)));
                        landed(&laid);
                        sync.laid();
                    }
                    events.push(e);
                }
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }

    /// `job` with a fetcher that counts the records asked of it, and waits at each until `open`.
    fn gated(job: &Job, open: &Arc<AtomicBool>, asked: &Arc<AtomicU64>) -> Job {
        let (inner, open, asked) = (Arc::clone(&job.fetch), Arc::clone(open), Arc::clone(asked));
        let fetch: FetchBody = Arc::new(move |url: &str, most: u64| {
            if url.contains("/rec/") {
                asked.fetch_add(1, Ordering::Relaxed);
                while !open.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            inner(url, most)
        });
        Job {
            fetch,
            ..job.clone()
        }
    }

    /// Wait until `sync` has read its manifest and says what it will fetch.
    fn planned(sync: &mut Syncing) {
        let began = Instant::now();
        while !matches!(sync.poll(), Some(Event::Planned { .. })) {
            assert!(began.elapsed() < Duration::from_secs(30), "the sync hung");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn job(root: &Path, store: &RetailDatStore, server: &Arc<Server>) -> Job {
        Job {
            base: Server::base(),
            root: root.join("published").join(folder_name(&Server::base())),
            store: store.clone(),
            fetch: server.fetch(),
            hello: None,
        }
    }

    #[test]
    fn the_server_is_greeted_once_its_manifest_is_taken_and_before_any_record() {
        let root = scratch("greeted");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a")]);
        let hello = "http://play.example.org:9000/ac-overlay/hello".to_owned();
        server.set(hello.clone(), b"OK\n".to_vec());
        let job = Job {
            hello: Some(hello.clone()),
            ..job(&root, &store, &server)
        };
        let (events, _) = run(&job, |_| {});
        assert_eq!(events.first(), Some(&Event::Greeted { answered: true }));
        let asked = std::mem::take(&mut *server.asked.lock().unwrap());
        assert_eq!(
            asked,
            [
                Server::base().manifest_url(),
                hello.clone(),
                Server::base().record_url(A)
            ]
        );

        // With every record kept it is told again, and one that does not answer stops nothing.
        server.pages.lock().unwrap().remove(&hello);
        let (events, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!(events, [Event::Greeted { answered: false }]);
        assert_eq!(outcome, Outcome::UpToDate);

        // Nothing is claimed of a manifest that is refused.
        server.asked.lock().unwrap().clear();
        server.set(Server::base().manifest_url(), b"AC-OVERLAY 1\n".to_vec());
        let (events, _) = run(&job, |_| panic!("nothing lands"));
        assert!(events.is_empty());
        assert!(!server.asked.lock().unwrap().contains(&hello));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_first_sync_keeps_every_record_and_the_next_fetches_none() {
        let root = scratch("first");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[
            (A, b"a"),
            (B, b"bb"),
            (RETAIL, b"replaced"),
            (LAND, b"new land"),
        ]);
        let job = job(&root, &store, &server);
        assert_eq!(current_folder(&job.root), None);
        // Nothing is laid from a folder that keeps nothing.
        assert!(!lay(store.clone(), &job.root, &job.base).has_published());

        let mut batches = 0;
        let (events, outcome) = run(&job, |laid| {
            batches += 1;
            assert!(laid.has_published());
        });
        assert_eq!(
            events.first(),
            Some(&Event::Planned {
                fetch: 4,
                bytes: 1 + 2 + 8 + 8,
                kept: 0,
                dropped: 0
            })
        );
        assert!(batches >= 1);
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 4,
                dropped: 0,
                failed: 0
            }
        );
        assert_eq!(server.records_asked(), 4);
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(A)).unwrap(), b"a");
        assert_eq!(laid.read_portal(DataId(B)).unwrap(), b"bb");
        assert_eq!(laid.read_portal(DataId(RETAIL)).unwrap(), b"replaced");
        assert_eq!(laid.read_cell(DataId(LAND)).unwrap(), b"new land");
        assert_eq!(
            laid.portal()
                .entry(DataId(A))
                .map(|e| (e.version(), e.iteration)),
            Some((2, 2079))
        );
        // The installed files were never written.
        assert_eq!(store.read_portal(DataId(RETAIL)).unwrap(), b"retail");

        let (events, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!((events, outcome), (Vec::new(), Outcome::UpToDate));
        assert_eq!(server.records_asked(), 0);

        // A folder filed by another rule is looked over record by record, and is found whole.
        let filed = current_folder(&job.root).unwrap().join(FILING_FILE);
        std::fs::write(&filed, "1 another way\n").unwrap();
        let (events, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!(
            events,
            [Event::Planned {
                fetch: 0,
                bytes: 0,
                kept: 4,
                dropped: 0
            }]
        );
        assert_eq!(outcome, Outcome::UpToDate);
        assert_eq!(server.records_asked(), 0);
        assert_eq!(
            std::fs::read_to_string(&filed).unwrap(),
            filing(&bases(&store))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn changed_and_dropped_records_go_into_the_next_generation() {
        let root = scratch("changed");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a"), (B, b"bb"), (RETAIL, b"replaced")]);
        let job = job(&root, &store, &server);
        run(&job, |_| {});
        let first = current_folder(&job.root).unwrap();
        let reader = lay(store.clone(), &job.root, &job.base);
        server.records_asked();

        server.publish(&[(A, b"a, changed"), (B, b"bb"), (C, b"ccc")]);
        let mut seen = Vec::new();
        let (events, outcome) = run(&job, |laid| {
            seen.push((
                laid.read_portal(DataId(A)).unwrap(),
                laid.read_portal(DataId(RETAIL)).unwrap(),
                laid.read_portal(DataId(C)).ok(),
            ));
        });
        assert_eq!(
            events.first(),
            Some(&Event::Planned {
                fetch: 2,
                bytes: 10 + 3,
                kept: 1,
                dropped: 1
            })
        );
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 2,
                dropped: 1,
                failed: 0
            }
        );
        assert_eq!(server.records_asked(), 2);
        // The changed and the dropped record land together, before the new one.
        assert_eq!(
            seen.first(),
            Some(&(b"a, changed".to_vec(), b"retail".to_vec(), None))
        );
        assert_eq!(
            seen.last(),
            Some(&(
                b"a, changed".to_vec(),
                b"retail".to_vec(),
                Some(b"ccc".to_vec())
            ))
        );
        let second = current_folder(&job.root).unwrap();
        assert_ne!(first, second);
        // A reader of the old generation was never written under.
        assert_eq!(reader.read_portal(DataId(B)).unwrap(), b"bb");

        let (_, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!(outcome, Outcome::UpToDate);
        assert!(!first.exists(), "the old generation is cleared");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_record_that_is_not_the_one_named_is_left_out_and_fetched_again() {
        let root = scratch("damaged");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a"), (B, b"bb"), (C, b"ccc")]);
        let good = server.pages.lock().unwrap()[&Server::base().record_url(B)].clone();
        let mut bad = good.clone();
        *bad.last_mut().unwrap() ^= 0xFF;
        server.set(Server::base().record_url(B), bad);
        let job = job(&root, &store, &server);

        let (_, outcome) = run(&job, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 2,
                dropped: 0,
                failed: 1
            }
        );
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(A)).unwrap(), b"a");
        assert!(laid.read_portal(DataId(B)).is_err());
        server.records_asked();

        // The folder says what it holds by its records, with no copy of the manifest to go by.
        server.set(Server::base().record_url(B), good);
        let (events, outcome) = run(&job, |_| {});
        assert_eq!(
            events.first(),
            Some(&Event::Planned {
                fetch: 1,
                bytes: 2,
                kept: 2,
                dropped: 0
            })
        );
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 1,
                dropped: 0,
                failed: 0
            }
        );
        assert_eq!(server.records_asked(), 1);
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(B)).unwrap(), b"bb");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_record_no_container_takes_is_left_out_and_the_rest_are_kept() {
        let root = scratch("untakable");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        // No bytes, no version in its line, and no version in its header alone.
        server.publish_versions(&[
            (A, 2, 2, b"a"),
            (B, 2, 2, b""),
            (C, 0, 0, b"ccc"),
            (LAND, 2, 0, b"new land"),
        ]);
        let job = job(&root, &store, &server);

        let (events, outcome) = run(&job, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 1,
                dropped: 0,
                failed: 0
            }
        );
        assert_eq!(
            events.first(),
            Some(&Event::Planned {
                fetch: 2,
                bytes: 1 + 8,
                kept: 0,
                dropped: 0
            })
        );
        assert_eq!(server.records_asked(), 2);
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(A)).unwrap(), b"a");
        assert!(laid.read_portal(DataId(B)).is_err());
        assert!(laid.read_portal(DataId(C)).is_err());
        assert_eq!(laid.read_cell(DataId(LAND)).unwrap(), b"retail land");

        // The next session has nothing to ask for.
        let (_, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!(outcome, Outcome::UpToDate);
        assert_eq!(server.records_asked(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_kept_container_that_cannot_be_read_is_fetched_afresh_once() {
        let root = scratch("unreadable");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a"), (B, b"bb")]);
        let job = job(&root, &store, &server);
        run(&job, |_| {});
        server.records_asked();

        let kept = current_folder(&job.root).unwrap();
        let container = kept.join(pyreal_dat::overlay::container_name(ModernDat::Portal));
        std::fs::write(&container, b"not a container").unwrap();
        assert!(!lay(store.clone(), &job.root, &job.base).has_published());

        // The manifest is the one the folder was brought up to, and the folder is still no use.
        let (_, outcome) = run(&job, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 2,
                dropped: 0,
                failed: 0
            }
        );
        assert_eq!(server.records_asked(), 2);
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(A)).unwrap(), b"a");
        assert_eq!(laid.read_portal(DataId(B)).unwrap(), b"bb");

        let (_, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!(outcome, Outcome::UpToDate);
        assert_eq!(server.records_asked(), 0);
        assert!(
            !kept.exists(),
            "the generation that could not be read is cleared"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_kept_container_left_half_written_is_fetched_afresh_once() {
        use std::io::{Seek, SeekFrom, Write};
        let root = scratch("half-written");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a")]);
        let job = job(&root, &store, &server);
        run(&job, |_| {});
        server.records_asked();

        // A client that died in the middle of a write leaves the container's journal open: the
        // container still reads, and no writer opens it.
        let kept = current_folder(&job.root).unwrap();
        let container = kept.join(pyreal_dat::overlay::container_name(ModernDat::Portal));
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .open(&container)
            .unwrap();
        f.seek(SeekFrom::Start(0x100)).unwrap();
        f.write_all(&[1]).unwrap();
        drop(f);
        let reader = lay(store.clone(), &job.root, &job.base);
        assert_eq!(reader.read_portal(DataId(A)).unwrap(), b"a");

        server.publish(&[(A, b"a"), (B, b"bb")]);
        let (_, outcome) = run(&job, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 2,
                dropped: 0,
                failed: 0
            }
        );
        // Each record once: the fault is found before any is asked for.
        assert_eq!(server.records_asked(), 2);
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(A)).unwrap(), b"a");
        assert_eq!(laid.read_portal(DataId(B)).unwrap(), b"bb");
        // A reader of the half-written generation was never written under.
        assert_eq!(reader.read_portal(DataId(A)).unwrap(), b"a");

        let (_, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!(outcome, Outcome::UpToDate);
        assert_eq!(server.records_asked(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_kept_record_whose_blocks_are_broken_has_the_folder_fetched_afresh_once() {
        use std::io::{Seek, SeekFrom, Write};
        let root = scratch("broken-blocks");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a"), (B, b"bb")]);
        let job = job(&root, &store, &server);
        run(&job, |_| {});
        server.records_asked();

        // The record's first block names a next block outside the file. The container still
        // opens, for reading and for writing; replacing the record walks the chain and fails.
        let kept = current_folder(&job.root).unwrap();
        let dir = OverlayDir::new(&kept).unwrap();
        let at = dir
            .open(ModernDat::Portal)
            .unwrap()
            .base_entry(DataId(A))
            .unwrap()
            .offset;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .open(dir.container(ModernDat::Portal))
            .unwrap();
        f.seek(SeekFrom::Start(u64::from(at))).unwrap();
        f.write_all(&0x7FFF_FF00u32.to_le_bytes()).unwrap();
        drop(f);

        server.publish(&[(A, b"a, changed"), (B, b"bb")]);
        let (_, outcome) = run(&job, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 2,
                dropped: 0,
                failed: 0
            }
        );
        // The changed record, then both afresh, and no more.
        assert_eq!(server.records_asked(), 3);
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(A)).unwrap(), b"a, changed");
        assert_eq!(laid.read_portal(DataId(B)).unwrap(), b"bb");

        let (_, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!(outcome, Outcome::UpToDate);
        assert_eq!(server.records_asked(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_container_over_a_file_the_world_no_longer_reads_is_dropped() {
        let root = scratch("stray");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a"), (B, b"bb")]);
        let job = job(&root, &store, &server);
        run(&job, |_| {});
        server.records_asked();

        // As a session that read the high-resolution file leaves it for one that does not.
        let kept = current_folder(&job.root).unwrap();
        let name = pyreal_dat::overlay::container_name;
        std::fs::copy(
            kept.join(name(ModernDat::Portal)),
            kept.join(name(ModernDat::HighRes)),
        )
        .unwrap();
        std::fs::write(kept.join(FILING_FILE), "2 with the high-resolution file\n").unwrap();

        let (_, outcome) = run(&job, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 0,
                dropped: 2,
                failed: 0
            }
        );
        assert_eq!(server.records_asked(), 0);
        let now = current_folder(&job.root).unwrap();
        assert!(!now.join(name(ModernDat::HighRes)).exists());
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(B)).unwrap(), b"bb");

        let (_, outcome) = run(&job, |_| panic!("nothing lands"));
        assert_eq!(outcome, Outcome::UpToDate);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_second_sync_of_a_folder_waits_for_the_first_and_finds_its_records_kept() {
        let root = scratch("two-writers");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a"), (B, b"bb"), (C, b"ccc")]);
        let job = job(&root, &store, &server);
        let (open, asked) = (Arc::default(), Arc::default());
        let first = gated(&job, &open, &asked);

        // One client is in the middle of its first download when another logs in.
        let mut one = Syncing::start(first.clone(), Duration::ZERO).unwrap();
        planned(&mut one);
        let mut two = Syncing::start(job.clone(), Duration::ZERO).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(two.poll(), None, "the second writes while the first does");

        open.store(true, Ordering::Relaxed);
        let (_, outcome) = finish(&first, one, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 3,
                dropped: 0,
                failed: 0
            }
        );
        let (events, outcome) = finish(&job, two, |_| panic!("nothing lands"));
        assert_eq!((events, outcome), (Vec::new(), Outcome::UpToDate));
        assert_eq!(server.records_asked(), 3);
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(C)).unwrap(), b"ccc");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_stopped_sync_asks_for_no_more_and_the_next_one_keeps_what_it_wrote() {
        let root = scratch("stopped");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        let ids: Vec<(u32, &[u8])> = (0..120u32).map(|i| (A + i, &b"x"[..])).collect();
        server.publish(&ids);
        let job = job(&root, &store, &server);
        let (open, asked): (_, Arc<AtomicU64>) = (Arc::default(), Arc::default());

        // A session ends in the middle of its download, long before a batch is due, and the
        // next begins at once.
        let mut one = Syncing::start(gated(&job, &open, &asked), Duration::from_secs(60)).unwrap();
        planned(&mut one);
        drop(one);
        open.store(true, Ordering::Relaxed);
        let (events, outcome) = run(&job, |_| {});
        let by_first = asked.load(Ordering::Relaxed);
        assert!(
            by_first <= 2 * WORKERS as u64,
            "the stopped sync asked for {by_first} records"
        );
        let Some(Event::Planned { fetch, kept, .. }) = events.first() else {
            panic!("the stopped sync left the folder called whole: {events:?} {outcome:?}");
        };
        assert_eq!(fetch + kept, 120);
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: *fetch,
                dropped: 0,
                failed: 0
            }
        );
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(A + 119)).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_manifest_that_is_refused_or_a_server_that_is_down_keeps_what_is_kept() {
        let root = scratch("refused");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a")]);
        let job = job(&root, &store, &server);
        run(&job, |_| {});

        server.set(
            Server::base().manifest_url(),
            b"AC-OVERLAY 1\n0600F000 2 2079 1 ".to_vec(),
        );
        let (events, outcome) = run(&job, |_| panic!("nothing lands"));
        assert!(events.is_empty());
        assert!(
            matches!(&outcome, Outcome::Failed(why) if why.contains("refused")),
            "{outcome:?}"
        );
        server.pages.lock().unwrap().clear();
        let (_, outcome) = run(&job, |_| panic!("nothing lands"));
        assert!(
            matches!(&outcome, Outcome::Failed(why) if why.contains("404")),
            "{outcome:?}"
        );
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(A)).unwrap(), b"a");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn records_that_keep_failing_end_the_sync() {
        let root = scratch("failing");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        let ids: Vec<(u32, &[u8])> = (0..500u32).map(|i| (A + i, &b"x"[..])).collect();
        server.publish(&ids);
        let manifest = server.pages.lock().unwrap()[&Server::base().manifest_url()].clone();
        server.pages.lock().unwrap().clear();
        server.set(Server::base().manifest_url(), manifest);
        let job = job(&root, &store, &server);

        let (_, outcome) = run(&job, |_| panic!("nothing lands"));
        assert!(
            matches!(&outcome, Outcome::Failed(why) if why.contains("in a row")),
            "{outcome:?}"
        );
        // The few being fetched and those waiting to be handed over, and no more.
        assert!(server.records_asked() < 100, "the rest were not asked for");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn records_kept_over_other_files_are_fetched_afresh() {
        let root = scratch("other-files");
        let store = world_files(&root.join("base"), b"retail");
        let server = Arc::new(Server::default());
        server.publish(&[(A, b"a"), (B, b"bb")]);
        run(&job(&root, &store, &server), |_| {});
        server.records_asked();

        let other = world_files(&root.join("other"), b"another retail picture");
        let job = job(&root, &other, &server);
        // What was kept does not lie over these files.
        assert!(!lay(other.clone(), &job.root, &job.base).has_published());
        let (_, outcome) = run(&job, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 2,
                dropped: 0,
                failed: 0
            }
        );
        assert_eq!(server.records_asked(), 2);
        let laid = lay(other, &job.root, &job.base);
        assert_eq!(laid.read_portal(DataId(B)).unwrap(), b"bb");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_landblock_or_cell_whose_id_a_typed_record_could_have_goes_in_the_cell_file() {
        let root = scratch("columns");
        let store = world_files(&root.join("base"), b"retail");
        let bases = bases(&store);
        let at = |id: u32| home(&store, &bases, id);
        // Held by the cell file, in a column a language type's ids cover.
        assert_eq!(at(FONT_COLUMN_LAND), Some(ModernDat::Cell));
        // Held by no file: a landblock's info, a landblock and a cell, off row 00.
        assert_eq!(at(0x40BF_FFFE), Some(ModernDat::Cell));
        assert_eq!(at(0x41C8_FFFF), Some(ModernDat::Cell));
        assert_eq!(at(0x78B2_0100), Some(ModernDat::Cell));
        assert_eq!(at(0xA9B4_0100), Some(ModernDat::Cell));
        // Portal and language ids, held or new.
        assert_eq!(at(RETAIL), Some(ModernDat::Portal));
        assert_eq!(at(A), Some(ModernDat::Portal));
        assert_eq!(at(0x0100_F000), Some(ModernDat::Portal));
        assert_eq!(at(0x2300_0005), Some(ModernDat::Local));
        assert_eq!(at(0x4000_0010), Some(ModernDat::Portal));
        // No record has these ids.
        assert_eq!(at(0xA9B4_0001), None);

        // And such a landblock is read back from the cell file.
        let server = Arc::new(Server::default());
        server.publish(&[(FONT_COLUMN_LAND, b"new land"), (0x41C8_0100, b"a room")]);
        let job = job(&root, &store, &server);
        let (_, outcome) = run(&job, |_| {});
        assert_eq!(
            outcome,
            Outcome::Synced {
                fetched: 2,
                dropped: 0,
                failed: 0
            }
        );
        let laid = lay(store.clone(), &job.root, &job.base);
        assert_eq!(
            laid.read_cell(DataId(FONT_COLUMN_LAND)).unwrap(),
            b"new land"
        );
        assert_eq!(laid.read_cell(DataId(0x41C8_0100)).unwrap(), b"a room");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn two_game_addresses_naming_one_base_share_a_folder() {
        let a = Base::parse("https://Files.example.org/overlay/").unwrap();
        let b = Base::parse("https://files.example.org:443/overlay").unwrap();
        assert_eq!(folder_name(&a), folder_name(&b));
        assert!(folder_name(&a).starts_with("files.example.org-"));
        assert_ne!(
            folder_name(&a),
            folder_name(&Base::parse("https://files.example.org/other").unwrap())
        );
    }
}
