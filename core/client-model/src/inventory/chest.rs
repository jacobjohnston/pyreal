//! The chest the player stores things in: which containers are one, what of the player's goes on
//! the stacks in it, and what a Deposit run says when it ends.
//!
//! A server sends what a chest's packs hold with the chest's own contents when it is opened, so
//! every stack in it is known. Deposit only joins stacks that are there: what doesn't fit stays
//! with the player.

use std::collections::BTreeSet;

use pyreal_primitives::{ObjectId, ServerTime};
use pyreal_rules::weenie::bitfield;

use super::item_run::ItemRunEnd;
use crate::weenie::Weenie;
use crate::world::World;

/// The weenie class of a house's Storage.
const STORAGE_CLASS: u32 = 9687;
/// How long a joined stack's new size is waited for, in seconds.
const SETTLE_WAIT: f64 = 1.0;

/// What a Deposit run has done.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Deposited {
    /// How many items went onto the chest's stacks.
    pub moved: u32,
    /// How many found no room there.
    pub left: u32,
    /// Stacks the server refused.
    pub refused: u32,
}

/// A stack something was joined to: its size before, and when to stop waiting for the new one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Joined {
    into: ObjectId,
    stack: Option<u16>,
    until: ServerTime,
}

fn items(n: u32) -> String {
    format!("{n} item{}", if n == 1 { "" } else { "s" })
}

/// The chat line at the end of a Deposit run.
pub(super) fn deposit_line(end: &ItemRunEnd, d: Deposited) -> String {
    let mut parts = Vec::new();
    let why = match end {
        ItemRunEnd::ChestClosed => Some("the chest closed"),
        ItemRunEnd::WalkedOff => Some("you moved away"),
        ItemRunEnd::Combat => Some("you went into combat"),
        ItemRunEnd::Died => Some("you died"),
        ItemRunEnd::Teleported => Some("you teleported"),
        _ => None,
    };
    if let Some(why) = why {
        parts.push(format!("Deposit stopped because {why}."));
    }
    parts.push(if d.moved == 0 {
        "Nothing was deposited.".to_owned()
    } else {
        format!("Deposited {}.", items(d.moved))
    });
    if d.left > 0 {
        let stay = if d.left == 1 { "stays" } else { "stay" };
        parts.push(format!(
            "{} did not fit on the stacks in the chest and {stay} with you.",
            items(d.left)
        ));
    }
    if d.refused > 0 {
        let s = if d.refused == 1 { "" } else { "s" };
        parts.push(format!("The game refused {} stack{s}.", d.refused));
    }
    parts.join(" ")
}

impl World {
    /// Whether `container` is one the player stores things in: a house's chest, or a pack left on
    /// the ground. A corpse, a hook and a dungeon's chest are not.
    #[must_use]
    pub fn stores_items(&self, container: ObjectId) -> bool {
        self.weenie(container).is_some_and(|w| {
            let a_house_s = w.is_storage(STORAGE_CLASS)
                || w.pwd.house_owner_iid.is_some_and(|owner| owner.0 != 0);
            w.pwd.items_capacity.unwrap_or(0) > 0
                && !w.is_corpse()
                && !w.is_hook()
                && w.pwd.bitfield & bitfield::VENDOR == 0
                && (a_house_s || w.pwd.bitfield & bitfield::STUCK == 0)
        })
    }

    /// The open chest, when it is one the player stores things in.
    pub(super) fn open_store(&self) -> Option<ObjectId> {
        self.ground_object.filter(|c| self.stores_items(*c))
    }

    /// The items in the packs that join a stack of the same thing in the open chest, in pack
    /// order.
    #[must_use]
    pub fn deposits(&self) -> Vec<ObjectId> {
        let (Some(chest), Some(player)) = (self.open_store(), self.player) else {
            return Vec::new();
        };
        let class = |id: &ObjectId| {
            self.weenie(*id)
                .filter(|w| stacks(w))
                .map(|w| w.pwd.wcid)
                .filter(|c| *c != 0)
        };
        let held: BTreeSet<u32> = self
            .exhaustive_contained_items(chest)
            .iter()
            .filter_map(class)
            .collect();
        self.exhaustive_contained_items(player)
            .into_iter()
            .filter(|id| class(id).is_some_and(|c| held.contains(&c)))
            .filter(|id| self.weenie(*id).is_some_and(|w| w.trade_state != 1))
            .collect()
    }

