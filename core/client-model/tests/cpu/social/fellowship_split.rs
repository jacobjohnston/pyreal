//! The even-split flag follows a fellow's level change, unless the server's rules leave the
//! flag to the server.
//! Fixture: synthetic state.

use crate::common::model_replay::*;
use pyreal_client_model::fellowship::FellowUpdate;
use pyreal_rules::fellowship::{Fellow, Fellowship};

const LEADER: ObjectId = ObjectId(0x5000_0001);
const FELLOW: ObjectId = ObjectId(0x5000_0002);

#[test]
fn a_fellow_levelling_out_of_range_ends_the_even_split() {
    let mut w = World::new();
    w.player = Some(LEADER);
    let mut f = Fellowship {
        leader: LEADER,
        share_xp: true,
        even_xp_split: true,
        ..Fellowship::default()
    };
    for (id, level) in [(LEADER, 20), (FELLOW, 22)] {
        f.members.insert(
            id,
            Fellow {
                name: format!("{id:?}"),
                level,
                ..Fellow::default()
            },
        );
    }
    w.fellowship = Some(f);
    let wire = pyreal_protocol::social::Fellow {
        name: "Fellow".into(),
        level: 30,
        ..Default::default()
    };
    w.recv_fellowship_update_fellow(FELLOW, &wire, FellowUpdate::Stats);
    assert!(!w.fellowship.as_ref().expect("fellowship").even_xp_split);
}

/// A server that decides the split itself keeps its flag through a level change retail's test
/// would fail.
#[test]
fn a_fellow_levelling_leaves_the_flag_of_a_server_that_sends_it() {
    use pyreal_rules::fellowship::{EvenShares, EvenSplit, Rules};
    let mut w = World::new();
    w.player = Some(LEADER);
    assert_eq!(w.fellowship_rules, Rules::RETAIL, "retail's until told");
    w.fellowship_rules = Rules {
        max_members: 20,
        max_is_sure: true,
        shares: EvenShares::Plateau { total: 2.7 },
        even: EvenSplit::AsSent,
    };
    let mut f = Fellowship {
        leader: LEADER,
        share_xp: true,
        even_xp_split: true,
        ..Fellowship::default()
    };
    for (id, level) in [(LEADER, 20), (FELLOW, 22)] {
        f.members.insert(
            id,
            Fellow {
                level,
                ..Fellow::default()
            },
        );
    }
    w.fellowship = Some(f);
    let wire = pyreal_protocol::social::Fellow {
        name: "Fellow".into(),
        level: 300,
        ..Default::default()
    };
    w.recv_fellowship_update_fellow(FELLOW, &wire, FellowUpdate::Stats);
    assert!(w.fellowship.as_ref().expect("fellowship").even_xp_split);
}
