//! The client cache's DDD (dynamic data download) half: receive, validate, and store a dat patch.
//!
//! The writer is `pyreal_dat::write::DatWriter`; this is the protocol on top of it.
//! `pyreal_client_net::client_session` decodes the five messages and hands them over as
//! [`pyreal_client_net::client_session::DddEvent`]; [`crate::app::App`] routes each one here.
//!
//! # The native state machine
//!
//! One switch on the leading opcode dispatches every blob on queue 5
//! (the client-cache queue). The switch covers
//! `0xF7E2 .. 0xF7EB` (ten cases, indexed by `et - 0xF7E2`):
//!
//! | opcode | name | dispatch behavior |
//! |---|---|---|
//! | `0xF7E2` | `DDD_DataMessage` | deserialize; during interrogation track the early resource and compressed size, queue its save, then report data downloaded |
//! | `0xF7E4` | `DDD_ErrorMessage` | Fail the outstanding asynchronous get. **Nothing is written.** |
//! | `0xF7E5` | `DDD_InterrogationMessage` | answer with `0xF7E6` |
//! | `0xF7E7` | `DDD_BeginDDDMessage` | enter patching state, retain missing iterations, report expected bytes minus early saves |
//! | `0xF7EA` | `DDD_OnEndDDD` | finish the patch |
//! | `0xF7EB` | `DDD_EndDDDMessage` | report patching pending — "wait", *not* "end" |
//!
//! `0xF7E3 DDD_RequestDataMessage` is **not** part of this exchange at all. Its only producer is
//! the asynchronous-cache hook for "the disk controller
//! does not have this object" — a run-time cache miss, which is why ACE registers its handler on
//! `SessionState.WorldConnected` and answers only `LandBlock`, `LandBlockInfo` and `EnvCell`.
//! [`pyreal_client_net::client_session::Session::request_ddd_data`] is that producer; see `request_message`.
//!
//! # What a patch does to the dat
//!
//! Asynchronous message saving queues a save request. The cache worker builds the disk entry
//! from the request and calls the data writer. The field mapping, checked against retail: the
//! version is shifted left 16 bits into the entry's flag word, the resource id becomes the entry's
//! id, and the iteration becomes the entry's iteration. The worker also passes the save flags and
//! cache payload.
//!
//! The message's compressed flag selects save flags `0xC` when set and `1` otherwise. The writer switches on
//! `flags & 7`, so that is **case 4 (decompress) or case 1 (store as-is)** — never case 2 or 3, the
//! compressing ones. A patched record therefore lands uncompressed, exactly like every one of
//! the 887,455 records already in the retail files.
//!
//! # Where a patch goes: the world's overlay
//!
//! **A deliberate divergence from retail** (client divergence CD-031). Retail saves every record
//! into its own data files. This client never writes the files a player installed: every record,
//! purge and iteration a server sends goes into that world's overlay folder
//! ([`pyreal_dat::overlay`]), one container per file, and the world is read through the overlay
//! laid over the locked files. A purge is a tombstone there, not a deletion: a landblock purge
//! hides the whole landblock family, a record purge one record. The iterations the client reports
//! are the locked files' and the overlay's together, so a server's ordinary patch logic carries an
//! overlay's revisions as it would retail's.
//!
//! **The overlay extension.** With a server that knows it (Empyrean), the client receives the
//! world's overlay manifest (`0xF7EC`) before the patch: the world's name, the base each file's
//! overlay was made against, and every record's SHA-256 and every deletion. The client refuses an
//! overlay made against another base, a world on its blocklist, and a folder holding another
//! world's overlay, and it refuses any record whose bytes are not the ones the manifest names; a
//! refused world is not played ([`crate::world_overlay`]). A run that keeps a folder for each world
//! at its server answers with the lists of the world the server served last and names it; a world
//! that names itself as another is written in its own folder from then on, and the server asks
//! again, so the answer it patches from is that world's.
//! Without the extension (a stock ACE server) the patch is retail's, into the overlay all the same.
//!
//! # The safety rails that are not native's
//!
//! All deliberate, all reported rather than silent:
//!
//! 1. The locked files are never opened for writing; the patch's only writer is the overlay's.
//!    `DatWriter::open` also refuses any path in a directory declared read-only with
//!    `pyreal_dat::protect_install`, which the client and headless binaries declare their data
//!    folders to be.
//! 2. A record's `DataID` must route to the dat file the message names it for — a portal id
//!    offered for the language dat is refused. Native checks nothing: the save is handed the
//!    disk controller the qualified id selects and stores whatever it is given.
//! 3. A compressed flag byte that is neither 0 nor 1 is refused. That one *is* native, in a
//!    roundabout way: archive decoding raises an error for any other value, and the per-frame
//!    update's guard, which saves only while flag bit 2 is clear, then skips the save *and* the
//!    notify.
//! 4. The overlay's own records (`0xFFFF0002` tombstones, `0xFFFF0003` manifest) are never taken
//!    from the wire.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pyreal_dat::overlay::{OverlayDir, OverlayError, OverlayWriter};
use pyreal_dat::write::SaveOutcome;
use pyreal_dat::{DatError, DatFile, DatKind, RetailDatStore};
use pyreal_primitives::DataId;
use pyreal_protocol::admin::{
    DddBeginDdd, DddData, DddDataPart, DddError, DddOverlayManifest, DddRequestData,
};

use crate::world_overlay::Refusal;

/// The `0xFFFF0000` mask used for a type-1 purge, which removes the whole landblock
/// family containing the named record.
pub const LANDBLOCK_MASK: u32 = 0xFFFF_0000;

/// Which of the four containers a message's dat-file type and id pair names: the retail file
/// itself.
pub use pyreal_dat::ModernDat as DatTarget;

/// `DDDManager.HiFi_String_As_Int` — the four bytes of `"HiFi"` read as a little-endian int.
pub const HIFI: u32 = u32::from_le_bytes(*b"HiFi");

/// The file a wire `(type, id)` pair names, or `None` for a pair no dat file answers to.
///
/// The pairs are `MasterDBMap`'s and are the same on both sides of the wire: ACE's
/// `GameMessageDDDDataMessage` writes exactly these
/// (ACE's `Source/ACE.Server/Network/GameMessages/Messages/GameMessageDDDDataMessage.cs`),
/// and `DDDHandler.DDD_InterrogationResponse` reads them back the same way: `(0, 1)` is
/// `client_portal.dat`, `(1, 2)` `client_cell_1.dat`, `(1, 3)` `client_local_English.dat` and
/// `("HiFi", 1)` `client_highres.dat`.
#[must_use]
pub fn target_from_wire(dat_file_type: u32, dat_file_id: u32) -> Option<DatTarget> {
    match (dat_file_type, dat_file_id) {
        (0, 1) => Some(DatTarget::Portal),
        (1, 2) => Some(DatTarget::Cell),
        (1, 3) => Some(DatTarget::Local),
        (HIFI, 1) => Some(DatTarget::HighRes),
        _ => None,
    }
}

/// Why a `DDD_DataMessage` was not written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DddRefusal {
    /// The revision's `(dat_file_type, dat_file_id)` names no file this client has open. Native
    /// skips the revision entirely (the begin-request worker accepts only file types below 4).
    UnknownDatFile {
        dat_file_type: u32,
        dat_file_id: u32,
    },
    /// Cache-record deserialization windows exactly `data_size` bytes *including*
    /// the size dword, so the payload that follows must be `data_size - 4` long. Anything else and
    /// reading the payload fails, the archive error latch trips, and the per-frame update drops
    /// the message.
    BadLength { declared: u32, actual: usize },
    /// Object serialization accepts only 0 or 1.
    BadCompressedFlag(u8),
    /// Saving a data record refuses version 0 outright.
    ZeroVersion,
    /// The directory entry's version field is 16 bits; retail carries 1, 2 or 3.
    VersionTooLarge(u32),
    /// A safety rail, not native: the id does not belong in the file the message named.
    WrongDatFile {
        id: u32,
        named: DatTarget,
        belongs: Option<DatKind>,
    },
    /// Disk decompression answered false.
    Decompress(String),
    /// One of the overlay's own records, which no server may send.
    ReservedId(u32),
    /// The record's bytes are not the ones the world's overlay manifest names.
    HashMismatch { id: u32 },
    /// The world's overlay was refused (blocked, made against another base, another world's
    /// folder, or no overlay folder at all), so nothing of this world is written.
    OverlayRefused(String),
    /// `DatWriter::save` refused or failed — including [`DatError::RetailDatRefused`], which is
    /// what a normal run gets for every record.
    Write(String),
    /// The disk the overlay is on is full.
    DiskFull,
    /// A compressed record declares more bytes than any record holds.
    TooLarge(usize),
    /// The run keeps no overlay folder for the world's records.
    NoFolder,
}

impl DddRefusal {
    /// What a refusal during the data patch ends the patch with; `None` for a record the patch
    /// does not wait on or a world already refused.
    fn ends_patch(&self) -> Option<Refusal> {
        Some(match self {
            Self::HashMismatch { .. } => Refusal::BadRecord,
            Self::WrongDatFile { .. } => Refusal::OtherFiles,
            Self::Write(_) => Refusal::NotSaved { disk_full: false },
            Self::DiskFull => Refusal::NotSaved { disk_full: true },
            Self::TooLarge(_) => Refusal::RecordTooLarge,
            Self::NoFolder => Refusal::NoFolder,
            Self::BadLength { .. }
            | Self::BadCompressedFlag(_)
            | Self::ZeroVersion
            | Self::VersionTooLarge(_)
            | Self::Decompress(_)
            | Self::ReservedId(_) => Refusal::UnreadableRecord,
            Self::UnknownDatFile { .. } | Self::OverlayRefused(_) => return None,
        })
    }

    /// A failed save: a full disk said so, anything else as the error has it.
    fn from_write(e: &DatError) -> Self {
        match e {
            DatError::Io(io) if io.kind() == std::io::ErrorKind::StorageFull => Self::DiskFull,
            e => Self::Write(e.to_string()),
        }
    }
}

impl std::fmt::Display for DddRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownDatFile {
                dat_file_type,
                dat_file_id,
            } => {
                write!(
                    f,
                    "no dat file is open for ({dat_file_type:#X}, {dat_file_id})"
                )
            }
            Self::BadLength { declared, actual } => write!(
                f,
                "the record declares {declared} bytes (payload {}) and carries {actual}",
                declared.saturating_sub(4)
            ),
            Self::BadCompressedFlag(b) => write!(f, "the compressed flag is {b}, not 0 or 1"),
            Self::ZeroVersion => {
                write!(f, "the record has version 0, which the dat writer refuses")
            }
            Self::VersionTooLarge(v) => write!(
                f,
                "version {v} does not fit the directory entry's version field"
            ),
            Self::WrongDatFile { id, named, belongs } => {
                write!(
                    f,
                    "{id:#010X} belongs in {belongs:?}, not in {}",
                    named.file_name()
                )
            }
            Self::ReservedId(id) => write!(f, "{id:#010X} is one of the overlay's own records"),
            Self::HashMismatch { id } => write!(
                f,
                "{id:#010X} is not the record the world's overlay manifest names"
            ),
            Self::OverlayRefused(why) => write!(f, "the world's overlay is refused: {why}"),
            Self::Decompress(e) | Self::Write(e) => write!(f, "{e}"),
            Self::DiskFull => write!(f, "the disk is full"),
            Self::TooLarge(n) => write!(f, "the record declares {n} bytes, more than any record"),
            Self::NoFolder => write!(f, "there is no overlay folder for this world"),
        }
    }
}

/// What [`DddPatcher::on_data`] did with one `DDD_DataMessage`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DataOutcome {
    /// The record is in the dat. `bytes` is the wire payload length: the compressed size
    /// reported by the data message to the DDD event notification.
    Applied {
        id: DataId,
        target: DatTarget,
        bytes: usize,
        save: SaveOutcome,
    },
    /// The save's never-downgrade rule fired: the stored iteration is newer. Native reports this
    /// as **success**, and so does this.
    RefusedOlderIteration { id: DataId, target: DatTarget },
    /// The server sent the file's iteration list (`0xFFFF0001`) as one of the revision's
    /// downloads. It counts as delivered and its bytes are not written: the list this client
    /// keeps is its own, added to as each revision completes. Native saves the server's copy and
    /// then writes its own list over it when the revision completes; keeping the server's bytes
    /// out means an interrupted patch cannot leave the file claiming iterations it never
    /// received.
    IterationListKept { target: DatTarget },
    /// Nothing was written.
    Refused(DddRefusal),
}

impl DataOutcome {
    /// Did the dat change?
    #[must_use]
    pub fn wrote(&self) -> bool {
        matches!(self, Self::Applied { .. })
    }
}

/// The name misspells "Received" exactly as the original does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DddPhase {
    /// Nothing has happened yet.
    Idle,
    /// `0xF7E5` arrived and `0xF7E6` went back. Records that arrive now are *early saves*.
    InterrogationReceved,
    /// `0xF7E7` arrived; the missing-iterations list is populated.
    Patching,
    /// The client has sent its own `0xF7EA`.
    EndSent,
    /// Patching is over.
    RunTime,
}

/// What the caller must do after handing an event over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DddAction {
    /// Send `0xF7EA DDD_OnEndDDD`. Retiring the last pending download does this when
    /// the pending-downloads list empties, and begin-request completion does
    /// it when there was nothing to download in the first place.
    pub send_end: bool,
}

/// One revision the server says this client is missing.
#[derive(Debug, Clone)]
struct Revision {
    target: DatTarget,
    iteration: u32,
    /// How many of `IDsToDownload` have not landed yet.
    outstanding: usize,
    /// Set once the iteration has been added to the file's `0xFFFF0001` set.
    recorded: bool,
    /// This revision's purges could not be performed, so its iteration must **not** be recorded
    /// however many downloads land. The iteration set is what the server reads next login to
    /// decide what to send, so recording an iteration whose purges never happened would tell it a
    /// revision landed that did not, and it would never offer the revision again.
    ///
    /// It is set only when a purge fails -- which in a normal run is every one of them, because
    /// `DatWriter::open` refuses the retail client directory outright.
    blocked: bool,
    /// The ids the revision's own purges named, which the manifest's deletions do not write again.
    purged: Vec<u32>,
    /// Set once the manifest's deletions of this revision are written: at `0xF7E7` when the
    /// manifest came first, else when it comes.
    deletions_taken: bool,
}

/// What the whole exchange did, for the log line and for the caller's invalidation decision.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DddSummary {
    /// Records written.
    pub applied: u32,
    /// Records refused, for any reason.
    pub refused: u32,
    /// Records the server's iteration rule made a no-op.
    pub stale: u32,
    /// Files whose bytes changed. Empty means no invalidation is needed at all.
    pub changed: Vec<DatTarget>,
    /// Downloads the server promised in `0xF7E7` and never sent.
    pub still_pending: usize,
}

impl DddSummary {
    /// Is there anything for a reader to re-read?
    #[must_use]
    pub fn changed_anything(&self) -> bool {
        !self.changed.is_empty()
    }
}

/// Where a world's patch is written: its overlay folder, over the files the world reads.
#[derive(Debug, Clone)]
pub struct OverlayTarget {
    dir: OverlayDir,
    /// Each file the world reads, as it is on disk, and its name: what that file's overlay
    /// container is made against.
    bases: BTreeMap<DatTarget, (DatFile, String)>,
    /// The world the overlay belongs to: the manifest's name for it, else the folder's, else the
    /// name the client knows the server by.
    world_key: String,
    /// The server's folder, which keeps a folder for each world the server serves, and the name
    /// the client knows the server by (the name of a world that names none); `None` when the run
    /// keeps the one folder `dir`.
    each_world: Option<(PathBuf, String)>,
}

impl OverlayTarget {
    /// The overlay folder `dir` over the files `store` reads, for the world `world_key` (the
    /// folder's own world when it already holds an overlay).
    #[must_use]
    pub fn new(dir: OverlayDir, store: &RetailDatStore, world_key: &str) -> Self {
        let world_key = dir.world_key().unwrap_or_else(|| world_key.to_owned());
        let mut me = Self {
            dir,
            bases: BTreeMap::new(),
            world_key,
            each_world: None,
        };
        me.set_bases(store);
        me
    }

    /// This target as one world's folder in the server's folder `root`, which holds a folder for
    /// each world the server serves: `world` is the world this folder is for (its own name for it
    /// when it holds an overlay already), and `address` the name of a world that names none. When
    /// the server names another world, that world's folder takes this one's place.
    #[must_use]
    pub fn for_each_world_in(mut self, root: &Path, address: &str, world: &str) -> Self {
        if self.dir.world_key().is_none() {
            world.clone_into(&mut self.world_key);
        }
        self.each_world = Some((root.to_path_buf(), address.to_owned()));
        self
    }

    /// The overlay folder `dir` over the given base files, for the world `world_key`.
    #[must_use]
    pub fn with_bases(
        dir: OverlayDir,
        bases: impl IntoIterator<Item = (DatTarget, DatFile)>,
        world_key: &str,
    ) -> Self {
        let world_key = dir.world_key().unwrap_or_else(|| world_key.to_owned());
        let bases = bases
            .into_iter()
            .map(|(t, f)| {
                let name = f
                    .path()
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (t, (f.base(), name))
            })
            .collect();
        Self {
            dir,
            bases,
            world_key,
            each_world: None,
        }
    }

    /// Read the base files again from `store` (after it was reopened, or the high-resolution
    /// file was granted).
    pub fn set_bases(&mut self, store: &RetailDatStore) {
        self.bases.clear();
        for t in DatTarget::ALL {
            if let Some(f) = store.target_file(t) {
                let name = f
                    .path()
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.bases.insert(t, (f.base(), name));
            }
        }
    }

