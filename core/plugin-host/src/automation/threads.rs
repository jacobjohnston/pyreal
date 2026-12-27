//! RynthAi's `ServerPolicy`: DreamWeave's owners asked for the dungeon patrol to be off in
//! Threads, that server's private copies of dungeons, and only there. The server tells where the
//! character is with two chat lines: the Thread Gem's just before the teleport into a Thread, and
//! `[REALM] ... eph=0/1` after each login and teleport. Leaving the Thread's landblock ends the
//! run too, so it stays with its dungeon when a line is missed.
//!
//! Where DreamWeave answers Pyreal's own question ([`pyreal_client_model::server_feed::zone`]),
//! that answer decides, and the lines decide from a teleport's start to its next one.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;

use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_navigation::dungeon::patrol::PATROL_OFF_MESSAGE;
use pyreal_plugin_api::BotFeature;

/// The part of a world's name that is DreamWeave's, any case (`PatrolOffInThreadsServers`).
const DREAMWEAVE: &str = "dreamweave";

/// DreamWeave's line just before the teleport into a Thread (`ThreadGemOpensLine`).
const THREAD_GEM_OPENS: &str = "The Thread Gem opens a way into ";

/// What `/ra dunnav-to` says in a Thread (`ServerPolicy.DunNavToOffMessage`).
pub const DUN_NAV_TO_OFF_MESSAGE: &str = "DreamWeave does not allow DunNav-To in Threads.";

/// A Thread run: its dungeon's landblock, 0 while it is not known, and the landblock the gem was
/// used in, 0 for a run learned from a `[REALM]` line (`ThreadRun`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadRun {
    pub landblock: u32,
    pub from: u32,
}

/// Whether the character is in a Thread, as DreamWeave's chat lines tell it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Threads {
    run: Option<ThreadRun>,
}

/// The landblock of dungeon cell `cell`, 0 outdoors or unknown (`DungeonLandblock`).
const fn dungeon_landblock(cell: u32) -> u32 {
    if cell & 0xFFFF >= 0x0100 {
        cell >> 16
    } else {
        0
    }
}

/// The `eph` of a `[REALM]` line: whether the character is in an instance of its own.
fn realm_eph(line: &str) -> Option<bool> {
    let head = line.strip_prefix("[REALM]")?.lines().next()?;
    head.split_whitespace().find_map(|w| match w {
        "eph=0" => Some(false),
        "eph=1" => Some(true),
        _ => None,
    })
}

impl Threads {
    /// The run the character is in, or is about to be.
    #[must_use]
    pub const fn run(&self) -> Option<ThreadRun> {
        self.run
    }

    /// Reads chat line `text` with the character in `cell`, 0 when unknown (`NoteChat`). True
    /// when it was one of the two lines.
    pub fn note_chat(&mut self, text: &str, cell: u32) -> bool {
        let line = text.trim_start();
        if line.starts_with(THREAD_GEM_OPENS) {
            let from = cell >> 16;
            self.run = Some(ThreadRun {
                landblock: 0,
                from: if from == 0 { u32::MAX } else { from },
            });
            return true;
        }
        let Some(eph) = realm_eph(line) else {
            return false;
        };
        // The teleport is done when the line comes: the character stands in the Thread already,
        // unless its place is still the one the gem was used in.
        let waits = self
            .run
            .is_some_and(|r| r.landblock == 0 && r.from == cell >> 16);
        if !eph {
            self.run = None;
        } else if !waits {
            self.run = Some(ThreadRun {
                landblock: dungeon_landblock(cell),
                from: 0,
            });
        }
        true
    }

    /// The server's own word that the character, now in `cell`, is in a Thread or not.
    pub fn told(&mut self, in_thread: bool, cell: u32) {
        self.run = in_thread.then(|| ThreadRun {
            landblock: dungeon_landblock(cell),
            from: 0,
        });
    }

    /// Whether the character, now in `cell`, is in a Thread (`InThread`): the run learns its
    /// landblock, and ends when the character leaves it.
    pub fn in_thread(&mut self, cell: u32) -> bool {
        let Some(run) = &mut self.run else {
            return false;
        };
        if cell == 0 || run.landblock == cell >> 16 {
            return true;
        }
        if run.landblock != 0 {
            self.run = None;
            return false;
        }
        // Still where the gem was used, or not in a dungeon yet: the teleport is on its way.
        let dungeon = dungeon_landblock(cell);
        if dungeon != run.from {
            run.landblock = dungeon;
        }
        true
    }
}

/// Whether the session is on DreamWeave, by its known host or its world's name
/// (`PatrolOffInThreadsOn`).
fn on_dreamweave(frame: &HookFrame<'_>) -> bool {
    frame.world.server_feed.dreamweave
        || frame
            .world_name
            .is_some_and(|w| w.to_ascii_lowercase().contains(DREAMWEAVE))
}

impl super::Native {
    /// The frame's chat read for DreamWeave's Thread lines, and the patrol, the explore and
    /// `/ra dunnav-to` turned off while the character is in a Thread (`ServerPolicy.PatrolOff`).
    /// The lines are read as the server sent them, before the chat hides or filters any.
    pub(super) fn threads_step(&mut self, frame: &HookFrame<'_>) {
        if !on_dreamweave(frame) {
            self.set_patrol_off(false);
            return;
        }
        let cell = self.world.obs.position.map_or(0, |p| p.cell);
        let was = self.threads.run().is_some();
        for l in frame.chat {
            self.threads.note_chat(&l.body, cell);
        }
        if let Some(in_thread) = frame.world.server_feed.zone.in_thread {
            self.threads.told(in_thread, cell);
        }
        let off = self.threads.in_thread(cell);
        if off != was {
            let line = if off {
                "in a Thread (the server says so)."
            } else {
                "out of the Thread."
            };
            cat_log!(
                info,
                "automation",
                LogCat::Navigation,
                "ServerPolicy: {line}"
            );
        }
        self.set_patrol_off(off);
        // Hunting an area indoors goes round the rooms as a patrol does.
        if off
            && self.engine.is_on(BotFeature::CombatRoam)
            && self.world.obs.position.is_some_and(|p| p.indoors())
        {
            self.asks
                .push(super::Ask::Switch(BotFeature::CombatRoam, false));
            self.tell(PATROL_OFF_MESSAGE.to_owned());
        }
    }

    const fn set_patrol_off(&mut self, off: bool) {
        self.dun_patrol.patrol_off = off;
        self.dun_hunt.patrol_off = off;
        self.dun_explore.patrol_off = off;
    }
}

#[cfg(test)]
#[path = "threads_tests.rs"]
mod tests;
