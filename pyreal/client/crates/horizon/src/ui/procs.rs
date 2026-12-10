//! Combat procs: what an attack sets off beside its damage, shown over the one it landed on.
//! Dirty Fighting's effects, a cloak weaving its magic or reducing a blow, and an aetheria surge
//! come from the game's lines, read by [`LINES`] and [`SPELLS`]. Sneak Attack and Overpower come
//! with the hit itself (see [`openers`]).
//!
//! The world plays a look on the body each Dirty Fighting effect lands on, and that names the
//! body by id; the game's line names the spell, who dealt it and the body by name alone. A line
//! goes on the body of that name whose look of its effect came, else on the body
//! [`crate::ui::combat_numbers::resolve`] finds. The player's own Dirty Fighting effects are
//! remembered for their [`DIRTY_SECONDS`], so the attack heights can show what is up on the
//! target and for how long.

use pyreal_primitives::ObjectId;

use crate::ui::combat_numbers::{frame_lines, resolve, without_timestamp, Over, Side};
use crate::ui::game::GameState;

/// How long each Dirty Fighting effect lasts, in seconds, as the data's spells say.
pub const DIRTY_SECONDS: f64 = 20.0;

/// The skill id of Dirty Fighting.
pub const DIRTY_FIGHTING_SKILL: u32 = 52;

/// How long a Dirty Fighting look waits for its line, in seconds.
const SCRIPT_SECONDS: f64 = 1.0;

/// How long a Dirty Fighting line waits for its look before it goes on a body found by name.
const LINE_WAIT: f64 = 0.25;

/// One of Dirty Fighting's effects. A high attack sets off two at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dirty {
    /// The target's attack skills are lowered.
    Attack,
    /// Heals on the target are lowered.
    Healing,
    /// The target bleeds.
    Bleed,
    /// The target's defense skills are lowered.
    Defense,
}

impl Dirty {
    pub const ALL: [Self; 4] = [Self::Attack, Self::Healing, Self::Bleed, Self::Defense];

    /// The attack height that sets it off, as the combat bar numbers them: 1 high, 2 medium and
    /// 3 low.
    #[must_use]
    pub const fn height(self) -> u32 {
        match self {
            Self::Attack | Self::Healing => 1,
            Self::Bleed => 2,
            Self::Defense => 3,
        }
    }

    /// The script type the world plays on the body it lands on.
    #[must_use]
    pub const fn script(self) -> u32 {
        match self {
            Self::Healing => 170,
            Self::Attack => 171,
            Self::Defense => 172,
            Self::Bleed => 173,
        }
    }

    /// What it does to the one it lands on.
    #[must_use]
    pub const fn does(self) -> &'static str {
        match self {
            Self::Attack => "lowers the target's attack skills",
            Self::Healing => "lowers the healing the target gets",
            Self::Bleed => "makes the target bleed",
            Self::Defense => "lowers the target's defense skills",
        }
    }
}

/// Something an attack set off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proc {
    SneakAttack,
    Overpower,
    /// A Dirty Fighting effect, with its spell's name.
    Dirty(Dirty, &'static str),
    /// A cloak weaving the magic of the spell named.
    Cloak(&'static str),
    /// A cloak reducing a blow's damage.
    CloakReduced,
    /// An aetheria surge of the spell named.
    Surge(&'static str),
}

impl Proc {
    /// The words it shows.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::SneakAttack => "Sneak Attack",
            Self::Overpower => "Overpower",
            Self::Dirty(_, spell) | Self::Cloak(spell) | Self::Surge(spell) => spell,
            Self::CloakReduced => "Damage Reduced",
        }
    }

    /// The colour its words show in.
    #[must_use]
    pub const fn colour(self) -> u32 {
        match self {
            Self::SneakAttack => 0xFF6C_F0D2,
            Self::Overpower => 0xFFFF_A040,
            Self::Dirty(..) => DIRTY_COLOUR,
            Self::Cloak(_) | Self::CloakReduced | Self::Surge(_) => 0xFFA8_B8FF,
        }
    }
}

/// The colour of Dirty Fighting's words and of its time on the attack heights.
pub const DIRTY_COLOUR: u32 = 0xFFFF_5A8C;

/// What kind of proc a line of [`LINES`] tells of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Dirty,
    Cloak,
    Reduced,
    Surge,
}