    #[must_use]
    pub fn dir(&self) -> &OverlayDir {
        &self.dir
    }

    #[must_use]
    pub fn world_key(&self) -> &str {
        &self.world_key
    }

    /// The base file `target` names, as it is on disk.
    #[must_use]
    pub fn base(&self, target: DatTarget) -> Option<&DatFile> {
        self.bases.get(&target).map(|(f, _)| f)
    }
}

/// The client cache's DDD state, its writers, and the bookkeeping the protocol needs.
///
/// One per client. Holds an overlay writer per file it has actually had to write to, opened
/// lazily — so a session with no patch never opens a container for writing at all, and the common
/// case costs nothing.
#[derive(Debug)]
pub struct DddPatcher {
    target: Option<OverlayTarget>,
    /// Why this world's overlay is refused, when it is: nothing is written and the patch ends at
    /// once. The log's words, then the player's.
    overlay_refused: Option<String>,
    overlay_refusal: Option<Refusal>,
    /// The record hashes the world's overlay manifest names, by file and id.
    expected: BTreeMap<(DatTarget, u32), [u8; 32]>,
    /// The single-record deletions the manifest names, by file and revision.
    manifest_tombstones: BTreeMap<(DatTarget, u32), Vec<(u32, u32)>>,
    /// The world keys whose overlays the player refuses.
    blocklist: BTreeSet<String>,
    /// The overlay containers this patcher made, which a refusal takes away again: they hold only
    /// what this session wrote.
    created: BTreeSet<DatTarget>,
    /// The records written before the manifest arrived (they may come ahead of it), checked
    /// against it when it does.
    unchecked: Vec<(DatTarget, u32)>,
    /// Whether the manifest has arrived.
    manifest_seen: bool,
    /// The world has named itself without its files since the server's question: its manifest is
    /// still to come with the patch.
    manifest_due: bool,
    /// The parts of a manifest sent in parts that have arrived, by index, until all of them have.
    manifest_parts: BTreeMap<u32, DddOverlayManifest>,
    /// The parts of each record sent in parts that have arrived, by the record's file and id,
    /// until all of its parts have.
    record_parts: BTreeMap<(u32, u32, u32), RecordParts>,
    /// Nothing is pending, and the `0xF7EA` waits for the manifest: one that is due, or the rest
    /// of one sent in parts.
    end_held: bool,
    /// When, by the caller's clock, the `0xF7EA` was first seen waiting since the last part came
    /// in ([`Self::end_if_parts_stall`]).
    end_held_since: Option<std::time::Duration>,
    /// When, by the caller's clock, the last part of the manifest to come in was first seen here
    /// ([`Self::parts_quiet_for`]).
    parts_quiet_since: Option<std::time::Duration>,
    /// The manifest comes in parts: at least one has come in, whether or not all have.
    parts_came: bool,
    /// The files a manifest that came after the patch's end wrote deletions to, for the caller to
    /// read again.
    late_changed: BTreeSet<DatTarget>,
    /// The world whose iteration lists the last answer to the server's question carried, when it
    /// named one.
    answered: Option<String>,
    /// The folder changed to the world's own when the world named itself, for the caller to lay
    /// over the files.
    switched: bool,
    /// The world named itself as another than the one the answer carried, and the server is to
    /// ask again.
    asked_again: bool,
    /// The set of files the world's overlay was made over, when that world asks again and they
    /// are not the files open: the caller opens them before the answer.
    rebase: Option<pyreal_dat::ContainerEra>,
    /// The files whose overlay carries the world's own iteration list, by the manifest: their
    /// records are the world's whatever iteration the base has of them.
    exact: BTreeSet<DatTarget>,
    phase: DddPhase,
    writers: BTreeMap<DatTarget, OverlayWriter>,
    /// The missing iterations.
    revisions: Vec<Revision>,
    /// The pending downloads, keyed the way the wire keys it: the id, per file. Native's key is the
    /// whole `QualifiedDataID`, but the id serializer shows the type is **derived locally**
    /// and never sent, so the id is the whole of the wire key.
    pending: BTreeMap<(DatTarget, u32), Vec<usize>>,
    /// The early saves — records that arrived between the interrogation and `0xF7E7`.
    early: Vec<(DatTarget, u32)>,
    /// The early-save byte count, which the begin handler subtracts from the byte count it shows
    /// the player.
    early_bytes: u64,
    /// The run-time gets this client has a `0xF7E3` outstanding
    /// for, keyed by `QualifiedDataID` exactly as native's hash is.
    gets: BTreeSet<(u32, u32)>,
    /// Records that arrived as the answer to one of those gets, for the caller's re-seed.
    resupplied: Vec<DataId>,
    /// Gets a `0xF7E4` failed, for the caller to forget so the next miss can ask again.
    failed: Vec<DataId>,
    changed: BTreeSet<DatTarget>,
    applied: u32,
    refused: u32,
    stale: u32,
    notices: Vec<String>,
}

/// The most parts a manifest sent in parts may have: far past any world's (a part carries
/// about 95,000 records), and a bound on what a server can make the client hold.
pub const MOST_MANIFEST_PARTS: u32 = 4096;

/// The most parts a record sent in parts may have: far past any world's record (the largest
/// known, New Dereth's region, is 59 MB, eight parts of 8 MiB), and with [`MOST_RECORD_BYTES`]
/// a bound on what a server can make the client hold.
pub const MOST_RECORD_PARTS: u32 = 256;
/// The most bytes one record's parts may hold together; see [`MOST_RECORD_PARTS`].
pub const MOST_RECORD_BYTES: usize = 1 << 30;

/// The parts of one record sent in parts that have come: how many it has, each part's bytes by its
/// index, and their bytes together.
#[derive(Debug, Default)]
struct RecordParts {
    count: u32,
    parts: BTreeMap<u32, Vec<u8>>,
    bytes: usize,
}

/// The manifest `parts` make, taken in index order: the first part's world and byte count, and
/// each file's records, deletions and revisions from every part that names it, in order.
fn join_manifest(parts: BTreeMap<u32, DddOverlayManifest>) -> DddOverlayManifest {
    let mut joined = DddOverlayManifest::default();
    for (index, part) in parts {
        if index == 0 {
            joined.world_key = part.world_key;
            joined.total_bytes = part.total_bytes;
        }
        for f in part.files {
            match joined
                .files
                .iter_mut()
                .find(|j| (j.dat_file_type, j.dat_file_id) == (f.dat_file_type, f.dat_file_id))
            {
                Some(j) => {
                    j.revisions.extend(f.revisions);
                    j.records.extend(f.records);
                    j.tombstones.extend(f.tombstones);
                }
                None => joined.files.push(f),
            }
        }
    }
    joined
}

impl DddPatcher {
    /// A patcher writing into `target`, the world's overlay; with none, every record is refused.
    #[must_use]
    pub fn new(target: Option<OverlayTarget>) -> Self {
        Self {
            target,
            overlay_refused: None,
            overlay_refusal: None,
            expected: BTreeMap::new(),
            manifest_tombstones: BTreeMap::new(),
            blocklist: BTreeSet::new(),
            created: BTreeSet::new(),
            unchecked: Vec::new(),
            manifest_seen: false,
            manifest_due: false,
            manifest_parts: BTreeMap::new(),
            record_parts: BTreeMap::new(),
            end_held: false,
            end_held_since: None,
            parts_quiet_since: None,
            parts_came: false,
            late_changed: BTreeSet::new(),
            answered: None,
            switched: false,
            asked_again: false,
            rebase: None,
            exact: BTreeSet::new(),
            phase: DddPhase::Idle,
            writers: BTreeMap::new(),
            revisions: Vec::new(),
            pending: BTreeMap::new(),
            early: Vec::new(),
            early_bytes: 0,
            gets: BTreeSet::new(),
            resupplied: Vec::new(),
            failed: Vec::new(),
            changed: BTreeSet::new(),
            applied: 0,
            refused: 0,
            stale: 0,
            notices: Vec::new(),
        }
    }

    /// The overlay folder patches go to, when there is one.
    #[must_use]
    pub fn dir(&self) -> Option<&Path> {
        self.target.as_ref().map(|t| t.dir.path())
    }

    /// Where patches go.
    #[must_use]
    pub fn target(&self) -> Option<&OverlayTarget> {
        self.target.as_ref()
    }

    /// Read the base files again from `store`.
    pub fn set_bases(&mut self, store: &RetailDatStore) {
        if let Some(t) = &mut self.target {
            t.set_bases(store);
        }
    }

    /// The world keys whose overlays are refused.
    pub fn set_blocklist(&mut self, keys: impl IntoIterator<Item = String>) {
        self.blocklist = keys.into_iter().collect();
        if let Some(t) = &self.target {
            if self.blocklist.contains(&t.world_key) {
                let world = t.world_key.clone();
                self.refuse(
                    Refusal::Blocked {
                        world: world.clone(),
                    },
                    format!("the world {world:?} is on the overlay blocklist"),
                );
            }
        }
    }

    /// Whether this run keeps the world's overlay: it has a folder to write the world's patches
    /// into. A run with none refuses every patch.
    #[must_use]
    pub fn keeps_overlay(&self) -> bool {
        self.target.is_some()
    }

    /// Why this world's overlay is refused, when it is.
    #[must_use]
    pub fn refused(&self) -> Option<&str> {
        self.overlay_refused.as_deref()
    }

    /// Why this world's overlay is refused, as the player is told it.
    #[must_use]
    pub fn refusal(&self) -> Option<&Refusal> {
        self.overlay_refusal.as_ref()
    }

    /// Refuse this world's overlay for `refusal`, which the caller found: nothing more of it is
    /// written.
    pub fn refuse_for(&mut self, refusal: Refusal) {
        let why = refusal.message();
        self.refuse(refusal, why);
    }

    /// Note the world whose iteration lists the answer to the server's question carried (`None`
    /// when it named none): the world the server is to name, or else ask again.
    pub fn answered_for(&mut self, world: Option<&str>) {
        self.answered = world.map(str::to_owned);
    }

    /// Whether the world named itself as another than the folder's and its own folder took that
    /// one's place since this was last asked: the files are to be read through it now.
    pub fn take_switched(&mut self) -> bool {
        std::mem::take(&mut self.switched)
    }

    /// The set of files to open before the server asks again, when the world it named was made
    /// over another set than the files open (a world moved to other files since the last run).
    pub fn take_rebase(&mut self) -> Option<pyreal_dat::ContainerEra> {
        self.rebase.take()
    }

    /// The set the files `m` names were made over, when it is not the set the bases are.
    fn other_set(&self, m: &DddOverlayManifest) -> Option<pyreal_dat::ContainerEra> {
        let target = self.target.as_ref()?;
        let set_of = |name: &str| {
            if pyreal_dat::ClassicDat::ALL
                .iter()
                .any(|d| d.file_name().eq_ignore_ascii_case(name))
            {
                pyreal_dat::ContainerEra::Classic
            } else {
                pyreal_dat::ContainerEra::Modern
            }
        };
        m.files.iter().find_map(|f| {
            let t = target_from_wire(f.dat_file_type, f.dat_file_id)?;
            let (_, held) = target.bases.get(&t)?;
            let wanted = set_of(&f.base_name);
            (wanted != set_of(held)).then_some(wanted)
        })
    }

    /// The file a patch target names, as this client holds it (`portal.dat` beside an older
    /// world, `client_portal.dat` beside a later one).
    fn name_of(&self, target: DatTarget) -> String {
        self.target
            .as_ref()
            .and_then(|t| t.bases.get(&target))
            .map_or_else(|| target.file_name().to_owned(), |(_, n)| n.clone())
    }

    fn refuse(&mut self, refusal: Refusal, why: String) {
        if self.overlay_refused.is_none() {
            tracing::warn!(
                "DDD the world's overlay is refused and nothing of it is written: {why}"
            );
            self.notices
                .push(format!("the world's overlay is refused: {why}"));
            self.overlay_refused = Some(why);
            self.overlay_refusal = Some(refusal);
            self.writers.clear();
            // What this session made of the overlay goes with it.
            if let Some(t) = &self.target {
                for c in std::mem::take(&mut self.created) {
                    let _ = t.dir.remove(c);
                }
            }
        }
    }

    /// `0xF7EC`, whole or one part of a manifest sent in parts: a whole one is taken at once
    /// ([`Self::on_manifest`]); a part is held until every part has come, in whatever order, and
    /// the manifest they make is taken then. A part that names an index past its count, or a
    /// count past [`MOST_MANIFEST_PARTS`], is noted and dropped; one of another count than the
    /// parts held starts a manifest of its own.
    ///
    /// The patch's `0xF7EA` waits while a manifest is due or its parts are partly in; the caller
    /// sends it when the answer says so.
    pub fn on_manifest_part(&mut self, m: &DddOverlayManifest) -> DddAction {
        self.take_manifest_part(m);
        let mut action = DddAction::default();
        if self.end_held && !self.awaits_manifest() {
            self.end_held = false;
            self.phase = DddPhase::EndSent;
            action.send_end = true;
        }
        action
    }

    /// Whether a manifest is due, or partly in.
    fn awaits_manifest(&self) -> bool {
        self.manifest_due || !self.manifest_parts.is_empty()
    }

    /// Whether nothing is pending and the patch's `0xF7EA` waits for the manifest: one that is
    /// due, or the rest of one sent in parts.
    #[must_use]
    pub fn end_held(&self) -> bool {
        self.end_held
    }

    /// The patch's `0xF7EA`, when it has waited `wait` by the caller's clock (`now`) for the
    /// manifest or the rest of its parts with none coming in: the parts held are dropped, and the
    /// patch ends with its records as they came, without the checks and deletions the manifest
    /// names, as a stream declined for want of it does. Each part that comes in starts the wait
    /// again; until the end is first seen waiting here, it has not begun.
    pub fn end_if_parts_stall(
        &mut self,
        now: std::time::Duration,
        wait: std::time::Duration,
    ) -> DddAction {
        if !self.end_held {
            self.end_held_since = None;
            return DddAction::default();
        }
        let since = *self.end_held_since.get_or_insert(now);
        let waited = now.saturating_sub(since);
        if waited < wait {
            return DddAction::default();
        }
        let count = self
            .manifest_parts
            .values()
            .next()
            .and_then(|p| p.part)
            .map_or(0, |p| p.count);
        let came = if count == 0 {
            "nothing of the manifest came".to_owned()
        } else {
            format!(
                "{} of the manifest's {count} part(s) came, and no more",
                self.manifest_parts.len()
            )
        };
        let line = format!(
            "0xF7EC {came} in {:.0} s: the patch ends without the checks and deletions the \
             manifest names",
            waited.as_secs_f64()
        );
        tracing::warn!("DDD {line}");
        self.notices.push(line);
        self.manifest_parts.clear();
        self.manifest_due = false;
        self.end_held = false;
        self.end_held_since = None;
        self.phase = DddPhase::EndSent;
        DddAction { send_end: true }
    }

    /// How long, by the caller's clock at `now`, no part of a manifest sent in parts has come in,
    /// as far as the calls have seen, the last part's coming included; `None` while none has.
    pub fn parts_quiet_for(&mut self, now: std::time::Duration) -> Option<std::time::Duration> {
        if !self.parts_came {
            return None;
        }
        let since = *self.parts_quiet_since.get_or_insert(now);
        Some(now.saturating_sub(since))
    }

    fn take_manifest_part(&mut self, m: &DddOverlayManifest) {
        let Some(part) = m.part else {
            self.manifest_parts.clear();
            self.parts_came = false;
            self.on_manifest(m);
            return;
        };
        if part.index >= part.count || part.count > MOST_MANIFEST_PARTS {
            self.note(format!(
                "0xF7EC names itself part {} of {}, which is no part of a manifest: dropped",
                part.index, part.count
            ));
            return;
        }
        let held = self
            .manifest_parts
            .values()
            .next()
            .and_then(|p| p.part)
            .map(|p| p.count);
        if held.is_some_and(|c| c != part.count) {
            self.manifest_parts.clear();
        }
        self.manifest_parts.insert(part.index, m.clone());
        // A part came in: the `0xF7EA`, and a stream's records, wait afresh for the rest.
        self.end_held_since = None;
        self.parts_quiet_since = None;
        self.parts_came = true;
        if u32::try_from(self.manifest_parts.len()).is_ok_and(|n| n == part.count) {
            let joined = join_manifest(std::mem::take(&mut self.manifest_parts));
            self.on_manifest(&joined);
        }
    }

