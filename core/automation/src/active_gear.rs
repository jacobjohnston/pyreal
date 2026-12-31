//! RynthAi's Active Gear (`ActiveGear/GearActivation.cs`): whether a worn item's magic is on, and
//! how long its mana lasts.
//!
//! An item's spells turn on once it is worn and its wearer meets its requirements (Arcane Lore
//! for its difficulty, an activation skill), while it has mana. Two places show them on: the
//! player's enchantments, where a spell an item casts on its wearer has no end time, and the
//! item's appraisal, whose spell book marks an enchantment on the item itself with bit 31. A spell
//! on the wearer is matched by its id, whichever item cast it.
//!
//! The server sends no change while worn items burn mana, so the time left is worked out from the
//! last read: the mana over its rate a second, less the read's age.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::report::grouped;

/// Whether an item's magic is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GearActive {
    #[default]
    Unknown,
    Yes,
    No,
}

impl GearActive {
    /// "Yes", "No" or "?".
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Yes => "Yes",
            Self::No => "No",
            Self::Unknown => "?",
        }
    }
}

/// What is known about one worn item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GearFacts {
    pub name: String,
    /// Where it is worn (`EquipMask` bits).
    pub slot: u32,
    /// It was appraised.
    pub identified: bool,
    /// The appraisal's spell book as read: bit 31 marks an enchantment on the item itself.
    pub raw_spells: Vec<u32>,
    pub mana: Option<u32>,
    pub max_mana: Option<u32>,
    /// Mana a second, negative while it burns.
    pub mana_rate: Option<f64>,
    /// Seconds since the appraisal.
    pub read_age: Option<f64>,
    /// Seconds since its mana was read, where the server told it after the appraisal.
    pub mana_age: Option<f64>,
    /// Seconds since it was first seen worn this session.
    pub worn_for: Option<f64>,
    /// The spells on the player with no end time, cast by worn items. None while the player's
    /// enchantments can't be read.
    pub on_player: Option<Arc<BTreeSet<u32>>>,
    /// The Arcane Lore it needs; 0 for none.
    pub lore_needed: u32,
    /// The player's Arcane Lore, buffed.
    pub lore: Option<u32>,
    /// The activation skill's name, the level it needs (0 for none) and the player's, buffed.
    pub skill_name: String,
    pub skill_needed: u32,
    pub skill: Option<u32>,
    /// The spell it casts when it triggers; 0 for none.
    pub proc_spell: u32,
}

/// The answer for one item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GearVerdict {
    pub active: GearActive,
    /// Why, in words; empty where nothing is to be said.
    pub reason: String,
    /// Its own spells, and whether each is on.
    pub spells: Vec<(u32, bool)>,
    pub seconds_left: Option<f64>,
    pub mana_percent: Option<u32>,
}

impl GearVerdict {
    #[must_use]
    pub fn spells_on(&self) -> usize {
        self.spells.iter().filter(|(_, on)| *on).count()
    }
}

/// Bit 31 of an appraisal's spell id: an enchantment on the item itself.
pub const ON_ITEM: u32 = 0x8000_0000;
/// The ammunition slot: arrows and bolts carry no spells.
pub const AMMO: u32 = 0x0080_0000;
/// The cloak slot and the three aetheria slots: their one spell is a proc.
pub const PROC_SLOTS: u32 = 0x0800_0000 | 0x1000_0000 | 0x2000_0000 | 0x4000_0000;

/// The item's own spells, each once in order, and the ones marked as on the item.
fn base_spells(raw: &[u32]) -> (Vec<u32>, BTreeSet<u32>) {
    let mut own = Vec::new();
    let mut on_item = BTreeSet::new();
    for r in raw {
        let id = r & !ON_ITEM;
        if id == 0 {
            continue;
        }
        if r & ON_ITEM != 0 {
            on_item.insert(id);
        } else if !own.contains(&id) {
            own.push(id);
        }
    }
    // An enchantment someone cast on the item isn't one of its spells. Only a book with nothing
    // but marked ids has those stand for its spells.
    if own.is_empty() {
        own.extend(&on_item);
    }
    (own, on_item)
}

