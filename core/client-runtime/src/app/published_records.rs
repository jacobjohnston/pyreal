//! The world's published records in a session ([`crate::ac_overlay`]): what is kept of them is
//! laid over the files as the session starts, and a sync brings them up to date while it runs.
//!
//! The records come while the client draws. Each batch the sync hands over is laid over the files
//! again, every reader of the files is given the new ones ([`App::adopt_store`]), and a world
//! already built is built again around the player, since it may have drawn what a record now
//! replaces. Before a character is in the world that costs little and batches come often; in the
//! world they come [`IN_WORLD_PACE`] apart.
//!
//! Clients on one world share the folder, and one sync writes it at a time. A session that finds
//! another's sync at work lays nothing of the folder then, and lays it once that sync has let go
//! ([`PublishedRecords::stale`]).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::ac_overlay::address::Base;
use crate::ac_overlay::sync::{self, Event, Job, Outcome, Syncing};

/// How long a sync writes between batches before a character is in the world.
pub const BEFORE_WORLD_PACE: Duration = Duration::from_secs(2);
/// And once one is: each batch builds the world again.
pub const IN_WORLD_PACE: Duration = Duration::from_secs(10);
/// How often a session with no sync of its own looks whether a folder it could not lay is free.
const LAY_AGAIN_PACE: Duration = Duration::from_secs(2);

/// A world's published records, for the session on it.
#[derive(Debug)]
pub struct PublishedRecords {
    /// Where the world publishes them.
    pub base: Base,
    /// The folder they are kept in.
    pub root: PathBuf,
    sync: Option<Syncing>,
    started: bool,
    in_world: bool,
    /// How the session's sync ended, once it has.
    pub outcome: Option<Outcome>,
    /// The folder's stamp ([`sync::stamp`]) when it was last laid.
    laid: AtomicU64,
    /// A lay found another sync writing the folder and read nothing of it.
    owed: AtomicBool,
    /// When the folder was last looked at for an owed lay.
    looked: Instant,
}

impl PublishedRecords {
    /// The published records of the world `cfg` connects to, when it publishes any this client
    /// asks for ([`crate::ac_overlay::base_for`]) and the host keeps a cache.
    #[must_use]
    pub fn for_run(cfg: &crate::config::Config) -> Option<Self> {
        if !cfg.will_connect() {
            return None;
        }
        let base = crate::ac_overlay::base_for(
            cfg.published_records.as_deref(),
            crate::ac_overlay::list::bundled(),
            &cfg.host,
            cfg.port,
        )?;
        let root = crate::platform::files::cache_dir()?
            .join("published-records")
            .join(sync::folder_name(&base));
        Some(Self::kept_in(base, root))
    }

    /// The records published at `base`, kept in `root`.
    #[must_use]
    pub fn kept_in(base: Base, root: PathBuf) -> Self {
        Self {
            base,
            root,
            sync: None,
            started: false,
            in_world: false,
            outcome: None,
            laid: AtomicU64::new(0),
            owed: AtomicBool::new(false),
            looked: Instant::now(),
        }
    }

    /// `store` with what is kept of them over its files; with none while another sync writes
    /// the folder, which is then laid later ([`Self::stale`]).
    #[must_use]
    pub fn lay(&self, store: pyreal_dat::RetailDatStore) -> pyreal_dat::RetailDatStore {
        let handed_over = self.sync.as_ref().is_some_and(Syncing::handed_over);
        let (store, at) = sync::lay_noting(store, &self.root, &self.base, handed_over);
        if let Some(at) = at {
            self.laid.store(at, Ordering::Relaxed);
        }
        self.owed.store(at.is_none(), Ordering::Relaxed);
        store
    }

    /// Whether the folder is no longer what the files were last laid with: a lay read nothing
    /// of it, or a sync, this session's or another client's, has changed it since.
    #[must_use]
    pub fn stale(&self) -> bool {
        self.owed.load(Ordering::Relaxed)
            || sync::stamp(&self.root) != self.laid.load(Ordering::Relaxed)
    }

    /// Whether the folder keeps any.
    #[must_use]
    pub fn keeps_any(&self) -> bool {
        sync::current_folder(&self.root).is_some()
    }

    /// Whether a sync is running.
    #[must_use]
    pub fn syncing(&self) -> bool {
        self.sync.is_some()
    }

    /// End the sync, if one runs: it asks for no more records and lets go of the folder, and
    /// what it has written stays.
    pub fn stop(&mut self) {
        self.sync = None;
    }
}

