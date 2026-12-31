//! Mana Stones on the Components tab: how many of each kind are carried and how many the player
//! wants kept. No server keeps a wanted count for them (they are not spell components), so
//! nothing here is sent; the front end keeps the counts and gives them back after each player
//! description.

use std::collections::BTreeMap;

use pyreal_client_contract::view::{ComponentRow, CountBy, ManaStoneRow};
use pyreal_primitives::{DataId, EraId};
use pyreal_rules::mana_stones;
use pyreal_rules::weenie::item_type::MANASTONE;

use crate::world::World;

/// The effect bit a Mana Stone shows while it holds mana.
const FILLED: u32 = 1;

impl World {
    /// The Mana Stones as the Components tab lists them: the kinds `era`'s vendors sell, carried
    /// or not, then any other kind carried or on the open vendor's list, by name.
    #[must_use]
    pub fn mana_stones(&self, era: EraId) -> Vec<ManaStoneRow> {
        let row = |wcid: u32, name: &str, icon: u32| ManaStoneRow {
            row: ComponentRow {
                wcid,
                name: name.to_owned(),
                icon: (icon != 0).then_some(DataId(icon)),
                desired: self.player_system.mana_stone_wanted(wcid),
                ..ComponentRow::default()
            },
            filled: 0,
        };
        let mut out: Vec<ManaStoneRow> = mana_stones::of_era(era)
            .map(|s| row(s.wcid, s.name, s.icon))
            .collect();
        let sold = out.len();
        let carried = self
            .player
            .into_iter()
            .flat_map(|p| self.carried_items(p))
            .filter_map(|id| Some((id, &self.weenie(id)?.pwd)))
            .filter(|(_, p)| p.obj_type & MANASTONE != 0);
        for (id, p) in carried {
            let at = out.iter().position(|r| r.row.wcid == p.wcid);
            let at = at.unwrap_or_else(|| {
                out.push(row(p.wcid, &p.name, p.icon_id));
                out.len() - 1
            });
            let r = &mut out[at];
            let n = i64::from(p.stack_size.unwrap_or(1).max(1));
            r.row.owned += n;
            r.row.object.get_or_insert(id);
            if p.effects.unwrap_or(0) & FILLED != 0 {
                r.filled += n;
            }
        }
        for p in self.shop.stock.iter().map(|s| &s.pwd) {
            if p.obj_type & MANASTONE != 0 && !out.iter().any(|r| r.row.wcid == p.wcid) {
                out.push(row(p.wcid, &p.name, p.icon_id));
            }
        }
        out[sold..].sort_by(|a, b| a.row.name.cmp(&b.row.name));
        // A charge is always filled, so only the refillable stones say how many are.
        for r in &mut out {
            if mana_stones::of_class(r.row.wcid).is_some_and(|s| s.charge) {
                r.filled = 0;
            }
        }
        out
    }

    /// How many Mana Stones of class `wcid` are carried in any pack, empty and filled.
    pub(crate) fn mana_stones_held(&self, wcid: u32) -> i64 {
        i64::from(self.carried_count(&CountBy::Class(wcid)))
    }

    /// The name to say a Mana Stone of class `wcid` by, where one is known.
    pub(crate) fn mana_stone_name(&self, wcid: u32) -> Option<&str> {
        if let Some(s) = mana_stones::of_class(wcid) {
            return Some(s.name);
        }
        let stocked = self.shop.stock.iter().map(|s| &s.pwd);
        let carried = self
            .player
            .into_iter()
            .flat_map(|p| self.carried_items(p))
            .filter_map(|id| Some(&self.weenie(id)?.pwd));
        stocked
            .chain(carried)
            .find(|p| p.wcid == wcid)
            .map(|p| p.name.as_str())
    }
}

impl crate::player::PlayerSystem {
    /// How many Mana Stones of class `wcid` the player wants kept; 0 when none is set.
    #[must_use]
    pub fn mana_stone_wanted(&self, wcid: u32) -> i32 {
        self.mana_stones_wanted.get(&wcid).copied().unwrap_or(0)
    }

