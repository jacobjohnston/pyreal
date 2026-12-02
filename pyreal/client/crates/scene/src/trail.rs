//! The run's last few events (entering the world, the landblock, settings, slow frames), kept so
//! a crash or a device loss can log what led up to it.
//!
//! Each event is one line with the seconds since the first one; the oldest go once
//! [`KEPT`] are held.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Instant;

/// The most events kept.
pub const KEPT: usize = 50;

struct Trail {
    started: Instant,
    events: VecDeque<(f64, String)>,
}

static TRAIL: Mutex<Option<Trail>> = Mutex::new(None);

/// Adds `event` to the trail.
pub fn note(event: impl Into<String>) {
    let mut t = TRAIL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let t = t.get_or_insert_with(|| Trail {
        started: Instant::now(),
        events: VecDeque::new(),
    });
    if t.events.len() == KEPT {
        t.events.pop_front();
    }
    let at = t.started.elapsed().as_secs_f64();
    t.events.push_back((at, event.into()));
}

/// The events kept, oldest first, each as `+SECONDS event`.
#[must_use]
pub fn lines() -> Vec<String> {
    let t = TRAIL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    t.as_ref().map_or_else(Vec::new, |t| {
        t.events
            .iter()
            .map(|(at, e)| format!("+{at:.1} s {e}"))
            .collect()
    })
}

/// The trail as a block for the log, `None` while it is empty.
#[must_use]
pub fn block() -> Option<String> {
    let lines = lines();
    (!lines.is_empty()).then(|| format!("the last events, oldest first:\n  {}", lines.join("\n  ")))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_trail_keeps_the_newest_events_oldest_first() {
        for i in 0..super::KEPT + 10 {
            super::note(format!("event {i}"));
        }
        let lines = super::lines();
        assert_eq!(lines.len(), super::KEPT);
        assert!(lines[0].ends_with("s event 10"), "{}", lines[0]);
        assert!(lines[super::KEPT - 1].ends_with(&format!("s event {}", super::KEPT + 9)));
        assert!(super::block().is_some_and(|b| b.starts_with("the last events, oldest first:")));
    }
}