impl<S: Shell> App<S> {
    /// `store` with the session's published records over it; with none for a world that
    /// publishes none.
    #[must_use]
    pub(super) fn with_published(
        &self,
        store: pyreal_dat::RetailDatStore,
    ) -> pyreal_dat::RetailDatStore {
        match &self.published {
            Some(p) => p.lay(store),
            None => store.without_published(),
        }
    }

    /// The published records of the world the configuration now names, in place of the last
    /// session's: what is kept of them is laid over the files before the world's characters are
    /// read, and another world's are taken away.
    pub(super) fn begin_published_records(&mut self) {
        self.published = PublishedRecords::for_run(&self.cfg);
        let lays = self
            .published
            .as_ref()
            .is_some_and(PublishedRecords::keeps_any);
        if lays || self.store.has_published() {
            self.lay_published_again();
        }
        if let Some(p) = &self.published {
            tracing::info!(
                "this world publishes records at {} (kept in {})",
                p.base.url(),
                p.root.display()
            );
        }
    }

    /// How many times a batch of the session's published records has been laid over the files
    /// since start-up. Each counts in [`Self::store_generation`] too: a host that does more than
    /// read the files again when that moves (the plugin host is built anew for other files) tells
    /// by this that they are the same files.
    #[must_use]
    pub fn published_lays(&self) -> u64 {
        self.published_lays
    }

    /// Lay the published records over the files as the folder now keeps them, and have every
    /// reader read the files again.
    fn lay_published_again(&mut self) {
        let fresh = self.with_published((*self.store).clone());
        self.published_lays += 1;
        self.adopt_store(std::sync::Arc::new(fresh));
        self.reload_store_tables();
        self.rebuild_world_after_patch();
    }

    /// Start the session's sync, once, when the host has given its fetcher.
    pub(super) fn start_published_sync(&mut self) {
        let (Some(p), Some(fetch)) = (self.published.as_mut(), self.fetch_body.clone()) else {
            return;
        };
        if std::mem::replace(&mut p.started, true) {
            return;
        }
        let job = Job {
            base: p.base.clone(),
            root: p.root.clone(),
            store: (*self.store).clone(),
            fetch,
        };
        match Syncing::start(job, BEFORE_WORLD_PACE) {
            Ok(s) => p.sync = Some(s),
            Err(e) => tracing::warn!("the published records' sync did not start: {e}"),
        }
    }

    /// The frame's share of the published records' sync: start it once the session is up and the
    /// host has given its fetcher, and lay each batch it hands over.
    pub(super) fn drive_published_records(&mut self) {
        let in_world = self.world.is_some();
        let Some(p) = self.published.as_mut() else {
            return;
        };
        if !p.started && self.link.is_some() {
            self.start_published_sync();
        }
        let Some(p) = self.published.as_mut() else {
            return;
        };
        if let Some(sync) = &p.sync {
            if in_world != p.in_world {
                p.in_world = in_world;
                sync.set_pace(if in_world {
                    IN_WORLD_PACE
                } else {
                    BEFORE_WORLD_PACE
                });
            }
        }
        while let Some(event) = self
            .published
            .as_mut()
            .and_then(|p| p.sync.as_mut())
            .and_then(Syncing::poll)
        {
            match event {
                Event::Planned {
                    fetch,
                    bytes,
                    kept,
                    dropped,
                } => tracing::info!(
                    "published records: {fetch} to fetch ({} kB), {kept} kept, {dropped} no longer \
                     published",
                    bytes / 1024
                ),
                Event::Landed { records } => {
                    self.lay_published_again();
                    tracing::info!(
                        "published records: {records} more laid over the files{}",
                        if in_world {
                            "; the world is built again"
                        } else {
                            ""
                        }
                    );
                    if let Some(sync) = self.published.as_mut().and_then(|p| p.sync.as_mut()) {
                        sync.laid();
                    }
                }
                Event::Finished(outcome) => {
                    if let Some(p) = self.published.as_mut() {
                        p.outcome = Some(outcome);
                        p.sync = None;
                    }
                    // The sync has let go of the folder. What it found there may be another
                    // client's work, which no batch of this session's told of.
                    if self.published.as_ref().is_some_and(PublishedRecords::stale) {
                        self.lay_published_again();
                    }
                }
            }
        }
        // With no sync of its own to say when, a session that could not lay the folder looks
        // now and then whether it is free.
        let Some(p) = self.published.as_mut() else {
            return;
        };
        if p.sync.is_none()
            && p.owed.load(Ordering::Relaxed)
            && p.looked.elapsed() >= LAY_AGAIN_PACE
        {
            p.looked = Instant::now();
            if !sync::being_written(&p.root) {
                self.lay_published_again();
            }
        }
    }
}