    /// `0xF7F3`, one part of a record too long for one `0xF7E2`: held until every part of its
    /// record has come, in whatever order, and then the record they make, read as the `0xF7E2` body
    /// they are joined in index order, for the caller to take as it takes a `0xF7E2`
    /// ([`Self::on_data`]). A part naming an index past its count, or a count past
    /// [`MOST_RECORD_PARTS`], is noted and dropped; one of another count than the parts held of its
    /// record starts that record afresh; parts past [`MOST_RECORD_BYTES`], or that do not read as
    /// that record whole, are noted and dropped with the rest of their record's; during the data
    /// patch those that do not read as that record refuse the world, as an unreadable `0xF7E2`
    /// does.
    pub fn on_data_part(&mut self, p: &DddDataPart) -> Option<DddData> {
        let key = (p.dat_file_type, p.dat_file_id, p.resource_id);
        if p.index >= p.count || p.count > MOST_RECORD_PARTS {
            self.note(format!(
                "0xF7F3 names itself part {} of {} of record {:#010X}, which is no part of a \
                 record: dropped",
                p.index, p.count, p.resource_id
            ));
            return None;
        }
        let held = self.record_parts.entry(key).or_default();
        if held.count != p.count {
            *held = RecordParts {
                count: p.count,
                ..RecordParts::default()
            };
        }
        if let Some(old) = held.parts.insert(p.index, p.bytes.clone()) {
            held.bytes -= old.len();
        }
        held.bytes += p.bytes.len();
        if held.bytes > MOST_RECORD_BYTES {
            self.record_parts.remove(&key);
            self.note(format!(
                "0xF7F3 record {:#010X}'s parts pass {MOST_RECORD_BYTES} bytes: dropped",
                p.resource_id
            ));
            return None;
        }
        if u32::try_from(held.parts.len()).is_ok_and(|n| n < p.count) {
            return None;
        }
        let parts = self.record_parts.remove(&key).unwrap_or_default();
        let mut body = Vec::with_capacity(parts.bytes);
        for bytes in parts.parts.into_values() {
            body.extend_from_slice(&bytes);
        }
        let why = match pyreal_protocol::read_body::<DddData>(&body) {
            Ok(m) if (m.dat_file_type, m.dat_file_id, m.resource_id) == key => return Some(m),
            Ok(m) => format!(
                "0xF7F3 record {:#010X}'s {} part(s) make record {:#010X}",
                p.resource_id, p.count, m.resource_id
            ),
            Err(e) => format!(
                "0xF7F3 record {:#010X}'s {} part(s) do not read as a record ({e})",
                p.resource_id, p.count
            ),
        };
        self.note(format!("{why}: dropped"));
        // The world sends the same parts again, so the record never comes: during the data patch,
        // as a record that does not read whole, it ends the patch.
        if matches!(
            self.phase,
            DddPhase::InterrogationReceved | DddPhase::Patching
        ) {
            self.refuse(Refusal::UnreadableRecord, why);
        }
        None
    }

    /// `0xF7EC`, the world's overlay manifest: check it names this client's bases and a world it
    /// takes, and keep its record hashes and deletions for the patch that follows.
    pub fn on_manifest(&mut self, m: &DddOverlayManifest) {
        // A world that keeps no overlay names none, and names no file.
        let keeps_none = m.world_key.is_empty() && m.files.is_empty();
        if let Some((root, address)) = self.target.as_ref().and_then(|t| t.each_world.clone()) {
            // The server serves this world now: the next run starts on its folder.
            let world = if keeps_none {
                address
            } else {
                m.world_key.clone()
            };
            if let Err(e) = crate::world_overlay::remember_world(&root, &world) {
                tracing::warn!(
                    "DDD {} could not note the world {world:?}: {e}",
                    root.display()
                );
            }
        }
        if !keeps_none && self.blocklist.contains(&m.world_key) {
            self.refuse(
                Refusal::Blocked {
                    world: m.world_key.clone(),
                },
                format!("the world {:?} is on the overlay blocklist", m.world_key),
            );
            return;
        }
        // One that names the world and no file of it says which world the patch to come is of; the
        // manifest itself is still to come.
        let name_alone = !keeps_none && m.files.is_empty();
        if !name_alone {
            self.manifest_seen = true;
            self.manifest_due = false;
        }
        if self.target.is_none() {
            if keeps_none {
                return;
            }
            self.refuse(
                Refusal::NoFolder,
                "there is no overlay folder for this world".into(),
            );
            return;
        }
        if self.target.as_ref().is_some_and(|t| t.each_world.is_some()) {
            if let Err((refusal, why)) = self.follow_world(m, keeps_none) {
                self.refuse(refusal, why);
                return;
            }
        }
        // The server asks again, and the world's overlay lies over another set than the files
        // open: that set is opened first, and the manifest ahead of the patch is checked then.
        if self.asked_again {
            if let Some(set) = self.other_set(m) {
                self.note(format!(
                    "0xF7EC the world {:?} was made over the {set:?} files; they are opened before \
                     the server asks again",
                    m.world_key
                ));
                self.rebase = Some(set);
                return;
            }
        }
        let Some(target) = &mut self.target else {
            return;
        };
        if keeps_none {
            // A world that keeps none is played from a folder holding none: the run's own folder
            // holding another world's overlay is refused.
            if target.each_world.is_none() {
                if let Some(found) = target.dir.world_key() {
                    let why = format!(
                        "{} holds the overlay of the world {found:?}, and this world keeps none",
                        target.dir.path().display()
                    );
                    let refusal = Refusal::OtherWorld {
                        folder: target.dir.path().to_path_buf(),
                        held: found,
                    };
                    self.refuse(refusal, why);
                }
            }
            return;
        }
        if let Some(found) = target.dir.world_key() {
            // Records may arrive ahead of the manifest. The containers they went into carry the
            // name the client knew the world by; when this session made every one of them, the
            // world's own name is theirs.
            let ours = found == target.world_key
                && target
                    .dir
                    .containers()
                    .iter()
                    .all(|p| self.created.iter().any(|c| target.dir.container(*c) == *p));
            if found != m.world_key && ours {
                // A manifest that comes after the patch's end finds them closed: they are opened
                // again to take it.
                let date = entry_date(crate::platform::clock::system_unix_time());
                for c in &self.created {
                    if self.writers.contains_key(c) {
                        continue;
                    }
                    let Some((base, name)) = target.bases.get(c) else {
                        continue;
                    };
                    match target.dir.writer(*c, base, name, &target.world_key, date) {
                        Ok(w) => {
                            self.writers.insert(*c, w);
                        }
                        Err(e) => tracing::warn!(
                            "DDD {} could not take the world's name: {e}",
                            target.dir.container(*c).display()
                        ),
                    }
                }
                for w in self.writers.values_mut() {
                    w.set_world_key(&m.world_key);
                }
            } else if found != m.world_key {
                let why = format!(
                    "{} holds the overlay of the world {found:?}, and this world is {:?}",
                    target.dir.path().display(),
                    m.world_key
                );
                let refusal = Refusal::OtherWorld {
                    folder: target.dir.path().to_path_buf(),
                    held: found,
                };
                self.refuse(refusal, why);
                return;
            }
        }
        target.world_key.clone_from(&m.world_key);
        if name_alone {
            self.manifest_due = !self.manifest_seen;
            return;
        }
        let mut mismatch = None;
        let mut bad_mask = None;
        // A manifest names every deletion of the world: one sent again names the same ones, which
        // are not taken twice.
        self.manifest_tombstones.clear();
        for f in &m.files {
            let Some(t) = target_from_wire(f.dat_file_type, f.dat_file_id) else {
                continue;
            };
            let Some((base, name)) = target.bases.get(&t) else {
                continue;
            };
            // The same layout is the same file; another is the base when the world names the base's
            // records and this file holds them.
            let records = f.base_records.as_ref();
            if !pyreal_dat::overlay::is_named_base(base, &f.base_fingerprint, records) {
                let (want, have) =
                    pyreal_dat::overlay::mismatch_names(base, &f.base_fingerprint, records);
                mismatch = Some(format!(
                    "the world's {name} overlay was made against {} {want}, and this client holds {name} {have}",
                    f.base_name,
                ));
                break;
            }
            if f.exact_iterations {
                self.exact.insert(t);
            }
            for r in &f.records {
                self.expected.insert((t, r.id), r.sha256);
            }
            // A deletion names one record or a run of ids under high bits; any other mask would
            // cost every read a set of its own.
            if let Some(x) = f
                .tombstones
                .iter()
                .find(|x| x.mask != 0 && x.mask.leading_ones() + x.mask.trailing_zeros() != 32)
            {
                bad_mask = Some(format!(
                    "the world's {name} overlay deletes under the mask {:#010X}, which is not a run \
                     of high bits",
                    x.mask
                ));
                break;
            }
            for x in &f.tombstones {
                self.manifest_tombstones
                    .entry((t, x.iteration))
                    .or_default()
                    .push((x.id, x.mask));
            }
        }
        if let Some(why) = mismatch {
            self.refuse(Refusal::OtherFiles, why);
            return;
        }
        if let Some(why) = bad_mask {
            self.refuse(Refusal::BadRecord, why);
            return;
        }
        // The records that came ahead of the manifest are held to it now.
        let forged = self.unchecked.iter().find(|(t, id)| {
            let want = self.expected.get(&(*t, *id));
            let have = self.writers.get(t).and_then(|w| w.hash_of(DataId(*id)));
            want.is_some_and(|w| have != Some(*w))
        });
        if let Some((t, id)) = forged.copied() {
            let why = format!(
                "{id:#010X} of {} is not the record the world's overlay manifest names",
                self.name_of(t)
            );
            self.refuse(Refusal::BadRecord, why);
            return;
        }
        self.unchecked.clear();
        self.forget_dropped(m);
        self.note(format!(
            "0xF7EC the world {:?} names {} file(s), {} record(s) and {} deletion(s)",
            m.world_key,
            m.files.len(),
            self.expected.len(),
            self.manifest_tombstones
                .values()
                .map(Vec::len)
                .sum::<usize>()
        ));
        // A manifest overtaken by its `0xF7E7` writes the deletions it names of the patch's
        // revisions now.
        self.take_late_deletions();
    }

