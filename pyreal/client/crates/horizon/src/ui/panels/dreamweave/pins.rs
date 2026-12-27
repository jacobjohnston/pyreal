//! DreamWeave's map pins (`0x44570009` to `0x4457000B`): up to five named places the server keeps
//! for each character, one of them its quest's at times. Pyreal keeps none of its own: it asks for
//! a change and the server sends all five back.

use pyreal_primitives::ObjectId;

use super::quests::{message, nav, Reader, Route};
use crate::art::Image;
use crate::ui::game::GameState;
use crate::ui::panels::map::spot_in;
use crate::ui::waypoint::{edge_distance, Waypoint};

/// Asks for the pins.
pub const SUBSCRIBE: u32 = 0x4457_0009;
/// The pins.
pub const UPDATE: u32 = 0x4457_000A;
/// Asks for a change to them.
pub const REQUEST: u32 = 0x4457_000B;
/// The version of the messages read here.
const VERSION: u32 = 1;
/// The most pins there are.
pub const SLOTS: u8 = 5;
/// The longest name, in bytes.
pub const NAME_BYTES: usize = 32;

/// Each slot's color, as DreamWeave's web client has them.
const COLORS: [u32; SLOTS as usize] = [
    0xFFFF_4A4A,
    0xFF4A_9BFF,
    0xFF46_E07A,
    0xFFFF_C23A,
    0xFFB4_6BFF,
];

/// What the pin's picture is kept under.
pub const PICTURE_KEY: &str = "dreamweave.pin";
/// The picture's side in its pixels, and the pin's tip as a share of it from the top.
const SIDE: u16 = 64;
pub const TIP: f32 = 61.0 / 64.0;

/// A change to ask for.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// A pin where the character stands, at the object or at the map's `(ns, ew)`.
    Here(u8, String),
    Target(u8, ObjectId, String),
    Map(u8, (f64, f64), String),
    Clear(u8),
    Hide(u8),
    Show(u8),
    Rename(u8, String),
    ClearAll,
}

impl Ask {
    /// The whole message.
    #[must_use]
    pub fn message(&self) -> Vec<u8> {
        let none = ObjectId(0);
        let off = (0.0, 0.0);
        let (op, slot, target, at, name) = match self {
            Self::Here(s, n) => (1u8, *s, none, off, n.as_str()),
            Self::Target(s, id, n) => (2, *s, *id, off, n.as_str()),
            Self::Map(s, at, n) => (3, *s, none, *at, n.as_str()),
            Self::Clear(s) => (4, *s, none, off, ""),
            Self::Hide(s) => (5, *s, none, off, ""),
            Self::Show(s) => (6, *s, none, off, ""),
            Self::Rename(s, n) => (7, *s, none, off, n.as_str()),
            Self::ClearAll => (8, 0, none, off, ""),
        };
        let name = cut(name.trim());
        let mut b = VERSION.to_le_bytes().to_vec();
        b.extend([op, slot, 0, 0]);
        b.extend(target.0.to_le_bytes());
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: map coordinates.
        for v in [at.0 as f32, at.1 as f32] {
            b.extend(v.to_le_bytes());
        }
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: at most NAME_BYTES.
        b.extend((name.len() as u16).to_le_bytes());
        b.extend(name.as_bytes());
        message(REQUEST, &b)
    }
}

/// `name` within [`NAME_BYTES`].
fn cut(name: &str) -> &str {
    &name[..name.floor_char_boundary(NAME_BYTES)]
}

/// The message that asks for the pins.
#[must_use]
pub fn subscribe() -> Vec<u8> {
    message(SUBSCRIBE, &VERSION.to_le_bytes())
}

/// A pin.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// 1 to 5.
    pub slot: u8,
    /// The server's own, at the tracked quest's place: it is neither renamed nor cleared.
    pub quest: bool,
    pub hidden: bool,
    pub indoors: bool,
    /// In a realm other than the character's.
    pub elsewhere: bool,
    pub cell: u32,
    pub pos: [f32; 3],
    pub label: String,
    /// The dungeon an indoor pin is in.
    pub place: String,
}

impl Pin {
    /// Its color.
    #[must_use]
    pub fn color(&self) -> u32 {
        COLORS[usize::from(self.slot.clamp(1, SLOTS) - 1)]
    }

