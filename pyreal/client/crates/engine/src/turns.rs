//! A lock given to its askers in the order they asked. A standard mutex may be taken again by the
//! thread that just let go of it, however long another has waited.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Debug, Default)]
struct Line {
    /// The number the next asker gets.
    next: u64,
    /// The number whose turn it is.
    serving: u64,
}

/// The lock: held while the [`Turn`] it gives lives.
#[derive(Debug, Default)]
pub struct Turns {
    line: Mutex<Line>,
    moved: Condvar,
}

/// The lock, held.
#[derive(Debug)]
#[must_use = "the lock is let go when this is dropped"]
pub struct Turn<'a>(&'a Turns);

impl Turns {
    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for those who asked before, then holds the lock.
    pub fn take(&self) -> Turn<'_> {
        let mut line = self.line();
        let mine = line.next;
        line.next += 1;
        while line.serving != mine {
            line = self
                .moved
                .wait(line)
                .unwrap_or_else(PoisonError::into_inner);
        }
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.line().serving += 1;
        self.0.moved.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::Duration;

    /// The portal thread's pattern: held for a refresh, then asked for again at once.
    #[test]
    fn a_thread_that_takes_it_again_at_once_keeps_no_one_waiting() {
        let (turns, held, done) = (Turns::default(), AtomicU32::new(0), AtomicBool::new(false));
        std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let _turn = turns.take();
                    held.fetch_add(1, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            while held.load(Ordering::Relaxed) == 0 {
                std::thread::yield_now();
            }
            let mut most = 0;
            for _ in 0..20 {
                let asked = held.load(Ordering::Relaxed);
                let turn = turns.take();
                most = most.max(held.load(Ordering::Relaxed) - asked);
                drop(turn);
            }
            done.store(true, Ordering::Relaxed);
            // The hold under way, and one more if it was asked for between the count and the ask.
            assert!(most <= 2, "waited through {most} holds");
        });
    }

    #[test]
    fn a_panic_while_held_lets_the_next_in() {
        let turns = Turns::default();
        std::thread::scope(|s| {
            let _ = s
                .spawn(|| {
                    let _turn = turns.take();
                    panic!("while held");
                })
                .join();
        });
        drop(turns.take());
    }
}