    /// For a run keeping a folder for each world at its server: the world `m` names (the server's
    /// own name for one that keeps no overlay) is written in its own folder from now on. A folder
    /// holding only what this session wrote, ahead of the world's name, goes with it; records of
    /// the world written into another world's folder refuse it, as does its own folder holding
    /// another world's overlay.
    fn follow_world(
        &mut self,
        m: &DddOverlayManifest,
        keeps_none: bool,
    ) -> Result<(), (Refusal, String)> {
        let Some(target) = self.target.as_mut() else {
            return Ok(());
        };
        let Some((root, address)) = target.each_world.clone() else {
            return Ok(());
        };
        let world = if keeps_none {
            address
        } else {
            m.world_key.clone()
        };
        let other_world = |folder: &Path, held: String| {
            let why = format!(
                "{} holds the overlay of the world {held:?}, and this world is {world:?}",
                folder.display()
            );
            (
                Refusal::OtherWorld {
                    folder: folder.to_path_buf(),
                    held,
                },
                why,
            )
        };
        if target.world_key == world {
            return match target.dir.world_key() {
                Some(held) if held != world => Err(other_world(target.dir.path(), held)),
                _ => Ok(()),
            };
        }
        let to = crate::world_overlay::world_folder(&root, &world);
        let next = crate::world_overlay::open_folder(&to).map_err(|e| {
            (
                Refusal::from_error(&e),
                format!("{} cannot hold the world's overlay: {e}", to.display()),
            )
        })?;
        if let Some(held) = next.world_key().filter(|h| *h != world) {
            return Err(other_world(&to, held));
        }
        // What the world sent there over other files than these is never laid over them.
        crate::world_overlay::discard_other_bases(&next, |t| target.bases.get(&t).map(|(f, _)| f));
        let made_here = target.dir.containers();
        let ours = !made_here.is_empty()
            && made_here
                .iter()
                .all(|p| self.created.iter().any(|c| target.dir.container(*c) == *p));
        if ours {
            // Records that came ahead of the world's name were written in the folder the run
            // started on, which held nothing before: they are this world's, and go to its folder.
            if !next.containers().is_empty() {
                return Err((
                    Refusal::WorldChanged,
                    format!(
                        "this session wrote the world {world:?} into {} and {} holds it already",
                        target.dir.path().display(),
                        to.display()
                    ),
                ));
            }
            for w in self.writers.values_mut() {
                w.set_world_key(&world);
            }
            // Each writer writes what it holds as it closes.
            self.writers.clear();
            let moved = std::fs::create_dir_all(&to).and_then(|()| {
                made_here.iter().try_for_each(|from| {
                    let name = from.file_name().unwrap_or_default();
                    std::fs::rename(from, to.join(name))
                })
            });
            if let Err(e) = moved {
                return Err((
                    Refusal::Unreadable,
                    format!(
                        "the world's overlay could not be moved to {}: {e}",
                        to.display()
                    ),
                ));
            }
        } else if !self.writers.is_empty() {
            // The world's records went into another world's folder.
            return Err((
                Refusal::WorldChanged,
                format!(
                    "records of the world {world:?} were written into {}, another world's folder",
                    target.dir.path().display()
                ),
            ));
        }
        tracing::info!(
            "DDD the world {world:?} is kept in {} from now on",
            next.path().display()
        );
        target.dir = next;
        target.world_key.clone_from(&world);
        self.switched = true;
        // The answer carried another world's lists: a server that knows the world it answered for
        // asks again, and one that does not has patched this world as that one.
        if self.answered.as_deref().is_some_and(|a| a != world) {
            self.asked_again = true;
        }
        // The containers that moved are written on, and held to the manifest, where they are now.
        if ours {
            for t in self.created.clone() {
                if let Err(e) = self.writer(t) {
                    return Err((
                        Refusal::Unreadable,
                        format!("the world's overlay could not be opened again: {e}"),
                    ));
                }
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn phase(&self) -> DddPhase {
        self.phase
    }

    /// Whether the world's manifest (`0xF7EC`) has been taken this exchange.
    #[must_use]
    pub fn manifest_seen(&self) -> bool {
        self.manifest_seen
    }

    /// Downloads promised and not yet delivered.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// The downloads still pending, as `(dat_file_type, dat_file_id, id)`: what a declined patch
    /// stream asks the server to send as `0xF7E2`s (CD-044).
    #[must_use]
    pub fn pending_wire(&self) -> Vec<(u32, u32, u32)> {
        self.pending
            .keys()
            .map(|&(target, id)| {
                let (t, f) = match target {
                    DatTarget::Portal => (0, 1),
                    DatTarget::Cell => (1, 2),
                    DatTarget::Local => (1, 3),
                    DatTarget::HighRes => (HIFI, 1),
                };
                (t, f, id)
            })
            .collect()
    }

    #[must_use]
    pub fn applied(&self) -> u32 {
        self.applied
    }

    /// Every refusal, in arrival order, as the line a log wants. Never cleared: a session that
    /// refused a patch should still be able to say so at the end of it.
    #[must_use]
    pub fn notices(&self) -> &[String] {
        &self.notices
    }

    /// `0xF7E5` was answered. Records that arrive from here to `0xF7E7` are early saves.
    pub fn on_interrogation(&mut self) {
        self.phase = DddPhase::InterrogationReceved;
        self.asked_again = false;
        // Each exchange's manifest is its own, and so are its revisions and its records' parts.
        self.manifest_seen = false;
        self.manifest_due = false;
        self.manifest_parts.clear();
        self.parts_came = false;
        self.record_parts.clear();
        self.manifest_tombstones.clear();
        self.end_held = false;
        self.end_held_since = None;
        self.revisions.clear();
    }

    /// Answer whether this `QualifiedDataID` needs a `0xF7E3` sent
    /// for it, and remember that one was.
    ///
    /// `false` means a get is already outstanding for it, which is what
    /// finding a hit in the asynchronous cache's pending-get table means:
    /// the new caller attaches to the existing request and no second
    /// message goes out.
    pub fn request_once(&mut self, resource_type: u32, id: DataId) -> bool {
        self.gets.insert((resource_type, id.raw()))
    }

    /// The run-time gets still outstanding.
    #[must_use]
    pub fn outstanding_gets(&self) -> usize {
        self.gets.len()
    }

    /// Records that arrived as the answer to a run-time get since the last drain, for the caller
    /// to hand to whatever cached the miss.
    #[must_use]
    pub fn take_resupplied(&mut self) -> Vec<DataId> {
        std::mem::take(&mut self.resupplied)
    }

    /// Run-time gets a `0xF7E4` failed since the last drain.
    ///
    /// Asynchronous-get failure takes the request out of the pending-gets list, but
    /// that on its own only lets a *new* get be issued -- something still has to ask. Here the
    /// asker is a cache that remembers the miss, so the caller has to tell it to forget:
    /// [`pyreal_world_data::land_source::DatLandSource::forget_blocks`].
    #[must_use]
    pub fn take_failed_gets(&mut self) -> Vec<DataId> {
        std::mem::take(&mut self.failed)
    }

    /// The cache's begin and request-finished handlers use this state.
    ///
    /// Returns the byte count the UI should show — expected bytes minus early-save bytes, the
    /// subtraction the begin handler performs — together with whether the client owes a `0xF7EA`
    /// already, which it does whenever there is nothing left to wait for.
    pub fn on_begin(&mut self, m: &DddBeginDdd) -> (u64, DddAction) {
        if self.asked_again {
            // The server patches the world as the one the answer carried the lists of.
            self.refuse(
                Refusal::WorldChanged,
                "the server named another world than the answer's and patched it as that one"
                    .into(),
            );
        }
        self.phase = DddPhase::Patching;
        self.revisions.clear();
        self.pending.clear();
        let changes = m
            .revisions
            .iter()
            .any(|r| !r.ids_to_download.is_empty() || !r.ids_to_purge.is_empty());
        if self.target.is_none() && changes {
            self.refuse(
                Refusal::NoFolder,
                "there is no overlay folder for this world".into(),
            );
        }
        if self.overlay_refused.is_some() {
            // Nothing of a refused world is written, so nothing is waited for either: the patch
            // ends now and the world is played over the locked files alone.
            self.phase = DddPhase::EndSent;
            return (0, DddAction { send_end: true });
        }

        for rev in &m.revisions {
            let Some(target) = target_from_wire(rev.dat_file_type, rev.dat_file_id) else {
                // The begin-request worker accepts only file types below 4: a revision for a file
                // this client has not opened is skipped whole.
                self.note(format!(
                    "0xF7E7 names ({:#X}, {}), which is no dat file this client has open",
                    rev.dat_file_type, rev.dat_file_id
                ));
                continue;
            };
            // The begin-request worker performs the revision's purges *before*
            // the revision can finish; its completion handler then updates the
            // iteration bookkeeping.
            let blocked = !self.purge(target, rev.iteration, &rev.ids_to_purge);
            let index = self.revisions.len();
            // An id a revision names twice, or another revision names too, is one download that
            // completes each revision waiting on it.
            let mut outstanding = 0;
            for id in &rev.ids_to_download {
                let waiting = self.pending.entry((target, *id)).or_default();
                if !waiting.contains(&index) {
                    waiting.push(index);
                    outstanding += 1;
                }
            }
            self.revisions.push(Revision {
                target,
                iteration: rev.iteration,
                outstanding,
                recorded: false,
                blocked,
                purged: rev.ids_to_purge.clone(),
                deletions_taken: false,
            });
            // The deletions only the manifest can say (a single interior cell), in the revision
            // that made them, when the manifest has come.
            self.take_manifest_deletions(index);
        }

        // The end of the begin-DDD request: anything already saved during the interrogation
        // window is not pending.
        for key in self.early.clone() {
            self.retire(key);
        }
        // The same function's head: a revision with an empty download list is complete the moment
        // it arrives, so its iteration goes into the file's set now.
        for i in 0..self.revisions.len() {
            if self.revisions[i].outstanding == 0 {
                self.record_iteration(i);
            }
        }

        tracing::info!(
            "DDD 0xF7E7 {} revision(s), {} download(s) pending, {} byte(s) expected",
            self.revisions.len(),
            self.pending.len(),
            m.data_expected
        );
        let expected = u64::from(m.data_expected).saturating_sub(self.early_bytes);
        (
            expected,
            DddAction {
                send_end: self.pending.is_empty() && self.end_now(),
            },
        )
    }

    /// `0xF7E2 DDD_DataMessage`: validate the record and put it in the dat.
    pub fn on_data(&mut self, m: &DddData) -> (DataOutcome, DddAction) {
        let outcome = self.apply(m);
        let mut action = DddAction::default();
        match &outcome {
            DataOutcome::Applied {
                id, target, bytes, ..
            } => {
                self.applied += 1;
                self.changed.insert(*target);
                if !self.manifest_seen {
                    self.unchecked.push((*target, id.raw()));
                }
                // Save completion retires the request the record answers.
                // A record that answered a *run-time* get (`0xF7E3`) also has to reach whatever
                // cached the miss, which is what `take_resupplied` is for.
                if self.retire_get(*id) {
                    self.resupplied.push(*id);
                }
                self.note_early((*target, id.raw()), *bytes);
                let key = (*target, id.raw());
                if self.retire(key)
                    && self.pending.is_empty()
                    && self.phase == DddPhase::Patching
                    && self.end_now()
                {
                    self.phase = DddPhase::EndSent;
                    action.send_end = true;
                }
            }
            DataOutcome::RefusedOlderIteration { id, target } => {
                self.stale += 1;
                let key = (*target, id.raw());
                self.note_early(key, m.data.len());
                if self.retire(key)
                    && self.pending.is_empty()
                    && self.phase == DddPhase::Patching
                    && self.end_now()
                {
                    self.phase = DddPhase::EndSent;
                    action.send_end = true;
                }
            }
            DataOutcome::IterationListKept { target } => {
                let key = (*target, pyreal_dat::ITERATION_LIST.raw());
                self.note_early(key, m.data.len());
                if self.retire(key)
                    && self.pending.is_empty()
                    && self.phase == DddPhase::Patching
                    && self.end_now()
                {
                    self.phase = DddPhase::EndSent;
                    action.send_end = true;
                }
            }
            DataOutcome::Refused(r) => {
                self.refused += 1;
                self.note(format!("0xF7E2 refused: {r}"));
                // A record the patch waits on and cannot have ends it, rather than leaving the
                // player on the patch screen.
                let patching = matches!(
                    self.phase,
                    DddPhase::InterrogationReceved | DddPhase::Patching
                );
                if let Some(refusal) = r.ends_patch().filter(|_| patching) {
                    self.refuse(refusal, r.to_string());
                    if self.phase == DddPhase::Patching {
                        self.phase = DddPhase::EndSent;
                        action.send_end = true;
                    }
                }
            }
        }
        (outcome, action)
    }

    /// `0xF7E4 DDD_ErrorMessage`: the cache's per-frame update reports the asynchronous get as
    /// failed — the outstanding get fails and **no byte is
    /// written**. The pending download stays pending, which is why a server that answers every
    /// request with `0xF7E4` leaves the client on the patch screen.
    pub fn on_error(&mut self, e: &DddError) {
        // Asynchronous-get failure takes the request out of the pending-gets list,
        // which is what lets the client ask again for the same id later. Without this a server
        // that answered one `0xF7E3` with `0xF7E4` would be asked once and never again for the
        // rest of the session.
        if self.gets.remove(&(e.resource_type, e.resource_id)) {
            self.failed.push(DataId(e.resource_id));
        }
        self.note(format!(
            "0xF7E4 for type {:#X} id {:#010X}: error {} -- the get fails and nothing is written",
            e.resource_type, e.resource_id, e.error
        ));
    }

    /// Finish the patch: drop the missing iterations, pending downloads and
    /// early saves, move to [`DddPhase::RunTime`], and tell the caller what changed so it can
    /// invalidate.
    ///
    /// The `0xF7EA` reply native sends from here is `pyreal_client_net::client_session`'s
    /// (`dispatch::database::dispatch`'s `send_end`, gated on the interrogation-received flag exactly
    /// as retail's end-of-DDD handler gates it); this half only closes the books.
    pub fn on_end(&mut self) -> DddSummary {
        let date = entry_date(crate::platform::clock::system_unix_time());
        let mut failed = Vec::new();
        for w in self.writers.values_mut() {
            if let Err(e) = w.flush(date) {
                failed.push(format!("{}: {e}", w.path().display()));
            }
        }
        for line in failed {
            self.note(format!("the overlay could not be written: {line}"));
        }
        let summary = DddSummary {
            applied: self.applied,
            refused: self.refused,
            stale: self.stale,
            changed: self.changed.iter().copied().collect(),
            still_pending: self.pending.len(),
        };
        // A manifest that has not come yet still writes its deletions of these revisions, until
        // the server asks again.
        self.revisions.retain(|r| !r.deletions_taken);
        self.pending.clear();
        self.early.clear();
        self.early_bytes = 0;
        // Close every writer. The reader reopens the file in `App::invalidate_after_ddd`, and a
        // writer still holding the handle is the kind of thing that works on this platform and
        // not on the next one.
        self.writers.clear();
        // With the files closed, a manifest still to come has nothing left to hold them to.
        self.unchecked.clear();
        self.expected.clear();
        self.manifest_tombstones.clear();
        self.manifest_due = false;
        self.end_held = false;
        self.end_held_since = None;
        self.phase = DddPhase::RunTime;
        summary
    }

    /// The files a manifest that came after the patch's end wrote deletions to since this was
    /// last asked, for the caller to read again as it does at the patch's end.
    #[must_use]
    pub fn take_late_changes(&mut self) -> Vec<DatTarget> {
        std::mem::take(&mut self.late_changed).into_iter().collect()
    }

    // -----------------------------------------------------------------------------------------
    // Internals.
    // -----------------------------------------------------------------------------------------

    /// The validate-then-write core, with no bookkeeping, so the bookkeeping above reads as one
    /// thing and this reads as the other.
    fn apply(&mut self, m: &DddData) -> DataOutcome {
        let Some(target) = target_from_wire(m.dat_file_type, m.dat_file_id) else {
            return DataOutcome::Refused(DddRefusal::UnknownDatFile {
                dat_file_type: m.dat_file_type,
                dat_file_id: m.dat_file_id,
            });
        };
        if m.compressed > 1 {
            return DataOutcome::Refused(DddRefusal::BadCompressedFlag(m.compressed));
        }
        if u64::from(m.data_size) != m.data.len() as u64 + 4 {
            return DataOutcome::Refused(DddRefusal::BadLength {
                declared: m.data_size,
                actual: m.data.len(),
            });
        }
        if m.version == 0 {
            return DataOutcome::Refused(DddRefusal::ZeroVersion);
        }
        let Ok(version) = u16::try_from(m.version) else {
            return DataOutcome::Refused(DddRefusal::VersionTooLarge(m.version));
        };
        let id = DataId(m.resource_id);
        if id == pyreal_dat::ITERATION_LIST && target != DatTarget::Cell {
            return DataOutcome::IterationListKept { target };
        }
        if pyreal_dat::overlay::is_reserved(id) {
            return DataOutcome::Refused(DddRefusal::ReservedId(id.raw()));
        }
        if let Some(why) = &self.overlay_refused {
            return DataOutcome::Refused(DddRefusal::OverlayRefused(why.clone()));
        }
        // A cell id is keyed by its landblock, and a landblock's number can fall in a portal
        // type's range (`0x2562xxxx` is a landblock and also a portal id map's range): for the
        // cell file the id's shape decides.
        let belongs = if target == DatTarget::Cell {
            pyreal_dat::classify_cell_id(id).map(|t| t.dat())
        } else {
            let era = self
                .target
                .as_ref()
                .and_then(|t| t.base(target))
                .map_or(pyreal_dat::ContainerEra::Modern, DatFile::era);
            id_home(era, id)
        };
        if belongs != Some(target.kind()) {
            return DataOutcome::Refused(DddRefusal::WrongDatFile {
                id: id.raw(),
                named: target,
                belongs,
            });
        }
        let payload = if m.compressed == 1 {
            match pyreal_dat::inflate::decompress_ddd_record(&m.data) {
                Ok(p) => p,
                Err(DatError::RecordTooLarge(n)) => {
                    return DataOutcome::Refused(DddRefusal::TooLarge(n))
                }
                Err(e) => return DataOutcome::Refused(DddRefusal::Decompress(e.to_string())),
            }
        } else {
            m.data.clone()
        };

        if let Some(want) = self.expected.get(&(target, id.raw())) {
            if pyreal_dat::overlay::record_hash(&payload) != *want {
                return DataOutcome::Refused(DddRefusal::HashMismatch { id: id.raw() });
            }
        }

        let bytes = m.data.len();
        let iteration = m.iteration;
        let date = entry_date(crate::platform::clock::system_unix_time());
        let run_time = self.phase == DddPhase::RunTime;
        let exact = self.exact.contains(&target);
        let Some(t) = self.target.as_ref() else {
            return DataOutcome::Refused(DddRefusal::NoFolder);
        };
        let Some(base) = t.base(target).cloned() else {
            return DataOutcome::Refused(DddRefusal::UnknownDatFile {
                dat_file_type: m.dat_file_type,
                dat_file_id: m.dat_file_id,
            });
        };
        match self.writer(target) {
            Err(e) => DataOutcome::Refused(DddRefusal::from_write(&e)),
            Ok(w) => match if exact {
                // The world numbers its iterations its own way: its record is its own.
                w.put(id, &payload, version, iteration, date)
            } else {
                w.save(&base, id, &payload, version, iteration, date)
            }
            .and_then(|s| {
                // A run-time answer has no end of patch behind it to write the manifest.
                if run_time {
                    w.flush(date)?;
                }
                Ok(s)
            }) {
                Ok(SaveOutcome::RefusedOlderIteration) => {
                    DataOutcome::RefusedOlderIteration { id, target }
                }
                Ok(save) => DataOutcome::Applied {
                    id,
                    target,
                    bytes,
                    save,
                },
                Err(e) => DataOutcome::Refused(DddRefusal::from_write(&e)),
            },
        }
    }

    /// Whether the patch's `0xF7EA` goes now that nothing is pending: not while the manifest is
    /// due, or partly in, since its checks and the deletions it names are part of the patch. It
    /// goes when the manifest is in ([`Self::on_manifest_part`]).
    fn end_now(&mut self) -> bool {
        self.end_held = self.awaits_manifest();
        !self.end_held
    }

    /// Write the deletions the manifest names in the revision at `index` that the revision's own
    /// purges did not, once, if the manifest has come. Those it could not write keep the
    /// revision's iteration from being recorded, as its purges' do.
    fn take_manifest_deletions(&mut self, index: usize) {
        if !self.manifest_seen {
            return;
        }
        let Some(rev) = self.revisions.get_mut(index) else {
            return;
        };
        if rev.deletions_taken {
            return;
        }
        rev.deletions_taken = true;
        let (target, iteration) = (rev.target, rev.iteration);
        let Some(mut more) = self.manifest_tombstones.remove(&(target, iteration)) else {
            return;
        };
        // Those the revision's purges already wrote are not written twice.
        let mask = if target == DatTarget::Cell {
            LANDBLOCK_MASK
        } else {
            0
        };
        let purged = &rev.purged;
        more.retain(|(id, m)| {
            *m != mask
                || !purged.iter().any(|p| {
                    if mask == 0 {
                        p == id
                    } else {
                        p & mask == id & mask
                    }
                })
        });
        if self.tombstone_all(target, iteration, &more) {
            if self.phase == DddPhase::RunTime && !more.is_empty() {
                self.late_changed.insert(target);
            }
        } else if let Some(rev) = self.revisions.get_mut(index) {
            rev.blocked = true;
            if rev.recorded {
                self.note(format!(
                    "iteration {iteration} of {} was recorded before the manifest named its \
                     deletions, and they were not all written",
                    self.name_of(target)
                ));
            }
        }
    }

    /// The manifest's deletions of the revisions whose `0xF7E7` came before it, written now: while
    /// the patch's records come in, or after its end, when the files are closed again for the
    /// caller to read.
    fn take_late_deletions(&mut self) {
        if self.overlay_refused.is_some() {
            return;
        }
        let ended = self.phase == DddPhase::RunTime && !self.revisions.is_empty();
        for index in 0..self.revisions.len() {
            self.take_manifest_deletions(index);
        }
        if ended {
            self.revisions.clear();
            let date = entry_date(crate::platform::clock::system_unix_time());
            let mut failed = Vec::new();
            for w in self.writers.values_mut() {
                if let Err(e) = w.flush(date) {
                    failed.push(format!("{}: {e}", w.path().display()));
                }
            }
            for line in failed {
                self.note(format!("the overlay could not be written: {line}"));
            }
            self.writers.clear();
        }
    }

    /// The cache worker's `IDsToPurge` loop.
    ///
    /// For each id: a type of 1 (the cell dat) deletes by mask `(id, 0xFFFF0000)` through the
    /// file's disk controller; any other type purges the single record.
    ///
    /// The type is not on the wire. The receiver derives it, and for the
    /// **cell** dat it sets the type to 1 unconditionally, bypassing type inference.
    /// So every id in a cell revision takes the mask arm and the
    /// whole `0xXXXX0000` landblock family goes; a portal id divines to 6 and a language id to
    /// 0x25 (the same function's fallbacks), so those use the single-record purge,
    /// which deletes `(id, 0)` -- one record, no mask.
    ///
    /// Answers whether every purge in the revision was performed. A revision whose purges could
    /// not be performed must not record its iteration: the set at `0xFFFF0001` is what the server
    /// reads next login, and claiming a revision landed when its deletions did not means the
    /// server never offers it again.
    fn purge(&mut self, target: DatTarget, iteration: u32, ids: &[u32]) -> bool {
        let mask = if target == DatTarget::Cell {
            LANDBLOCK_MASK
        } else {
            0
        };
        let pairs: Vec<(u32, u32)> = ids.iter().map(|id| (*id, mask)).collect();
        self.tombstone_all(target, iteration, &pairs)
    }

    /// Write each `(id, mask)` deletion into the overlay as a tombstone of revision `iteration`.
    /// Answers whether every one was written.
    fn tombstone_all(&mut self, target: DatTarget, iteration: u32, ids: &[(u32, u32)]) -> bool {
        if ids.is_empty() {
            return true;
        }
        let mut removed = 0usize;
        let mut failure: Option<String> = self.overlay_refused.clone();
        match self.writer(target) {
            Err(e) => failure = Some(e.to_string()),
            Ok(_) if failure.is_some() => {}
            Ok(w) => {
                for (id, mask) in ids {
                    match w.tombstone(DataId(*id), *mask, iteration) {
                        Ok(n) => removed += n,
                        // Native ignores the result and carries on through the list; so does this,
                        // but the first failure is what blocks the iteration.
                        Err(e) => {
                            if failure.is_none() {
                                failure = Some(e.to_string());
                            }
                        }
                    }
                }
                // The deletions are on disk before the revision's downloads land, as the retail
                // purge is.
                let date = entry_date(crate::platform::clock::system_unix_time());
                if let Err(e) = w.flush(date) {
                    failure.get_or_insert(e.to_string());
                }
            }
        }
        if failure.is_none() {
            // A tombstone changes what the world reads even where the overlay held nothing.
            self.changed.insert(target);
        }
        match failure {
            None => {
                self.note(format!(
                    "0xF7E7 iteration {iteration}: {} deletion(s) of {} written to the overlay \
                     ({removed} of its own record(s) went)",
                    ids.len(),
                    self.name_of(target)
                ));
                true
            }
            Some(e) => {
                self.note(format!(
                    "0xF7E7 iteration {iteration}: the purge of {} id(s) from {} failed ({e}); \
                     {removed} record(s) went, and the iteration is not recorded",
                    ids.len(),
                    self.name_of(target)
                ));
                false
            }
        }
    }

    /// A newer overlay of the world holds only what its manifest `m` names: each record the
    /// client kept from an older one, in a file the manifest names, that it no longer names is
    /// taken out of the client's copy, so the base's record (where there is one) is read again;
    /// and each deletion it no longer makes is lifted, so the base's records it hid are read
    /// again.
    fn forget_dropped(&mut self, m: &DddOverlayManifest) {
        let named: Vec<(DatTarget, Vec<(u32, u32)>)> = m
            .files
            .iter()
            .filter_map(|f| {
                let t = target_from_wire(f.dat_file_type, f.dat_file_id)?;
                Some((t, f.tombstones.iter().map(|x| (x.id, x.mask)).collect()))
            })
            .collect();
        let mut dropped = 0usize;
        let mut lifted = 0usize;
        for (t, deletions) in named {
            if !self.target.as_ref().is_some_and(|d| d.dir.holds(t)) {
                continue;
            }
            // The deletions of a revision this patch has begun were written by its own purges.
            let this_patch: BTreeSet<u32> = self
                .revisions
                .iter()
                .filter(|r| r.target == t)
                .map(|r| r.iteration)
                .collect();
            let (stale, old_deletions): (Vec<DataId>, Vec<(u32, u32)>) = match self.writer(t) {
                Ok(w) => (
                    w.record_ids().collect(),
                    w.tombstones()
                        .iter()
                        .filter(|x| !this_patch.contains(&x.iteration))
                        .map(|x| (x.id, x.mask))
                        .collect(),
                ),
                Err(_) => continue,
            };
            let stale: Vec<DataId> = stale
                .into_iter()
                .filter(|id| !self.expected.contains_key(&(t, id.raw())))
                .collect();
            let unmade: Vec<(u32, u32)> = old_deletions
                .into_iter()
                .filter(|d| !deletions.contains(d))
                .collect();
            if stale.is_empty() && unmade.is_empty() {
                continue;
            }
            let date = entry_date(crate::platform::clock::system_unix_time());
            let Ok(w) = self.writer(t) else {
                continue;
            };
            let mut failed = None;
            for id in &stale {
                if let Err(e) = w.revert(*id) {
                    failed = Some(e);
                    break;
                }
                dropped += 1;
            }
            for (id, mask) in unmade {
                lifted += usize::from(w.lift_tombstone(id, mask));
            }
            if let Err(e) = w.flush(date) {
                failed.get_or_insert(e);
            }
            // What the world reads changed: the file is reopened at the patch's end.
            self.changed.insert(t);
            if let Some(e) = failed {
                tracing::warn!(
                    "DDD {}: the records the world's overlay no longer holds were not all taken out: {e}",
                    self.name_of(t)
                );
            }
        }
        if dropped > 0 || lifted > 0 {
            self.note(format!(
                "the world's overlay no longer holds {dropped} record(s) and {lifted} deletion(s) this client kept; they are taken out"
            ));
        }
    }

    /// Open the file's overlay writer, once.
    fn writer(&mut self, target: DatTarget) -> Result<&mut OverlayWriter, DatError> {
        if !self.writers.contains_key(&target) {
            let t = self.target.as_ref().ok_or(DatError::NotFound(DataId(0)))?;
            let (base, name) = t.bases.get(&target).ok_or(DatError::NotFound(DataId(0)))?;
            let date = entry_date(crate::platform::clock::system_unix_time());
            let fresh = !t.dir.holds(target);
            let w = match t.dir.writer(target, base, name, &t.world_key, date) {
                Ok(w) => w,
                Err(OverlayError::Dat(e)) => return Err(e),
                Err(e) => {
                    let why = e.to_string();
                    self.refuse(Refusal::from_error(&e), why.clone());
                    return Err(DatError::Io(std::io::Error::other(why)));
                }
            };
            let mut w = w;
            if fresh {
                self.created.insert(target);
            }
            // A world with its own iteration list starts from the base's: the iterations of the
            // records the client already holds.
            if self.exact.contains(&target) && !w.manifest().exact_iterations {
                let have = w.iterations()?;
                let mut all = pyreal_dat::overlay::base_iterations(base);
                all.extend(have);
                w.set_exact_iterations(&all, date)?;
                w.flush(date)?;
            }
            self.writers.insert(target, w);
        }
        Ok(self
            .writers
            .get_mut(&target)
            .unwrap_or_else(|| unreachable!("just inserted")))
    }

    /// Retire a run-time get this record answers, whatever `QualifiedDataID::Type` it was asked
    /// for under -- the wire's `0xF7E2` carries a `resource_type` of its own and the client's
    /// pending-gets key is the pair, so matching on the id alone is what makes the answer to
    /// "landblock `0xAABBFFFF`" retire the request for it.
    fn retire_get(&mut self, id: DataId) -> bool {
        let before = self.gets.len();
        self.gets.retain(|(_, i)| *i != id.raw());
        self.gets.len() != before
    }

    /// Pending-download removal: drop the key, and when that empties its revision, add
    /// the revision's iteration to the file's `0xFFFF0001` set
    /// (add, sort, then save the mostly-consecutive integer set's iteration list).
    ///
    /// Answers whether the key was pending at all.
    fn retire(&mut self, key: (DatTarget, u32)) -> bool {
        let Some(waiting) = self.pending.remove(&key) else {
            return false;
        };
        for index in waiting {
            if let Some(rev) = self.revisions.get_mut(index) {
                rev.outstanding = rev.outstanding.saturating_sub(1);
                if rev.outstanding == 0 {
                    self.record_iteration(index);
                }
            }
        }
        true
    }

    /// Save the iteration list for one completed revision.
    fn record_iteration(&mut self, index: usize) {
        let Some(rev) = self.revisions.get(index) else {
            return;
        };
        if rev.recorded || rev.blocked {
            return;
        }
        let (target, iteration) = (rev.target, rev.iteration);
        let outcome = self.writer(target).and_then(|w| {
            w.add_iteration(
                iteration,
                entry_date(crate::platform::clock::system_unix_time()),
            )
        });
        match outcome {
            Ok(()) => {
                if let Some(rev) = self.revisions.get_mut(index) {
                    rev.recorded = true;
                }
                self.changed.insert(target);
            }
            Err(e) => self.note(format!(
                "iteration {iteration} could not be recorded in {}: {e}",
                self.name_of(target)
            )),
        }
    }

    /// A record that came between the interrogation and `0xF7E7` is not pending once the
    /// begin arrives.
    fn note_early(&mut self, key: (DatTarget, u32), bytes: usize) {
        if self.phase == DddPhase::InterrogationReceved {
            self.early.push(key);
            self.early_bytes += bytes as u64;
        }
    }

    fn note(&mut self, line: String) {
        tracing::info!("DDD {line}");
        self.notices.push(line);
    }
}

/// Which container a `DataID` lives in, for the routing rail.
///
/// Resource-type classification uses a range table over the portal and language id spaces; the cell dat
/// is keyed by landblock instead, so an id that is not a portal or local type falls through to
/// `classify_cell_id`. That is the same two-step `RetailDatStore::resolve` takes, minus the
/// membership check — a patch is allowed to *add* an id the file does not have yet. Files from before
/// Throne of Destiny (`era`) hold a few ids outside the later ranges.
#[must_use]
fn id_home(era: pyreal_dat::ContainerEra, id: DataId) -> Option<DatKind> {
    if let Some(t) = pyreal_dat::divine_type_in(era, id) {
        let kind = t.dat();
        if kind != DatKind::None {
            return Some(kind);
        }
    }
    pyreal_dat::classify_cell_id(id).map(|t| t.dat())
}

/// The client's one `0xF7E3` producer constructs the request from its resource type and id,
/// then delivers it through queue 5. Serialization writes the opcode and the two dwords of the
/// `QualifiedDataID`, type first — sixteen bytes on the wire with the blob's own framing, eight in
/// the body. It carries **no** iteration and no dat-file id: the server works both out from the
/// type (`DDDHandler.DDD_RequestDataMessage` switches on `qdid_type`).
#[must_use]
pub fn request_message(resource_type: u32, resource_id: DataId) -> DddRequestData {
    DddRequestData {
        resource_type,
        resource_id: resource_id.raw(),
    }
}

/// **The production caller for `0xF7E3`.**
///
/// Asynchronous cache lookup follows this order:
///
/// ```text
///   already decoded in memory?             done
///   may load from disk and it is on disk?  queue the worker read
///   may request from the network?          ask other sources -> 0xF7E3
/// ```
///
/// [`pyreal_world_data::land_source::DatLandSource::take_missing`] is the "neither" arm: a record the store
/// does not carry, found while a landblock was being built. The two conditions this adds are
/// native's own:
///
/// * **A connection must exist.** The network lookup opens with
///   the packet-controller singleton and returns `false` when it is null -- the get fails outright,
///   nothing is queued for later. The caller's `Option<Session>` is that check.
/// * **One request per `QualifiedDataID`.** The pending-request table is a
///   table from `QualifiedDataID` to pending asynchronous request; a second get for an outstanding id
///   attaches to the existing request rather than issuing another `0xF7E3`
///   through the table's lookup arm. [`DddPatcher::request_once`] is that hash,
///   and it is retired by the answering `0xF7E2` or by a `0xF7E4` --
///   the asynchronous-get failure path, which is what makes a retry possible at all.
///
/// ACE's side agrees: `DDD_RequestDataMessage` is registered on `SessionState.WorldConnected` and
/// answers only `LandBlock`, `LandBlockInfo` and `EnvCell`, and a `LandBlock` request also gets
/// the `0xFFFE` `LandBlockInfo` sent with it.
///
/// Returns how many requests went out.
pub fn drain_cache_misses<T: pyreal_primitives::Transport>(
    land: &pyreal_world_data::land_source::DatLandSource,
    patcher: &mut DddPatcher,
    session: &mut pyreal_client_net::client_session::Session<T>,
) -> usize {
    let mut sent = 0usize;
    for (resource_type, id) in land.take_missing() {
        if patcher.request_once(resource_type, id) {
            session.request_ddd_data(resource_type, id.raw());
            sent += 1;
        }
    }
    sent
}

/// DAT entries store whole Unix seconds in a wrapping unsigned 32-bit field.
fn entry_date(time: Option<std::time::Duration>) -> u32 {
    #[allow(clippy::cast_possible_truncation)]
    // LINT-OK: the stored field deliberately keeps the low 32 bits of Unix seconds.
    time.map_or(0, |duration| duration.as_secs() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_dates_use_whole_seconds_with_zero_fallback_and_wrap() {
        use std::time::Duration;
        assert_eq!(entry_date(None), 0);
        assert_eq!(entry_date(Some(Duration::ZERO)), 0);
        assert_eq!(entry_date(Some(Duration::new(123, 999_999_999))), 123);
        assert_eq!(
            entry_date(Some(Duration::from_secs(u64::from(u32::MAX)))),
            u32::MAX
        );
        assert_eq!(
            entry_date(Some(Duration::from_secs(u64::from(u32::MAX) + 2))),
            1
        );
    }

    /// A 1999 world's push reaches the patcher as an interrogation, its records as early saves,
    /// then the begin naming them and the end, and lands in the overlay at the server's iteration.
    #[test]
    fn a_1999_push_lands_in_the_overlay_as_early_saves() {
        use pyreal_wire1999::dats::{Begin, DatOut, DatPush, BEGIN, RECORD};
        use pyreal_wire1999::strings::Writer;

        let scratch = pyreal_dat::testing::ScratchDir::new("ddd-1999-push").expect("scratch");
        let dir = scratch.path().to_path_buf();
        std::fs::create_dir_all(dir.join("base")).expect("base folder");
        let make = |target: DatTarget, set: u32, subset: u32, top: u32| {
            let path = target.in_dir(&dir.join("base"));
            let mut w = pyreal_dat::write::DatWriter::create(&path, 0x400, set, subset, 64 * 1024)
                .expect("create");
            let all: Vec<u32> = (1..=top).collect();
            w.save(
                pyreal_dat::ITERATION_LIST,
                &pyreal_dat::iteration::encode(&all),
                1,
                0,
                1,
            )
            .expect("iterations");
            drop(w);
            DatFile::open(&path).expect("the base")
        };
        let portal = make(DatTarget::Portal, 1, 0, 3);
        let cell = make(DatTarget::Cell, 2, 1, 2);
        let overlay = OverlayDir::new(&dir.join("overlay")).expect("an overlay folder");
        let mut patcher = DddPatcher::new(Some(OverlayTarget::with_bases(
            overlay.clone(),
            [(DatTarget::Portal, portal), (DatTarget::Cell, cell)],
            "127.0.0.1:9030",
        )));

        // A stored-block zlib stream, as the 1999 record carries.
        let record = |id: u32, cache: u32, data: &[u8]| {
            let len = u16::try_from(data.len()).unwrap();
            let mut z = vec![0x78, 0x01, 0x01];
            z.extend_from_slice(&len.to_le_bytes());
            z.extend_from_slice(&(!len).to_le_bytes());
            z.extend_from_slice(data);
            z.extend_from_slice(&pyreal_dat::inflate::adler32(data).to_be_bytes());
            let mut w = Writer::new(RECORD);
            w.u32(id)
                .u32(cache)
                .u32(u32::try_from(z.len()).unwrap())
                .u32(u32::from(len))
                .bytes(&z)
                .align();
            w.into_inner()
        };
        let begin = Begin {
            portal_iteration: 4,
            portal_records: 1,
            cell_iteration: 2,
            cell_records: 1,
            portal_bytes: 0,
            cell_bytes: 0,
        }
        .write();
        let mut push = DatPush::new((3, 2));
        let mut out = Vec::new();
        for (opcode, m) in [
            (BEGIN, begin.clone()),
            (BEGIN, begin),
            (RECORD, record(0x0600_0002, 6, b"new texture")),
            (RECORD, record(0xA9B4_FFFF, 0, b"new land")),
        ] {
            out.extend(push.on_message(opcode, &m).expect("reads"));
        }
        let mut ends = 0;
        for o in out {
            match o {
                DatOut::Interrogation(_) => patcher.on_interrogation(),
                DatOut::Begin(b) => assert!(patcher.on_begin(&b).1.send_end, "all early saves"),
                DatOut::Data(d) => {
                    let (outcome, _) = patcher.on_data(&d);
                    assert!(outcome.wrote(), "{outcome:?}");
                }
                DatOut::End => {
                    ends += 1;
                    assert_eq!(patcher.on_end().applied, 2);
                }
            }
        }
        assert_eq!(ends, 1);
        let portal = DatFile::open(&overlay.container(DatTarget::Portal)).expect("portal overlay");
        assert_eq!(portal.iteration_list().expect("iterations"), [4]);
        assert!(portal.entry(DataId(0x0600_0002)).is_some());
        let cell = DatFile::open(&overlay.container(DatTarget::Cell)).expect("cell overlay");
        assert!(cell.entry(DataId(0xA9B4_FFFF)).is_some());
        drop(patcher);
        drop(scratch);
    }

    /// Behaviour: net.dat-patch.a-record-sent-in-parts-is-joined-in-any-order
    /// A record too long for one message, sent in parts, is taken only once every part has come,
    /// in whatever order, and is then the record it was cut from, written into the overlay as one
    /// that came whole. A part naming an index past its count is dropped, and parts that make
    /// another record than the one they name are dropped with it.
    #[test]
    fn a_record_sent_in_parts_is_taken_whole_once_every_part_has_come_in_any_order() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 % 251) as u8).collect();
        let a = DataId(0x2100_0001);
        let record = DddData {
            dat_file_type: 1,
            dat_file_id: 3,
            resource_type: 0x21,
            resource_id: a.raw(),
            iteration: 2,
            compressed: 0,
            version: 1,
            data_size: u32::try_from(data.len() + 4).unwrap(),
            data: data.clone(),
        };
        let body = pyreal_protocol::write_body(&record).expect("a body");
        let parts: Vec<DddDataPart> = (0u32..)
            .zip(body.chunks(400))
            .map(|(index, bytes)| DddDataPart {
                dat_file_type: 1,
                dat_file_id: 3,
                resource_id: a.raw(),
                index,
                count: 3,
                bytes: bytes.to_vec(),
            })
            .collect();
        assert_eq!(parts.len(), 3);

        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-record-parts").expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        let base = language_file(&dir.join("base"), [], 1);
        let overlay = OverlayDir::new(&dir.join("overlay")).expect("an overlay folder");
        let mut patcher = DddPatcher::new(Some(OverlayTarget::with_bases(
            overlay.clone(),
            [(DatTarget::Local, base)],
            "a world",
        )));
        patcher.on_interrogation();
        patcher.on_begin(&DddBeginDdd {
            data_expected: u32::try_from(body.len()).unwrap(),
            revisions: vec![pyreal_protocol::admin::PatchRevision {
                dat_file_type: 1,
                dat_file_id: 3,
                iteration: 2,
                ids_to_download: vec![a.raw()],
                ids_to_purge: Vec::new(),
            }],
        });
        // No part past its count, and nothing taken until the last of them.
        let mut stray = parts[0].clone();
        stray.index = 3;
        assert_eq!(patcher.on_data_part(&stray), None);
        assert_eq!(patcher.on_data_part(&parts[2]), None);
        assert_eq!(patcher.on_data_part(&parts[0]), None);
        let joined = patcher
            .on_data_part(&parts[1])
            .expect("the record, once whole");
        assert_eq!(joined, record);
        let (outcome, action) = patcher.on_data(&joined);
        assert!(
            matches!(outcome, DataOutcome::Applied { .. }),
            "{outcome:?}"
        );
        assert!(action.send_end, "the patch's one record is in");
        patcher.on_end();
        let reader = DatFile::open(&overlay.container(DatTarget::Local)).expect("the overlay");
        assert_eq!(reader.read(a).unwrap(), data);

        // Parts that name one record and make another are dropped.
        let mut other = record.clone();
        other.resource_id = 0x2100_0002;
        let body = pyreal_protocol::write_body(&other).expect("a body");
        let liar = DddDataPart {
            dat_file_type: 1,
            dat_file_id: 3,
            resource_id: a.raw(),
            index: 0,
            count: 1,
            bytes: body,
        };
        assert_eq!(patcher.on_data_part(&liar), None);
        assert!(
            patcher
                .notices()
                .iter()
                .any(|n| n.contains("make record 0x21000002")),
            "{:?}",
            patcher.notices()
        );
    }

    /// Behaviour: none (Pyreal's own: a patch that cannot be finished ends with a reason)
    /// During the data patch, parts that make another record than the one they name refuse the
    /// world as an unreadable record does: the world sends the same parts again, so the record it
    /// waits on never comes.
    #[test]
    fn parts_that_make_another_record_during_the_patch_refuse_the_world() {
        let a = DataId(0x2100_0001);
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-record-parts-refused").expect("scratch");
        let dir = scratch.path().to_path_buf();
        let base = language_file(&dir.join("base"), [], 1);
        let overlay = OverlayDir::new(&dir.join("overlay")).expect("an overlay folder");
        let mut patcher = DddPatcher::new(Some(OverlayTarget::with_bases(
            overlay,
            [(DatTarget::Local, base)],
            "a world",
        )));
        patcher.on_interrogation();
        patcher.on_begin(&DddBeginDdd {
            data_expected: 100,
            revisions: vec![pyreal_protocol::admin::PatchRevision {
                dat_file_type: 1,
                dat_file_id: 3,
                iteration: 2,
                ids_to_download: vec![a.raw()],
                ids_to_purge: Vec::new(),
            }],
        });
        assert!(patcher.refusal().is_none());
        let other = DddData {
            dat_file_type: 1,
            dat_file_id: 3,
            resource_type: 0x21,
            resource_id: 0x2100_0002,
            iteration: 2,
            compressed: 0,
            version: 1,
            data_size: 8,
            data: vec![1, 2, 3, 4],
        };
        let liar = DddDataPart {
            dat_file_type: 1,
            dat_file_id: 3,
            resource_id: a.raw(),
            index: 0,
            count: 1,
            bytes: pyreal_protocol::write_body(&other).expect("a body"),
        };
        assert_eq!(patcher.on_data_part(&liar), None);
        assert_eq!(
            patcher.refusal(),
            Some(&Refusal::UnreadableRecord),
            "{:?}",
            patcher.notices()
        );
    }

    #[test]
    fn patch_records_and_completed_revisions_receive_wall_clock_dates() {
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-entry-dates").expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        let base_path = DatTarget::Local.in_dir(&dir.join("base"));
        std::fs::create_dir_all(dir.join("base")).expect("base folder");
        {
            let mut writer =
                pyreal_dat::write::DatWriter::create(&base_path, 0x400, 1, 3, 64 * 1024)
                    .expect("create");
            writer
                .save(
                    pyreal_dat::ITERATION_LIST,
                    &pyreal_dat::iteration::encode(&[1]),
                    1,
                    0,
                    1,
                )
                .expect("seed iterations");
        }
        let base = DatFile::open(&base_path).expect("the base");
        let overlay = OverlayDir::new(&dir.join("overlay")).expect("an overlay folder");
        let id = DataId(0x2100_0001);
        let mut patcher = DddPatcher::new(Some(OverlayTarget::with_bases(
            overlay.clone(),
            [(DatTarget::Local, base.clone())],
            "a world",
        )));
        patcher.on_interrogation();
        let (_, action) = patcher.on_begin(&DddBeginDdd {
            data_expected: 4,
            revisions: vec![pyreal_protocol::admin::PatchRevision {
                dat_file_type: 1,
                dat_file_id: 3,
                iteration: 2,
                ids_to_download: vec![id.raw()],
                ids_to_purge: Vec::new(),
            }],
        });
        assert!(!action.send_end);
        let before = entry_date(crate::platform::clock::system_unix_time());
        assert!(before > 1, "the host clock differs from the seeded date");
        let (outcome, action) = patcher.on_data(&DddData {
            dat_file_type: 1,
            dat_file_id: 3,
            resource_type: 0x21,
            resource_id: id.raw(),
            iteration: 2,
            compressed: 0,
            version: 1,
            data_size: 8,
            data: vec![1, 2, 3, 4],
        });
        let after = entry_date(crate::platform::clock::system_unix_time());
        assert!(
            matches!(outcome, DataOutcome::Applied { .. }),
            "{outcome:?}"
        );
        assert!(action.send_end, "the revision completed");
        patcher.on_end();
        let reader = DatFile::open(&overlay.container(DatTarget::Local)).expect("the overlay");
        for record in [id, pyreal_dat::ITERATION_LIST] {
            let date = reader.entry(record).expect("written entry").date;
            assert!(
                (before..=after).contains(&date),
                "{record:?}: {date} outside {before}..={after}"
            );
        }
        assert_eq!(reader.iteration_list().expect("iterations"), [2]);
        // Read over its base, the file's iterations are the base's and the overlay's.
        let layer = pyreal_dat::overlay::Layer::over(&base, reader, Some("a world"))
            .expect("the overlay over its base");
        assert_eq!(
            base.layered(std::sync::Arc::new(layer))
                .iteration_list()
                .unwrap(),
            [1, 2]
        );
        assert!(
            DatFile::open(&base_path).unwrap().entry(id).is_none(),
            "the base is untouched"
        );
        drop(base);
        drop(patcher);
        drop(scratch);
    }

    #[test]
    fn a_region_of_the_older_files_second_set_is_taken_over_those_files_only() {
        let id = DataId(0x130F_0000);
        let take = |name: &str, base: Vec<u8>| {
            let scratch = pyreal_dat::testing::ScratchDir::new(name).expect("scratch directory");
            let path = scratch.path().join("a-file");
            std::fs::write(&path, base).expect("the base");
            let base = DatFile::open(&path).expect("the base");
            let overlay =
                OverlayDir::new(&scratch.path().join("overlay")).expect("an overlay folder");
            let mut patcher = DddPatcher::new(Some(OverlayTarget::with_bases(
                overlay,
                [(DatTarget::Portal, base)],
                "a world",
            )));
            patcher.on_interrogation();
            patcher.on_begin(&DddBeginDdd {
                data_expected: 4,
                revisions: vec![pyreal_protocol::admin::PatchRevision {
                    dat_file_type: 0,
                    dat_file_id: 1,
                    iteration: 106,
                    ids_to_download: vec![id.raw()],
                    ids_to_purge: Vec::new(),
                }],
            });
            let (outcome, _) = patcher.on_data(&DddData {
                dat_file_type: 0,
                dat_file_id: 1,
                resource_type: 0x13,
                resource_id: id.raw(),
                iteration: 106,
                compressed: 0,
                version: 1,
                data_size: 8,
                data: vec![1, 2, 3, 4],
            });
            outcome
        };
        let classic = pyreal_dat::testing::classic_container(0x100, 105, &[(0x0100_0000, vec![7])]);
        let outcome = take("ddd-classic-region", classic);
        assert!(
            matches!(outcome, DataOutcome::Applied { .. }),
            "{outcome:?}"
        );
        let scratch = pyreal_dat::testing::ScratchDir::new("ddd-modern-base").expect("scratch");
        let modern_path = scratch.path().join("a-modern-file");
        pyreal_dat::write::DatWriter::create(&modern_path, 0x400, 1, 2, 64 * 1024).expect("create");
        let modern = std::fs::read(&modern_path).expect("the file");
        let outcome = take("ddd-modern-region", modern);
        assert!(
            matches!(
                outcome,
                DataOutcome::Refused(DddRefusal::WrongDatFile { .. })
            ),
            "{outcome:?}"
        );
    }

    /// A language file in `dir` holding the iteration list and the records `ids`, written in the
    /// order given and stamped `date`.
    fn language_file(
        dir: &std::path::Path,
        ids: impl IntoIterator<Item = u32>,
        date: u32,
    ) -> DatFile {
        std::fs::create_dir_all(dir).expect("folder");
        let path = DatTarget::Local.in_dir(dir);
        {
            let mut w = pyreal_dat::write::DatWriter::create(&path, 0x400, 1, 3, 64 * 1024)
                .expect("create");
            for id in ids {
                w.save(DataId(id), &id.to_le_bytes(), 1, 1, date)
                    .expect("a record");
            }
            w.save(
                pyreal_dat::ITERATION_LIST,
                &pyreal_dat::iteration::encode(&[1]),
                1,
                0,
                date,
            )
            .expect("seed iterations");
        }
        DatFile::open(&path).expect("the file")
    }

    /// A client that kept two records of an older overlay of the world, given the manifest of a
    /// newer one that holds only one of them, takes the other out of its copy, so the base's own
    /// record is read again, and the file is reopened at the patch's end.
    #[test]
    fn a_record_a_newer_overlay_no_longer_holds_is_taken_out_of_the_clients_copy() {
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-overlay-drops").expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        let base = language_file(&dir.join("base"), [0x2100_0001, 0x2100_0002], 1);
        let overlay = OverlayDir::new(&dir.join("overlay")).expect("an overlay folder");
        let (kept, dropped) = (DataId(0x2100_0002), DataId(0x2100_0003));
        let kept_hash = {
            let mut w = overlay
                .writer(
                    DatTarget::Local,
                    &base,
                    "client_local_English.dat",
                    "a world",
                    1,
                )
                .expect("the older overlay");
            for id in [kept, dropped] {
                w.save(&base, id, b"older", 1, 2, 1).expect("a record");
            }
            w.add_iteration(2, 1).expect("its revision");
            w.flush(1).expect("flushed");
            w.hash_of(kept).expect("the kept record's hash")
        };
        let newer = DddOverlayManifest {
            world_key: "a world".into(),
            total_bytes: 0,
            files: vec![pyreal_protocol::admin::OverlayFileManifest {
                dat_file_type: 1,
                dat_file_id: 3,
                base_name: "client_local_English.dat".into(),
                base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                base_records: None,
                base_iterations: 1,
                exact_iterations: false,
                revisions: vec![2],
                records: vec![pyreal_protocol::admin::OverlayRecord {
                    id: kept.raw(),
                    iteration: 2,
                    size: 5,
                    sha256: kept_hash,
                }],
                tombstones: Vec::new(),
            }],
            part: None,
        };
        let mut patcher = DddPatcher::new(Some(OverlayTarget::with_bases(
            overlay.clone(),
            [(DatTarget::Local, base.clone())],
            "a world",
        )));
        patcher.on_manifest(&newer);
        assert_eq!(patcher.refused(), None);
        assert!(
            patcher.changed.contains(&DatTarget::Local),
            "the file is reopened"
        );
        drop(patcher);
        let w = overlay
            .writer(
                DatTarget::Local,
                &base,
                "client_local_English.dat",
                "a world",
                1,
            )
            .expect("the overlay");
        let held: Vec<DataId> = w.record_ids().collect();
        assert_eq!(
            held,
            [kept],
            "the dropped record is gone, the kept one stays"
        );
        drop(w);
        let layered = base.layered(std::sync::Arc::new(
            overlay
                .layer_over(DatTarget::Local, &base, Some("a world"))
                .expect("the layer opens")
                .expect("a layer"),
        ));
        assert_eq!(
            layered.read(DataId(0x2100_0003)).ok(),
            None,
            "the base never held 0x21000003, and the overlay no longer does"
        );
        assert_eq!(
            layered.read(kept).expect("the kept record"),
            b"older",
            "the newer overlay's record stays"
        );
        drop(scratch);
    }

    /// A base record an older overlay of the world deleted reads again once the manifest of a
    /// newer one no longer makes that deletion.
    #[test]
    fn a_deletion_a_newer_overlay_no_longer_makes_is_lifted() {
        let scratch = pyreal_dat::testing::ScratchDir::new("ddd-overlay-undelete")
            .expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        let base = language_file(&dir.join("base"), [0x2100_0001, 0x2100_0002], 1);
        let overlay = OverlayDir::new(&dir.join("overlay")).expect("an overlay folder");
        let hidden = DataId(0x2100_0001);
        {
            let mut w = overlay
                .writer(
                    DatTarget::Local,
                    &base,
                    "client_local_English.dat",
                    "a world",
                    1,
                )
                .expect("the older overlay");
            w.tombstone(hidden, 0, 2).expect("deleted");
            w.add_iteration(2, 1).expect("its revision");
            w.flush(1).expect("flushed");
        }
        let read = |overlay: &OverlayDir| {
            base.layered(std::sync::Arc::new(
                overlay
                    .layer_over(DatTarget::Local, &base, Some("a world"))
                    .expect("the layer opens")
                    .expect("a layer"),
            ))
            .read(hidden)
            .ok()
        };
        assert_eq!(read(&overlay), None, "the older overlay hides it");
        let newer = DddOverlayManifest {
            world_key: "a world".into(),
            total_bytes: 0,
            files: vec![pyreal_protocol::admin::OverlayFileManifest {
                dat_file_type: 1,
                dat_file_id: 3,
                base_name: "client_local_English.dat".into(),
                base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                base_records: None,
                base_iterations: 1,
                exact_iterations: false,
                revisions: vec![2],
                records: Vec::new(),
                tombstones: Vec::new(),
            }],
            part: None,
        };
        let mut patcher = DddPatcher::new(Some(OverlayTarget::with_bases(
            overlay.clone(),
            [(DatTarget::Local, base.clone())],
            "a world",
        )));
        patcher.on_manifest(&newer);
        assert_eq!(patcher.refused(), None);
        assert!(
            patcher.changed.contains(&DatTarget::Local),
            "the file is reopened"
        );
        drop(patcher);
        assert_eq!(
            read(&overlay).as_deref(),
            Some(&0x2100_0001u32.to_le_bytes()[..]),
            "the base's record reads again"
        );
        drop(scratch);
    }

    #[test]
    fn a_manifest_naming_the_bases_records_is_taken_over_a_file_laid_out_otherwise() {
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-base-records").expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        // The world's overlay was made over a file holding these records in the other order.
        let made = language_file(&dir.join("made"), [0x2100_0001, 0x2100_0002], 1);
        let base = language_file(&dir.join("base"), [0x2100_0002, 0x2100_0001], 9);
        assert_ne!(
            pyreal_dat::overlay::fingerprint(&made),
            pyreal_dat::overlay::fingerprint(&base)
        );
        let manifest = |records: Option<[u8; 32]>| DddOverlayManifest {
            world_key: "a world".into(),
            total_bytes: 0,
            files: vec![pyreal_protocol::admin::OverlayFileManifest {
                dat_file_type: 1,
                dat_file_id: 3,
                base_name: "client_local_English.dat".into(),
                base_fingerprint: pyreal_dat::overlay::fingerprint(&made),
                base_records: records,
                base_iterations: 1,
                exact_iterations: false,
                revisions: vec![2],
                records: Vec::new(),
                tombstones: Vec::new(),
            }],
            part: None,
        };
        let patcher = |tag: &str| {
            let overlay = OverlayDir::new(&dir.join(tag)).expect("an overlay folder");
            DddPatcher::new(Some(OverlayTarget::with_bases(
                overlay,
                [(DatTarget::Local, base.clone())],
                "a world",
            )))
        };
        let same = pyreal_dat::overlay::records_digest(&made).expect("the records");

        let mut taken = patcher("taken");
        taken.on_manifest(&manifest(Some(same)));
        assert_eq!(taken.refused(), None, "the same records are the same base");

        let mut other = patcher("other");
        other.on_manifest(&manifest(Some([0xCD; 32])));
        assert!(
            other.refused().is_some_and(|r| r.contains("records")),
            "{:?}",
            other.refused()
        );

        // A manifest that names no records names its base by its layout alone.
        let mut layout = patcher("layout");
        layout.on_manifest(&manifest(None));
        assert!(layout.refused().is_some_and(|r| r.contains("made against")));
        drop(scratch);
    }

    /// A deletion's mask is 0 (one record) or a run of high bits (a run of ids), the two kinds
    /// retail and the decompose tool make; any other mask would cost every read a set of its own,
    /// so a manifest naming one is refused.
    #[test]
    fn a_manifest_deleting_under_a_mask_that_is_not_a_run_of_high_bits_is_refused() {
        let scratch = pyreal_dat::testing::ScratchDir::new("ddd-masks").expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        let base = language_file(&dir.join("base"), [0x2100_0001, 0x2100_0002], 1);
        let manifest = |mask: u32| DddOverlayManifest {
            world_key: "a world".into(),
            total_bytes: 0,
            files: vec![pyreal_protocol::admin::OverlayFileManifest {
                dat_file_type: 1,
                dat_file_id: 3,
                base_name: "client_local_English.dat".into(),
                base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                base_records: None,
                base_iterations: 1,
                exact_iterations: false,
                revisions: vec![2],
                records: Vec::new(),
                tombstones: vec![pyreal_protocol::admin::OverlayTombstone {
                    id: 0x2100_0001,
                    mask,
                    iteration: 2,
                }],
            }],
            part: None,
        };
        for (mask, taken) in [
            (0, true),
            (0xFFFF_0000, true),
            (0xFFFF_FF00, true),
            (0x00FF_00FF, false),
            (0x0000_FFFF, false),
        ] {
            let overlay = OverlayDir::new(&dir.join(format!("{mask:x}"))).expect("a folder");
            let mut p = DddPatcher::new(Some(OverlayTarget::with_bases(
                overlay,
                [(DatTarget::Local, base.clone())],
                "a world",
            )));
            p.on_manifest(&manifest(mask));
            assert_eq!(
                p.refused().is_none(),
                taken,
                "{mask:#010X}: {:?}",
                p.refused()
            );
        }
        drop(scratch);
    }

    /// Records that come ahead of the world's name, written in the folder the run started on, go
    /// with the world into its own folder when it names itself, and are held to its manifest
    /// there: the one it names is kept, another refuses the world and goes.
    #[test]
    fn records_ahead_of_the_worlds_name_go_into_its_own_folder_and_are_held_to_its_manifest() {
        const ADDRESS: &str = "127.0.0.1:9000";
        const RECORD: u32 = 0x2100_0003;
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-each-world").expect("scratch directory");
        let base = language_file(&scratch.path().join("base"), [0x2100_0001, 0x2100_0002], 1);
        let body = vec![7u8; 24];
        let turn = |tag: &str, sent: &[u8]| {
            let root = scratch.path().join(tag);
            let start = crate::world_overlay::world_folder(&root, ADDRESS);
            let mut p = DddPatcher::new(Some(
                OverlayTarget::with_bases(
                    OverlayDir::new(&start).expect("a folder"),
                    [(DatTarget::Local, base.clone())],
                    ADDRESS,
                )
                .for_each_world_in(&root, ADDRESS, ADDRESS),
            ));
            p.on_interrogation();
            p.answered_for(None);
            let data = DddData {
                dat_file_type: 1,
                dat_file_id: 3,
                resource_type: 0x21,
                resource_id: RECORD,
                iteration: 2,
                compressed: 0,
                version: 1,
                data_size: u32::try_from(sent.len() + 4).unwrap(),
                data: sent.to_vec(),
            };
            assert!(p.on_data(&data).0.wrote(), "ahead of the name");
            p.on_manifest(&DddOverlayManifest {
                world_key: "World".into(),
                total_bytes: 0,
                files: vec![pyreal_protocol::admin::OverlayFileManifest {
                    dat_file_type: 1,
                    dat_file_id: 3,
                    base_name: "client_local_English.dat".into(),
                    base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                    base_records: None,
                    base_iterations: 1,
                    exact_iterations: false,
                    revisions: vec![2],
                    records: vec![pyreal_protocol::admin::OverlayRecord {
                        id: RECORD,
                        iteration: 2,
                        size: 24,
                        sha256: pyreal_dat::overlay::record_hash(&body),
                    }],
                    tombstones: Vec::new(),
                }],
                part: None,
            });
            (p, root, start)
        };

        let (mut p, root, start) = turn("named", &body);
        assert_eq!(p.refused(), None, "{:?}", p.notices());
        assert!(p.take_switched());
        let own = crate::world_overlay::world_folder(&root, "World");
        assert_eq!(p.dir(), Some(own.as_path()));
        assert!(
            OverlayDir::new(&start).unwrap().containers().is_empty(),
            "nothing is left where the run started"
        );
        let (_, action) = p.on_begin(&DddBeginDdd {
            data_expected: 24,
            revisions: vec![pyreal_protocol::admin::PatchRevision {
                dat_file_type: 1,
                dat_file_id: 3,
                iteration: 2,
                ids_to_download: vec![RECORD],
                ids_to_purge: Vec::new(),
            }],
        });
        assert!(
            action.send_end,
            "the record ahead of the name retired its download"
        );
        p.on_end();
        let dir = OverlayDir::new(&own).unwrap();
        assert_eq!(dir.world_key().as_deref(), Some("World"));
        let layer = dir
            .layer_over(DatTarget::Local, &base, Some("World"))
            .expect("the world's own")
            .expect("a container");
        assert_eq!(layer.read(DataId(RECORD)).unwrap(), body);

        let (p, root, _) = turn("forged", &[9u8; 24]);
        assert!(
            p.refused().is_some_and(|r| r.contains("not the record")),
            "{:?}",
            p.refused()
        );
        assert!(
            OverlayDir::new(&crate::world_overlay::world_folder(&root, "World"))
                .unwrap()
                .containers()
                .is_empty(),
            "the session's container goes with the refusal"
        );
        drop(p);
        drop(scratch);
    }

    /// A patcher over a language file holding two records, writing into a fresh overlay folder.
    fn local_patcher(scratch: &pyreal_dat::testing::ScratchDir) -> (DatFile, DddPatcher) {
        let base = language_file(&scratch.path().join("base"), [0x2100_0001, 0x2100_0002], 1);
        let overlay = OverlayDir::new(&scratch.path().join("overlay")).expect("an overlay folder");
        let p = DddPatcher::new(Some(OverlayTarget::with_bases(
            overlay,
            [(DatTarget::Local, base.clone())],
            "a world",
        )));
        (base, p)
    }

    /// A language-file record.
    fn local_data(id: u32, body: &[u8]) -> DddData {
        DddData {
            dat_file_type: 1,
            dat_file_id: 3,
            resource_type: 0x21,
            resource_id: id,
            iteration: 2,
            compressed: 0,
            version: 1,
            data_size: u32::try_from(body.len() + 4).unwrap(),
            data: body.to_vec(),
        }
    }

    /// A begin naming language-file revisions, each `(iteration, downloads)`.
    fn local_begin(revisions: &[(u32, &[u32])]) -> DddBeginDdd {
        DddBeginDdd {
            data_expected: 0,
            revisions: revisions
                .iter()
                .map(|(iteration, ids)| pyreal_protocol::admin::PatchRevision {
                    dat_file_type: 1,
                    dat_file_id: 3,
                    iteration: *iteration,
                    ids_to_download: ids.to_vec(),
                    ids_to_purge: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn a_refused_record_ends_the_patch_with_its_reason() {
        const RECORD: u32 = 0x2100_0003;
        let too_large = {
            let mut d = local_data(RECORD, &[0; 20]);
            d.compressed = 1;
            d.data[..4].copy_from_slice(&(64u32 << 20 | 1).to_le_bytes());
            d
        };
        let zero_version = DddData {
            version: 0,
            ..local_data(RECORD, &[1; 8])
        };
        let misfiled = local_data(0x0600_0001, &[1; 8]);
        let cases = [
            ("too-large", too_large, Refusal::RecordTooLarge),
            ("zero-version", zero_version, Refusal::UnreadableRecord),
            ("misfiled", misfiled, Refusal::OtherFiles),
        ];
        for (tag, data, want) in cases {
            let scratch = pyreal_dat::testing::ScratchDir::new(&format!("ddd-ends-{tag}"))
                .expect("scratch directory");
            let (_base, mut p) = local_patcher(&scratch);
            p.on_interrogation();
            p.on_begin(&local_begin(&[(2, &[RECORD])]));
            let (outcome, _) = p.on_data(&data);
            assert!(!outcome.wrote(), "{tag}");
            assert_eq!(p.refusal(), Some(&want), "{tag}: {:?}", p.notices());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_record_that_cannot_be_saved_ends_the_patch() {
        use std::os::unix::fs::PermissionsExt;
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-ends-unsaved").expect("scratch directory");
        let (_base, mut p) = local_patcher(&scratch);
        let overlay = scratch.path().join("overlay");
        std::fs::create_dir_all(&overlay).unwrap();
        std::fs::set_permissions(&overlay, std::fs::Permissions::from_mode(0o500)).unwrap();
        p.on_interrogation();
        p.on_begin(&local_begin(&[(2, &[0x2100_0003])]));
        let (outcome, _) = p.on_data(&local_data(0x2100_0003, &[1; 8]));
        std::fs::set_permissions(&overlay, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!outcome.wrote());
        assert_eq!(
            p.refusal(),
            Some(&Refusal::NotSaved { disk_full: false }),
            "{:?}",
            p.notices()
        );
    }

    #[test]
    fn with_no_overlay_folder_a_patch_with_downloads_is_refused_at_its_start() {
        let mut p = DddPatcher::new(None);
        p.on_interrogation();
        let (_, action) = p.on_begin(&local_begin(&[(2, &[0x2100_0003])]));
        assert_eq!(p.refusal(), Some(&Refusal::NoFolder));
        assert!(action.send_end, "nothing is waited for");
        // Nothing to download needs no folder.
        let mut q = DddPatcher::new(None);
        q.on_interrogation();
        let (_, action) = q.on_begin(&local_begin(&[]));
        assert_eq!(q.refusal(), None);
        assert!(action.send_end);
    }

    #[test]
    fn a_record_the_manifest_does_not_name_refuses_the_world_in_either_order() {
        const RECORD: u32 = 0x2100_0003;
        let named = vec![7u8; 24];
        let forged = local_data(RECORD, &[9u8; 24]);
        for record_first in [true, false] {
            let scratch =
                pyreal_dat::testing::ScratchDir::new(&format!("ddd-manifest-order-{record_first}"))
                    .expect("scratch directory");
            let (base, mut p) = local_patcher(&scratch);
            let manifest = DddOverlayManifest {
                world_key: "a world".into(),
                total_bytes: 0,
                files: vec![pyreal_protocol::admin::OverlayFileManifest {
                    dat_file_type: 1,
                    dat_file_id: 3,
                    base_name: "client_local_English.dat".into(),
                    base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                    base_records: None,
                    base_iterations: 1,
                    exact_iterations: false,
                    revisions: vec![2],
                    records: vec![pyreal_protocol::admin::OverlayRecord {
                        id: RECORD,
                        iteration: 2,
                        size: 24,
                        sha256: pyreal_dat::overlay::record_hash(&named),
                    }],
                    tombstones: Vec::new(),
                }],
                part: None,
            };
            p.on_interrogation();
            if record_first {
                p.on_data(&forged);
                p.on_manifest(&manifest);
            } else {
                p.on_manifest(&manifest);
                p.on_data(&forged);
            }
            assert_eq!(
                p.refusal(),
                Some(&Refusal::BadRecord),
                "record first: {record_first}: {:?}",
                p.notices()
            );
        }
    }

    #[test]
    fn early_records_the_save_kept_out_are_not_left_pending() {
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-early-kept").expect("scratch directory");
        let (_base, mut p) = local_patcher(&scratch);
        p.on_interrogation();
        let list = local_data(
            pyreal_dat::ITERATION_LIST.raw(),
            &pyreal_dat::iteration::encode(&[1, 2]),
        );
        assert!(matches!(
            p.on_data(&list).0,
            DataOutcome::IterationListKept { .. }
        ));
        let (_, action) = p.on_begin(&local_begin(&[(2, &[pyreal_dat::ITERATION_LIST.raw()])]));
        assert_eq!(p.pending(), 0);
        assert!(action.send_end, "the early list retired its download");
    }

    #[test]
    fn an_id_two_revisions_download_completes_both() {
        const RECORD: u32 = 0x2100_0003;
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-shared-id").expect("scratch directory");
        let (_base, mut p) = local_patcher(&scratch);
        p.on_interrogation();
        p.on_begin(&local_begin(&[(2, &[RECORD, RECORD]), (3, &[RECORD])]));
        let mut data = local_data(RECORD, &[1; 8]);
        data.iteration = 3;
        let (outcome, action) = p.on_data(&data);
        assert!(outcome.wrote(), "{outcome:?}");
        assert!(action.send_end, "nothing is left pending");
        p.on_end();
        let reader = DatFile::open(
            &OverlayDir::new(&scratch.path().join("overlay"))
                .unwrap()
                .container(DatTarget::Local),
        )
        .expect("the overlay");
        assert_eq!(reader.iteration_list().expect("iterations"), [2, 3]);
    }

    /// A manifest sent in parts is taken only once every part has come, in whatever order they
    /// came, and is then the manifest it was cut from: the same records held to their hashes and
    /// the same deletions. A part naming an index past its count is dropped.
    #[test]
    fn a_manifest_sent_in_parts_is_taken_once_every_part_has_come_in_any_order() {
        use pyreal_protocol::admin::{
            ManifestPart, OverlayFileManifest, OverlayRecord, OverlayTombstone,
        };
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-manifest-parts").expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        let base = language_file(&dir.join("base"), [0x2100_0001, 0x2100_0002], 1);
        let record = |i: u32| OverlayRecord {
            id: 0x2100_0010 + i,
            iteration: 2,
            size: 4,
            sha256: [u8::try_from(i).unwrap(); 32],
        };
        let tombstone = |i: u32| OverlayTombstone {
            id: 0x2100_0020 + i,
            mask: 0,
            iteration: 2,
        };
        let file =
            |revisions: Vec<u32>, records: Vec<OverlayRecord>, tombstones| OverlayFileManifest {
                dat_file_type: 1,
                dat_file_id: 3,
                base_name: "client_local_English.dat".into(),
                base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                base_records: None,
                base_iterations: 1,
                exact_iterations: false,
                revisions,
                records,
                tombstones,
            };
        let manifest = |files, part| DddOverlayManifest {
            world_key: "a world".into(),
            total_bytes: 77,
            files,
            part,
        };
        let whole = manifest(
            vec![file(
                vec![2],
                (0..5).map(record).collect(),
                (0..2).map(tombstone).collect(),
            )],
            None,
        );
        // The parts as a server cuts them: the file named again where its records run on, its
        // revisions only in the first, its deletions after its records.
        let of = |index| Some(ManifestPart { index, count: 3 });
        let parts = [
            manifest(
                vec![file(vec![2], (0..2).map(record).collect(), Vec::new())],
                of(0),
            ),
            manifest(
                vec![file(Vec::new(), (2..5).map(record).collect(), Vec::new())],
                of(1),
            ),
            manifest(
                vec![file(
                    Vec::new(),
                    Vec::new(),
                    (0..2).map(tombstone).collect(),
                )],
                of(2),
            ),
        ];
        let patcher = |tag: &str| {
            let overlay = OverlayDir::new(&dir.join(tag)).expect("an overlay folder");
            DddPatcher::new(Some(OverlayTarget::with_bases(
                overlay,
                [(DatTarget::Local, base.clone())],
                "a world",
            )))
        };
        let mut from_whole = patcher("whole");
        from_whole.on_manifest_part(&whole);
        assert!(from_whole.manifest_seen());
        assert_eq!(from_whole.expected.len(), 5);

        for (tag, order) in [
            ("in-order", [0, 1, 2]),
            ("backwards", [2, 1, 0]),
            ("mixed", [1, 2, 0]),
        ] {
            let mut p = patcher(tag);
            // A part past its count is no part of this manifest.
            let mut stray = parts[0].clone();
            stray.part = Some(ManifestPart { index: 3, count: 3 });
            p.on_manifest_part(&stray);
            for (n, i) in order.into_iter().enumerate() {
                assert!(!p.manifest_seen(), "{tag}: not before every part, {n} in");
                p.on_manifest_part(&parts[i]);
            }
            assert!(p.manifest_seen(), "{tag}: every part is in");
            assert_eq!(p.refused(), None, "{tag}");
            assert_eq!(p.expected, from_whole.expected, "{tag}: the same records");
            assert_eq!(
                p.manifest_tombstones, from_whole.manifest_tombstones,
                "{tag}: the same deletions"
            );
            assert_eq!(p.exact, from_whole.exact, "{tag}");
        }
        drop(scratch);
    }

    /// The deletions a manifest names are written once whether it comes before the patch's
    /// `0xF7E7`, after it, in parts on either side of it, twice before or after it, or after the
    /// patch's end: the records they name read no more, one the revision's own purge deleted is
    /// not deleted again, and the revision is recorded. A manifest sent twice names its deletions
    /// once. The `0xF7EA` of a patch with nothing to download waits for the rest of a manifest
    /// sent in parts; a manifest after the end names the file to read again.
    #[test]
    fn a_manifests_deletions_are_written_once_whichever_comes_first() {
        use pyreal_protocol::admin::{
            ManifestPart, OverlayFileManifest, OverlayTombstone, PatchRevision,
        };
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-late-deletions").expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        // Two records only the manifest deletes, one the revision purges as well, one that stays.
        let (only, also, purged, kept) = (0x2100_0001, 0x2100_0002, 0x2100_0003, 0x2100_0004);
        let base = language_file(&dir.join("base"), [only, also, purged, kept], 1);
        let file = |revisions: Vec<u32>, gone: &[u32]| OverlayFileManifest {
            dat_file_type: 1,
            dat_file_id: 3,
            base_name: "client_local_English.dat".into(),
            base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
            base_records: None,
            base_iterations: 1,
            exact_iterations: false,
            revisions,
            records: Vec::new(),
            tombstones: gone
                .iter()
                .map(|id| OverlayTombstone {
                    id: *id,
                    mask: 0,
                    iteration: 2,
                })
                .collect(),
        };
        let manifest = |files, part| DddOverlayManifest {
            world_key: "a world".into(),
            total_bytes: 0,
            files,
            part,
        };
        let whole = manifest(vec![file(vec![2], &[only, also, purged])], None);
        let of = |index| Some(ManifestPart { index, count: 2 });
        let parts = [
            manifest(vec![file(vec![2], &[only])], of(0)),
            manifest(vec![file(Vec::new(), &[also, purged])], of(1)),
        ];
        // Nothing to download: the revision only deletes.
        let begin = DddBeginDdd {
            data_expected: 0,
            revisions: vec![PatchRevision {
                dat_file_type: 1,
                dat_file_id: 3,
                iteration: 2,
                ids_to_download: Vec::new(),
                ids_to_purge: vec![purged],
            }],
        };
        let written = |p: &DddPatcher| -> usize {
            p.notices()
                .iter()
                .filter_map(|n| n.strip_prefix("0xF7E7 iteration 2: "))
                .filter_map(|n| n.split(' ').next()?.parse::<usize>().ok())
                .sum()
        };
        for tag in [
            "before",
            "after",
            "in-parts",
            "twice",
            "twice-before",
            "after-the-end",
        ] {
            let overlay = OverlayDir::new(&dir.join(tag)).expect("an overlay folder");
            let mut p = DddPatcher::new(Some(OverlayTarget::with_bases(
                overlay.clone(),
                [(DatTarget::Local, base.clone())],
                "a world",
            )));
            p.on_interrogation();
            let mut late = Vec::new();
            match tag {
                "before" => {
                    p.on_manifest_part(&whole);
                    assert!(p.on_begin(&begin).1.send_end, "{tag}");
                }
                "after" => {
                    assert!(p.on_begin(&begin).1.send_end, "{tag}");
                    assert!(!p.on_manifest_part(&whole).send_end, "{tag}: sent already");
                }
                "in-parts" => {
                    p.on_manifest_part(&parts[1]);
                    assert!(
                        !p.on_begin(&begin).1.send_end,
                        "{tag}: the 0xF7EA waits for the manifest's last part"
                    );
                    assert!(p.on_manifest_part(&parts[0]).send_end, "{tag}: then goes");
                }
                "twice" => {
                    assert!(p.on_begin(&begin).1.send_end, "{tag}");
                    p.on_manifest_part(&whole);
                    p.on_manifest_part(&whole);
                }
                "twice-before" => {
                    p.on_manifest_part(&whole);
                    p.on_manifest_part(&whole);
                    assert!(
                        p.notices()
                            .last()
                            .is_some_and(|n| n.ends_with("3 deletion(s)")),
                        "{tag}: named once: {:?}",
                        p.notices()
                    );
                    assert!(p.on_begin(&begin).1.send_end, "{tag}");
                }
                _ => {
                    assert!(p.on_begin(&begin).1.send_end, "{tag}");
                    p.on_end();
                    p.on_manifest_part(&whole);
                    late = p.take_late_changes();
                }
            }
            if tag != "after-the-end" {
                p.on_end();
            }
            assert_eq!(p.refused(), None, "{tag}");
            assert_eq!(
                written(&p),
                3,
                "{tag}: the purge and the manifest's two others, each once: {:?}",
                p.notices()
            );
            let ended_late = if tag == "after-the-end" {
                vec![DatTarget::Local]
            } else {
                Vec::new()
            };
            assert_eq!(late, ended_late, "{tag}: the file to read again");
            drop(p);
            let layered = base.layered(std::sync::Arc::new(
                overlay
                    .layer_over(DatTarget::Local, &base, Some("a world"))
                    .expect("the layer opens")
                    .expect("a layer"),
            ));
            for id in [only, also, purged] {
                assert_eq!(
                    layered.read(DataId(id)).ok(),
                    None,
                    "{tag}: {id:#010X} is deleted"
                );
            }
            assert_eq!(
                layered.read(DataId(kept)).expect("the kept record"),
                kept.to_le_bytes(),
                "{tag}"
            );
            let mut w = overlay
                .writer(
                    DatTarget::Local,
                    &base,
                    "client_local_English.dat",
                    "a world",
                    1,
                )
                .expect("the overlay");
            assert_eq!(w.tombstones().len(), 3, "{tag}: {:?}", w.tombstones());
            assert!(
                w.iterations().expect("its revisions").contains(&2),
                "{tag}: the revision is recorded"
            );
        }
        drop(scratch);
    }

    /// A world the client already keeps, reached at an address it has not played it at: named ahead
    /// of the patch's start, with its manifest to come behind it, the start's deletions go into the
    /// folder the client keeps for that world. The name alone is not taken for the manifest.
    #[test]
    fn a_world_named_ahead_of_the_patchs_start_is_patched_in_the_folder_kept_for_it() {
        const ADDRESS: &str = "127.0.0.1:9000";
        let scratch = pyreal_dat::testing::ScratchDir::new("ddd-named").expect("scratch");
        let (gone, kept) = (0x2100_0001, 0x2100_0002);
        let base = language_file(&scratch.path().join("base"), [gone, kept], 1);
        let root = scratch.path().join("server");
        let own = crate::world_overlay::world_folder(&root, "World");
        let mut w = pyreal_dat::overlay::OverlayWriter::open_or_create(
            &OverlayDir::new(&own)
                .expect("a folder")
                .container(DatTarget::Local),
            &base,
            "client_local_English.dat",
            "World",
            0,
        )
        .expect("the world's overlay");
        w.put(DataId(0x2100_0003), &[5; 24], 1, 2, 0)
            .expect("its record");
        w.add_iteration(2, 0).expect("its iteration");
        w.flush(0).expect("written");
        drop(w);
        let start = crate::world_overlay::world_folder(&root, ADDRESS);
        let mut p = DddPatcher::new(Some(
            OverlayTarget::with_bases(
                OverlayDir::new(&start).expect("a folder"),
                [(DatTarget::Local, base.clone())],
                ADDRESS,
            )
            .for_each_world_in(&root, ADDRESS, ADDRESS),
        ));
        p.on_interrogation();
        p.answered_for(None);
        let name = DddOverlayManifest {
            world_key: "World".into(),
            ..DddOverlayManifest::default()
        };
        p.on_manifest_part(&name);
        assert!(!p.manifest_seen(), "the manifest is still to come");
        assert!(p.take_switched());
        assert_eq!(p.dir(), Some(own.as_path()));
        p.on_begin(&DddBeginDdd {
            data_expected: 0,
            revisions: vec![pyreal_protocol::admin::PatchRevision {
                dat_file_type: 1,
                dat_file_id: 3,
                iteration: 3,
                ids_to_download: Vec::new(),
                ids_to_purge: vec![gone],
            }],
        });
        p.on_manifest_part(&DddOverlayManifest {
            files: vec![pyreal_protocol::admin::OverlayFileManifest {
                dat_file_type: 1,
                dat_file_id: 3,
                base_name: "client_local_English.dat".into(),
                base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                base_records: None,
                base_iterations: 1,
                exact_iterations: false,
                revisions: vec![3],
                records: Vec::new(),
                tombstones: vec![pyreal_protocol::admin::OverlayTombstone {
                    id: gone,
                    mask: 0,
                    iteration: 3,
                }],
            }],
            ..name
        });
        p.on_end();
        assert_eq!(p.refused(), None, "{:?}", p.notices());
        assert!(p.manifest_seen());
        let layer = OverlayDir::new(&own)
            .unwrap()
            .layer_over(DatTarget::Local, &base, Some("World"))
            .expect("the world's overlay")
            .expect("a container");
        assert!(layer.read(DataId(gone)).is_err(), "deleted there");
        assert!(
            !start.is_dir() || OverlayDir::new(&start).unwrap().containers().is_empty(),
            "nothing is written under the address"
        );
    }

    /// A world that named itself without its files has its manifest still to come with the patch:
    /// the `0xF7EA` waits for it though every record is in and no part of it has come, and goes
    /// with the last part, the records held to it. One that never comes ends the patch after a
    /// minute; coming later still, it is taken, not refused for the records of a patch that has
    /// ended. Nothing waits for a world that asked again after its name, nor for one with nothing
    /// to patch.
    #[test]
    fn a_patch_waits_for_the_manifest_of_a_world_that_named_itself_ahead_of_it() {
        use pyreal_protocol::admin::{ManifestPart, OverlayFileManifest, PatchRevision};
        use std::time::Duration;
        const MINUTE: Duration = Duration::from_secs(60);
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-due-manifest").expect("scratch directory");
        let (old, new) = (0x2100_0001, 0x2100_0002);
        let base = language_file(&scratch.path().join("base"), [old], 1);
        let data = vec![7u8; 24];
        let manifest = |sha256| DddOverlayManifest {
            world_key: "a world".into(),
            files: vec![OverlayFileManifest {
                dat_file_type: 1,
                dat_file_id: 3,
                base_name: "client_local_English.dat".into(),
                base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                base_records: None,
                base_iterations: 1,
                exact_iterations: false,
                revisions: vec![2],
                records: vec![pyreal_protocol::admin::OverlayRecord {
                    id: new,
                    iteration: 2,
                    size: 24,
                    sha256,
                }],
                tombstones: Vec::new(),
            }],
            ..DddOverlayManifest::default()
        };
        let whole = manifest(pyreal_dat::overlay::record_hash(&data));
        let name = DddOverlayManifest {
            files: Vec::new(),
            ..whole.clone()
        };
        let part = |m: &DddOverlayManifest, index| DddOverlayManifest {
            files: if index == 0 {
                m.files.clone()
            } else {
                Vec::new()
            },
            part: Some(ManifestPart { index, count: 2 }),
            ..m.clone()
        };
        let begin = |ids: &[u32]| DddBeginDdd {
            data_expected: 0,
            revisions: vec![PatchRevision {
                dat_file_type: 1,
                dat_file_id: 3,
                iteration: 2,
                ids_to_download: ids.to_vec(),
                ids_to_purge: Vec::new(),
            }],
        };
        let record = DddData {
            iteration: 2,
            ..local_data(new, &data)
        };
        let patcher = |tag: &str| {
            let overlay = OverlayDir::new(&scratch.path().join(tag)).expect("an overlay folder");
            let mut p = DddPatcher::new(Some(OverlayTarget::with_bases(
                overlay,
                [(DatTarget::Local, base.clone())],
                "a world",
            )));
            p.on_interrogation();
            p
        };
        // Named, patched, and every record in ahead of the manifest.
        let waiting = |tag: &str| {
            let mut p = patcher(tag);
            assert!(!p.on_manifest_part(&name).send_end, "{tag}");
            assert!(
                !p.end_held(),
                "{tag}: nothing waits before the patch starts"
            );
            assert!(!p.on_begin(&begin(&[new])).1.send_end, "{tag}");
            assert!(!p.on_data(&record).1.send_end, "{tag}: the 0xF7EA waits");
            assert!(p.end_held(), "{tag}");
            assert_eq!(p.pending(), 0, "{tag}");
            p
        };

        let mut p = waiting("in-parts");
        assert!(!p.on_manifest_part(&part(&whole, 1)).send_end, "one of two");
        assert!(p.on_manifest_part(&part(&whole, 0)).send_end, "both are in");
        assert!(p.manifest_seen());
        assert_eq!(p.on_end().applied, 1);
        assert_eq!(p.refused(), None, "{:?}", p.notices());

        let mut p = waiting("another-record");
        p.on_manifest_part(&manifest([9; 32]));
        assert_eq!(p.refusal(), Some(&Refusal::BadRecord), "it is held to it");

        let mut p = waiting("never");
        let at = Duration::from_secs;
        assert!(!p.end_if_parts_stall(at(5), MINUTE).send_end);
        assert!(!p.end_if_parts_stall(at(64), MINUTE).send_end);
        assert!(p.end_if_parts_stall(at(65), MINUTE).send_end, "a minute");
        assert!(!p.end_if_parts_stall(at(200), MINUTE).send_end, "once");
        p.on_end();
        assert!(!p.on_manifest_part(&whole).send_end, "late");
        assert!(p.manifest_seen());
        assert_eq!(p.refused(), None, "{:?}", p.notices());

        // The world asks again after its name, and then sends its patch with no manifest.
        let mut p = patcher("asked-again");
        p.on_manifest_part(&name);
        p.on_interrogation();
        assert!(!p.on_begin(&begin(&[new])).1.send_end);
        assert!(p.on_data(&record).1.send_end, "nothing is waited for");
        assert!(!p.end_held());

        // It has nothing to patch: its own `0xF7EA` is the end.
        let mut p = patcher("nothing-to-patch");
        p.on_manifest_part(&name);
        assert!(!p.end_held());
        p.on_end();
        assert!(!p.end_held());
        assert_eq!(p.phase(), DddPhase::RunTime);
        assert!(!p.end_if_parts_stall(at(100), MINUTE).send_end);
        assert_eq!(p.refused(), None, "{:?}", p.notices());
    }

    /// A patch whose `0xF7EA` waits for the rest of a manifest sent in parts waits a minute by the
    /// caller's clock from the last part that came; each part that comes starts the minute again.
    /// Then the parts held are dropped, the `0xF7EA` goes once, a part that comes later sends no
    /// second one, and the patch ends without the manifest's deletions, its revision recorded.
    #[test]
    fn a_patch_waits_a_minute_at_most_for_the_rest_of_a_manifest_sent_in_parts() {
        use pyreal_protocol::admin::{
            ManifestPart, OverlayFileManifest, OverlayTombstone, PatchRevision,
        };
        use std::time::Duration;
        const MINUTE: Duration = Duration::from_secs(60);
        let ms = Duration::from_millis;
        let scratch =
            pyreal_dat::testing::ScratchDir::new("ddd-stalled-parts").expect("scratch directory");
        let dir = scratch.path().to_path_buf();
        let (gone, kept) = (0x2100_0001, 0x2100_0002);
        let base = language_file(&dir.join("base"), [gone, kept], 1);
        let part =
            |index, revisions: Vec<u32>, tombstones: Vec<OverlayTombstone>| DddOverlayManifest {
                world_key: "a world".into(),
                total_bytes: 0,
                files: vec![OverlayFileManifest {
                    dat_file_type: 1,
                    dat_file_id: 3,
                    base_name: "client_local_English.dat".into(),
                    base_fingerprint: pyreal_dat::overlay::fingerprint(&base),
                    base_records: None,
                    base_iterations: 1,
                    exact_iterations: false,
                    revisions,
                    records: Vec::new(),
                    tombstones,
                }],
                part: Some(ManifestPart { index, count: 3 }),
            };
        let parts = [
            part(0, vec![2], Vec::new()),
            part(1, Vec::new(), Vec::new()),
            part(
                2,
                Vec::new(),
                vec![OverlayTombstone {
                    id: gone,
                    mask: 0,
                    iteration: 2,
                }],
            ),
        ];
        // Nothing to download: the patch waits only for the manifest.
        let begin = DddBeginDdd {
            data_expected: 0,
            revisions: vec![PatchRevision {
                dat_file_type: 1,
                dat_file_id: 3,
                iteration: 2,
                ids_to_download: Vec::new(),
                ids_to_purge: Vec::new(),
            }],
        };
        let overlay = OverlayDir::new(&dir.join("overlay")).expect("an overlay folder");
        let mut p = DddPatcher::new(Some(OverlayTarget::with_bases(
            overlay.clone(),
            [(DatTarget::Local, base.clone())],
            "a world",
        )));
        p.on_interrogation();
        p.on_manifest_part(&parts[0]);
        assert!(!p.end_held(), "nothing waits before the patch starts");
        assert!(!p.end_if_parts_stall(ms(0), MINUTE).send_end);
        assert!(!p.on_begin(&begin).1.send_end, "the 0xF7EA waits");
        assert!(p.end_held());
        // The minute starts when the end is first seen waiting, and again when a part comes in.
        for at in [10_000, 40_000, 69_999] {
            assert!(!p.end_if_parts_stall(ms(at), MINUTE).send_end, "{at} ms");
        }
        assert!(!p.on_manifest_part(&parts[1]).send_end, "two of three");
        for at in [69_999, 100_000, 129_998] {
            assert!(!p.end_if_parts_stall(ms(at), MINUTE).send_end, "{at} ms");
        }
        assert_eq!(p.phase(), DddPhase::Patching);
        assert!(
            p.end_if_parts_stall(ms(129_999), MINUTE).send_end,
            "a minute since the last part"
        );
        assert_eq!(p.phase(), DddPhase::EndSent);
        assert!(!p.end_held());
        assert!(
            p.notices()
                .iter()
                .any(|n| n.starts_with("0xF7EC 2 of the manifest's 3 part(s) came")),
            "{:?}",
            p.notices()
        );
        assert!(!p.end_if_parts_stall(ms(200_000), MINUTE).send_end, "once");
        // The last part, late, is no manifest of its own and sends nothing.
        assert!(!p.on_manifest_part(&parts[2]).send_end);
        assert!(!p.manifest_seen());
        p.on_end();
        assert_eq!(p.refused(), None);
        drop(p);
        let mut w = overlay
            .writer(
                DatTarget::Local,
                &base,
                "client_local_English.dat",
                "a world",
                1,
            )
            .expect("the overlay");
        assert!(w.tombstones().is_empty(), "the manifest's deletion is lost");
        assert!(
            w.iterations().expect("its revisions").contains(&2),
            "the revision is recorded"
        );
        drop(scratch);
    }

    #[test]
    fn the_four_dat_file_pairs_are_the_ones_ace_writes() {
        // GameMessageDDDDataMessage.cs's switch, transcribed.
        assert_eq!(target_from_wire(0, 1), Some(DatTarget::Portal));
        assert_eq!(target_from_wire(1, 2), Some(DatTarget::Cell));
        assert_eq!(target_from_wire(1, 3), Some(DatTarget::Local));
        assert_eq!(target_from_wire(HIFI, 1), Some(DatTarget::HighRes));
        assert_eq!(target_from_wire(1, 1), None);
        // "HiFi" little-endian. ACE computes it the same way and never writes the literal.
        assert_eq!(HIFI, 0x6946_6948);
    }

    #[test]
    fn the_request_message_is_the_qualified_data_id_and_nothing_else() {
        let m = request_message(1, DataId(0x0100_0134));
        assert_eq!(
            m,
            DddRequestData {
                resource_type: 1,
                resource_id: 0x0100_0134
            }
        );
    }
}
