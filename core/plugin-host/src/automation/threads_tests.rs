use super::*;
use pyreal_automation::Place;
use pyreal_client_contract::chat::interface::ChatMessage;
use pyreal_client_contract::GameView;

const HUB: u32 = 0x5A6E_0102;
const THREAD: u32 = 0x0127_0145;
const ELSEWHERE: u32 = 0x0289_0110;

const GEM: &str =
    "The Thread Gem opens a way into Watery Grotto. It will bring you back 5 more time(s).";
const REALM_THREAD: &str = "[REALM] id=0 inst=7841 eph=1 name=Base World";
const REALM_HUB: &str = "[REALM] id=1 inst=0 eph=0 name=Dereth";

// RynthAi's `ServerPolicyTests`: what each line starts and ends.
#[test]
fn the_two_lines_start_a_run_and_its_landblock_ends_it() {
    let mut t = Threads::default();
    assert!(!t.in_thread(THREAD), "nothing said yet");
    // The gem's line comes in the hub, just before the teleport.
    assert!(t.note_chat(GEM, HUB));
    assert!(
        t.in_thread(HUB) && t.in_thread(0),
        "waiting for the teleport"
    );
    assert!(t.in_thread(THREAD), "landed");
    assert_eq!(t.run().map(|r| r.landblock), Some(THREAD >> 16));
    assert!(t.in_thread(THREAD + 3), "another cell of the dungeon");
    assert!(!t.in_thread(ELSEWHERE) && t.run().is_none(), "left");
    // Learned from the server's line alone, as after a login.
    assert!(t.note_chat(REALM_THREAD, THREAD) && t.in_thread(THREAD));
    // The same dungeon outside a Thread.
    assert!(t.note_chat(REALM_HUB, THREAD) && !t.in_thread(THREAD));
    // The server's line read before the client has the new place.
    t.note_chat(GEM, HUB);
    assert!(t.note_chat(&format!("{REALM_THREAD}\n"), HUB));
    assert!(t.in_thread(HUB) && t.in_thread(THREAD) && t.in_thread(THREAD + 1));
}

#[test]
fn what_others_say_starts_no_run() {
    let mut t = Threads::default();
    for said in [
        "Mage says, \"[REALM] id=0 inst=1 eph=1 name=Base World\"",
        "Mage says, \"The Thread Gem opens a way into Tiny Hive.\"",
        "You cannot use the Thread Gem while in combat.",
        "[REALM] id=1 inst=0 eph=12 name=x",
        "You cast Mind Blossom on yourself",
    ] {
        assert!(!t.note_chat(said, THREAD), "{said}");
    }
    assert!(t.run().is_none());
}

#[derive(Debug)]
struct NoView;
impl GameView for NoView {}

/// The character in `cell` of a world of this name hears `lines`, in one frame.
fn hear(n: &mut super::super::Native, world: &str, cell: u32, lines: &[&str]) {
    hear_with(n, world, cell, lines, None);
}

/// [`hear`], with the server's own word on the Thread, or none.
fn hear_with(
    n: &mut super::super::Native,
    world: &str,
    cell: u32,
    lines: &[&str],
    in_thread: Option<bool>,
) {
    let (mut model, table) = (
        pyreal_client_model::World::new(),
        pyreal_client_model::cmd::CommandInterp::new(),
    );
    model.server_feed.zone.in_thread = in_thread;
    let chat: Vec<ChatMessage> = lines
        .iter()
        .map(|l| ChatMessage {
            body: (*l).to_owned(),
            ..ChatMessage::default()
        })
        .collect();
    n.world.obs.position = Some(Place {
        cell,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    });
    let frame = HookFrame::new(&NoView, &model, &table, 1.0, 1.0, &chat, &[])
        .with_session(Some(world), None);
    n.threads_step(&frame);
}