/// Seconds of mana left: the mana over its rate, less the read's `age`, never under 0. None
/// without a mana or a rate.
#[must_use]
pub fn seconds_left(mana: Option<u32>, rate: Option<f64>, age: Option<f64>) -> Option<f64> {
    let rate = rate.filter(|r| !r.is_nan() && *r != 0.0)?;
    Some((f64::from(mana?) / rate.abs() - age.unwrap_or(0.0).max(0.0)).max(0.0))
}

/// The item's proc spell: the one read, else a cloak's or aetheria's only spell.
fn proc_of(f: &GearFacts, spells: &[u32]) -> Option<u32> {
    if f.proc_spell != 0 {
        return spells.contains(&f.proc_spell).then_some(f.proc_spell);
    }
    match spells {
        [one] if f.slot & PROC_SLOTS != 0 => Some(*one),
        _ => None,
    }
}

impl GearFacts {
    /// Whether it belongs in the list: it has spells or mana, or may have as it was never
    /// identified. Never ammunition.
    #[must_use]
    pub fn listed(&self) -> bool {
        self.slot != AMMO
            && (!self.identified
                || !base_spells(&self.raw_spells).0.is_empty()
                || self.max_mana.is_some_and(|m| m > 0))
    }

    /// Whether its magic is on (see the module documentation).
    #[must_use]
    pub fn judge(&self) -> GearVerdict {
        let (own, on_item) = base_spells(&self.raw_spells);
        // A proc is cast when the item triggers and never lasts on the wearer or the item, so it
        // is not looked for. It shows as on whenever the item is.
        let proc = proc_of(self, &own);
        let needed = own.iter().filter(|s| Some(**s) != proc).count();
        let (mut on_player, mut seen) = (0, 0);
        let mut spells = Vec::with_capacity(own.len());
        for id in own {
            let cast = Some(id) != proc;
            let player = cast && self.on_player.as_ref().is_some_and(|p| p.contains(&id));
            let on = player || (cast && on_item.contains(&id));
            on_player += usize::from(player);
            seen += usize::from(on);
            spells.push((id, on));
        }
        let left = self
            .identified
            .then(|| seconds_left(self.mana, self.mana_rate, self.mana_age.or(self.read_age)))
            .flatten();
        let (active, reason) = self.decide(proc, needed, on_player, seen, left);
        if active == GearActive::Yes {
            for (id, on) in &mut spells {
                *on |= Some(*id) == proc;
            }
        }
        let mana_percent = match (self.identified, self.mana, self.max_mana) {
            (true, Some(m), Some(max)) if max > 0 => {
                u32::try_from((u64::from(m) * 100 / u64::from(max)).min(100)).ok()
            }
            _ => None,
        };
        GearVerdict {
            active,
            reason,
            spells,
            seconds_left: left,
            mana_percent,
        }
    }

    /// The verdict and why: `needed` spells are looked for, `seen` of them are on, `on_player` of
    /// those on the player.
    fn decide(
        &self,
        proc: Option<u32>,
        needed: usize,
        on_player: usize,
        seen: usize,
        left: Option<f64>,
    ) -> (GearActive, String) {
        use GearActive::{No, Unknown, Yes};
        if !self.identified {
            return (Unknown, "not identified yet".into());
        }
        let dry = self.max_mana.is_some_and(|m| m > 0) && self.mana == Some(0);
        if seen > 0 {
            // Seen only in the appraisal, which is as old as the read.
            if on_player == 0 && left.is_some_and(|l| l <= 0.0) {
                let why = "its mana may have run out since it was identified";
                return (Unknown, why.into());
            }
            let mut why = Vec::new();
            if seen != needed {
                why.push(format!("{seen} of {needed} spells seen"));
            }
            if dry {
                why.push("the mana read is older than its spells".into());
            }
            return (Yes, why.join("; "));
        }
        if dry {
            return (No, "out of mana".into());
        }
        if let Some(lore) = self.lore.filter(|l| *l < self.lore_needed) {
            let need = self.lore_needed;
            return (No, format!("needs Arcane Lore {need}, you have {lore}"));
        }
        if let Some(skill) = self.skill.filter(|s| *s < self.skill_needed) {
            let name = if self.skill_name.is_empty() {
                "its skill"
            } else {
                &self.skill_name
            };
            let need = self.skill_needed;
            return (No, format!("needs {name} {need}, you have {skill}"));
        }
        if proc.is_some() && needed == 0 {
            return (Yes, "casts its spell when it triggers".into());
        }
        if needed == 0 {
            return (Unknown, "no spells read".into());
        }
        if self.on_player.is_none() {
            return (Unknown, "your enchantments can't be read yet".into());
        }
        // An appraisal from while it was worn would list its own spells on it. An older one can't
        // tell.
        if matches!((self.read_age, self.worn_for), (Some(age), Some(worn)) if age < worn) {
            return (No, "none of its spells is on you or on it".into());
        }
        let why = "its spells aren't seen (Check Items reads it again)";
        (Unknown, why.into())
    }
}

