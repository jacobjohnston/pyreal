//! Work handed to a thread of its own, done in the order it was sent.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::platform::files;

/// A thread's jobs. The thread is started by the first, and keeps its files where the thread that
/// sent it does.
#[derive(Debug)]
pub struct Queue<J> {
    thread: Option<(Sender<J>, JoinHandle<()>)>,
    /// The jobs not yet done.
    waiting: Arc<AtomicUsize>,
}

impl<J> Default for Queue<J> {
    fn default() -> Self {
        Self {
            thread: None,
            waiting: Arc::default(),
        }
    }
}

impl<J: Send + 'static> Queue<J> {
    /// Hand on `job`, for `work` on the thread `name`, which is told how many jobs wait, its own
    /// among them. A thread that is already running goes on with the `work` it has.
    pub fn send(
        &mut self,
        job: J,
        name: &str,
        mut work: impl FnMut(J, &AtomicUsize) + Send + 'static,
    ) {
        if self.thread.as_ref().is_none_or(|(_, h)| h.is_finished()) {
            let (send, jobs) = channel();
            self.waiting = Arc::default();
            let waiting = Arc::clone(&self.waiting);
            let host = files::host();
            let run = move || {
                files::install(host);
                while let Ok(job) = jobs.recv() {
                    work(job, &waiting);
                    waiting.fetch_sub(1, Ordering::AcqRel);
                }
            };
            match std::thread::Builder::new().name(name.into()).spawn(run) {
                Ok(h) => self.thread = Some((send, h)),
                Err(error) => {
                    tracing::warn!(%error, "the thread {name} could not be started");
                    return;
                }
            }
        }
        if let Some((send, _)) = &self.thread {
            self.waiting.fetch_add(1, Ordering::AcqRel);
            if send.send(job).is_err() {
                self.waiting.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    /// Whether a job is not yet done.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.waiting.load(Ordering::Acquire) != 0
    }

    /// Wait for every job sent to be done.
    pub fn finish(&mut self) {
        if let Some((send, h)) = self.thread.take() {
            drop(send);
            let _ = h.join();
        }
    }
}
