//! The allegiance seam: `pyreal_client_model`'s hierarchy walked into the retired retail UI roster.
//!
//! This is the join the client's allegiance panel makes: the retired retail UI could not depend on
//! `pyreal-client-model`, so the walk has to
//! happen on this side of the seam, in the crate that can see both. It lives in its own file
//! rather than in `hud.rs` so that the whole of the conversion is reviewable in one place — the
//! `GameView` implementation is a single forwarding line.
//!
//! The walk joins the world's monarch and patron ids with its ordered vassal traversal. Each id is
//! then joined to the world's allegiance record and object state to produce the panel's header,
//! display name, and online fields. Those are the same three lookups the original panel performs
//! for each node.

use pyreal_client_contract::view::{AllegianceBranchEntry, AllegianceEntry, AllegianceRoster};
use pyreal_rules::quality::QualityRead;

/// Int property 30, the player's allegiance rank as the shard stores it.
const ALLEGIANCE_RANK: u32 = 30;

/// The allegiance panel's three walks plus the header, for one world.
///
/// A world with no allegiance produces [`AllegianceRoster::default`] — no monarch, no patron, no
/// vassals, `total == 0`. That is the state **every** capture in the corpus is in: all twelve
/// `0x0020 Allegiance_AllegianceUpdate` carry `total_members = 0`.
///
/// `player` is the local player description's qualities and `filter` the quality filter: the rank
/// line reads the player's allegiance-rank quality through the ordinary, enchanted int read.
#[must_use]
pub fn roster(
    w: &pyreal_client_model::World,
    player: Option<&pyreal_client_model::Qualities>,
    filter: Option<&pyreal_assets::tables::QualityFilter>,
) -> AllegianceRoster {
    let ids = w.allegiance_roster_ids();
    let entry = |id| entry_for(w, id);
    AllegianceRoster {
        allegiance_name: w.allegiance.allegiance_name.clone(),
        // The two `AllegianceProfile` header dwords, not the total: they are what
        // the player-data and monarch-data updates (the latter minus 1) format into the two
        // "Followers" boxes.
        total_members: w.allegiance.total_members,
        total_vassals: w.allegiance.total_vassals,
        // The patron-data update and the patron-is-monarch arm at load
        // `_cp_tithed` from the player's own `AllegianceData`, not `_cp_cached` from either
        // displayed person. The wire/model already preserve it; this is the projection.
        own_cp_tithed: ids
            .subject
            .and_then(|id| w.allegiance.look_up(id))
            .map_or(0, |data| data.cp_tithed),
        own_held_back: ids
            .subject
            .and_then(|id| w.allegiance.look_up(id))
            .is_some_and(|data| {
                data.bitfield
                    & pyreal_client_model::allegiance::allegiance_index::MAY_PASSUP_EXPERIENCE
                    == 0
            }),
        subject: ids.subject.and_then(entry),
        // Seeded with 0 and left there when the player carries no rank; otherwise enchanted,
        // never with negatives allowed.
        player_rank_quality: player
            .and_then(|q| q.inq_int_enchanted(ALLEGIANCE_RANK, false, filter))
            .unwrap_or(0),
        monarch: ids.monarch.and_then(entry),
        patron: ids.patron.and_then(entry),
        vassals: ids.vassals.into_iter().filter_map(entry).collect(),
        can_ask_branches: w.can_ask_allegiance_branches(),
        branch_probe: w.allegiance_branch_probe(),
        can_name: w.can_name_allegiance(),
        name_refusal: w.allegiance_naming.refusal.clone(),
    }
}

/// Look up one allegiance node in the tree `0x0020` sent and project it, with any branch below it.
fn entry_for(
    w: &pyreal_client_model::World,
    id: pyreal_primitives::ObjectId,
) -> Option<AllegianceEntry> {
    let d = w.allegiance.look_up(id)?;
    let mut path = Vec::new();
    Some(project(w, d, &mut path))
}