    /// Its name, or its number when it has none.
    #[must_use]
    pub fn name(&self) -> String {
        if self.label.is_empty() {
            format!("Pin {}", self.slot)
        } else {
            self.label.clone()
        }
    }

    /// Its place on the map; none in a dungeon or another realm.
    #[must_use]
    pub fn waypoint(&self) -> Option<Waypoint> {
        if self.indoors || self.elsewhere {
            return None;
        }
        let (ns, ew) = spot_in(self.cell, self.pos[0], self.pos[1]);
        Some(Waypoint {
            ns,
            ew,
            name: Some(self.name()),
        })
    }
}

/// The pins this session.
#[derive(Debug, Clone, Default)]
pub struct Pins {
    pub subscribed: bool,
    /// The server has sent them.
    pub heard: bool,
    pub disabled: bool,
    pub list: Vec<Pin>,
    /// The pin the way is shown to, and the way as last sent.
    pub way: Option<u8>,
    pub route: Option<Route>,
    /// The pin the player just cleared (0 for all of them), which is no arrival.
    pub cleared: Option<u8>,
    /// The pin being renamed and its name so far.
    pub renaming: Option<(u8, String)>,
    /// Clear All was pressed and waits for a yes.
    pub clearing: bool,
    /// The list's buttons as drawn last, each with its pin, 0 for those over the list.
    pub buttons: Vec<(u8, &'static str, crate::draw::Rect)>,
}

impl Pins {
    /// Take a `0x4457000A` body: all the pins, or that the server has them off. A broken one
    /// changes nothing. Whether it was taken.
    pub fn hear(&mut self, body: &[u8]) -> bool {
        let Some(list) = read(body) else {
            return false;
        };
        self.heard = true;
        self.disabled = list.is_none();
        self.list = list.unwrap_or_default();
        let kept = |s: u8| self.list.iter().any(|p| p.slot == s);
        if let Some(slot) = self.way.filter(|s| !kept(*s)) {
            // The server takes a pin away when the character reaches it.
            let by_hand = self.cleared.is_some_and(|c| c == 0 || c == slot);
            self.route = (!by_hand).then_some(Route::Cleared(2));
            self.way = None;
        }
        self.cleared = None;
        if self.renaming.as_ref().is_some_and(|(s, _)| !kept(*s)) {
            self.renaming = None;
        }
        true
    }

    /// Take the way to pin `slot`, or that ways are off.
    pub fn hear_way(&mut self, slot: u8, route: &Route) {
        if *route != Route::Disabled && self.way != Some(slot) {
            return;
        }
        // Put off, the way is asked for again and stays shown.
        if matches!(route, Route::Cleared(why) if super::quests::asks_again(*why)) {
            self.route = Some(Route::Pending);
            return;
        }
        self.route = Some(route.clone());
        if matches!(route, Route::Cleared(_) | Route::Disabled) {
            self.way = None;
        }
    }

    /// Whether pins can be set and shown.
    #[must_use]
    pub const fn on(&self) -> bool {
        self.heard && !self.disabled
    }

    /// The first slot with no pin.
    #[must_use]
    pub fn free(&self) -> Option<u8> {
        (1..=SLOTS).find(|s| self.list.iter().all(|p| p.slot != *s))
    }

    #[must_use]
    pub fn get(&self, slot: u8) -> Option<&Pin> {
        self.list.iter().find(|p| p.slot == slot)
    }

    /// The pins the map and the radar show, with their places.
    #[must_use]
    pub fn shown(&self) -> Vec<(Pin, Waypoint)> {
        self.list
            .iter()
            .filter(|p| !p.hidden)
            .filter_map(|p| Some((p.clone(), p.waypoint()?)))
            .collect()
    }