/// The game's lines that tell of a proc: `{by}` who set it off, `{on}` who it shows over and
/// `{spell}` its spell; `{n}` is a number. A line without `{on}` shows over the player.
pub const LINES: [(&str, LineKind); 5] = [
    (
        "Dirty Fighting! {by} delivers a {spell} to {on}!",
        LineKind::Dirty,
    ),
    (
        "The cloak of {on} weaves the magic of {spell}!",
        LineKind::Cloak,
    ),
    (
        "Your cloak reduced the damage from {n} down to {n}!",
        LineKind::Reduced,
    ),
    (
        "The cloak of {on} reduced the damage from {n} down to {n}!",
        LineKind::Reduced,
    ),
    (
        "Aetheria surges on {on} with the power of {spell}!",
        LineKind::Surge,
    ),
];

/// The spells procs cast, by their names in End of Retail's spell table, and what each is.
pub const SPELLS: [(&str, Proc); 25] = [
    ("Blinding Blow", Proc::Dirty(Dirty::Attack, "Blinding Blow")),
    (
        "Blinding Assault",
        Proc::Dirty(Dirty::Attack, "Blinding Assault"),
    ),
    (
        "Traumatic Blow",
        Proc::Dirty(Dirty::Healing, "Traumatic Blow"),
    ),
    (
        "Traumatic Assault",
        Proc::Dirty(Dirty::Healing, "Traumatic Assault"),
    ),
    ("Bleeding Blow", Proc::Dirty(Dirty::Bleed, "Bleeding Blow")),
    (
        "Bleeding Assault",
        Proc::Dirty(Dirty::Bleed, "Bleeding Assault"),
    ),
    (
        "Unbalancing Blow",
        Proc::Dirty(Dirty::Defense, "Unbalancing Blow"),
    ),
    (
        "Unbalancing Assault",
        Proc::Dirty(Dirty::Defense, "Unbalancing Assault"),
    ),
    ("Searing Disc", Proc::Cloak("Searing Disc")),
    ("Horizon's Blades", Proc::Cloak("Horizon's Blades")),
    (
        "Cassius' Ring of Fire",
        Proc::Cloak("Cassius' Ring of Fire"),
    ),
    ("Nuhmudira's Spines", Proc::Cloak("Nuhmudira's Spines")),
    ("Halo of Frost", Proc::Cloak("Halo of Frost")),
    ("Eye of the Storm", Proc::Cloak("Eye of the Storm")),
    ("Tectonic Rifts", Proc::Cloak("Tectonic Rifts")),
    ("Clouded Soul", Proc::Cloak("Clouded Soul")),
    ("Cloaked in Skill", Proc::Cloak("Cloaked in Skill")),
    (
        "Shroud of Darkness (Magic)",
        Proc::Cloak("Shroud of Darkness (Magic)"),
    ),
    (
        "Shroud of Darkness (Melee)",
        Proc::Cloak("Shroud of Darkness (Melee)"),
    ),
    (
        "Shroud of Darkness (Missile)",
        Proc::Cloak("Shroud of Darkness (Missile)"),
    ),
    ("Surge of Destruction", Proc::Surge("Surge of Destruction")),
    ("Surge of Protection", Proc::Surge("Surge of Protection")),
    (
        "Surge of Regeneration",
        Proc::Surge("Surge of Regeneration"),
    ),
    ("Surge of Affliction", Proc::Surge("Surge of Affliction")),
    ("Surge of Festering", Proc::Surge("Surge of Festering")),
];

/// The chat types proc lines come in: the server's broadcast, combat and magic lines (a cloak's
/// and a surge's spellcasting lines show as magic).
const READ_TYPES: [u32; 4] = [
    pyreal_client_model::chat::text_type::DEFAULT,
    pyreal_client_model::chat::text_type::COMBAT,
    pyreal_client_model::chat::text_type::MAGIC,
    pyreal_client_model::chat::text_type::SPELLCASTING,
];

/// A proc line read: what it tells of, who set it off when it says, and who it shows over by
/// name (`None` for the player).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub proc: Proc,
    pub by: Option<String>,
    pub on: Option<String>,
}

/// Read a chat line of `chat_type` as a proc, if it is one of [`LINES`] with a spell of
/// [`SPELLS`] of its kind.
#[must_use]
pub fn recognise(chat_type: u8, text: &str) -> Option<Line> {
    if !READ_TYPES.contains(&u32::from(chat_type)) {
        return None;
    }
    let text = without_timestamp(text.trim());
    LINES.iter().find_map(|(template, kind)| {
        let fills = fill(template, text)?;
        let get = |key: &str| fills.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        let proc = match kind {
            LineKind::Reduced => Proc::CloakReduced,
            _ => {
                let spell = get("spell")?;
                let proc = SPELLS.iter().find(|(name, _)| *name == spell)?.1;
                let fits = matches!(
                    (kind, proc),
                    (LineKind::Dirty, Proc::Dirty(..))
                        | (LineKind::Cloak, Proc::Cloak(_))
                        | (LineKind::Surge, Proc::Surge(_))
                );
                fits.then_some(proc)?
            }
        };
        Some(Line {
            proc,
            by: get("by").map(str::to_owned),
            on: get("on").map(str::to_owned),
        })
    })
}

