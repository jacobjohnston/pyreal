//! Loot by name (RynthAi's `LootByName`): anything lying in the world with a name on the player's
//! list, inside the radius, is picked up, or used when it cannot be carried (a container then
//! opens and is looted as an opened chest is).

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{Extra, Job, RynthLoot};
use crate::action::ActionKind;
use crate::command::Command;
use crate::inventory::{GroundObject, Inventory, Room};

const MOST_NAMES: usize = 50;
/// How often one object is used before it is set aside, how far apart, and for how long.
const MOST_USES: u32 = 4;
const USE_GAP: Duration = Duration::from_secs(5);
const GIVE_UP: Duration = Duration::from_secs(120);
const YARD: f32 = 0.9144;

/// The list as it is kept: trimmed names with ` | ` between them, none twice.
#[must_use]
pub fn clean_list(text: &str) -> String {
    let mut names: Vec<&str> = Vec::new();
    for name in text.split('|') {
        let name = name.trim().trim_matches('"').trim();
        if !name.is_empty()
            && names.len() < MOST_NAMES
            && !names.iter().any(|n| n.eq_ignore_ascii_case(name))
        {
            names.push(name);
        }
    }
    names.join(" | ")
}

/// Whether `pattern` names `name`, case aside: a `*` at either end matches any more there.
#[must_use]
pub fn matches(pattern: &str, name: &str) -> bool {
    let head = pattern.starts_with('*');
    let tail = pattern.len() > 1 && pattern.ends_with('*');
    let core = pattern.trim_matches('*').to_lowercase();
    if core.is_empty() || name.is_empty() {
        return false;
    }
    let name = name.to_lowercase();
    match (head, tail) {
        (true, true) => name.contains(&core),
        (true, false) => name.ends_with(&core),
        (false, true) => name.starts_with(&core),
        (false, false) => name == core,
    }
}

#[derive(Debug, Clone, Default)]
struct Tried {
    uses: u32,
    last: Duration,
    blocked_until: Duration,
    done: bool,
}

/// What has been tried on each object.
#[derive(Debug, Default)]
pub(super) struct ByName {
    tried: BTreeMap<u32, Tried>,
}

impl ByName {
    fn blocked(&self, id: u32, now: Duration) -> bool {
        self.tried
            .get(&id)
            .is_some_and(|t| t.done || now < t.blocked_until)
    }

    pub(super) fn used(&mut self, id: u32, now: Duration) {
        let t = self.tried.entry(id).or_default();
        t.uses += 1;
        t.last = now;
    }

    /// Forget what is gone, close what opened, and set aside what no use opened.
    pub(super) fn tick(&mut self, inv: &Inventory, now: Duration) {
        self.tried
            .retain(|id, _| inv.ground.iter().any(|g| g.id == *id));
        for (id, t) in &mut self.tried {
            if inv.containers.iter().any(|c| c.id == *id && c.open) {
                t.done = true;
            } else if t.uses >= MOST_USES && now.saturating_sub(t.last) >= USE_GAP {
                t.uses = 0;
                t.blocked_until = now + GIVE_UP;
            }
        }
    }
}

impl RynthLoot {
    /// The nearest object on the list inside the radius, not set aside.
    fn named_near<'a>(&self, inv: &'a Inventory, now: Duration) -> Option<&'a GroundObject> {
        if self.settings.loot_names.is_empty() || self.blocked_by_pack(inv) {
            return None;
        }
        let radius = self.settings.loot_name_radius_yards * YARD;
        let names: Vec<&str> = self.settings.loot_names.split('|').map(str::trim).collect();
        inv.ground.iter().find(|g| {
            g.distance <= radius
                // One that can be carried waits for room: using it could use it up.
                && (!g.carried
                    || inv
                        .items
                        .get(&g.id)
                        .is_some_and(|t| inv.room_for(t).is_some()))
                && !self.by_name.blocked(g.id, now)
                && names.iter().any(|n| matches(n, &g.name))
        })
    }

    /// Whether loot by name has anything to go for.
    pub(super) fn by_name_waiting(&self, inv: &Inventory, now: Duration) -> bool {
        self.named_near(inv, now).is_some()
    }

    /// Use or pick up the next named object, once the last try has had its time.
    pub(super) fn by_name_job(&self, inv: &Inventory, now: Duration) -> Option<Job> {
        let g = self.named_near(inv, now)?;
        let tried = self.by_name.tried.get(&g.id);
        if !inv.ready
            || tried.is_some_and(|t| t.uses >= MOST_USES || now.saturating_sub(t.last) < USE_GAP)
        {
            return None;
        }
        let item = inv.items.get(&g.id).filter(|_| g.carried);
        let pick_up = format!("picking up the {} by name", g.name);
        let (command, kind, what) = match item.and_then(|t| inv.room_for(t)) {
            Some(Room::Join(target)) => (
                Command::Join { item: g.id, target },
                ActionKind::PickUp,
                pick_up,
            ),
            Some(Room::Pack(container)) => (
                Command::Take {
                    item: g.id,
                    container,
                },
                ActionKind::PickUp,
                pick_up,
            ),
            None => (
                Command::Use(g.id),
                ActionKind::Use,
                format!("using the {} by name", g.name),
            ),
        };
        Some(Job {
            command,
            kind,
            domain: AutoDomain::Loot,
            what,
            extra: Extra::Named(g.id),
        })
    }
}