// ── Words ────────────────────────────────────────────────────────────

/// "12 min", "3 h 5 min", "2 d 4 h", "<1 min", and "-" for none.
#[must_use]
pub fn time_text(seconds: Option<f64>) -> String {
    let Some(s) = seconds.filter(|s| !s.is_nan()) else {
        return "-".into();
    };
    if s < 60.0 {
        return if s <= 0.0 { "0 min" } else { "<1 min" }.into();
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: at least 60.
    let min = (s / 60.0) as u64;
    let (h, m) = (min / 60, min % 60);
    match (h, m) {
        (0, _) => format!("{min} min"),
        (..48, 0) => format!("{h} h"),
        (..48, _) => format!("{h} h {m} min"),
        _ if h % 24 == 0 => format!("{} d", h / 24),
        _ => format!("{} d {} h", h / 24, h % 24),
    }
}

/// The slots by their bits: armor first (a coat covers the chest and arms, and is "Chest").
const SLOTS: [(u32, &str); 27] = [
    (0x0000_0200, "Chest"),
    (0x0000_0400, "Abdomen"),
    (0x0000_0800, "Upper Arms"),
    (0x0000_1000, "Lower Arms"),
    (0x0000_2000, "Upper Legs"),
    (0x0000_4000, "Lower Legs"),
    (0x0000_0001, "Head"),
    (0x0000_0020, "Hands"),
    (0x0000_0100, "Feet"),
    (0x0000_001E, "Shirt"),
    (0x0000_00C0, "Pants"),
    (0x0000_8000, "Neck"),
    (0x0001_0000, "Left Wrist"),
    (0x0002_0000, "Right Wrist"),
    (0x0004_0000, "Left Ring"),
    (0x0008_0000, "Right Ring"),
    (0x0010_0000, "Melee"),
    (0x0020_0000, "Shield"),
    (0x0040_0000, "Missile"),
    (AMMO, "Ammo"),
    (0x0100_0000, "Held"),
    (0x0200_0000, "Two-Handed"),
    (0x0400_0000, "Trinket"),
    (0x0800_0000, "Cloak"),
    (0x1000_0000, "Blue Aetheria"),
    (0x2000_0000, "Yellow Aetheria"),
    (0x4000_0000, "Red Aetheria"),
];

/// Where a slot stands in the list, the unknown last.
#[must_use]
pub fn slot_order(slot: u32) -> usize {
    let at = SLOTS.iter().position(|(bit, _)| slot & bit != 0);
    at.unwrap_or(SLOTS.len())
}

/// The slot's name, "Left Ring", or "Worn" for one not known.
#[must_use]
pub fn slot_name(slot: u32) -> &'static str {
    SLOTS.get(slot_order(slot)).map_or("Worn", |s| s.1)
}

