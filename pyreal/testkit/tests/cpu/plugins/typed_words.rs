//! The Mag-Tools and UtilityBelt words typed, or sent from a button, a timed command or a route:
//! they do what a meta's lines do, with no meta on.

use pyreal_automation::InputKind;
use pyreal_client_model::Request;
use pyreal_dat::testing::ScratchDir;
use pyreal_protocol::social::{Fellow, Fellowship, FellowshipFullUpdate, FellowshipLocks};
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{ui_event, PluginRun, ScriptedObject, SCRIPTED_PLAYER};

const HERE: (f64, f64) = (42.10, 33.60);
const TRAINER: u32 = 0x8000_0901;
const GATEWAY: u32 = 0x8000_0902;
const CORPSE: u32 = 0x8000_0903;
const MOTE: u32 = 0x8000_0904;
const FRIEND: u32 = 0x5000_0099;

fn item(id: u32, name: &str, stack: u16, holder: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::MISC,
        container: Some(holder),
        stack: Some(stack),
        ..ScriptedObject::default()
    }
}

fn near(id: u32, name: &str, obj_type: u32, flags: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        bitfield: flags,
        place: Some((HERE.0 + 0.008, HERE.1)),
        ..ScriptedObject::default()
    }
}

fn run(name: &str) -> (PluginRun, ScratchDir) {
    let dir = ScratchDir::new(name).expect("a scratch folder");
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world(
        "Alba",
        vec![
            near(TRAINER, "Trainer", item_type::CREATURE, 0),
            near(GATEWAY, "Gateway", item_type::PORTAL, bitfield::STUCK),
            near(
                CORPSE,
                "Corpse of Drudge",
                item_type::CONTAINER,
                bitfield::CORPSE | bitfield::OPENABLE | bitfield::STUCK,
            ),
            item(MOTE, "Pyreal Mote", 1, CORPSE),
            item(2, "Leather Cap", 1, SCRIPTED_PLAYER),
            item(3, "Leather Cap", 1, SCRIPTED_PLAYER),
            item(5, "Arrow", 100, SCRIPTED_PLAYER),
        ],
    );
    run.place_player(HERE.0, HERE.1);
    run.set_vitals((400, 400), (400, 400), (400, 400));
    run.advance(1.0);
    (run, dir)
}

/// What the client sent and printed after `line`, `secs` later.
fn after(run: &mut PluginRun, line: &str, secs: f64) -> (Vec<String>, Vec<String>) {
    let (sent, printed) = (run.sent().len(), run.printed().len());
    run.type_line(line);
    run.advance(secs);
    (run.sent().split_off(sent), run.printed().split_off(printed))
}

fn gives(sent: &[String]) -> Vec<&String> {
    sent.iter().filter(|s| s.starts_with("give ")).collect()
}

fn has(lines: &[String], text: &str) {
    assert!(lines.iter().any(|l| l.contains(text)), "{text}: {lines:#?}");
}

#[test]
fn the_use_and_give_words_typed_act_with_no_meta_on() {
    let (mut run, _dir) = run("typed-use");
    let (sent, _) = after(&mut run, "/mt usep gate", 1.0);
    has(&sent, &format!("use {GATEWAY:#x}"));
    after(&mut run, "/ub select Trainer", 1.0);
    assert_eq!(run.selected(), Some(TRAINER));
    let (_, printed) = after(&mut run, "/mt use Nothing There", 1.0);
    has(&printed, "nothing called Nothing There is here");
    let (_, printed) = after(&mut run, "/ub mexec 1+2", 1.0);
    has(&printed, "1+2 = 3");
    let (sent, _) = after(&mut run, "/mt give Leather Cap to Trainer", 4.0);
    assert_eq!(gives(&sent), [&format!("give 0x2 {TRAINER:#x} 1")]);
    let (sent, _) = after(&mut run, "/ub givexp Arrow to Train", 4.0);
    assert_eq!(gives(&sent), [&format!("give 0x5 {TRAINER:#x} 100")]);
}

