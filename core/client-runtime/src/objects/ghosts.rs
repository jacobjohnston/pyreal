//! Takes out the objects the server no longer holds for this player, so that no stale copy of a
//! monster stands in the way. ACE forgets an object that has been out of the player's view for 25
//! seconds (Empyrean 21) and sends no delete, so the same rule runs here. A monster that walks out
//! of the server's reach mid-move is never sent the move that takes it out, so one the server had
//! moving and has gone quiet about is counted out of view from its last word. An appraisal answer
//! with nothing in it is the server saying it has no such object, and while automation runs quiet
//! monsters close by are asked after.

use std::collections::BTreeMap;

use pyreal_primitives::{CellId, LocalTime, ObjectId, ServerTime};
use pyreal_rules::weenie::bitfield;

use super::ObjectStream;

/// How long an object is out of view, and quiet, before it is taken out: the server's 25 seconds
/// and the 5 it may be late in acting on them.
const FORGOTTEN_AFTER: f64 = 30.0;
/// How long a monster the server had moving may go unheard of before it has walked out of reach:
/// one moving in reach is sent its place five times a second.
const LEFT_REACH_AFTER: f64 = 5.0;
/// How often the view is looked over.
const VIEW_EVERY: f64 = 0.5;
/// How long a monster says nothing before it is asked after.
const QUIET_BEFORE_ASKING: f64 = 10.0;
/// How long before the same monster is asked after again.
const ASK_AGAIN_AFTER: f64 = 30.0;
/// The shortest time between two asks.
const ASK_GAP: f64 = 0.5;
/// How near a monster is asked after, in metres.
const ASK_RANGE: f32 = 30.0;

/// What the server counts as in view of a player standing in `cell`.
#[derive(Debug, Clone, Copy)]
pub(super) struct ServerView<'a> {
    pub cell: CellId,
    /// The cells the room lists as seen from it.
    pub stabs: &'a [CellId],
    /// Whether the land around is in view: outdoors, and from a room that is seen from outside.
    pub outside: bool,
}

impl ServerView<'_> {
    fn holds(&self, object: CellId) -> bool {
        object == self.cell
            || self.stabs.contains(&object)
            || (self.outside && neighbouring(self.cell, object))
    }
}

/// A monster the server last had moving over the ground, quiet for `quiet` seconds and off the
/// landblock the player stands in, has left the server's reach: no move of one in reach goes
/// unsent. One that gets home or stops is sent a motion that ends its moving.
fn left_reach(
    world: &pyreal_client_model::World,
    id: ObjectId,
    p: &super::Presence,
    here: CellId,
    quiet: f64,
) -> bool {
    if quiet < LEFT_REACH_AFTER || p.moving != Some(true) {
        return false;
    }
    let Some(at) = p.server_position.or(p.position) else {
        return false;
    };
    at.cell.landblock() != here.landblock()
        && world.weenie(id).is_some_and(|m| {
            m.is_creature() && !m.is_player() && m.pwd.bitfield & bitfield::ATTACKABLE != 0
        })
}

/// The same landblock or one of the eight around it.
fn neighbouring(a: CellId, b: CellId) -> bool {
    let (a, b) = (a.landblock().0, b.landblock().0);
    (a >> 8).abs_diff(b >> 8) <= 1 && (a & 0xFF).abs_diff(b & 0xFF) <= 1
}

#[derive(Debug, Clone, Copy, Default)]
struct Watched {
    /// When the server last sent anything about it.
    heard: f64,
    unseen_since: Option<f64>,
    /// Whether it was counted out of view for walking out of reach.
    left_reach: bool,
    /// How long it was out of view the last time it came back.
    last_away: Option<f64>,
    asked: Option<f64>,
}

#[derive(Debug, Default)]
pub(super) struct Watch {
    objects: BTreeMap<ObjectId, Watched>,
    looked: Option<f64>,
    asked: Option<f64>,
    /// Quiet monsters are asked after only while automation runs, since an appraisal can wake one.
    asking: bool,
    /// A line for each monster taken out, for the log file.
    lines: Vec<String>,
    /// A line for each other player gone from the client, for the log a bug report carries.
    players: Vec<String>,
}

impl Watch {
    fn heard(&mut self, id: ObjectId, now: f64) {
        self.objects.entry(id).or_default().heard = now;
    }

    pub(super) fn forget(&mut self, id: ObjectId) {
        self.objects.remove(&id);
    }

    pub(super) fn clear(&mut self) {
        self.objects.clear();
        self.looked = None;
        self.asked = None;
    }
}

impl ObjectStream {
    /// The server sent something about the object a message body opens with.
    pub(super) fn heard_of(&mut self, body: &[u8], now: f64) {
        let Some(id) = body.first_chunk::<4>() else {
            return;
        };
        let id = ObjectId(u32::from_le_bytes(*id));
        if self.presences.contains_key(&id) {
            self.ghosts.heard(id, now);
        }
    }

