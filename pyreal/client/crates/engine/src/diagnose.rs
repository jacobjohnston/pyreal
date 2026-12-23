//! Switches for finding what hangs a graphics device: `diagnose.txt` in the settings folder, one
//! word a line, read once by [`crate::gpu_reset::start`]. Without the file nothing changes.
//!
//! A vapour kind's name ([`crate::puffs::KIND_NAMES`]) leaves that kind's marched bodies out,
//! `half` draws the big bodies whole without the half-size pass, `lamps` leaves the lamps out of
//! the marched vapour's light, `labels` names each translucent draw in Direct3D's removal
//! record without a reset this week, and `mirrors` draws metal and mirrors without mirroring
//! what stands round them (metal as before mirrors). `marched` draws soft vapour the old way, marched a
//! body at a time, in place of [`crate::vapour`]'s sum. `draws` sends each object draw on its own,
//! without [`crate::bulk`].

use std::sync::OnceLock;

/// The file, in the settings folder.
pub const FILE: &str = "diagnose.txt";

/// What the file asks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Diagnose {
    /// The vapour kinds left out, a bit each by [`crate::puffs`]'s numbers.
    pub kinds: u32,
    /// The big vapour bodies drawn whole, without the half-size pass.
    pub no_half: bool,
    /// The marched vapour lit without the lamps.
    pub no_lamps: bool,
    /// Each translucent draw labelled.
    pub labels: bool,
    /// Metal and mirrors drawn without mirroring what stands round them.
    pub no_mirrors: bool,
    /// Soft vapour marched, not summed ([`crate::vapour`]).
    pub marched: bool,
    /// Object draws sent one at a time ([`crate::bulk`]).
    pub no_bulk: bool,
}

impl Diagnose {
    /// The switches in `text`; words it doesn't know are skipped.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut d = Self::default();
        for word in text.split_whitespace().map(str::to_ascii_lowercase) {
            match word.as_str() {
                "half" => d.no_half = true,
                "lamps" => d.no_lamps = true,
                "labels" => d.labels = true,
                "mirrors" => d.no_mirrors = true,
                "marched" => d.marched = true,
                "draws" => d.no_bulk = true,
                w => {
                    if let Some(k) = crate::puffs::KIND_NAMES.iter().position(|n| *n == w) {
                        d.kinds |= 1 << k;
                    }
                }
            }
        }
        d
    }

    /// Whether vapour kind `kind` is left out.
    #[must_use]
    pub fn left_out(self, kind: u8) -> bool {
        self.kinds & 1u32.checked_shl(u32::from(kind)).unwrap_or(0) != 0
    }

    /// The switches as the file's words, for a report; empty without any.
    #[must_use]
    pub fn words(self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = crate::puffs::KIND_NAMES
            .iter()
            .enumerate()
            .filter(|(k, _)| self.kinds & (1 << k) != 0)
            .map(|(_, n)| *n)
            .collect();
        for (on, w) in [
            (self.no_half, "half"),
            (self.no_lamps, "lamps"),
            (self.labels, "labels"),
            (self.no_mirrors, "mirrors"),
            (self.marched, "marched"),
            (self.no_bulk, "draws"),
        ] {
            if on {
                out.push(w);
            }
        }
        out
    }
}

static SET: OnceLock<Diagnose> = OnceLock::new();

/// Reads the file in the settings folder `dir`. The first call holds.
pub fn read_in(dir: &std::path::Path) -> Diagnose {
    let d = std::fs::read_to_string(dir.join(FILE))
        .map(|t| Diagnose::parse(&t))
        .unwrap_or_default();
    *SET.get_or_init(|| d)
}

/// This run's switches: none until [`read_in`].
#[must_use]
pub fn get() -> Diagnose {
    SET.get().copied().unwrap_or_default()
}