    /// Keep `level` Mana Stones of class `wcid`, within a component's bounds; 0 takes it off.
    pub fn set_mana_stone_wanted(&mut self, wcid: u32, level: i32) -> bool {
        if !(0..=crate::player::MAX_DESIRED_COMP_LEVEL).contains(&level) {
            return false;
        }
        if level == 0 {
            self.mana_stones_wanted.remove(&wcid);
        } else {
            self.mana_stones_wanted.insert(wcid, level);
        }
        true
    }

    /// Every wanted Mana Stone count above none, by class.
    #[must_use]
    pub fn mana_stones_wanted(&self) -> &BTreeMap<u32, i32> {
        &self.mana_stones_wanted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vendor::ItemProfile;
    use crate::{RecordingRequests, RecordingSink};
    use pyreal_primitives::{ObjectId, ServerTime};
    use pyreal_protocol::types::PublicWeenieDesc;

    const PLAYER: ObjectId = ObjectId(1);
    const SACK: ObjectId = ObjectId(2);
    const MANA_STONE: u32 = 2435;
    const TITAN: u32 = 9060;

    fn stone(wcid: u32, name: &str, filled: bool) -> PublicWeenieDesc {
        PublicWeenieDesc {
            name: name.into(),
            wcid,
            obj_type: MANASTONE,
            icon_id: 0x0600_0001,
            value: Some(1000),
            effects: filled.then_some(FILLED),
            ..PublicWeenieDesc::default()
        }
    }

    fn put(w: &mut World, id: u32, container: ObjectId, pwd: PublicWeenieDesc) {
        let mut wn = crate::weenie::Weenie::new(ObjectId(id));
        wn.pwd = pwd;
        wn.pwd.container_id = Some(container);
        wn.valid = true;
        w.tables.weenies.insert(ObjectId(id), wn);
        let mut inv = w
            .tables
            .inventories
            .remove(container)
            .unwrap_or_else(|| crate::objects::ObjectInventory::new(container));
        inv.items.push(ObjectId(id));
        w.tables.inventories.insert(container, inv);
    }

    /// Two Mana Stones in the main pack, one of them filled, and an empty one in a side pack.
    fn carrying_three() -> World {
        let mut w = World::new();
        w.player = Some(PLAYER);
        for id in [PLAYER, SACK] {
            w.tables.weenies.insert(id, crate::weenie::Weenie::new(id));
        }
        put(&mut w, 10, PLAYER, stone(MANA_STONE, "Mana Stone", true));
        put(&mut w, 11, PLAYER, stone(MANA_STONE, "Mana Stone", false));
        put(&mut w, 12, SACK, stone(MANA_STONE, "Mana Stone", false));
        let main = w.tables.inventories.get_mut(PLAYER).unwrap();
        main.containers.push(SACK);
        w
    }

    /// The shop open with an unlimited row of each of `kinds`.
    fn at_a_shop(w: &mut World, kinds: &[(u32, &str)]) {
        w.shop.vendor_id = Some(ObjectId(0x7000_0001));
        w.shop.profile.sell_price = 1.0;
        w.shop.stock = kinds
            .iter()
            .zip(0x100..)
            .map(|((wcid, name), iid)| ItemProfile {
                iid: ObjectId(iid),
                amount: -1,
                pwd: stone(*wcid, name, false),
            })
            .collect();
    }

    fn row(w: &World, wcid: u32) -> Option<ManaStoneRow> {
        let rows = w.mana_stones(EraId::Eor);
        rows.into_iter().find(|r| r.row.wcid == wcid)
    }

    #[test]
    fn stones_are_counted_in_all_packs_with_the_filled_ones_told_apart() {
        let mut w = carrying_three();
        put(&mut w, 13, PLAYER, stone(TITAN, "Titan Mana Charge", true));
        let r = row(&w, MANA_STONE).unwrap();
        assert_eq!((r.row.owned, r.filled), (3, 1));
        let r = row(&w, TITAN).unwrap();
        assert_eq!((r.row.owned, r.filled), (1, 0), "a charge is always filled");
        assert_eq!(row(&w, 2434).map(|r| r.row.owned), Some(0));
        assert_eq!(w.mana_stones(EraId::Launch).len(), 9, "eight and the Titan");
    }

    #[test]
    fn a_kind_the_era_does_not_sell_is_listed_while_carried_or_on_the_vendor_s_list() {
        let mut w = carrying_three();
        assert_eq!(w.mana_stones(EraId::Eor).len(), 14);
        put(&mut w, 14, PLAYER, stone(90_001, "Royal Mana Stone", true));
        at_a_shop(&mut w, &[(90_002, "Ancient Mana Stone")]);
        let rows = w.mana_stones(EraId::Eor);
        let others: Vec<_> = rows[14..]
            .iter()
            .map(|r| (r.row.name.as_str(), r.row.owned, r.filled))
            .collect();
        assert_eq!(
            others,
            [("Ancient Mana Stone", 0, 0), ("Royal Mana Stone", 1, 1)]
        );
    }

    #[test]
    fn the_component_fill_buys_the_stones_short_of_the_wanted_count_and_names_the_rest() {
        let mut w = carrying_three();
        at_a_shop(
            &mut w,
            &[(MANA_STONE, "Mana Stone"), (2434, "Lesser Mana Stone")],
        );
        for (wcid, n) in [(MANA_STONE, 5), (2434, 0), (TITAN, 2)] {
            assert!(w.player_system.set_mana_stone_wanted(wcid, n));
        }
        let mut said = RecordingSink::default();
        let r = w.fill_component_list(None, 0, &mut said);
        assert_eq!(
            w.shop.buy_list,
            [(ObjectId(0x100), 2)],
            "three of five carried"
        );
        assert_eq!((r.added, r.not_stocked, r.total), (1, 1, 2000));
        assert_eq!(
            r.missing_line.as_deref(),
            Some("There was not enough: Titan Mana Charge")
        );
        // The same press for one kind of component leaves the stones alone.
        w.shop.buy_list.clear();
        w.fill_component_list(Some(0), 0, &mut said);
        assert!(w.shop.buy_list.is_empty());
        // With enough carried nothing is bought.
        w.player_system.set_mana_stone_wanted(MANA_STONE, 3);
        w.fill_component_list(None, 0, &mut said);
        assert!(w.shop.buy_list.is_empty());
    }

    #[test]
    fn buying_the_list_asks_for_the_shortfall_in_one_row() {
        let mut w = carrying_three();
        let me = w.tables.weenies.get_mut(PLAYER).unwrap();
        (me.pwd.items_capacity, me.pwd.containers_capacity) = (Some(102), Some(7));
        me.qualities = Some(crate::qualities::Qualities::default());
        at_a_shop(&mut w, &[(MANA_STONE, "Mana Stone")]);
        w.shop.total_value = 10_000;
        w.player_system.set_mana_stone_wanted(MANA_STONE, 7);
        w.fill_component_list(None, 0, &mut RecordingSink::default());
        let mut asked = RecordingRequests::default();
        let bought = w.buy_all(&mut asked, &mut RecordingSink::default(), ServerTime(0.0));
        assert_eq!(bought, Ok(true));
        assert!(
            matches!(asked.0.as_slice(), [crate::Request::VendorBuy(b)]
                if b.items.len() == 1 && b.items[0].amount == 4),
            "{:?}",
            asked.0
        );
    }

    #[test]
    fn a_wanted_count_keeps_a_component_s_bounds_and_goes_with_a_new_description_or_clear() {
        let mut w = World::new();
        let p = &mut w.player_system;
        assert!(p.set_mana_stone_wanted(MANA_STONE, 5000));
        assert!(!p.set_mana_stone_wanted(MANA_STONE, 5001) && !p.set_mana_stone_wanted(TITAN, -1));
        assert_eq!(p.mana_stone_wanted(MANA_STONE), 5000);
        assert!(p.set_mana_stone_wanted(MANA_STONE, 0) && p.mana_stones_wanted().is_empty());
        p.set_mana_stone_wanted(TITAN, 2);
        p.apply_player_module(&pyreal_protocol::login::PlayerModule::default());
        assert!(
            p.mana_stones_wanted().is_empty(),
            "the front end gives it back"
        );
        p.set_mana_stone_wanted(TITAN, 2);
        let mut asked = RecordingRequests::default();
        w.clear_desired_components(&mut asked);
        assert!(w.player_system.mana_stones_wanted().is_empty());
        assert_eq!(asked.0.len(), 1, "the components' clear alone is sent");
    }
}
