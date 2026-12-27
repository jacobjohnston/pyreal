//! The Items lists of a character with no settings, filled once from the pack, as RynthAi fills a new
//! profile's (LegacyDashboardRenderer.TickPackSetup and LegacyWeaponsUi.FillFromPack).

use pyreal_automation::heal::healing_kit_rank;
use pyreal_automation::{Field, PetKind};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::bitfield;

use super::items::ItemsChange;
use super::Native;

/// The pack is looked at this often, seconds.
const EVERY: f64 = 0.5;
/// It is read this long after login, once its count has stood for [`STEADY`].
const WAIT: f64 = 5.0;
const STEADY: f64 = 3.0;
/// The appraisals that say what can be used are waited for this long at most.
const APPRAISED_BY: f64 = 30.0;
/// A pack with nothing in it is taken for one still arriving this long.
const EMPTY_BY: f64 = 60.0;
/// The names left out that the chat line says.
const NAMED: usize = 8;

/// The wait for the pack to arrive after login.
#[derive(Debug, Default)]
pub(super) struct PackFill {
    start: Option<f64>,
    looked: f64,
    count: usize,
    steady_since: f64,
    /// The carried items' appraisals were asked for.
    asked: bool,
}

impl PackFill {
    /// Whether the pack, `count` items with `unread` of them not appraised, is all here at `now`.
    fn arrived(&mut self, now: f64, count: usize, unread: usize) -> bool {
        let start = *self.start.get_or_insert(now);
        if count != self.count {
            self.count = count;
            self.steady_since = now;
            return false;
        }
        let waited = now - start;
        waited >= WAIT
            && now - self.steady_since >= STEADY
            && (unread == 0 || waited >= APPRAISED_BY)
            && (count > 0 || waited >= EMPTY_BY)
    }
}

/// What goes on the two lists, and what is left out with why.
#[derive(Debug, Default, PartialEq, Eq)]
struct Filled {
    weapons: Vec<String>,
    consumables: Vec<(String, String)>,
    left_out: Vec<String>,
}

/// The weapons of `field`, the wielded first and then by name, its essences, and the kits (the
/// best first) and lockpicks `tools`, each name once and without the ones the character can't use.
fn filled(field: &Field, tools: &[(String, &str)]) -> Filled {
    let mut out = Filled::default();
    let mut seen = std::collections::BTreeSet::new();
    let mut usable = |name: &str, left_out: &mut Vec<String>| {
        let key = name.trim().to_lowercase();
        if key.is_empty() || !seen.insert(key.clone()) {
            return false;
        }
        let Some(why) = field.unusable.get(&key) else {
            return true;
        };
        let why = why.trim_end_matches('.');
        left_out.push(format!(
            "{name} ({})",
            why.strip_prefix("it ").unwrap_or(why)
        ));
        false
    };
    let mut weapons: Vec<_> = field.weapons.iter().collect();
    weapons.sort_by_key(|w| (!w.held, w.name.to_lowercase()));
    for w in weapons {
        if usable(&w.name, &mut out.left_out) {
            out.weapons.push(w.name.clone());
        }
    }
    let pets = field
        .pets
        .iter()
        .filter(|p| p.kind != PetKind::NotCombat)
        .map(|p| (p.name.clone(), "pet"));
    let mut rest: Vec<_> = tools.iter().cloned().chain(pets).collect();
    // RynthAi lists by name alone, and the first kit listed is the one used: a new list keeps
    // the best kit first, as with none listed.
    let rank = |n: &str, kind: &str| match kind {
        "kit" => (0, healing_kit_rank(n)),
        _ => (1, 0),
    };
    rest.sort_by_key(|(n, kind)| (rank(n, kind), n.to_lowercase()));
    for (name, kind) in rest {
        if usable(&name, &mut out.left_out) {
            out.consumables.push((name, kind.to_owned()));
        }
    }
    out
}

/// `n` of a thing, as "1 weapon" and "3 weapons".
fn count_of(n: usize, thing: &str) -> String {
    format!("{n} {thing}{}", if n == 1 { "" } else { "s" })
}

