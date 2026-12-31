//! The world's published records in a session ([`crate::ac_overlay`]): what is kept of them is
//! laid over the files as the session starts, and a sync brings them up to date while it runs.
//!
//! The records come while the client draws. Each batch the sync hands over is laid over the files
//! again, every reader of the files is given the new ones ([`App::adopt_store`]), and a world
//! already built is built again around the player, since it may have drawn what a record now
//! replaces. Before a character is in the world batches come often; in the world they come
//! [`IN_WORLD_PACE`] apart.
//!
//! Laying a batch stops the frame for as long as the engine takes to be made again, about a
//! second. While a character is being made the batches are kept and not laid, and they are laid
//! together once that screen is left ([`PublishedRecords::held`]).
//!
//! A server may take log-ons only from addresses it has been told show its records
//! ([`crate::ac_overlay::hello_for`]). The log-on to one waits until the sync has told it
//! ([`PublishedRecords::holds_log_on`]), [`LOG_ON_WAIT`] at most.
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
/// How long the log-on waits for the server to be told that its records are shown.
pub const LOG_ON_WAIT: Duration = Duration::from_secs(10);
/// How often a session with no sync of its own looks whether a folder it could not lay is free.
const LAY_AGAIN_PACE: Duration = Duration::from_secs(2);

/// A world's published records, for the session on it.
#[derive(Debug)]
pub struct PublishedRecords {
    /// Where the world publishes them.
    pub base: Base,
    /// The folder they are kept in.
    pub root: PathBuf,
    /// Where the server is still to be told that its records are shown here.
    pub hello: Option<String>,
    /// When the sync began.
    began: Option<Instant>,
    sync: Option<Syncing>,
    started: bool,
    /// How often the sync was last asked to hand batches over.
    pace: Duration,
    /// Records came while a character was being made, and are laid once that screen is left.
    held: bool,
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
        let hello = crate::ac_overlay::hello_for(
            crate::ac_overlay::list::bundled(),
            &cfg.host,
            cfg.port,
            &base,
        );
        let root = crate::platform::files::cache_dir()?
            .join("published-records")
            .join(sync::folder_name(&base));
        Some(Self {
            hello,
            ..Self::kept_in(base, root)
        })
    }

    /// The records published at `base`, kept in `root`.
    #[must_use]
    pub fn kept_in(base: Base, root: PathBuf) -> Self {
        Self {
            base,
            root,
            hello: None,
            began: None,
            sync: None,
            started: false,
            pace: BEFORE_WORLD_PACE,
            held: false,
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

    /// Whether records wait to be laid until the character being made is done with.
    #[must_use]
    pub fn held(&self) -> bool {
        self.held
    }

    /// Whether the folder keeps any.
    #[must_use]
    pub fn keeps_any(&self) -> bool {
        sync::current_folder(&self.root).is_some()
    }

    /// Whether the log-on waits: the server is still to be told that its records are shown here.
    #[must_use]
    pub fn holds_log_on(&self) -> bool {
        self.hello.is_some()
    }

    /// Let the log-on go once it has waited [`LOG_ON_WAIT`].
    fn end_long_wait(&mut self) {
        if self.hello.is_some() && self.began.is_some_and(|t| t.elapsed() >= LOG_ON_WAIT) {
            tracing::warn!("the log-on waits no longer for the published records' manifest");
            self.hello = None;
        }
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
        if let Some(p) = &mut self.published {
            p.held = false;
        }
        let fresh = self.with_published((*self.store).clone());
        self.published_lays += 1;
        self.adopt_store(std::sync::Arc::new(fresh));
        self.reload_store_tables();
        self.rebuild_world_after_patch();
    }

    /// Whether the link sends no log-on yet, for the server is still to be told that its records
    /// are shown here. A host with no fetcher tells it nothing and waits for nothing.
    pub(super) fn log_on_held(&self) -> bool {
        self.fetch_body.is_some()
            && self
                .published
                .as_ref()
                .is_some_and(PublishedRecords::holds_log_on)
            && self
                .link
                .as_ref()
                .is_some_and(|l| l.net.status() == crate::net::LinkStatus::Idle)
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
            hello: p.hello.clone(),
        };
        p.began = Some(Instant::now());
        match Syncing::start(job, BEFORE_WORLD_PACE) {
            Ok(s) => p.sync = Some(s),
            Err(e) => {
                p.hello = None;
                tracing::warn!("the published records' sync did not start: {e}");
            }
        }
    }

    /// The frame's share of the published records' sync: start it once the session is up and the
    /// host has given its fetcher, and lay each batch it hands over, or hold it while a character
    /// is being made.
    pub(super) fn drive_published_records(&mut self) {
        let in_world = self.world.is_some();
        let creating = self.duties.creating_character && !in_world;
        let Some(p) = self.published.as_mut() else {
            return;
        };
        if !p.started && self.link.is_some() {
            self.start_published_sync();
        }
        let Some(p) = self.published.as_mut() else {
            return;
        };
        p.end_long_wait();
        if let Some(sync) = &p.sync {
            let pace = if p.held && !creating {
                // What was held is laid with the next record to come.
                Duration::ZERO
            } else if in_world {
                IN_WORLD_PACE
            } else {
                BEFORE_WORLD_PACE
            };
            if pace != p.pace {
                p.pace = pace;
                sync.set_pace(pace);
            }
        }
        while let Some(event) = self
            .published
            .as_mut()
            .and_then(|p| p.sync.as_mut())
            .and_then(Syncing::poll)
        {
            match event {
                Event::Greeted { answered } => {
                    if let Some(p) = self.published.as_mut() {
                        p.hello = None;
                    }
                    if answered {
                        tracing::info!("the server knows that its records are shown here");
                    }
                }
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
                Event::Landed { records } if creating => {
                    tracing::info!(
                        "published records: {records} more kept, to be laid once the character \
                         is made"
                    );
                    if let Some(p) = self.published.as_mut() {
                        p.held = true;
                        if let Some(sync) = p.sync.as_mut() {
                            sync.laid();
                        }
                    }
                }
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
                        p.hello = None;
                        p.sync = None;
                    }
                    // The sync has let go of the folder. What it found there may be another
                    // client's work, which no batch of this session's told of.
                    if self.published.as_ref().is_some_and(PublishedRecords::stale) {
                        if creating {
                            if let Some(p) = self.published.as_mut() {
                                p.held = true;
                            }
                        } else {
                            self.lay_published_again();
                        }
                    }
                }
            }
        }
        if creating {
            return;
        }
        let Some(p) = self.published.as_mut() else {
            return;
        };
        // The sync ended while a character was being made: what it brought is laid now.
        if p.sync.is_none() && p.held {
            self.lay_published_again();
            return;
        }
        // With no sync of its own to say when, a session that could not lay the folder looks
        // now and then whether it is free.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_on_waits_no_longer_than_its_limit() {
        let base = Base::parse("https://files.example.org/overlay").expect("a base");
        let mut p = PublishedRecords::kept_in(base, PathBuf::from("nowhere"));
        assert!(!p.holds_log_on(), "a server that is not to be told");
        p.hello = Some("http://play.example.org:9000/ac-overlay/hello".to_owned());
        p.end_long_wait();
        assert!(p.holds_log_on(), "the sync has not begun");
        p.began = Some(Instant::now());
        p.end_long_wait();
        assert!(p.holds_log_on());
        p.began = Instant::now().checked_sub(LOG_ON_WAIT);
        p.end_long_wait();
        assert!(!p.holds_log_on());
    }
}