/// One member as the panel reads them, with their branch when an info answer gave it. `path` holds
/// the branch's ancestors so that answers which name each other end the walk.
fn project(
    w: &pyreal_client_model::World,
    d: &pyreal_client_model::allegiance::AllegianceData,
    path: &mut Vec<pyreal_primitives::ObjectId>,
) -> AllegianceEntry {
    let known = (!path.contains(&d.id))
        .then(|| w.allegiance_branches.known.get(&d.id))
        .flatten();
    let branch = known.map(|b| {
        path.push(d.id);
        let vassals = b.vassals.iter().map(|v| project(w, v, path)).collect();
        path.pop();
        AllegianceBranchEntry {
            followers: b.followers,
            vassals,
        }
    });
    AllegianceEntry {
        id: d.id,
        // `full_name` prepends the rank title selected by rank, heritage group, and gender, and
        // falls back to the bare name when the rank is out of range.
        full_name: d.full_name(),
        logged_in: d.is_logged_in(),
        rank: d.rank,
        cp_tithed: d.cp_tithed,
        name: d.name.clone(),
        level: d.level,
        heritage: pyreal_rules::allegiance::heritage_name(d.hg)
            .unwrap_or_default()
            .to_owned(),
        gender: d.gender,
        loyalty: d.loyalty,
        leadership: d.leadership,
        cp_cached: d.cp_cached,
        sworn_seconds: u32::try_from(d.allegiance_age).unwrap_or(0),
        branch,
        unreachable: w.allegiance_branches.unreachable.contains(&d.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_assets::tables::QualityFilter;
    use pyreal_client_model::qualities::{Qualities, StatKey, StatType, StatValue};
    use pyreal_primitives::{DataId, ObjectId};
    use pyreal_protocol::types::qualities::StatMod;
    use {pyreal_rules::enchant::ench_type, pyreal_rules::enchant::Enchantment};

    fn filter(ints: Vec<u32>) -> QualityFilter {
        let mut property_lists: [Vec<u32>; 8] = Default::default();
        property_lists[0] = ints;
        QualityFilter {
            id: DataId(0x0E01_0001),
            property_lists,
            attribute_lists: Default::default(),
        }
    }

    /// A player stored at rank 2 under one additive +1 on the rank.
    fn buffed_player() -> Qualities {
        let mut q = Qualities::new();
        q.set(
            StatKey::new(StatType::Int, ALLEGIANCE_RANK),
            StatValue::Int(2),
        );
        q.enchantments.add_list.push(Enchantment {
            id: 2787,
            spell_category: 1,
            power_level: 1,
            start_time: 0.0,
            duration: 3600.0,
            caster: ObjectId(1),
            degrade_modifier: 0.0,
            degrade_limit: 0.0,
            last_time_degraded: 0.0,
            smod: StatMod {
                kind: ench_type::INT | ench_type::SINGLE_STAT | ench_type::ADDITIVE,
                key: ALLEGIANCE_RANK,
                value: 1.0,
            },
            spell_set_id: None,
        });
        q
    }

    /// Each member carries what they passed up (`_cp_tithed`), not their own uncollected
    /// pass-up (`_cp_cached`).
    #[test]
    fn each_member_carries_the_experience_they_passed_up() {
        use pyreal_client_model::allegiance::AllegianceData;
        let mut w = pyreal_client_model::World::new();
        let node = |id: u32, cp_tithed: u32, cp_cached: u32| AllegianceData {
            id: ObjectId(id),
            name: format!("M{id}"),
            rank: 1,
            cp_tithed,
            cp_cached,
            ..AllegianceData::default()
        };
        w.allegiance.add(None, node(1, 0, 900));
        w.allegiance
            .add(Some(ObjectId(1)), node(2, 3_000_000_000, 7));
        w.allegiance.add(Some(ObjectId(2)), node(3, 1_234_567, 8));
        w.player = Some(ObjectId(2));
        let r = roster(&w, None, None);
        assert!(
            r.own_held_back,
            "the player's record has no may-pass-up flag"
        );
        assert_eq!(r.own_cp_tithed, 3_000_000_000);
        assert_eq!(r.subject.map(|e| e.cp_tithed), Some(3_000_000_000));
        assert_eq!(r.patron.map(|e| e.cp_tithed), Some(0));
        w.allegiance
            .data
            .get_mut(&ObjectId(2))
            .expect("the player")
            .bitfield |= pyreal_client_model::allegiance::allegiance_index::MAY_PASSUP_EXPERIENCE;
        assert!(!roster(&w, None, None).own_held_back);
        assert_eq!(
            r.vassals.iter().map(|e| e.cp_tithed).collect::<Vec<_>>(),
            [1_234_567]
        );
    }

    /// The monarch's two vassals, one with a branch two levels deep from info answers.
    #[test]
    fn the_roster_carries_sub_vassals_from_info_answers_with_their_facts() {
        use pyreal_client_model::allegiance::{AllegianceBranch, AllegianceData};
        let node = |id: u32, name: &str, level: u32| AllegianceData {
            id: ObjectId(id),
            name: name.into(),
            gender: 2,
            hg: 3,
            rank: 4,
            level,
            loyalty: 120,
            leadership: 80,
            allegiance_age: 3 * 86_400,
            ..AllegianceData::default()
        };
        let mut w = pyreal_client_model::World::new();
        w.allegiance.add(None, node(1, "Ethan", 275));
        w.allegiance.add(Some(ObjectId(1)), node(2, "Akira", 274));
        w.allegiance.add(Some(ObjectId(1)), node(3, "Kiyoshi", 265));
        w.player = Some(ObjectId(1));
        let branch = |of: AllegianceData, followers: u32, vassals: Vec<AllegianceData>| {
            (
                of.id,
                AllegianceBranch {
                    data: of,
                    followers,
                    vassals,
                },
            )
        };
        let known = &mut w.allegiance_branches.known;
        known.extend([
            branch(node(2, "Akira", 274), 2, vec![node(20, "Corus", 247)]),
            branch(node(20, "Corus", 247), 1, vec![node(200, "Isys", 243)]),
            branch(node(3, "Kiyoshi", 265), 0, Vec::new()),
        ]);
        let r = roster(&w, None, None);
        assert!(
            !r.can_ask_branches,
            "nothing offered before the shard answers"
        );
        assert_eq!(r.branch_probe, Some(ObjectId(3)), "the window's one probe");
        w.allegiance_branches.access = pyreal_client_model::allegiance::BranchAccess::Granted;
        w.allegiance_branches.unreachable.insert(ObjectId(3));
        let r = roster(&w, None, None);
        assert!(r.can_ask_branches);
        assert_eq!(r.branch_probe, None);
        assert!(r
            .vassals
            .iter()
            .any(|v| v.id == ObjectId(3) && v.unreachable));
        let akira = r
            .vassals
            .iter()
            .find(|v| v.id == ObjectId(2))
            .expect("Akira");
        assert_eq!(
            (
                akira.name.as_str(),
                akira.level,
                akira.heritage.as_str(),
                akira.gender
            ),
            ("Akira", 274, "Sho", 2)
        );
        assert_eq!((akira.loyalty, akira.leadership), (120, 80));
        assert_eq!(akira.sworn_seconds, 3 * 86_400);
        let b = akira.branch.as_ref().expect("Akira's branch");
        assert_eq!(b.followers, 2);
        let corus = &b.vassals[0];
        assert_eq!((corus.name.as_str(), corus.level), ("Corus", 247));
        let isys = &corus.branch.as_ref().expect("Corus's branch").vassals[0];
        assert_eq!((isys.name.as_str(), isys.level), ("Isys", 243));
        assert!(isys.branch.is_none(), "nobody asked about Isys");
        let kiyoshi = r
            .vassals
            .iter()
            .find(|v| v.id == ObjectId(3))
            .expect("Kiyoshi");
        assert_eq!(kiyoshi.branch.as_ref().map(|b| b.vassals.len()), Some(0));
    }

    /// Answers that name each other (a shard that moved people between asks) end the walk.
    #[test]
    fn answers_that_name_each_other_end_the_walk() {
        use pyreal_client_model::allegiance::{AllegianceBranch, AllegianceData};
        let node = |id: u32| AllegianceData {
            id: ObjectId(id),
            name: format!("M{id}"),
            ..AllegianceData::default()
        };
        let mut w = pyreal_client_model::World::new();
        w.allegiance.add(None, node(1));
        w.allegiance.add(Some(ObjectId(1)), node(2));
        w.player = Some(ObjectId(1));
        for (of, under) in [(2, 3), (3, 2)] {
            w.allegiance_branches.known.insert(
                ObjectId(of),
                AllegianceBranch {
                    data: node(of),
                    followers: 1,
                    vassals: vec![node(under)],
                },
            );
        }
        let r = roster(&w, None, None);
        let two = &r.vassals[0];
        let three = &two.branch.as_ref().expect("2's branch").vassals[0];
        let again = &three.branch.as_ref().expect("3's branch").vassals[0];
        assert_eq!(again.id, ObjectId(2));
        assert!(
            again.branch.is_none(),
            "2 is already above, so the walk stops"
        );
    }

    #[test]
    fn the_roster_carries_the_players_rank_read_enchanted_through_the_filter() {
        let w = pyreal_client_model::World::new();
        let q = buffed_player();
        assert_eq!(
            roster(&w, Some(&q), Some(&filter(vec![30]))).player_rank_quality,
            3,
            "listed: the stored 2 plus the buff"
        );
        assert_eq!(
            roster(&w, Some(&q), Some(&filter(vec![28]))).player_rank_quality,
            2,
            "not listed: the stored rank"
        );
        assert_eq!(
            roster(&w, Some(&q), None).player_rank_quality,
            2,
            "no filter: the stored rank"
        );
        assert_eq!(
            roster(&w, Some(&Qualities::new()), Some(&filter(vec![30]))).player_rank_quality,
            0,
            "no rank carried: the seeded 0"
        );
        assert_eq!(
            roster(&w, None, Some(&filter(vec![30]))).player_rank_quality,
            0
        );
    }
}