/// The summary line: "9 of 10 items active, lowest: Left Ring 12 min", with how many are unknown
/// and the first two that are off.
#[must_use]
pub fn summary<'a>(items: impl IntoIterator<Item = (&'a GearFacts, &'a GearVerdict)>) -> String {
    let (mut all, mut yes, mut unknown) = (0, 0, 0);
    let mut off = Vec::new();
    let mut soonest: Option<(f64, String)> = None;
    let mut least: Option<(u32, String)> = None;
    for (f, v) in items {
        let slot = slot_name(f.slot);
        all += 1;
        match v.active {
            GearActive::Yes => yes += 1,
            GearActive::No => off.push(format!("{slot} ({})", v.reason)),
            GearActive::Unknown => unknown += 1,
        }
        if v.active != GearActive::Yes {
            continue;
        }
        if let Some(s) = v.seconds_left {
            if soonest.as_ref().is_none_or(|(l, _)| s < *l) {
                soonest = Some((s, format!("{slot} {}", time_text(Some(s)))));
            }
        }
        if let Some(p) = v.mana_percent {
            if least.as_ref().is_none_or(|(l, _)| p < *l) {
                least = Some((p, format!("{slot} {p}% mana")));
            }
        }
    }
    if all == 0 {
        return "No worn items with spells.".into();
    }
    let s = if all == 1 { "" } else { "s" };
    let mut out = format!("{yes} of {all} item{s} active");
    if unknown > 0 {
        out.push_str(&format!(", {unknown} unknown"));
    }
    if !off.is_empty() {
        out.push_str(", off: ");
        out.push_str(&off[..off.len().min(2)].join(", "));
        if off.len() > 2 {
            out.push_str(&format!(" and {} more", off.len() - 2));
        }
    }
    if let Some(low) = soonest.map(|s| s.1).or(least.map(|l| l.1)) {
        out.push_str(&format!(", lowest: {low}"));
    }
    out
}

/// One worn item as the window and `/ra gear list` show it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GearRow {
    pub id: u32,
    pub facts: GearFacts,
    pub verdict: GearVerdict,
    /// Its spells' names, in the verdict's order.
    pub spell_names: Vec<String>,
}

impl GearRow {
    #[must_use]
    pub fn name(&self) -> &str {
        match self.facts.name.as_str() {
            "" => "(no name)",
            n => n,
        }
    }

    /// "370 / 2,000", "?" before it is identified, "-" for an item with none.
    #[must_use]
    pub fn mana(&self) -> String {
        let f = &self.facts;
        match f.max_mana {
            _ if !f.identified => "?".into(),
            Some(max) if max > 0 => format!(
                "{} / {}",
                f.mana.map_or_else(|| "?".into(), |m| grouped(m.into())),
                grouped(max.into())
            ),
            _ => "-".into(),
        }
    }

    #[must_use]
    pub fn time_left(&self) -> String {
        if self.facts.identified {
            time_text(self.verdict.seconds_left)
        } else {
            "?".into()
        }
    }

    /// "1/2 on".
    #[must_use]
    pub fn spells(&self) -> String {
        match self.verdict.spells.len() {
            _ if !self.facts.identified => "?".into(),
            0 => "-".into(),
            n => format!("{}/{n} on", self.verdict.spells_on()),
        }
    }

    /// "Left Ring, Ring of X: Yes, mana 1,234 / 4,000, 3 h 5 min left, 2/2 spells on".
    #[must_use]
    pub fn line(&self) -> String {
        let v = &self.verdict;
        let mut out = format!(
            "{}, {}: {}",
            slot_name(self.facts.slot),
            self.name(),
            v.active.text()
        );
        if !v.reason.is_empty() {
            out.push_str(&format!(" ({})", v.reason));
        }
        if self.facts.identified {
            let mana = self.mana();
            if mana != "-" {
                out.push_str(&format!(", mana {mana}"));
            }
            if v.seconds_left.is_some() {
                out.push_str(&format!(", {} left", self.time_left()));
            }
            if !v.spells.is_empty() {
                let (on, all) = (v.spells_on(), v.spells.len());
                out.push_str(&format!(", {on}/{all} spells on"));
            }
        }
        out
    }
}
