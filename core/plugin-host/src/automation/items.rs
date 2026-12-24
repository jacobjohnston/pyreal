//! The Items window's lists, as RynthAi's Items tab keeps them: the weapons list Auto-Combat
//! picks from (with its default weapon, its caster and the shields Auto-Buff leaves alone), the
//! consumables (`[items].assist`, and the essences Auto-Combat summons from), and Auto-Buff's
//! Recharge Items, and RynthAi's Pets tab (each essence's role and the healing and cosmetic
//! pets). Each change is in force at once and kept in the character's file.

use crate::trace::cat_log;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_api::LogCat;

use super::Native;

/// The kinds a consumable row may be, as `[items].assist` keeps them; `pet` rows are the
/// essences in `[auto_combat.summons]`.
pub const KINDS: [&str; 9] = [
    "kit", "health", "stamina", "mana", "stone", "charge", "lockpick", "general", "pet",
];

/// The kinds Auto-Heal uses first, where the pack holds them.
pub const HEAL_KINDS: [&str; 4] = ["kit", "health", "stamina", "mana"];

/// The kinds Recharge Items refills worn items from.
pub const RECHARGE_KINDS: [&str; 2] = ["stone", "charge"];

/// The lists as the window shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemLists {
    /// The weapons list, in order: what Auto picks from, the caster and the shield taken first.
    pub weapons: Vec<String>,
    /// The weapon fought with when a monster's rule names none, as the Monsters window sets it.
    pub weapon: Option<String>,
    /// The caster Auto-Combat debuffs with, where its settings name one; else the list's first.
    pub caster: Option<String>,
    /// The items Auto-Buff leaves alone, by name.
    pub no_buff: Vec<String>,
    /// The consumables, in order: each name with its kind, `pet` for an essence.
    pub consumables: Vec<(String, String)>,
    /// Recharge Items is on, and its line in percent.
    pub recharge: bool,
    pub recharge_below: u32,
}

/// What the window changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemsChange {
    /// The weapons list, whole, in its new order.
    Weapons(Vec<String>),
    /// Leave an item unbuffed (true), or buff it again.
    NoBuff(String, bool),
    /// The consumables, whole: each name with one of [`KINDS`].
    Consumables(Vec<(String, String)>),
    /// Recharge Items on or off.
    Recharge(bool),
    /// Refill a worn item under this percent of its mana.
    RechargeBelow(u32),
    /// A change on the Pets tab.
    Pets(PetChange),
}

/// What the Pets tab changed, or a press of its buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetChange {
    /// The essence given a role, or sorted by its signs again with `None`.
    Role(String, Option<pyreal_automation::PetRole>),
    /// The essence ticked under its role, or not.
    Pick(String, pyreal_automation::PetRole, bool),
    /// The listed essence one place up the summon order (true) or down.
    Move(String, bool),
    /// The healing and cosmetic pets' settings. Their roles and picks are kept as they are.
    Care(pyreal_automation::PetCare),
    /// Summon or despawn now.
    Press(pyreal_automation::PetPress),
}

/// The `[items].assist` rows of a doc: each name with its kind.
#[must_use]
pub fn assist_rows(items: &toml::Table) -> Vec<(String, String)> {
    items
        .get("assist")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_table)
        .filter_map(|r| {
            let name = r.get("name").and_then(toml::Value::as_str)?.trim();
            let kind = r
                .get("kind")
                .and_then(toml::Value::as_str)
                .unwrap_or("general");
            (!name.is_empty()).then(|| (name.to_owned(), kind.to_owned()))
        })
        .collect()
}

/// The names of rows of the kinds given.
fn names_of(rows: &[(String, String)], kinds: &[&str]) -> Vec<String> {
    rows.iter()
        .filter(|(_, k)| kinds.contains(&k.as_str()))
        .map(|(n, _)| n.clone())
        .collect()
}

/// A list without blanks or a name twice (in any case), in its order.
fn tidy(names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        let n = n.trim().to_owned();
        if !n.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
            out.push(n);
        }
    }
    out
}

/// The stones and charges the Items list names, which the looter counts as its mana stones.
#[must_use]
pub fn stone_names(listed: &[(String, String)]) -> Vec<String> {
    names_of(listed, &RECHARGE_KINDS)
}