/// RynthAi's chat line for a new profile's items.
fn line(who: &str, f: &Filled) -> String {
    let mut line = format!(
        "[RynthAi] Created item lists for {who}. Added {} and {} from your packs.",
        count_of(f.weapons.len(), "weapon"),
        count_of(f.consumables.len(), "consumable")
    );
    if !f.left_out.is_empty() {
        let more = if f.left_out.len() > NAMED {
            ", ..."
        } else {
            ""
        };
        let named: Vec<&str> = f.left_out.iter().take(NAMED).map(String::as_str).collect();
        line.push_str(&format!(
            " Skipped {}: {}{more}.",
            count_of(f.left_out.len(), "unusable item"),
            named.join(", ")
        ));
    }
    line
}

impl Native {
    /// Whether the lists are to be filled: automation is allowed, nothing is listed, and they
    /// never were filled or changed by hand.
    pub(super) fn pack_fill_due(&self) -> bool {
        self.pack_fill.is_some() && self.engine.is_allowed()
    }

    fn lists_empty(&self) -> bool {
        let lists = self.item_lists();
        lists.weapons.is_empty() && lists.consumables.is_empty()
    }

    /// The wait for the pack begun, for a character with no settings kept. One with settings may
    /// carry loot, and a listed name keeps each item of that name from salvage and sale.
    pub(super) fn pack_fill_begin(&mut self) {
        let new = self.doc.character.is_empty() && self.doc.refused.is_empty();
        self.pack_fill =
            (self.files.is_some() && new && self.lists_empty()).then(PackFill::default);
    }

    /// The lists filled once the pack has arrived.
    pub(super) fn pack_fill_step(&mut self, frame: &HookFrame<'_>) {
        if !self.pack_fill_due() {
            return;
        }
        let (Some(me), Some(field)) = (frame.world.player, self.world.obs.field.clone()) else {
            return;
        };
        let now = frame.local_time;
        let Some(wait) = self.pack_fill.as_mut() else {
            return;
        };
        if (now - wait.looked).abs() < EVERY {
            return;
        }
        wait.looked = now;
        let world = frame.world;
        let mut count = 0;
        let mut tools: Vec<(ObjectId, String, &str)> = Vec::new();
        for (id, w) in world.tables.weenies.iter() {
            let holder = w.pwd.container_id;
            let carried = w.pwd.wielder_id == Some(me)
                || holder.is_some_and(|c| {
                    c == me || world.weenie(c).and_then(|c| c.pwd.container_id) == Some(me)
                });
            if !carried {
                continue;
            }
            count += 1;
            if w.pwd.bitfield & bitfield::HEALER != 0 {
                tools.push((id, w.pwd.name.clone(), "kit"));
            } else if w.pwd.bitfield & bitfield::LOCKPICK != 0 {
                tools.push((id, w.pwd.name.clone(), "lockpick"));
            }
        }
        let unread: Vec<u32> = (field.weapons.iter().map(|w| w.id))
            .chain(field.pets.iter().map(|p| p.id))
            .chain(tools.iter().map(|t| t.0 .0))
            .filter(|id| world.appraisal.get(ObjectId(*id)).is_none())
            .collect();
        let arrived = wait.arrived(now, count, unread.len());
        if !wait.asked && now - wait.steady_since >= STEADY {
            wait.asked = true;
            self.assess_carried(unread);
        }
        if !arrived {
            return;
        }
        self.pack_fill = None;
        // Listed another way meanwhile, the lists are the player's.
        if !self.lists_empty() {
            return;
        }
        let tools: Vec<(String, &str)> = tools.into_iter().map(|(_, n, k)| (n, k)).collect();
        let f = filled(&field, &tools);
        self.fill_lists(&f);
    }