/// The pieces of `text` that fill `template`'s `{key}`s, each the shortest that lets the rest
/// follow, the last the rest of the line; `None` when the text is not the template's.
fn fill<'t>(template: &'static str, text: &'t str) -> Option<Vec<(&'static str, &'t str)>> {
    let mut fills = Vec::new();
    let (lead, mut rest_t) = template.split_once('{').unwrap_or((template, ""));
    let mut s = text.strip_prefix(lead)?;
    if rest_t.is_empty() {
        return s.is_empty().then_some(fills);
    }
    loop {
        let (key, after) = rest_t.split_once('}')?;
        let (literal, next) = after.split_once('{').unwrap_or((after, ""));
        let (value, rest) = if next.is_empty() {
            (s.strip_suffix(literal)?, "")
        } else {
            let at = s.find(literal)?;
            (&s[..at], &s[at + literal.len()..])
        };
        if value.is_empty() || (key == "n" && !value.chars().all(|c| c.is_ascii_digit())) {
            return None;
        }
        fills.push((key, value));
        if next.is_empty() {
            return Some(fills);
        }
        s = rest;
        rest_t = next;
    }
}

/// The procs a combat line's opening words tell of: "Sneak Attack!" and "Overpower!" before its
/// sentence.
#[must_use]
pub fn openers(text: &str) -> Vec<Proc> {
    const OPENERS: [(&str, Option<Proc>); 5] = [
        ("Critical hit!", None),
        ("Overpower!", Some(Proc::Overpower)),
        ("Sneak Attack!", Some(Proc::SneakAttack)),
        ("Recklessness!", None),
        ("Reckless!", None),
    ];
    let mut s = without_timestamp(text.trim());
    let mut procs = Vec::new();
    while let Some((proc, rest)) = OPENERS
        .iter()
        .find_map(|(o, proc)| Some((*proc, s.strip_prefix(o)?)))
    {
        procs.extend(proc);
        s = rest.trim_start();
    }
    procs
}

/// The procs a hit from a world with the damage dealt extension carries.
#[must_use]
pub fn flagged(h: &pyreal_client_model::combat::DamageHit) -> Vec<Proc> {
    use pyreal_client_model::combat::DamageHit as H;
    let mut procs = Vec::new();
    if h.flags & H::FLAG_OVERPOWER != 0 {
        procs.push(Proc::Overpower);
    }
    if h.flags & H::FLAG_SNEAK != 0 {
        procs.push(Proc::SneakAttack);
    }
    procs
}

/// A proc that landed this frame: on which body, what, and whether it was the player's or on
/// the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landed {
    pub on: ObjectId,
    pub proc: Proc,
    pub side: Side,
}

/// One of the player's Dirty Fighting effects on a body, and when it ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirtyMark {
    pub on: ObjectId,
    pub effect: Dirty,
    pub spell: &'static str,
    pub ends: f64,
}

/// The procs this frame and the player's Dirty Fighting effects still up.
#[derive(Debug, Default)]
pub struct Procs {
    /// The procs read this frame.
    pub landed: Vec<Landed>,
    /// The player's Dirty Fighting effects on bodies, until they end.
    pub dirty: Vec<DirtyMark>,
    /// The Dirty Fighting looks seen lately: body, script type and when.
    scripts: Vec<(ObjectId, u32, f64)>,
    /// Dirty Fighting lines waiting for their look, and when they came.
    waiting: Vec<(Line, f64)>,
}

impl Procs {
    /// The character left the world: nothing of it carries to the next.
    pub fn left_world(&mut self) {
        *self = Self::default();
    }