/// What Recharge Items refills from: the stones and charges listed, else the file's own sources.
#[must_use]
pub fn recharge_sources(listed: &[(String, String)], own: &[String]) -> Vec<String> {
    let named = names_of(listed, &RECHARGE_KINDS);
    if named.is_empty() {
        own.to_vec()
    } else {
        named
    }
}

impl Native {
    /// The Items window's lists as they are in force.
    #[must_use]
    pub fn item_lists(&self) -> ItemLists {
        let s = self.combat.settings();
        let mut consumables = assist_rows(&self.doc.section("items"));
        consumables.extend(s.pets.iter().map(|p| (p.clone(), "pet".to_owned())));
        let buff = &self.in_force.buff;
        ItemLists {
            weapons: s.weapons.clone(),
            weapon: s.weapon.clone(),
            caster: s.caster.clone(),
            no_buff: buff
                .buffed
                .iter()
                .filter(|b| b.never)
                .filter_map(|b| b.name.clone())
                .collect(),
            consumables,
            recharge: buff.recharge.on,
            recharge_below: buff.recharge.below_percent,
        }
    }

    /// The player changed the Items window's lists: in force at once and kept in the character's
    /// file.
    ///
    /// # Errors
    /// The settings could not be kept, or a kind is not one of [`KINDS`].
    pub fn set_item_lists(&mut self, change: ItemsChange) -> Result<(), String> {
        match change {
            ItemsChange::Weapons(list) => {
                self.lists_are_set();
                let mut s = self.combat.settings();
                s.weapons = tidy(list);
                self.combat.set_settings(s);
                self.keep_combat_settings();
                Ok(())
            }
            ItemsChange::NoBuff(name, never) => {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Err("An item to buff or not needs its name.".to_owned());
                }
                let key = if never { "never" } else { "buff" };
                self.engine.set_option(BotFeature::SelfBuff, key, &name)?;
                pyreal_automation::buff::set_never(&mut self.in_force.buff.buffed, &name, never);
                let rows: Vec<toml::Value> = self
                    .in_force
                    .buff
                    .buffed
                    .iter()
                    .map(|b| {
                        let mut t = toml::Table::new();
                        if let Some(n) = &b.name {
                            t.insert("name".into(), n.as_str().into());
                        }
                        if let Some(id) = b.id {
                            t.insert("id".into(), i64::from(id).into());
                        }
                        if !b.families.is_empty() {
                            t.insert("families".into(), b.families.clone().into());
                        }
                        if b.never {
                            t.insert("never".into(), true.into());
                        }
                        t.into()
                    })
                    .collect();
                let mut t = self.doc.section("auto_buff");
                if rows.is_empty() {
                    t.remove("item");
                } else {
                    t.insert("item".into(), rows.into());
                }
                self.doc.set_section("auto_buff", t);
                self.keep_settings("Auto-Buff")
            }
            ItemsChange::Consumables(rows) => {
                if let Some((_, k)) = rows.iter().find(|(_, k)| !KINDS.contains(&k.as_str())) {
                    return Err(format!("{k} is not a kind of consumable."));
                }
                let mut seen: Vec<String> = Vec::new();
                let rows: Vec<(String, String)> = rows
                    .into_iter()
                    .map(|(n, k)| (n.trim().to_owned(), k))
                    .filter(|(n, _)| {
                        let fresh =
                            !n.is_empty() && !seen.iter().any(|s| s.eq_ignore_ascii_case(n));
                        if fresh {
                            seen.push(n.clone());
                        }
                        fresh
                    })
                    .collect();
                // The essences are Auto-Combat's.
                let mut s = self.combat.settings();
                s.pets = names_of(&rows, &["pet"]);
                self.combat.set_settings(s);
                let assist: Vec<toml::Value> = rows
                    .iter()
                    .filter(|(_, k)| k != "pet")
                    .map(|(n, k)| {
                        let mut t = toml::Table::new();
                        t.insert("name".into(), n.as_str().into());
                        t.insert("kind".into(), k.as_str().into());
                        t.into()
                    })
                    .collect();
                self.lists_are_set();
                let mut t = self.doc.section("items");
                if assist.is_empty() {
                    t.remove("assist");
                } else {
                    t.insert("assist".into(), assist.into());
                }
                self.doc.set_section("items", t);
                self.apply_item_lists();
                self.keep_combat_settings();
                self.keep_settings("The item lists")
            }
            ItemsChange::Recharge(on) => {
                let v = if on { "yes" } else { "no" };
                self.engine
                    .set_option(BotFeature::SelfBuff, "recharge", v)?;
                self.in_force.buff.recharge.on = on;
                self.keep_recharge()
            }
            ItemsChange::RechargeBelow(p) => {
                let p = p.clamp(1, 99);
                self.engine
                    .set_option(BotFeature::SelfBuff, "recharge_below", &p.to_string())?;
                self.in_force.buff.recharge.below_percent = p;
                self.keep_recharge()
            }
            ItemsChange::Pets(PetChange::Press(p)) => {
                if !self.engine.is_allowed() {
                    return Err(pyreal_automation::AUTOMATIONS_OFF.to_owned());
                }
                self.combat.press_pet(p);
                Ok(())
            }
            ItemsChange::Pets(change) => {
                let mut s = self.combat.settings();
                match change {
                    PetChange::Role(name, role) => s.set_pet_role(&name, role),
                    PetChange::Pick(name, role, on) => s.pick_pet(&name, role, on),
                    PetChange::Move(name, up) => s.move_pet(&name, up),
                    PetChange::Care(mut c) => {
                        // The roles and the picks are changed one by one.
                        c.roles = s.pet_care.roles.clone();
                        c.heal_pet.clone_from(&s.pet_care.heal_pet);
                        c.cosmetic_pet.clone_from(&s.pet_care.cosmetic_pet);
                        c.bound();
                        s.pet_care = c;
                    }
                    PetChange::Press(_) => {}
                }
                self.combat.set_settings(s);
                self.keep_combat_settings();
                Ok(())
            }
        }
    }

    /// The lists are the player's from here, so an empty one is not filled from the pack again.
    fn lists_are_set(&mut self) {
        self.pack_fill = None;
    }

    /// The consumables' kits and potions for Auto-Heal, and their stones and charges for
    /// Recharge Items, put in force from the character's file.
    pub(super) fn apply_item_lists(&mut self) {
        let listed = assist_rows(&self.doc.section("items"));
        let (heal, _) = super::heal_settings(&self.doc.feature_text("auto-heal.toml"));
        let mut items = heal.items;
        for n in names_of(&listed, &HEAL_KINDS) {
            if !items.iter().any(|i| i.eq_ignore_ascii_case(&n)) {
                items.push(n);
            }
        }
        if let Err(why) = self
            .engine
            .set_option(BotFeature::Vitals, "items", &items.join("\n"))
        {
            cat_log!(warn, "automation", LogCat::Combat, "{why}");
        }
        self.in_force.heal.items = items;
        let (buff, _) = super::buff_settings(&self.doc.feature_text("auto-buff.toml"));
        if let Err(why) = self.engine.set_option(
            BotFeature::Loot,
            "rynth_stone_names",
            &stone_names(&listed).join("\n"),
        ) {
            cat_log!(warn, "automation", LogCat::Combat, "{why}");
        }
        let sources = recharge_sources(&listed, &buff.recharge.sources);
        if let Err(why) = self.engine.set_option(
            BotFeature::SelfBuff,
            "recharge_sources",
            &sources.join("\n"),
        ) {
            cat_log!(warn, "automation", LogCat::Combat, "{why}");
        }
        self.in_force.buff.recharge.sources = sources;
    }

    /// Recharge Items' switch and line kept in `[auto_buff.recharge]`.
    fn keep_recharge(&mut self) -> Result<(), String> {
        let mut t = self.doc.section("auto_buff");
        let mut r = t
            .get("recharge")
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap_or_default();
        r.insert("on".into(), self.in_force.buff.recharge.on.into());
        r.insert(
            "below_percent".into(),
            i64::from(self.in_force.buff.recharge.below_percent).into(),
        );
        t.insert("recharge".into(), r.into());
        self.doc.set_section("auto_buff", t);
        self.keep_settings("Auto-Buff")
    }
}