    /// Show the way to pin `slot`, or stop when it is the one shown: the messages to send.
    pub fn toggle_way(&mut self, slot: u8) -> Vec<Vec<u8>> {
        let was = self.way.take();
        self.route = None;
        let mut out: Vec<Vec<u8>> = was.map(|s| nav(2, s)).into_iter().collect();
        if was == Some(slot) {
            return out;
        }
        self.way = Some(slot);
        self.route = Some(Route::Pending);
        out.push(nav(1, slot));
        out
    }
}

/// A new pin's name when it is set where the character stands: its coordinates, or its number.
#[must_use]
pub fn name_here(state: &GameState, slot: u8) -> String {
    match state.here.filter(|_| !state.in_dungeon) {
        Some((ns, ew)) => pyreal_client_model::cmd::waypoint::place_text(ns, ew),
        None => format!("Pin {slot}"),
    }
}

/// The pins of a body, `None` inside when the server has them off; `None` when it is broken.
#[allow(clippy::option_option)]
fn read(body: &[u8]) -> Option<Option<Vec<Pin>>> {
    let mut r = Reader::new(body);
    if r.u32().ok()? != VERSION {
        return None;
    }
    let (kind, _) = (r.u8().ok()?, r.u8().ok()?);
    let count = r.u16().ok()?;
    let _now = r.u32().ok()?;
    match kind {
        0 if count <= u16::from(SLOTS) => {}
        2 => return Some(None),
        _ => return None,
    }
    let mut list: Vec<Pin> = Vec::new();
    for _ in 0..count {
        let mut e = r.block(24).ok()?;
        let (slot, flags) = (e.u8().ok()?, e.u8().ok()?);
        let cell = e.u32().ok()?;
        let pos = [e.f32().ok()?, e.f32().ok()?, e.f32().ok()?];
        let _realm = e.u16().ok()?;
        let (label, place) = (e.str().ok()?, e.str().ok()?);
        let taken = list.iter().any(|p| p.slot == slot);
        if !(1..=SLOTS).contains(&slot) || taken || !pos.iter().all(|v| v.is_finite()) {
            return None;
        }
        list.push(Pin {
            slot,
            quest: flags & 1 != 0,
            hidden: flags & 2 != 0,
            indoors: flags & 4 != 0,
            elsewhere: flags & 8 != 0,
            cell,
            pos,
            label,
            place,
        });
    }
    list.sort_by_key(|p| p.slot);
    Some(Some(list))
}

/// A pin's picture, white in a dark edge to be drawn in its color, its tip at [`TIP`] in the
/// middle.
#[must_use]
pub fn picture() -> Image {
    // A round head on a point.
    const POINT: [(f32, f32); 3] = [(14.6, 34.0), (49.4, 34.0), (32.0, 61.0)];
    let mut bgra = Vec::new();
    for (y, x) in (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (y, x))) {
        let (x, y) = (f32::from(x) + 0.5, f32::from(y) + 0.5);
        let from_head = ((x - 32.0).powi(2) + (y - 23.0).powi(2)).sqrt();
        let d = (from_head - 20.5).min(edge_distance(&POINT, x, y));
        let cover = (0.5 - d).clamp(0.0, 1.0);
        let fill = (0.5 - d - 3.5).clamp(0.0, 1.0) * (from_head - 6.5).clamp(0.0, 1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: shares of a byte.
        let (light, alpha) = ((12.0 + 243.0 * fill) as u8, (cover * 255.0) as u8);
        bgra.extend([light, light, light, alpha]);
    }
    Image {
        width: u32::from(SIDE),
        height: u32::from(SIDE),
        bgra,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::quests::tests::W;
    use super::*;

    /// A body of `kind` with `pins`, each its slot, flags, label and dungeon.
    pub(crate) fn body(kind: u8, pins: &[(u8, u8, &str, &str)]) -> Vec<u8> {
        let count = u16::try_from(pins.len()).unwrap();
        let mut b = W::default().u32(1).u8(kind).u8(0).u16(count).u32(1000);
        for (slot, flags, label, place) in pins {
            let at = W::default().u8(*slot).u8(*flags).u32(0xA9B4_0022);
            let at = at.f32(84.0).f32(102.0).f32(20.0).u16(0);
            b = b.block(at.s(label).s(place));
        }
        b.0
    }

    #[test]
    fn the_pins_are_read_and_each_snapshot_replaces_them() {
        let mut pins = Pins::default();
        assert!(!pins.on());
        assert!(pins.hear(&body(
            0,
            &[(3, 1 | 4, "The Lost Ring", "Mite Maze"), (1, 2, "Home", "")]
        )));
        assert!(pins.on());
        let slots: Vec<u8> = pins.list.iter().map(|p| p.slot).collect();
        assert_eq!(slots, [1, 3]);
        assert_eq!(pins.free(), Some(2));
        let home = pins.get(1).unwrap();
        assert!(home.hidden && !home.quest);
        let at = home.waypoint().unwrap();
        assert!(
            (at.ns - 42.475).abs() < 0.01 && (at.ew - 33.6).abs() < 0.01,
            "{at:?}"
        );
        let quest = pins.get(3).unwrap();
        assert!(quest.quest && quest.waypoint().is_none(), "in a dungeon");
        assert!(pins.shown().is_empty(), "one hidden, one in a dungeon");
        assert!(pins.hear(&body(2, &[])));
        assert!(pins.disabled && pins.list.is_empty() && !pins.on());
    }

    #[test]
    fn a_broken_message_changes_nothing() {
        let mut pins = Pins::default();
        let whole = body(0, &[(1, 0, "Home", "")]);
        assert!(pins.hear(&whole));
        for cut in 0..whole.len() {
            assert!(!pins.hear(&whole[..cut]), "{cut} bytes");
        }
        assert!(!pins.hear(&body(0, &[(6, 0, "", "")])), "no sixth slot");
        assert!(!pins.hear(&body(0, &[(1, 0, "", ""), (1, 0, "", "")])));
        assert!(!pins.hear(&body(1, &[])), "another kind");
        assert_eq!(pins.list.len(), 1);
    }

    #[test]
    fn a_request_names_its_slot_and_place_with_the_name_cut_to_size() {
        assert_eq!(subscribe(), [9, 0, 0x57, 0x44, 1, 0, 0, 0]);
        let m = Ask::Map(2, (12.5, -3.25), "Home".into()).message();
        let want = W::default().u32(REQUEST).u32(1).u8(3).u8(2).u16(0);
        assert_eq!(m, want.u32(0).f32(12.5).f32(-3.25).s("Home").0);
        let m = Ask::Target(5, ObjectId(7), String::new()).message();
        let want = W::default().u32(REQUEST).u32(1).u8(2).u8(5).u16(0);
        assert_eq!(m, want.u32(7).f32(0.0).f32(0.0).s("").0);
        // 32 bytes, never half a letter.
        let m = Ask::Rename(1, format!("{}é", "a".repeat(31))).message();
        assert_eq!(
            &m[m.len() - 33..],
            ["\u{1f}\0", &"a".repeat(31)].concat().as_bytes()
        );
    }

    #[test]
    fn the_way_goes_to_one_pin_at_a_time_and_ends_when_it_is_reached() {
        let mut pins = Pins::default();
        pins.hear(&body(0, &[(1, 0, "Home", ""), (2, 0, "Mine", "")]));
        assert_eq!(pins.toggle_way(1), [nav(1, 1)]);
        assert_eq!(pins.toggle_way(2), [nav(2, 1), nav(1, 2)]);
        pins.hear_way(1, &Route::Cleared(1));
        assert_eq!((pins.way, &pins.route), (Some(2), &Some(Route::Pending)));
        pins.hear_way(2, &Route::Cleared(2));
        assert_eq!((pins.way, &pins.route), (None, &Some(Route::Cleared(2))));
        assert_eq!(pins.toggle_way(2), [nav(1, 2)]);
        assert_eq!(pins.toggle_way(2), [nav(2, 2)]);
        assert!(pins.way.is_none() && pins.route.is_none());
        // A pin the player cleared takes its way with it.
        pins.toggle_way(1);
        pins.cleared = Some(1);
        pins.hear(&body(0, &[(2, 0, "Mine", "")]));
        assert!(pins.way.is_none() && pins.route.is_none() && pins.cleared.is_none());
        // One the server took away was reached.
        pins.toggle_way(2);
        pins.hear(&body(0, &[]));
        assert_eq!((pins.way, &pins.route), (None, &Some(Route::Cleared(2))));
        // Put off by the server, the way stays shown while it is asked for again.
        pins.hear(&body(0, &[(3, 0, "Camp", "")]));
        pins.toggle_way(3);
        pins.hear_way(3, &Route::Cleared(9));
        assert_eq!((pins.way, &pins.route), (Some(3), &Some(Route::Pending)));
    }
}