    /// Read this frame's looks and lines into [`Self::landed`], and let the ended effects go.
    pub fn take(&mut self, state: &GameState, now: f64) {
        self.landed.clear();
        self.dirty.retain(|d| d.ends > now);
        self.scripts.retain(|(_, _, at)| now - at < SCRIPT_SECONDS);
        if !state.in_world {
            self.left_world();
            return;
        }
        self.scripts
            .extend(state.proc_scripts.iter().map(|(id, ty)| (*id, *ty, now)));
        for line in frame_lines(state) {
            if let Some(read) = recognise(line.chat_type, &line.text) {
                self.waiting.push((read, now));
            }
        }
        for (line, at) in std::mem::take(&mut self.waiting) {
            match self.place(&line, state, now - at >= LINE_WAIT) {
                Placed::On(on) => self.land(&line, on, state, now),
                Placed::Wait => self.waiting.push((line, at)),
                Placed::Nowhere => {}
            }
        }
    }

    /// The body `line` shows over: the player, the one of its name whose look came, or once it
    /// has waited `waited`, the one of its name found otherwise. A cloak's or a surge's broadcast
    /// shows only over the player or the selection.
    fn place(&mut self, line: &Line, state: &GameState, waited: bool) -> Placed {
        let Some(name) = line.on.as_deref().filter(|n| *n != state.name) else {
            return state.player_id.map_or(Placed::Nowhere, Placed::On);
        };
        match line.proc {
            Proc::Dirty(effect, _) => {
                let looked = self.scripts.iter().position(|(id, ty, _)| {
                    *ty == effect.script() && name_of(*id, state) == Some(name)
                });
                if let Some(i) = looked {
                    return Placed::On(self.scripts.remove(i).0);
                }
                if !waited {
                    return Placed::Wait;
                }
                resolve(&Over::Named(name.to_owned()), state).map_or(Placed::Nowhere, Placed::On)
            }
            Proc::Cloak(_) | Proc::Surge(_) => state
                .target
                .as_ref()
                .filter(|t| t.name == name)
                .map_or(Placed::Nowhere, |t| Placed::On(t.id)),
            _ => resolve(&Over::Named(name.to_owned()), state).map_or(Placed::Nowhere, Placed::On),
        }
    }

    /// `line` landed on `on`: note it, and remember the player's own Dirty Fighting effect.
    fn land(&mut self, line: &Line, on: ObjectId, state: &GameState, now: f64) {
        let side = if Some(on) == state.player_id {
            Side::Incoming
        } else {
            Side::Outgoing
        };
        let mine = line.by.as_deref().is_none_or(|by| by == state.name);
        if side == Side::Outgoing && !mine {
            return;
        }
        self.landed.push(Landed {
            on,
            proc: line.proc,
            side,
        });
        if let (Proc::Dirty(effect, spell), Side::Outgoing) = (line.proc, side) {
            self.dirty.retain(|d| !(d.on == on && d.effect == effect));
            self.dirty.push(DirtyMark {
                on,
                effect,
                spell,
                ends: now + DIRTY_SECONDS,
            });
        }
    }

    /// The player's Dirty Fighting effects of attack `height` up on `on`, and the seconds the
    /// longest has left at `now`.
    #[must_use]
    pub fn up(&self, on: ObjectId, height: u32, now: f64) -> Option<(Vec<&'static str>, f64)> {
        let marks: Vec<&DirtyMark> = self
            .dirty
            .iter()
            .filter(|d| d.on == on && d.effect.height() == height && d.ends > now)
            .collect();
        let left = marks
            .iter()
            .map(|d| d.ends - now)
            .fold(None, |a: Option<f64>, l| Some(a.map_or(l, |a| a.max(l))))?;
        Some((marks.iter().map(|d| d.spell).collect(), left))
    }
}

/// Where a line goes.
enum Placed {
    On(ObjectId),
    Wait,
    Nowhere,
}

/// The name over `id`: the selection's, a nameplate's or a radar blip's.
fn name_of(id: ObjectId, state: &GameState) -> Option<&str> {
    if let Some(t) = state.target.as_ref().filter(|t| t.id == id) {
        return Some(&t.name);
    }
    state
        .nameplates
        .iter()
        .find(|n| n.id == id)
        .map(|n| n.name.as_str())
        .or_else(|| {
            state
                .blips
                .iter()
                .find(|b| b.id == id)
                .map(|b| b.name.as_str())
        })
}

/// The Dirty Fighting effects of attack `height`, for the attack heights' tips.
#[must_use]
pub fn at_height(height: u32) -> Vec<Dirty> {
    Dirty::ALL
        .into_iter()
        .filter(|d| d.height() == height)
        .collect()
}

/// Whether the player has trained Dirty Fighting.
#[must_use]
pub fn trained(state: &GameState) -> bool {
    state
        .skills
        .iter()
        .any(|s| s.id == DIRTY_FIGHTING_SKILL && s.training >= 2)
}