#[test]
fn a_give_typed_while_automation_is_stopped_is_still_made() {
    let (mut run, _dir) = run("typed-give-stopped");
    run.host()
        .ask_automation(pyreal_plugin_host::automation::Ask::StopAll);
    run.advance(0.5);
    let (sent, _) = after(&mut run, "/ub give 2 Leather Cap to Trainer", 6.0);
    assert_eq!(gives(&sent).len(), 2, "{sent:?}");
}

#[test]
fn loot_typed_before_the_corpse_is_open_takes_the_item_once_it_is() {
    let (mut run, _dir) = run("typed-loot");
    run.type_line("/mt loot Pyreal Mote");
    run.advance(1.0);
    assert_eq!(run.container_of(MOTE), Some(CORPSE));
    run.player_uses(CORPSE);
    run.advance(3.0);
    assert_eq!(
        run.container_of(MOTE),
        Some(SCRIPTED_PLAYER),
        "{:?}",
        run.sent()
    );
    // It gives up after 8 seconds, and says so.
    let (_, printed) = after(&mut run, "/mt loot Diamond Scarab", 10.0);
    has(&printed, "holds nothing called Diamond Scarab");
}

#[test]
fn delay_count_and_portal_typed_do_as_utility_belts_do() {
    let (mut run, _dir) = run("typed-delay");
    let (_, printed) = after(&mut run, "/ub count item arrow", 0.5);
    has(&printed, "You have 100 arrow.");
    let (sent, _) = after(
        &mut run,
        "/ub delay 2000 /mt give Leather Cap to Trainer",
        1.5,
    );
    assert!(gives(&sent).is_empty(), "{sent:?}");
    run.advance(3.0);
    assert!(run.sent().iter().any(|s| s.starts_with("give 0x2 ")));
    let (sent, _) = after(&mut run, "/ub closestportal", 1.0);
    has(&sent, &format!("use {GATEWAY:#x}"));
    let (_, printed) = after(&mut run, "/ub portal Nowhere", 1.0);
    has(&printed, "no matching portal was found nearby");
}

/// The moves `line` makes.
fn jumped(line: &str) -> Vec<String> {
    let (mut run, _dir) = run("typed-vt-jump");
    let before = run.moves().len();
    run.type_line(line);
    run.advance(3.0);
    run.moves().split_off(before)
}

#[test]
fn a_vt_jump_is_read_as_utility_belts_and_as_v_tanks() {
    let east = jumped("/ub jumpsw 90 500");
    assert!(east.iter().any(|m| m.starts_with("leap 0.5 s")), "{east:?}");
    assert_eq!(jumped("/vt jumpsw 90 500"), east);
    assert_eq!(jumped("/vt jump 90 500"), jumped("/ub jump 90 500"));
    assert_eq!(jumped("/vt jump 90 true 500"), jumped("/ub jumps 90 500"));
    assert_eq!(jumped("/vt jump 90 0 300"), jumped("/ub jump 90 300"));
}

#[test]
fn prepclick_yes_answers_the_next_question_alone() {
    let (mut run, _dir) = run("typed-prepclick");
    run.ask(7, 0x90, "Before it was asked?");
    run.advance(0.5);
    run.type_line("/ub prepclick yes 60");
    run.advance(0.5);
    run.type_line("/mt give Leather Cap to Trainer");
    run.advance(1.0);
    run.ask(7, 0x91, "Give the cap?");
    run.advance(1.0);
    has(&run.sent(), "confirm 7 0x91 yes");
    run.answer_question(0x90, false);
    run.ask(7, 0x92, "And again?");
    run.advance(1.0);
    assert!(!run.sent().iter().any(|s| s.contains("0x92 yes")));
    run.type_line("/ub prepclick yes");
    run.type_line("/ub prepclick no");
    run.advance(0.5);
    run.ask(7, 0x93, "Then?");
    run.advance(1.0);
    assert!(!run.sent().iter().any(|s| s.contains("0x93 yes")));
}

