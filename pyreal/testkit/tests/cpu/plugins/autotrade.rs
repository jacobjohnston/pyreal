//! AutoTrade through the real client in the scripted world: a partner opens a trade, the items the
//! loot profile keeps go into the window (a `Keep #` splitting its stack), nothing unsafe goes
//! with them, the accept follows only when the player turned it on and knows the partner, and a
//! listed partner's accept is answered.

use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER, START_EW, START_NS};

/// Metres to map units: a map unit is 240 metres.
const UNIT: f64 = 1.0 / 240.0;
const MULE: u32 = 0x5000_3002;
const KEYS: u32 = 0x5000_0301;
const GEM: u32 = 0x5000_0302;
const JUNK: u32 = 0x5000_0303;

fn item(id: u32, name: &str, value: u32, stack: Option<u16>) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::KEY,
        container: Some(SCRIPTED_PLAYER),
        stack,
        max_stack: stack.map(|_| 100),
        value,
        class: id & 0xFFFF,
        ..ScriptedObject::default()
    }
}

/// `Keep #` 10 of what is named Key, and keep what is worth 5,000 or more.
fn profile() -> String {
    let rule = |head: &str, body: &str| format!("{head}{}\r\n{body}", body.len());
    format!(
        "UTL\r\n1\r\n2\r\n{}{}",
        rule("Keys\r\n\r\n0;10;1\r\n10\r\n", "Key\r\n1\r\n"),
        rule("Valuable\r\n\r\n0;1;3\r\n", "5000\r\n19\r\n"),
    )
}

fn rig(name: &str) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let trade = super::suite::root(dir.path()).join("AutoTrade");
    std::fs::create_dir_all(&trade).expect("the AutoTrade folder");
    std::fs::write(trade.join("default.utl"), profile()).expect("a profile");
    let mut run = PluginRun::new();
    run.trades(4.0);
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world(
        "Mira",
        vec![
            item(KEYS, "Iron Key", 350, Some(14)),
            item(GEM, "Large Gem", 9000, None),
            item(JUNK, "Pebble", 1, None),
            ScriptedObject {
                id: MULE,
                name: "Mule".into(),
                obj_type: item_type::CREATURE,
                bitfield: bitfield::PLAYER | bitfield::STUCK,
                useability: Some(1),
                place: Some((START_NS + 2.0 * UNIT, START_EW)),
                ..ScriptedObject::default()
            },
        ],
    );
    run.advance(1.0);
    (run, dir)
}

/// The stack sizes of the items in the character's side of the window, with their names.
fn offered(run: &PluginRun) -> Vec<(String, u32)> {
    let held = run.held_items();
    let mut out: Vec<(String, u32)> = run
        .trade()
        .expect("trading")
        .mine
        .iter()
        .filter_map(|id| held.iter().find(|(i, ..)| *i == id.0))
        .map(|(_, name, n)| (name.clone(), *n))
        .collect();
    out.sort();
    out
}

fn asked_to_accept(run: &PluginRun) -> bool {
    run.trade()
        .expect("trading")
        .asked
        .iter()
        .any(|a| a == "accept")
}

#[test]
fn off_by_default_a_partners_trade_is_left_alone() {
    let (mut run, mut dir) = rig("autotrade-off");
    run.partner_opens(MULE);
    run.advance(5.0);
    run.partner_accepts();
    run.advance(5.0);
    assert!(run.trade().expect("trading").asked.is_empty());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_profiles_items_go_in_and_nothing_is_accepted_unless_asked() {
    let (mut run, mut dir) = rig("autotrade-run");
    run.type_line("/ub autotrade on");
    run.partner_opens(MULE);
    run.advance(20.0);
    assert_eq!(
        offered(&run),
        [("Iron Key".to_owned(), 10), ("Large Gem".to_owned(), 1)],
        "{:?}",
        run.printed()
    );
    assert!(!asked_to_accept(&run), "{:?}", run.printed());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_partner_served_by_the_default_profile_is_left_to_the_player_to_accept() {
    let (mut run, mut dir) = rig("autotrade-stranger");
    run.type_line("/ub opt set AutoTrade.AutoAccept true");
    run.type_line("/ub autotrade on");
    run.partner_opens(MULE);
    run.advance(20.0);
    assert_eq!(offered(&run).len(), 2, "{:?}", run.printed());
    assert!(!asked_to_accept(&run), "{:?}", run.printed());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn with_auto_accept_on_it_accepts_what_it_added_for_a_listed_partner() {
    let (mut run, mut dir) = rig("autotrade-accept");
    run.type_line("/ub opt set AutoTrade.AutoAccept true");
    run.type_line("/ub autotrade autoaccept add Mule");
    run.type_line("/ub autotrade on");
    run.partner_opens(MULE);
    run.advance(20.0);
    assert_eq!(offered(&run).len(), 2, "{:?}", run.printed());
    assert!(asked_to_accept(&run), "{:?}", run.printed());
    run.partner_accepts();
    run.advance(2.0);
    assert_eq!(run.trade().expect("trading").completed, 1);
    let left: Vec<_> = run
        .held_items()
        .into_iter()
        .map(|(_, n, c)| (n, c))
        .collect();
    assert!(left.contains(&("Iron Key".to_owned(), 4)), "{left:?}");
    assert!(left.contains(&("Pebble".to_owned(), 1)), "{left:?}");
    assert!(!left.iter().any(|(n, _)| n == "Large Gem"), "{left:?}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_listed_partners_accept_is_answered_and_a_change_stops_it() {
    let (mut run, mut dir) = rig("autotrade-partner");
    run.type_line("/ub autotrade autoaccept add Mule");
    run.partner_opens(MULE);
    run.partner_offers(vec![item(0x5000_0401, "Trade Note", 100, None)]);
    run.advance(2.0);
    // Changed within the second: not accepted.
    run.partner_accepts();
    run.advance(0.3);
    run.partner_takes_out(0x5000_0401);
    run.advance(3.0);
    assert!(!asked_to_accept(&run), "{:?}", run.printed());
    // Accepted afresh and left alone: accepted.
    run.partner_accepts();
    run.advance(3.0);
    assert_eq!(
        run.trade().expect("trading").completed,
        1,
        "{:?}",
        run.printed()
    );
    dir.cleanup().expect("cleaned up");
}