    /// Whether quiet monsters close by are asked after: while automation runs.
    pub fn ask_after_quiet_monsters_while(&mut self, running: bool) {
        self.ghosts.asking = running;
    }

    /// The monsters taken out since the last call, one line each.
    pub fn take_ghost_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ghosts.lines)
    }

    /// The other players gone since the last call, however they went, one line each.
    pub fn take_player_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ghosts.players)
    }

    /// Write down `id` going, where it is another player, before it goes.
    pub(super) fn note_player_gone(&mut self, id: ObjectId, why: &str, now: f64) {
        let line = self.player_line(id, why, now);
        self.ghosts.players.extend(line);
    }

    fn player_line(&self, id: ObjectId, why: &str, now: f64) -> Option<String> {
        (self.world.player != Some(id) && self.world.weenie(id)?.is_player())
            .then(|| self.line(id, why, now))?
    }

    /// The other players whose destruction deadline is past, each with its line.
    pub(super) fn players_due_to_go(&self, now: ServerTime) -> Vec<(ObjectId, String)> {
        let due = self.world.tables.doomed.iter().filter(|(_, t)| t.0 < now.0);
        due.filter_map(|(id, _)| {
            let why = "it had no loaded place for 25 s";
            Some((id, self.player_line(id, why, now.0)?))
        })
        .collect()
    }

    /// Keep the lines of the players of [`Self::players_due_to_go`] who went.
    pub(super) fn note_players_gone(&mut self, due: Vec<(ObjectId, String)>) {
        for (id, line) in due {
            if self.world.weenie(id).is_none() {
                self.ghosts.players.push(line);
            }
        }
    }

    /// The cell the player's body stands in, `None` while it is between places.
    fn player_cell(&self) -> Option<CellId> {
        self.world.physics(self.world.player?)?.cell
    }

    /// Look over what the server has in view from where the player stands.
    pub(super) fn watch_server_view(&mut self, now: f64, world: &pyreal_physics::PhysicsWorld) {
        if self.ghosts.looked.is_some_and(|t| now - t < VIEW_EVERY) {
            return;
        }
        self.ghosts.looked = Some(now);
        let Some(cell) = self.player_cell() else {
            self.watch_view(now, None);
            return;
        };
        if cell.is_outdoor() {
            self.watch_view(
                now,
                Some(ServerView {
                    cell,
                    stabs: &[],
                    outside: true,
                }),
            );
            return;
        }
        let room = world.land().env_cell(cell);
        self.watch_view(
            now,
            room.as_deref().map(|room| ServerView {
                cell,
                stabs: &room.stab_list,
                outside: room.seen_outside,
            }),
        );
    }

    /// Start or stop each world object's time out of view. With no view to judge by, nothing is
    /// out of it.
    fn watch_view(&mut self, now: f64, view: Option<ServerView<'_>>) {
        let player = self.world.player;
        for (&id, p) in &self.presences {
            let (Some(at), None) = (p.position, p.parent) else {
                self.ghosts.forget(id);
                continue;
            };
            if player == Some(id) || self.world.physics(id).is_none_or(|b| b.is_static()) {
                continue;
            }
            // Where its body is and where the server last put it: either in view keeps it.
            let seen = view.is_none_or(|v| {
                v.holds(at.cell) || p.server_position.is_some_and(|s| v.holds(s.cell))
            });
            let watched = self.ghosts.objects.entry(id).or_insert(Watched {
                heard: now,
                ..Watched::default()
            });
            let left =
                view.is_some_and(|v| left_reach(&self.world, id, p, v.cell, now - watched.heard));
            if seen && !left {
                if let Some(since) = watched.unseen_since.take() {
                    watched.last_away = Some(now - since);
                }
                watched.left_reach = false;
            } else {
                let from = if left { watched.heard } else { now };
                watched.unseen_since = Some(watched.unseen_since.map_or(from, |t| t.min(from)));
                watched.left_reach |= left;
            }
        }
    }

    /// Take out what the server has disowned and what it has had time to forget.
    pub(super) fn take_out_ghosts(
        &mut self,
        now: f64,
        mut dispatch: Option<&mut super::ObjectDispatch<'_>>,
    ) {
        let mut out: Vec<(ObjectId, bool)> = Vec::new();
        let disowned = std::mem::take(&mut self.world.disowned);
        // Between places the server has no landblock to look in, and disowns everything.
        if self.player_cell().is_some() {
            out.extend(
                disowned
                    .into_iter()
                    .filter(|id| {
                        self.presences
                            .get(id)
                            .is_some_and(|p| p.position.is_some() && p.parent.is_none())
                    })
                    .map(|id| (id, true)),
            );
        }
        // An object released with a destruction deadline waits out that deadline.
        let doomed = &self.world.tables.doomed;
        out.extend(
            self.ghosts
                .objects
                .iter()
                .filter(|(id, w)| {
                    w.unseen_since.is_some_and(|t| now - t >= FORGOTTEN_AFTER)
                        && now - w.heard >= FORGOTTEN_AFTER
                        && !doomed.contains_key(**id)
                })
                .map(|(&id, _)| (id, false)),
        );
        for (id, gone) in out {
            if !self.presences.contains_key(&id) {
                continue;
            }
            self.note_ghost(id, gone, now);
            if gone {
                self.stats.ghosts_gone += 1;
            } else {
                self.stats.ghosts_forgotten += 1;
            }
            match dispatch.as_mut() {
                Some(callback) => self.remove(id, LocalTime(now), Some(&mut **callback)),
                None => self.remove(id, LocalTime(now), None),
            }
            // What the client only forgot is there when the player comes back.
            if gone {
                self.world.note_corpse_loot_deleted(id);
            }
            self.ghosts.forget(id);
        }
    }

    /// Write down a monster being taken out, with what tells how it came to be left behind.
    fn note_ghost(&mut self, id: ObjectId, gone: bool, now: f64) {
        if !self.world.weenie(id).is_some_and(|w| w.is_creature()) {
            return;
        }
        let why = if gone {
            "the server does not hold it"
        } else {
            "the server has had time to forget it"
        };
        self.note_player_gone(id, why, now);
        let line = self.line(id, why, now);
        self.ghosts.lines.extend(line);
    }

    /// Where `id` stood as it went, and how long it was quiet and out of view.
    fn line(&self, id: ObjectId, why: &str, now: f64) -> Option<String> {
        let name = &self.world.weenie(id)?.pwd.name;
        let at = self.presences.get(&id)?.position?;
        let watched = self.ghosts.objects.get(&id).copied().unwrap_or_default();
        let player = self
            .world
            .player
            .and_then(|p| self.presences.get(&p))
            .and_then(|p| p.position);
        let away = match (watched.unseen_since, watched.last_away) {
            (Some(since), _) if watched.left_reach => {
                format!("walked out of reach while moving {:.0} s ago", now - since)
            }
            (Some(since), _) => format!("out of view for {:.0} s", now - since),
            (None, Some(last)) => format!("in view, last out of it for {last:.0} s"),
            (None, None) => "in view, never out of it".to_owned(),
        };
        let from = player.map_or_else(String::new, |p| {
            format!(
                ", {:.0} m off from cell {:08X}",
                pyreal_primitives::position::distance(&p, &at),
                p.cell.0
            )
        });
        Some(format!(
            "{name} {:08X} taken out as {why}: cell {:08X}{from}, quiet for {:.0} s, {away}",
            id.0,
            at.cell.0,
            now - watched.heard,
        ))
    }

    /// The nearest quiet monster that has not been asked after lately.
    fn next_to_ask(&self, now: f64) -> Option<ObjectId> {
        if !self.ghosts.asking || self.ghosts.asked.is_some_and(|t| now - t < ASK_GAP) {
            return None;
        }
        self.player_cell()?;
        let here = self.presences.get(&self.world.player?)?.position?;
        self.ghosts
            .objects
            .iter()
            .filter(|(_, w)| {
                now - w.heard >= QUIET_BEFORE_ASKING
                    && w.asked.is_none_or(|t| now - t >= ASK_AGAIN_AFTER)
            })
            .filter_map(|(&id, _)| {
                let m = self.world.weenie(id)?;
                if !m.is_creature() || m.is_player() || m.pwd.bitfield & bitfield::ATTACKABLE == 0 {
                    return None;
                }
                // The examine window asks after what it shows by itself.
                if self.world.appraisal.examining == Some(id) {
                    return None;
                }
                let p = self.presences.get(&id).filter(|p| p.parent.is_none())?;
                let off = pyreal_primitives::position::distance(&here, &p.position?);
                (off <= ASK_RANGE).then_some((id, off))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// Ask the server about one quiet monster. One it no longer holds is answered with nothing,
    /// which takes it out.
    pub(super) fn ask_after_quiet_monsters<T: pyreal_primitives::Transport>(
        &mut self,
        now: f64,
        session: &mut pyreal_client_net::client_session::Session<T>,
    ) {
        let Some(id) = self.next_to_ask(now) else {
            return;
        };
        let mut ask = pyreal_client_model::RecordingRequests::default();
        self.world.attempt_appraise(&mut ask, id);
        let mut sent = false;
        for request in &ask.0 {
            sent |= crate::requests::send_request(session, request);
        }
        if sent {
            self.stats.ghost_asks += 1;
        }
        self.ghosts.asked = Some(now);
        if let Some(w) = self.ghosts.objects.get_mut(&id) {
            w.asked = Some(now);
        }
    }
}

#[cfg(test)]
#[path = "ghosts_tests.rs"]
mod tests;