/// The server's word of Alba's fellowship, closed, with Bryn the Bold in it.
fn hunters(run: &mut PluginRun) {
    let fellow = |name: &str| Fellow {
        name: name.into(),
        level: 10,
        max_health: 100,
        current_health: 100,
        ..Fellow::default()
    };
    run.server_says(&[ui_event(&FellowshipFullUpdate(Fellowship {
        members: pyreal_protocol::archive::PackedHash {
            table_size: 16,
            entries: vec![
                (SCRIPTED_PLAYER, fellow("Alba")),
                (FRIEND, fellow("Bryn the Bold")),
            ],
        },
        name: "Hunters".into(),
        leader: pyreal_primitives::ObjectId(SCRIPTED_PLAYER),
        share_xp: 1,
        even_xp_split: 0,
        open_fellow: 0,
        locked: 0,
        fellows_departed: pyreal_protocol::archive::PackedHash::default(),
        locks: FellowshipLocks::default(),
    }))]);
}

#[test]
fn the_fellowship_words_typed_say_and_change_the_fellowship() {
    let (mut run, _dir) = run("typed-fellow");
    let (_, printed) = after(&mut run, "/ra fellow", 0.5);
    has(&printed, "your character is not in a fellowship");
    hunters(&mut run);
    run.advance(0.5);
    let (_, printed) = after(&mut run, "/ub fellow status", 0.5);
    for said in [
        "Fellowship: Hunters.",
        "Leader: Alba.",
        "Alba, Bryn the Bold",
        "Open: no.",
    ] {
        has(&printed, said);
    }
    let (_, printed) = after(&mut run, "/ub fellow dismiss Bryn", 0.5);
    has(&printed, "Bryn is not a member of this fellowship");
    let (sent, _) = after(&mut run, "/ub fellow leaderp bryn", 0.5);
    has(&sent, &format!("fellowship_leader {FRIEND:#x}"));
    // The game answers the new leader before the next is sent.
    run.advance(10.0);
    let before = run.requests().len();
    run.type_line("/mt fellow open");
    run.advance(0.5);
    let opened = |r: &&Request| matches!(r, Request::FellowshipChangeFellowOpenness(_));
    assert_eq!(run.requests()[before..].iter().filter(opened).count(), 1);
}

/// Open Fellowship On Create opens one made by a typed word, as a meta's.
#[test]
fn a_fellowship_made_by_a_typed_word_is_opened_as_a_metas_is() {
    let opened = |managed: &str| {
        let (mut run, _dir) = run("typed-fellow-open");
        run.host().set_automation_knob("fellow.manage", managed);
        run.advance(0.2);
        // The player is at the keyboard, where the world only lets an attended one act.
        run.host().note_automation_input(InputKind::Other);
        after(&mut run, "/ub fellow create Hunters", 1.0);
        hunters(&mut run);
        run.advance(10.0);
        let is = |r: &&Request| matches!(r, Request::FellowshipChangeFellowOpenness(_));
        run.requests().iter().filter(is).count()
    };
    assert_eq!(opened("true"), 1);
    assert_eq!(opened("false"), 0);
}

#[test]
fn the_windows_words_sent_from_elsewhere_reach_the_interface() {
    let (mut run, _dir) = run("typed-window");
    let (_, printed) = after(&mut run, "/ra ginv mote", 0.3);
    assert!(printed.is_empty(), "{printed:?}");
    assert_eq!(run.host().take_window_lines(), ["/ra ginv mote"]);
    let (_, printed) = after(&mut run, "/ra help", 0.3);
    assert!(printed.len() > 4, "{printed:?}");
    has(&printed, "/ra follow");
    let (_, printed) = after(&mut run, "/ra scan", 0.3);
    has(&printed, "Enter /ra help for available commands.");
}