    /// Whether `item` is in `chest` or one of its packs.
    pub(super) fn in_chest(&self, chest: ObjectId, item: ObjectId) -> bool {
        match self.weenie(item).and_then(|w| w.pwd.container_id) {
            Some(c) if c == chest => true,
            Some(c) => self
                .weenie(c)
                .is_some_and(|pack| pack.pwd.container_id == Some(chest)),
            None => false,
        }
    }

    /// The fullest stack in `chest` and its packs that `item` can join, and how much of it fits.
    pub(super) fn deposit_target(
        &self,
        item: ObjectId,
        chest: ObjectId,
    ) -> Option<(ObjectId, u32)> {
        let stack = u32::from(self.weenie(item)?.pwd.stack_size.unwrap_or(1).max(1));
        self.exhaustive_contained_items(chest)
            .into_iter()
            .filter(|c| self.is_merge_attempt_legal(item, *c).is_ok())
            .filter_map(|c| {
                let d = &self.weenie(c)?.pwd;
                let held = d.stack_size.unwrap_or(1).max(1);
                let room = d.max_stack_size.unwrap_or(0).saturating_sub(held);
                (room > 0).then(|| (held, c, stack.min(u32::from(room))))
            })
            .min_by_key(|(held, _, _)| std::cmp::Reverse(*held))
            .map(|(_, c, amount)| (c, amount))
    }

    /// Whether `item` can be deposited at all: it stacks and is not in a trade.
    pub(super) fn can_deposit(&self, item: ObjectId) -> bool {
        self.weenie(item)
            .is_some_and(|w| stacks(w) && w.trade_state != 1)
    }

    /// Note the size of the stack `into` as something is joined to it.
    pub(super) fn joining(&self, into: ObjectId, now: ServerTime) -> Joined {
        Joined {
            into,
            stack: self.weenie(into).and_then(|w| w.pwd.stack_size),
            until: ServerTime(now.0 + SETTLE_WAIT),
        }
    }

    /// Whether the server's new size for a joined stack is still to come: it follows the answer
    /// that frees the lock.
    pub(super) fn still_joining(&self, j: &Joined, now: ServerTime) -> bool {
        now.0 < j.until.0
            && self
                .weenie(j.into)
                .is_some_and(|w| w.pwd.stack_size == j.stack)
    }
}

