//! The automation's trace lines from the host: each `tracing` line of the automation and its
//! walks, kept by [`cat_log`] for its category while that category is traced, for the engine's
//! log to take each frame ([`take`]). The host's automation runs on one thread, so what is kept
//! is that thread's.

use std::cell::RefCell;

use pyreal_plugin_api::{LogCat, TraceLevels};

/// The most lines kept between frames; older ones are dropped.
const KEPT: usize = 1000;

#[derive(Default)]
struct Sink {
    levels: TraceLevels,
    lines: Vec<(LogCat, String)>,
}

thread_local! {
    static SINK: RefCell<Sink> = RefCell::new(Sink::default());
}

/// Which categories are traced; the lines of the others are no longer kept.
pub fn set_levels(levels: TraceLevels) {
    SINK.with(|s| {
        let mut s = s.borrow_mut();
        s.levels = levels;
        s.lines.retain(|(c, _)| levels.traced(*c));
    });
}

/// Whether `cat`'s lines are kept.
#[must_use]
pub fn wanted(cat: LogCat) -> bool {
    SINK.with(|s| s.borrow().levels.traced(cat))
}

/// Keep `line` for `cat`.
pub fn keep(cat: LogCat, line: String) {
    SINK.with(|s| {
        let mut s = s.borrow_mut();
        if s.lines.len() == KEPT {
            s.lines.remove(0);
        }
        s.lines.push((cat, line));
    });
}

/// The lines kept since the last call.
#[must_use]
pub fn take() -> Vec<(LogCat, String)> {
    SINK.with(|s| std::mem::take(&mut s.borrow_mut().lines))
}

/// `tracing::<level>!` under `target`, the line also kept for `cat` while it is traced.
macro_rules! cat_log {
    ($lvl:ident, $target:literal, $cat:expr, $($arg:tt)+) => {{
        let cat: pyreal_plugin_api::LogCat = $cat;
        if $crate::trace::wanted(cat) {
            $crate::trace::keep(cat, format!($($arg)+));
        }
        tracing::$lvl!(target: $target, $($arg)+);
    }};
}
pub(crate) use cat_log;

#[cfg(test)]
mod tests {
    use pyreal_plugin_api::{LogCat, TraceLevel, TraceLevels};

    #[test]
    fn only_a_traced_categorys_lines_are_kept() {
        let mut levels = TraceLevels::default();
        levels.set(LogCat::Doors, TraceLevel::Trace);
        super::set_levels(levels);
        cat_log!(
            info,
            "nav",
            LogCat::Doors,
            "door {:08X}: targeted",
            0x7000_0001_u32
        );
        cat_log!(info, "nav", LogCat::Navigation, "a walk");
        assert_eq!(
            super::take(),
            [(LogCat::Doors, "door 70000001: targeted".to_owned())]
        );
        assert!(super::take().is_empty(), "taken once");
        super::keep(LogCat::Doors, "kept".into());
        super::set_levels(TraceLevels::default());
        assert!(
            super::take().is_empty(),
            "a category turned off drops its lines"
        );
    }
}
