//! When no item may move: never while a corpse or chest is being looted, a vendor or trade is
//! open, the character is busy or in portal space, or RynthAi is at something a move would get in
//! the way of. After any pause, moves wait a little longer: the next corpse, cast or buff is
//! often a moment away.

/// How long the way must have been clear before the next move.
pub const QUIET_MS: i64 = 1500;

/// What RynthAi is doing now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Bot {
    pub looting: bool,
    pub salvaging: bool,
    /// Buffing or healing.
    pub buffing: bool,
    pub making_ammo: bool,
    /// Something it sent has no answer yet.
    pub waiting: bool,
    pub fighting: bool,
}

/// What the gate looks at, read once a pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct GateInputs {
    pub in_portal_space: bool,
    pub looting: bool,
    pub vendor_open: bool,
    pub trading: bool,
    /// A use, a cast, an item move or an animation is under way.
    pub busy: bool,
    pub bot: Bot,
}

impl GateInputs {
    /// Why nothing may move, not counting the quiet time.
    #[must_use]
    pub const fn reason(&self, sort_in_combat: bool) -> Option<&'static str> {
        let b = &self.bot;
        Some(if self.in_portal_space {
            "portal space"
        } else if self.looting {
            "looting"
        } else if self.vendor_open {
            "vendor open"
        } else if self.trading {
            "trading"
        } else if self.busy {
            "busy"
        } else if b.looting {
            "RynthAi is looting"
        } else if b.salvaging {
            "RynthAi is salvaging"
        } else if b.buffing {
            "RynthAi is buffing"
        } else if b.making_ammo {
            "RynthAi is making ammo"
        } else if b.waiting {
            "RynthAi is waiting on the server"
        } else if b.fighting && !sort_in_combat {
            "RynthAi is fighting"
        } else {
            return None;
        })
    }
}

/// The reason, held for the quiet time after it clears.
#[derive(Debug, Clone, Copy, Default)]
pub struct Gate {
    paused: Option<(i64, &'static str)>,
}

impl Gate {
    pub fn evaluate(
        &mut self,
        inputs: &GateInputs,
        sort_in_combat: bool,
        now: i64,
    ) -> Option<&'static str> {
        if let Some(why) = inputs.reason(sort_in_combat) {
            self.paused = Some((now, why));
            return Some(why);
        }
        self.paused
            .filter(|(at, _)| now - at < QUIET_MS)
            .map(|(_, why)| why)
    }
}

/// Whether the open corpse or chest is being looted. It stays open after it has been looted, so it
/// only counts just after it opened or its contents changed.
#[derive(Debug, Clone, Copy, Default)]
pub struct LootWatch {
    open: Option<(u32, usize)>,
    changed_at: i64,
    looting_at: Option<i64>,
}

impl LootWatch {
    /// An open container counts this long after it changed.
    pub const ACTIVE_MS: i64 = 4000;
    /// And this long after that.
    pub const AFTER_MS: i64 = 1500;

    /// `open` is the open container and how many items it holds, `None` when that is not known.
    pub fn update(&mut self, open: Option<(u32, Option<usize>)>, now: i64) -> bool {
        if let Some((id, count)) = open {
            let changed = match self.open {
                Some((was, held)) => was != id || count.is_some_and(|c| c != held),
                None => true,
            };
            if changed {
                self.open = Some((id, count.unwrap_or(usize::MAX)));
                self.changed_at = now;
            }
            if now - self.changed_at < Self::ACTIVE_MS {
                self.looting_at = Some(now);
                return true;
            }
        }
        self.looting_at.is_some_and(|t| now - t < Self::AFTER_MS)
    }
}