/// Whether an item stacks.
fn stacks(w: &Weenie) -> bool {
    w.pwd.max_stack_size.unwrap_or(0) > 1 && w.pwd.wielder_id.is_none_or(|p| p.0 == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Notice, RecordingRequests, RecordingSink, Request};
    use pyreal_client_contract::view::{ItemRunKind, ItemStep};
    use pyreal_protocol::types::{ContentProfile, PublicWeenieDesc};

    const PLAYER: ObjectId = ObjectId(1);
    const POUCH: ObjectId = ObjectId(2);
    const CHEST: ObjectId = ObjectId(50);
    const SACK: ObjectId = ObjectId(51);
    const GLYPH: u32 = 40_001;
    const TAPER: u32 = 20_631;

    /// A stack: its id, where it is, its class and its size, a hundred at most.
    type Stack = (u32, ObjectId, u32, u16);

    /// A player with a Pouch at a house's Storage holding a Sack, all open to them, and `stacks`.
    fn at_the_chest(stacks: &[Stack]) -> World {
        let mut w = World::new();
        let mut add = |id: ObjectId, pwd: PublicWeenieDesc| {
            let mut wn = Weenie::new(id);
            wn.pwd = pwd;
            wn.valid = true;
            w.tables.weenies.insert(id, wn);
        };
        let holder = |inside: Option<ObjectId>, bits: u32| PublicWeenieDesc {
            items_capacity: Some(102),
            containers_capacity: Some(7),
            container_id: inside,
            bitfield: bitfield::OPENABLE | bits,
            ..PublicWeenieDesc::default()
        };
        add(PLAYER, holder(None, 0));
        add(POUCH, holder(Some(PLAYER), 0));
        add(SACK, holder(Some(CHEST), 0));
        add(
            CHEST,
            PublicWeenieDesc {
                house_owner_iid: Some(ObjectId(0x5000_0009)),
                ..holder(None, bitfield::STUCK)
            },
        );
        for (id, inside, class, size) in stacks {
            add(
                ObjectId(*id),
                PublicWeenieDesc {
                    container_id: Some(*inside),
                    wcid: *class,
                    stack_size: Some(*size),
                    max_stack_size: Some(100),
                    ..PublicWeenieDesc::default()
                },
            );
        }
        w.player = Some(PLAYER);
        for holder in [PLAYER, POUCH, CHEST, SACK] {
            let pack = match holder {
                PLAYER => Some(POUCH),
                CHEST => Some(SACK),
                _ => None,
            };
            let contents: Vec<_> = pack
                .map(|p| (p, 1))
                .into_iter()
                .chain(
                    stacks
                        .iter()
                        .filter(|s| s.1 == holder)
                        .map(|s| (ObjectId(s.0), 0)),
                )
                .map(|(iid, container_properties)| ContentProfile {
                    iid,
                    container_properties,
                })
                .collect();
            w.view_object_contents(holder, &contents, &mut RecordingSink::default());
        }
        w.ground_object = Some(CHEST);
        w
    }

    fn size(w: &World, id: u32) -> Option<u16> {
        w.weenie(ObjectId(id)).and_then(|i| i.pwd.stack_size)
    }

    fn list_of(w: &mut World, holder: ObjectId) -> &mut Vec<ObjectId> {
        &mut w.tables.inventories.get_mut(holder).unwrap().items
    }

    /// What the server does with the last request: a merge pours, a move puts in place.
    fn answer(w: &mut World, req: &RecordingRequests) {
        match req.0.last().expect("a request") {
            Request::StackableMerge(m) => {
                let amount = u16::try_from(m.amount).unwrap();
                let left = size(w, m.merge_from.0).unwrap() - amount;
                let into = size(w, m.merge_to.0).unwrap() + amount;
                assert!(into <= 100, "a server refuses more than the stack holds");
                w.weenie_mut(m.merge_to).unwrap().pwd.stack_size = Some(into);
                if left == 0 {
                    // Used up: out of its pack at once, and known a while longer.
                    let now = ServerTime(1.0);
                    w.server_says_remove(m.merge_from, now, &mut RecordingSink::default());
                    assert!(w.weenie(m.merge_from).is_some());
                } else {
                    w.weenie_mut(m.merge_from).unwrap().pwd.stack_size = Some(left);
                }
            }
            Request::PutItemInContainer(m) => {
                let (item, to, slot) = (m.item, m.container, m.slot as usize);
                let from = w.weenie(item).unwrap().pwd.container_id.unwrap();
                list_of(w, from).retain(|i| *i != item);
                list_of(w, to).insert(slot, item);
                w.weenie_mut(item).unwrap().pwd.container_id = Some(to);
            }
            other => panic!("not a step: {other:?}"),
        }
        w.request_lock.clear();
    }

    fn lines(out: &RecordingSink) -> Vec<String> {
        out.0
            .iter()
            .filter_map(|n| match n {
                Notice::DisplayString { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// Run to the end with a server that says yes.
    fn run(w: &mut World) -> (ItemRunEnd, RecordingRequests, Vec<String>) {
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        for _ in 0..200 {
            let before = req.0.len();
            if let Some(end) = w.item_run_step(&mut req, &mut out, ServerTime(1.0)) {
                return (end, req, lines(&out));
            }
            assert_eq!(req.0.len(), before + 1, "one step at a time");
            // The lock holds: nothing goes twice.
            w.item_run_step(&mut req, &mut out, ServerTime(1.0));
            assert_eq!(req.0.len(), before + 1);
            answer(w, &req);
        }
        panic!("the run does not end");
    }

    fn deposit(w: &mut World) -> bool {
        let steps = w
            .deposits()
            .into_iter()
            .map(|item| ItemStep::Deposit { item })
            .collect();
        w.start_item_run(ItemRunKind::Deposit, steps)
    }

    #[test]
    fn a_deposit_fills_the_stacks_in_the_chest_and_its_packs_and_keeps_what_does_not_fit() {
        let mut w = at_the_chest(&[
            (60, PLAYER, GLYPH, 90),
            (61, POUCH, TAPER, 30),
            (62, PLAYER, 7, 5),
            (70, CHEST, GLYPH, 80),
            (71, SACK, GLYPH, 95),
            (72, SACK, TAPER, 10),
        ]);
        assert_eq!(w.deposits(), [ObjectId(60), ObjectId(61)]);
        assert!(deposit(&mut w));
        let (end, _, said) = run(&mut w);
        assert_eq!(end, ItemRunEnd::Done);
        assert_eq!(size(&w, 71), Some(100), "the fullest first");
        assert_eq!(size(&w, 70), Some(100), "then the next, in the chest");
        assert_eq!(size(&w, 72), Some(40), "the tapers found their pack");
        assert_eq!(size(&w, 60), Some(65), "the rest stays");
        assert_eq!(size(&w, 62), Some(5), "nothing of its kind is in the chest");
        assert_eq!(
            said,
            ["Deposited 55 items. 65 items did not fit on the stacks in the chest and stay with you."]
        );
    }

    #[test]
    fn a_deposit_leaves_worn_traded_and_single_items_alone() {
        let mut w = at_the_chest(&[
            (60, PLAYER, GLYPH, 5),
            (61, PLAYER, GLYPH, 5),
            (62, PLAYER, 9, 1),
            (70, CHEST, GLYPH, 80),
            (71, CHEST, 9, 1),
        ]);
        w.weenie_mut(ObjectId(60)).unwrap().pwd.wielder_id = Some(PLAYER);
        w.weenie_mut(ObjectId(61)).unwrap().trade_state = 1;
        w.weenie_mut(ObjectId(62)).unwrap().pwd.max_stack_size = None;
        assert!(w.deposits().is_empty(), "{:?}", w.deposits());
    }

    #[test]
    fn a_corpse_a_hook_and_a_dungeon_s_chest_store_nothing() {
        let mut w = at_the_chest(&[(60, PLAYER, GLYPH, 5), (70, CHEST, GLYPH, 5)]);
        assert!(w.stores_items(CHEST));
        let desc = w.weenie(CHEST).unwrap().pwd.clone();
        let step = vec![ItemStep::Deposit { item: ObjectId(60) }];
        let cases: [fn(&mut PublicWeenieDesc); 3] = [
            |d| d.bitfield |= bitfield::CORPSE,
            |d| {
                d.hook_type = Some(1);
                d.hook_item_types = Some(1);
            },
            |d| d.house_owner_iid = None,
        ];
        for change in cases {
            w.weenie_mut(CHEST).unwrap().pwd = desc.clone();
            change(&mut w.weenie_mut(CHEST).unwrap().pwd);
            assert!(!w.stores_items(CHEST));
            assert!(w.deposits().is_empty());
            for kind in [ItemRunKind::Deposit, ItemRunKind::TidyChest] {
                assert!(!w.start_item_run(kind, step.clone()));
            }
        }
        // The game's own Storage class, before its house says who owns it, and a dropped pack.
        w.weenie_mut(CHEST).unwrap().pwd.wcid = STORAGE_CLASS;
        assert!(w.stores_items(CHEST));
        w.weenie_mut(CHEST).unwrap().pwd.wcid = 136;
        w.weenie_mut(CHEST).unwrap().pwd.bitfield = bitfield::OPENABLE;
        assert!(w.stores_items(CHEST));
    }

    /// A deposit of two stacks whose first request is out.
    fn under_way() -> (World, RecordingRequests, RecordingSink) {
        let mut w = at_the_chest(&[
            (60, PLAYER, GLYPH, 5),
            (61, PLAYER, TAPER, 5),
            (70, CHEST, GLYPH, 10),
            (71, CHEST, TAPER, 10),
        ]);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        assert!(deposit(&mut w));
        w.item_run_step(&mut req, &mut out, ServerTime(1.0));
        assert_eq!(req.0.len(), 1);
        (w, req, out)
    }

    #[test]
    fn a_deposit_stops_when_the_chest_closes_a_fight_starts_or_the_player_dies_or_leaves() {
        type Stop = (fn(&mut World), ItemRunEnd, &'static str);
        let cases: [Stop; 4] = [
            (
                |w| w.ground_object = None,
                ItemRunEnd::ChestClosed,
                "Deposit stopped because the chest closed. Deposited 5 items.",
            ),
            (
                |w| w.attack_in_progress = true,
                ItemRunEnd::Combat,
                "Deposit stopped because you went into combat. Deposited 5 items.",
            ),
            (
                |w| w.interrupt_item_run(ItemRunEnd::Died),
                ItemRunEnd::Died,
                "Deposit stopped because you died. Deposited 5 items.",
            ),
            (
                |w| w.interrupt_item_run(ItemRunEnd::Teleported),
                ItemRunEnd::Teleported,
                "Deposit stopped because you teleported. Deposited 5 items.",
            ),
        ];
        for (stop, end, line) in cases {
            let (mut w, mut req, mut out) = under_way();
            answer(&mut w, &req);
            w.item_run_step(&mut req, &mut out, ServerTime(1.0));
            assert_eq!(req.0.len(), 2);
            stop(&mut w);
            assert_eq!(
                w.item_run_step(&mut req, &mut out, ServerTime(1.0)),
                Some(end)
            );
            assert_eq!(lines(&out), [line]);
            // The step that was out is the server's to answer, and none follows it.
            w.request_lock.clear();
            w.item_run_step(&mut req, &mut out, ServerTime(2.0));
            assert_eq!(req.0.len(), 2);
        }
    }

    #[test]
    fn a_deposit_whose_player_moves_away_stops() {
        let (mut w, mut req, mut out) = under_way();
        w.note_chest_refusal(0x0036);
        w.request_lock.clear();
        assert_eq!(
            w.item_run_step(&mut req, &mut out, ServerTime(1.0)),
            Some(ItemRunEnd::WalkedOff)
        );
        assert_eq!(
            lines(&out),
            ["Deposit stopped because you moved away. Nothing was deposited."]
        );
        assert_eq!(size(&w, 60), Some(5));
    }

    #[test]
    fn a_busy_server_is_asked_again_and_a_refused_stack_is_passed_over() {
        let (mut w, mut req, mut out) = under_way();
        w.note_chest_refusal(0x001D);
        w.note_chest_refusal(0);
        w.request_lock.clear();
        w.item_run_step(&mut req, &mut out, ServerTime(1.1));
        assert_eq!(req.0.len(), 1, "it waits a moment");
        w.item_run_step(&mut req, &mut out, ServerTime(2.0));
        let first =
            |r: &Request| matches!(r, Request::StackableMerge(m) if m.merge_from == ObjectId(60));
        assert!(first(&req.0[1]), "the same stack again");
        // Refused for good this time.
        w.note_chest_refusal(0);
        w.request_lock.clear();
        w.item_run_step(&mut req, &mut out, ServerTime(3.0));
        assert!(!first(&req.0[2]), "then the next stack");
        answer(&mut w, &req);
        assert_eq!(
            w.item_run_step(&mut req, &mut out, ServerTime(4.0)),
            Some(ItemRunEnd::Done)
        );
        assert_eq!(
            lines(&out),
            ["Deposited 5 items. The game refused 1 stack."]
        );
    }

    #[test]
    fn a_deposit_waits_for_the_new_size_of_the_stack_it_joined() {
        let mut w = at_the_chest(&[
            (60, PLAYER, GLYPH, 10),
            (61, PLAYER, GLYPH, 10),
            (70, CHEST, GLYPH, 85),
        ]);
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        deposit(&mut w);
        w.item_run_step(&mut req, &mut out, ServerTime(1.0));
        // The first stack is gone and the lock free, but the chest's stack still says 85.
        w.server_says_remove(ObjectId(60), ServerTime(1.0), &mut RecordingSink::default());
        w.request_lock.clear();
        w.item_run_step(&mut req, &mut out, ServerTime(1.1));
        assert_eq!(req.0.len(), 1);
        w.weenie_mut(ObjectId(70)).unwrap().pwd.stack_size = Some(95);
        w.item_run_step(&mut req, &mut out, ServerTime(1.2));
        assert!(
            matches!(&req.0[1], Request::StackableMerge(m) if m.amount == 5),
            "{:?}",
            req.0[1]
        );
    }

    #[test]
    fn a_chest_tidy_joins_and_orders_the_chest_and_a_pack_in_it_and_nothing_carried() {
        let mut w = at_the_chest(&[
            (60, PLAYER, GLYPH, 5),
            (70, CHEST, GLYPH, 10),
            (71, CHEST, TAPER, 20),
            (72, CHEST, GLYPH, 60),
            (80, SACK, 7, 1),
            (81, SACK, 8, 1),
        ]);
        let arrange = |item, container| ItemStep::Arrange {
            item: ObjectId(item),
            container,
        };
        let steps = vec![
            ItemStep::Merge {
                item: ObjectId(70),
                into: ObjectId(72),
            },
            ItemStep::Merge {
                item: ObjectId(60),
                into: ObjectId(72),
            },
            arrange(72, CHEST),
            arrange(71, CHEST),
            // The second pack's places start from the first again.
            arrange(81, SACK),
            arrange(80, SACK),
        ];
        assert!(w.start_item_run(ItemRunKind::TidyChest, steps));
        let (end, _, said) = run(&mut w);
        assert_eq!(end, ItemRunEnd::Done);
        assert_eq!(*list_of(&mut w, CHEST), [ObjectId(72), ObjectId(71)]);
        assert_eq!(*list_of(&mut w, SACK), [ObjectId(81), ObjectId(80)]);
        assert_eq!(size(&w, 72), Some(70));
        assert_eq!(size(&w, 60), Some(5), "what is carried stays carried");
        assert!(said.is_empty(), "{said:?}");
    }

    /// Loot Pack takes what the Sack holds and leaves the Sack and the rest, one at a time even
    /// on a world that takes a whole chest in one request.
    #[test]
    fn loot_pack_takes_what_one_pack_holds() {
        for batch in [false, true] {
            let mut w = at_the_chest(&[(70, CHEST, GLYPH, 10), (80, SACK, 7, 1), (81, SACK, 8, 1)]);
            w.loot_all_batch = batch;
            assert!(
                !w.start_loot_all(POUCH),
                "the player's own pack is no chest's"
            );
            assert!(w.start_loot_all(SACK));
            let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
            let mut end = None;
            for _ in 0..10 {
                end = w.loot_all_step(&mut req, &mut out, ServerTime(1.0));
                if end.is_some() {
                    break;
                }
                answer(&mut w, &req);
            }
            assert_eq!(end, Some(crate::inventory::loot_all::LootAllEnd::Done));
            assert_eq!(req.0.len(), 2);
            assert_eq!(*list_of(&mut w, CHEST), [ObjectId(70)]);
            assert!(list_of(&mut w, SACK).is_empty());
            assert!(w.inventory(CHEST).unwrap().containers.contains(&SACK));
        }
    }

    #[test]
    fn loot_pack_stops_when_its_pack_leaves_the_chest() {
        let mut w = at_the_chest(&[(80, SACK, 7, 1), (81, SACK, 8, 1)]);
        assert!(w.start_loot_all(SACK));
        let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
        w.loot_all_step(&mut req, &mut out, ServerTime(1.0));
        w.tables
            .inventories
            .get_mut(CHEST)
            .unwrap()
            .containers
            .clear();
        w.request_lock.clear();
        assert_eq!(
            w.loot_all_step(&mut req, &mut out, ServerTime(1.0)),
            Some(crate::inventory::loot_all::LootAllEnd::Closed)
        );
        assert_eq!(req.0.len(), 1);
    }
}