    fn fill_lists(&mut self, f: &Filled) {
        let listed = !f.weapons.is_empty() || !f.consumables.is_empty();
        let kept = self
            .set_item_lists(ItemsChange::Weapons(f.weapons.clone()))
            .and_then(|()| self.set_item_lists(ItemsChange::Consumables(f.consumables.clone())));
        if listed && kept.is_ok() {
            let who = self.character.clone();
            self.tell(line(&who, f));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    use pyreal_automation::{Arm, PetDevice, Weapon};

    fn weapon(id: u32, name: &str, held: bool) -> Weapon {
        Weapon {
            id,
            name: name.into(),
            arm: Arm::Melee,
            held,
            ..Weapon::default()
        }
    }

    fn pack() -> (Field, Vec<(String, &'static str)>) {
        let field = Field {
            weapons: vec![
                weapon(1, "Sword", false),
                weapon(2, "Axe", false),
                weapon(3, "Tetsubo", false),
                weapon(4, "Spear", true),
                weapon(5, "Sword", false),
            ],
            pets: vec![
                PetDevice {
                    id: 6,
                    name: "Fire Moar Essence (50)".into(),
                    kind: PetKind::Combat,
                    ..PetDevice::default()
                },
                PetDevice {
                    id: 7,
                    name: "Common Golem Essence".into(),
                    kind: PetKind::NotCombat,
                    ..PetDevice::default()
                },
            ],
            unusable: BTreeMap::from([("tetsubo".to_owned(), "it needs level 80.".to_owned())]),
            ..Field::default()
        };
        let tools = vec![
            ("Plain Lockpick".to_owned(), "lockpick"),
            ("Handy Healing Kit".to_owned(), "kit"),
            ("Peerless Healing Kit".to_owned(), "kit"),
        ];
        (field, tools)
    }

    #[test]
    fn the_pack_fills_both_lists_with_the_wielded_weapon_first_and_says_what_it_left_out() {
        let (field, tools) = pack();
        let f = filled(&field, &tools);
        assert_eq!(f.weapons, ["Spear", "Axe", "Sword"]);
        let kinds: Vec<(&str, &str)> = f
            .consumables
            .iter()
            .map(|(n, k)| (n.as_str(), k.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Peerless Healing Kit", "kit"),
                ("Handy Healing Kit", "kit"),
                ("Fire Moar Essence (50)", "pet"),
                ("Plain Lockpick", "lockpick")
            ]
        );
        assert_eq!(
            line("Mira", &f),
            "[RynthAi] Created item lists for Mira. Added 3 weapons and 4 consumables from your \
             packs. Skipped 1 unusable item: Tetsubo (needs level 80)."
        );
    }

    #[test]
    fn the_pack_is_read_once_it_has_stood_for_three_seconds_and_its_items_are_appraised() {
        let mut w = PackFill::default();
        let at = |w: &mut PackFill, t: u32, count, unread| w.arrived(f64::from(t), count, unread);
        for t in 100..108 {
            assert!(!at(&mut w, t, if t < 105 { 10 } else { 12 }, 0), "at {t}");
        }
        assert!(at(&mut w, 108, 12, 0));
        // Not appraised yet, it waits until 30 seconds after login.
        let mut w = PackFill::default();
        for t in 100..130 {
            assert!(!at(&mut w, t, 12, 3), "at {t}");
        }
        assert!(at(&mut w, 130, 12, 3));
        // And an empty pack for a minute.
        let mut w = PackFill::default();
        for t in 100..160 {
            assert!(!at(&mut w, t, 0, 0), "at {t}");
        }
        assert!(at(&mut w, 160, 0, 0));
    }

    #[test]
    fn a_character_with_no_items_listed_is_filled_once_and_one_with_lists_never() {
        let dir = std::env::temp_dir().join(format!("pyreal-pack-fill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let open = |who: &str| Native::open(Some(&dir), "Thistledown", who);
        let mut n = open("Mira");
        assert!(n.pack_fill.is_some(), "nothing listed");
        let (field, tools) = pack();
        n.fill_lists(&filled(&field, &tools));
        assert_eq!(n.item_lists().weapons, ["Spear", "Axe", "Sword"]);
        // Emptied by hand afterwards, they stay empty.
        n.set_item_lists(ItemsChange::Weapons(vec![]))
            .expect("kept");
        n.set_item_lists(ItemsChange::Consumables(vec![]))
            .expect("kept");
        assert!(open("Mira").pack_fill.is_none(), "filled once");
        // One with settings and nothing listed keeps its empty lists.
        let mut n = open("Tessa");
        n.set_knob("combat.tries", "5").expect("taken");
        assert!(open("Tessa").pack_fill.is_none());
        // One whose player lists something and takes it off again is not filled either.
        let mut n = open("Aldren");
        n.set_item_lists(ItemsChange::Weapons(vec!["Axe".into()]))
            .expect("kept");
        assert!(open("Aldren").pack_fill.is_none());
        n.set_item_lists(ItemsChange::Weapons(vec![]))
            .expect("kept");
        assert!(open("Aldren").pack_fill.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