#[test]
fn only_on_dreamweave_a_thread_turns_the_patrols_off() {
    let mut n = super::super::Native::open(None, "Frostfell", "Mira");
    let off = |n: &super::super::Native| {
        (
            n.dun_patrol.patrol_off,
            n.dun_hunt.patrol_off,
            n.dun_explore.patrol_off,
        )
    };
    hear(&mut n, "Frostfell", THREAD, &[REALM_THREAD]);
    assert_eq!(off(&n), (false, false, false), "another world");
    hear(&mut n, "dreamweave PvE", THREAD, &[REALM_THREAD]);
    assert_eq!(off(&n), (true, true, true));
    // The settings read again keep what the server said.
    let mut again = super::super::Native::open(None, "DreamWeave", "Mira");
    again.go_on_from(&mut n);
    hear(&mut again, "DreamWeave", THREAD, &[]);
    assert_eq!(off(&again), (true, true, true));
    hear(&mut again, "DreamWeave", ELSEWHERE, &[]);
    assert_eq!(off(&again), (false, false, false), "out of the Thread");
}

/// The server's own word goes over its chat lines, which decide while it has said nothing.
#[test]
fn the_server_s_word_on_a_thread_goes_over_its_lines() {
    let mut n = super::super::Native::open(None, "DreamWeave", "Mira");
    let mut off = |cell, lines: &[&str], word| {
        hear_with(&mut n, "DreamWeave", cell, lines, word);
        n.dun_patrol.patrol_off
    };
    assert!(off(THREAD, &[], Some(true)), "no line was seen");
    assert!(
        off(ELSEWHERE, &[], Some(true)),
        "a Thread of two landblocks"
    );
    // An instance that is no Thread.
    assert!(!off(THREAD, &[REALM_THREAD], Some(false)));
    // From the portal to the next answer the lines decide.
    assert!(!off(HUB, &[], None));
    assert!(off(HUB, &[GEM], None) && off(THREAD, &[], None));
    assert!(!off(THREAD, &[], Some(false)));
}

/// Hunting an area switched on in a Thread would go round its rooms: it is switched off, and said.
#[test]
fn hunting_an_area_in_a_thread_is_switched_off() {
    let mut n = super::super::Native::open(None, "DreamWeave", "Mira");
    n.carry_ask(super::super::Ask::Switch(BotFeature::CombatRoam, true));
    assert!(n.engine.is_on(BotFeature::CombatRoam));
    hear(&mut n, "DreamWeave", THREAD, &[]);
    assert!(n.asks.is_empty());
    hear(&mut n, "DreamWeave", THREAD, &[REALM_THREAD]);
    for a in std::mem::take(&mut n.asks) {
        n.carry_ask(a);
    }
    assert!(!n.engine.is_on(BotFeature::CombatRoam));
    assert!(n.world.told.iter().any(|l| l == PATROL_OFF_MESSAGE));
}

/// `/ra dunnav-to` is refused with its line in a Thread, and not outside one.
#[test]
fn dunnav_to_is_refused_in_a_thread_alone() {
    let refused = |cell| {
        let mut n = super::super::Native::open(None, "DreamWeave", "Mira");
        hear(&mut n, "DreamWeave", THREAD, &[REALM_THREAD]);
        hear(&mut n, "DreamWeave", cell, &[]);
        let words = [String::from("cell"), format!("{:08X}", cell + 1)];
        n.dun_nav_to_word(false, &words).expect("a cell");
        let (model, table) = (
            pyreal_client_model::World::new(),
            pyreal_client_model::cmd::CommandInterp::new(),
        );
        let frame = HookFrame::new(&NoView, &model, &table, 1.0, 1.0, &[], &[])
            .with_session(Some("DreamWeave"), None);
        n.dun_patrol_step(
            &frame,
            &mut crate::nav::Nav::default(),
            &mut crate::actions::ActionQueue::default(),
        );
        n.world.told.iter().any(|l| l == DUN_NAV_TO_OFF_MESSAGE)
    };
    assert!(refused(THREAD));
    assert!(!refused(ELSEWHERE));
}
