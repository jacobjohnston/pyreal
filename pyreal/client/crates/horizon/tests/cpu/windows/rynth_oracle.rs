//! RynthOracle's three windows: the quest flags read from the server's own lines, the lists and
//! the checks over them, the guide, the search, and what opens each window.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use pyreal_assets::tables::SpellTable;
use pyreal_assets::Decode as _;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::{ChatLine, Effect, GameState, Skill, StatRow, Target};
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::rynth_oracle::state::{Pane, Panes, Want, WebAnswer, WebAsk};
use pyreal_horizon::ui::panels::rynth_settings::ports;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::{HorizonUi, Outcome};
use pyreal_plugin_api::{FeatureRule, WorldPolicy};
use pyreal_primitives::{AssetSource as _, DataId, ObjectId};
use pyreal_rynth_oracle::command::{GuideList, Kind, Tab};
use pyreal_rynth_oracle::files::{write, Files};
use pyreal_rynth_oracle::guide::{Guide, GuideQuest, Step};
use pyreal_rynth_oracle::settings::Settings;

use crate::Harness;

const NOW: u64 = 1_798_600_000;
const FLETCH: &str = "arcticmattekarkilltask";

/// A `/myquests` line done `ago` seconds back.
fn quest(flag: &str, solves: i32, max: i32, repeat: i64, ago: u64) -> String {
    let at = NOW - ago;
    format!("{flag} - {solves} solves ({at})\"A note\" {max} {repeat}")
}

fn answer() -> Vec<String> {
    vec![
        quest("graverobbercompleted_0213", 2, -1, 72_000, 600),
        quest("legendaryquestcounter_0913", 12, 30, 0, 600),
        quest(FLETCH, 7, 50, 0, 60),
        quest("aercyno", 1, 1, 0, 90_000),
        quest("somenewflag", 1, 1, 0, 90_000),
        quest("30minattributes", 1, 1, 0, 90_000),
    ]
}

fn heard(lines: &[String]) -> Vec<ChatLine> {
    lines
        .iter()
        .map(|l| ChatLine {
            chat_type: 0,
            text: l.clone(),
            window: 0,
        })
        .collect()
}

fn state() -> GameState {
    let skill = |id, name: &str, value, training| Skill {
        id,
        name: name.into(),
        value,
        training,
        cost: 4_000,
        cost_10: 48_000,
        count_10: 10,
        ..Skill::default()
    };
    let effect = |spell, layered, name: &str, harmful, left: f64| Effect {
        spell,
        layered,
        name: name.into(),
        harmful,
        ac_icon: 0,
        remaining: Some(left),
        superseded: false,
    };
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        world: Some("Test World".into()),
        address: "127.0.0.1:9000".into(),
        level: 180,
        total_xp: 31_000_000_000,
        unassigned_xp: 9_000,
        xp_this: Some(600_000_000),
        xp_next: Some(790_000_000),
        luminance: (120_000, 1_500_000),
        skill_credits: 6,
        deaths: Some(14),
        wall: NOW,
        skills: vec![
            skill(6, "Melee Defense", 412, 3),
            skill(23, "Lockpick", 555, 2),
            skill(43, "Void Magic", 402, 3),
            skill(33, "Life Magic", 300, 1),
        ],
        stats: vec![StatRow {
            name: "Strength".into(),
            wire: 1,
            shown: "100".into(),
            cost: 5_000,
            cost_10: 60_000,
            count_10: 10,
            ..StatRow::default()
        }],
        effects: vec![
            effect(5204, 1, "Surge of Destruction", false, 15.0),
            effect(2, 2, "Weakness Other I", true, 40.0),
        ],
        target: Some(Target {
            id: ObjectId(0x8000_0001),
            name: "Drudge Prowler".into(),
            ..Target::default()
        }),
        oracle_ints: BTreeMap::from([(365, 3), (344, 1)]),
        ..GameState::default()
    }
}

fn guide() -> Guide {
    let step = |text: &str, stamp: &str, coords: &str| Step {
        text: text.into(),
        stamps: (!stamp.is_empty())
            .then(|| stamp.into())
            .into_iter()
            .collect(),
        coords: (!coords.is_empty())
            .then(|| coords.into())
            .into_iter()
            .collect(),
        ..Step::default()
    };
    Guide {
        reader: 1,
        source: "test".into(),
        updated: Some(i64::try_from(NOW).expect("a time")),
        quests: vec![
            GuideQuest {
                title: "Lady Aerfalle Quest".into(),
                url: "https://asheron.fandom.com/wiki/Lady_Aerfalle_Quest".into(),
                level: "80+".into(),
                starts_at: "Crater Lake Village".into(),
                overview: "A long climb through the keep of an old lich.".into(),
                steps: vec![
                    step("Read the scroll in the caves.", "aercyno", "66.7N 12.5E"),
                    step("Go up to the keep.", "", ""),
                    step("Take her charm.", "aerfallecharmpickup", ""),
                ],
                loot: vec!["Aerfalle's Charm".into()],
                ..GuideQuest::default()
            },
            GuideQuest {
                title: "Arctic Mattekar Kill Task".into(),
                kind: "Kill Task".into(),
                starts_with: "Enzo Ilario".into(),
                extra_stamps: vec![FLETCH.into()],
                ..GuideQuest::default()
            },
        ],
        kill_tasks: vec!["Arctic Mattekar Kill Task".into()],
        ..Guide::default()
    }
}

/// A folder of the test's own, emptied first.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-oracle-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The windows with their files in a folder of the test's own.
fn harness(name: &str, h: Harness) -> Harness {
    let mut h = h;
    let dir = folder(name);
    let files = Files::new(&dir);
    write(&files.wiki_guide(), &guide().to_json()).expect("the guide is written");
    h.ui.windows.rynth_oracle.state.set_folder(&dir);
    h
}

/// The Oracle window open on `tab`, the quest flags read.
fn on(name: &str, state: &mut GameState, tab: Tab) -> Harness {
    let h = harness(name, Harness::with_built_in_art());
    settled(h, state, tab)
}

fn settled(mut h: Harness, state: &mut GameState, tab: Tab) -> Harness {
    h.frame(state);
    h.ui.windows.rynth_oracle.state.show_tab(tab);
    h.ui.windows.open(WindowId::RynthOracle, 0.0);
    let mut s = h.ui.windows.state(WindowId::RynthOracle);
    s.pos = Some((20.0, 20.0));
    h.ui.windows.set_state(WindowId::RynthOracle, s);
    h.frame(state);
    assert!(h.ui.windows.rynth_oracle.state.request(), "it asks once");
    h.frame(state);
    state.new_chat = heard(&answer());
    h.frame(state);
    state.new_chat.clear();
    // The reply ends once no line of it came for a while, and the guide is read on a thread.
    for _ in 0..600 {
        h.frame(state);
        let o = &h.ui.windows.rynth_oracle.state;
        if o.flags.last_read.is_some() && !o.guide.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    h.frame(state);
    h
}

fn control(h: &Harness, pane: Pane, label: &str) -> Rect {
    let controls = &h.ui.windows.rynth_oracle.pane(pane).controls;
    let names = || controls.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>();
    controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", names()))
        .1
}

fn click_in(h: &mut Harness, state: &GameState, pane: Pane, label: &str) -> Vec<UiRequest> {
    let r = control(h, pane, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    let mut out = h.frame(state).requests;
    h.release();
    out.extend(h.frame(state).requests);
    out.extend(h.frame(state).requests);
    out
}

fn click(h: &mut Harness, state: &GameState, label: &str) -> Vec<UiRequest> {
    click_in(h, state, Pane::Main, label)
}

fn lines(h: &Harness, pane: Pane) -> &[String] {
    &h.ui.windows.rynth_oracle.pane(pane).lines
}

fn says(h: &Harness, text: &str) -> bool {
    lines(h, Pane::Main).iter().any(|l| l.contains(text))
}

fn printed(out: &[UiRequest]) -> String {
    let text = out.iter().filter_map(|r| match r {
        UiRequest::DisplayChatText { text, .. } => Some(text.as_str()),
        _ => None,
    });
    text.collect::<Vec<_>>().join("\n")
}

#[test]
fn the_servers_answer_fills_the_quest_list() {
    let mut state = state();
    let mut h = on("list", &mut state, Tab::Quests);
    assert_eq!(h.ui.windows.rynth_oracle.state.flags.flags().len(), 6);
    assert!(
        says(&h, "6 quest flags on this character"),
        "{:?}",
        lines(&h, Pane::Main)
    );
    // A flag no list knows is shown by its own check.
    click(&mut h, &state, "quests not in list");
    assert!(says(&h, "1 shown"), "{:?}", lines(&h, Pane::Main));
    assert!(says(&h, "(new) A note"));
    click(&mut h, &state, "quests not in list");
    click(&mut h, &state, "quests kill tasks");
    assert!(says(&h, "1 shown"), "{:?}", lines(&h, Pane::Main));
    // Its own quest's texts are printed, and its panel opens under the list.
    let out = click(&mut h, &state, &format!("quest {FLETCH}"));
    assert!(printed(&out).contains(FLETCH), "{out:?}");
    assert!(says(&h, "7 of 50"), "{:?}", lines(&h, Pane::Main));
}

/// Pyreal's own ask at sign-in is the one the flags are read from; RynthOracle adds none.
#[test]
fn a_sign_in_asks_for_the_quests_once_and_a_world_without_them_never() {
    let asks = |state: &mut GameState, name: &str| {
        let mut h = harness(name, Harness::with_built_in_art());
        let mut sent = 0;
        for _ in 0..20 * 60 {
            let out = h.frame(state);
            state.new_chat.clear();
            let asked = |r: &UiRequest| matches!(r, UiRequest::ChatLine { text, .. } if text == "/myquests");
            if out.requests.iter().any(asked) {
                sent += 1;
                state.new_chat = heard(&answer());
            }
        }
        h.ui.windows.rynth_oracle.state.command("quests", state);
        let said = printed(&h.frame(state).requests);
        (
            sent,
            h.ui.windows.rynth_oracle.state.flags.flags().len(),
            said,
        )
    };
    let mut state = state();
    state.player_id = Some(ObjectId(0x5000_0001));
    let (sent, flags, _) = asks(&mut state, "sign-in");
    assert_eq!((sent, flags), (1, 6));
    let mut policy = WorldPolicy::published(BTreeMap::new());
    policy
        .features
        .insert("quest_timers".into(), FeatureRule::Deny);
    state.world_policy = Arc::new(policy);
    let (sent, flags, said) = asks(&mut state, "denied");
    assert_eq!((sent, flags), (0, 0));
    assert!(said.contains("turned off"), "{said}");
}

#[test]
fn a_quest_tracked_is_in_quest_timers_and_kept_in_the_characters_file() {
    let mut state = state();
    let mut h = on("track", &mut state, Tab::Quests);
    for _ in 0..90 {
        h.frame(&state);
    }
    click(&mut h, &state, "quests kill tasks");
    click(&mut h, &state, &format!("track {FLETCH}"));
    assert!(h.ui.windows.rynth_oracle.state.book.is_tracked(FLETCH));
    click(&mut h, &state, "quest timers");
    assert!(h.ui.windows.is_open(WindowId::QuestTimers));
    h.frame(&state);
    let row = format!("untrack {FLETCH}");
    click_in(&mut h, &state, Pane::Timers, &row);
    assert!(!h.ui.windows.rynth_oracle.state.book.is_tracked(FLETCH));
    let shown = lines(&h, Pane::Timers);
    assert!(shown.iter().any(|l| l == "No quests tracked."), "{shown:?}");
}

#[test]
fn the_trackers_count_toward_john_and_the_markers() {
    let mut state = state();
    let mut h = on("trackers", &mut state, Tab::Quests);
    let o = &mut h.ui.windows.rynth_oracle.state;
    o.quests_page.show_trackers(Some(Kind::Legendary));
    h.frame(&state);
    assert!(says(&h, "John: 12 / 30"), "{:?}", lines(&h, Pane::Main));
    assert!(says(&h, "have"));
    let controls = &h.ui.windows.rynth_oracle.pane(Pane::Main).controls;
    let row = controls.iter().find(|(l, _)| l.starts_with("legendary "));
    let row = row.expect("a Legendary Key row").0.clone();
    click(&mut h, &state, &row);
    assert!(says(&h, "Notes by Billobs"), "{:?}", lines(&h, Pane::Main));
    let out = click(&mut h, &state, "legendary print");
    assert!(printed(&out).contains("Notes by Billobs"));
}

#[test]
fn the_guide_ticks_the_steps_the_stamps_say_are_done() {
    let mut state = state();
    let mut h = on("guide", &mut state, Tab::Guide);
    click(&mut h, &state, "w:Lady Aerfalle Quest");
    h.frame(&state);
    assert!(
        says(&h, "1 of 2 stamps done"),
        "{:?}",
        lines(&h, Pane::Main)
    );
    assert!(says(&h, "[x] 1. Read the scroll"));
    assert!(says(&h, "[>] 2. Go up to the keep"));
    click(&mut h, &state, "guide Kill Tasks");
    assert_eq!(
        h.ui.windows.rynth_oracle.state.guide_page.list,
        GuideList::KillTasks
    );
    assert!(says(&h, "1 counting"), "{:?}", lines(&h, Pane::Main));
}

#[test]
fn a_question_finds_its_quest_and_sends_nothing() {
    let mut state = state();
    let mut h = on("ask", &mut state, Tab::Ask);
    let o = &mut h.ui.windows.rynth_oracle.state;
    o.outbox.clear();
    o.ask("Who gives the Arctic Mattekar kill task?");
    for _ in 0..3_000 {
        h.frame(&state);
        if says(&h, "Guide: Summary") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(says(&h, "Guide: Summary"), "{:?}", lines(&h, Pane::Main));
    assert!(h.ui.windows.rynth_oracle.state.outbox.is_empty());
    click(&mut h, &state, "answer 0");
    assert_ne!(h.ui.windows.rynth_oracle.state.tab(), Tab::Ask);
}

/// Nothing is read from the web until the player turns it on, and off stops it.
#[test]
fn the_wiki_is_read_only_once_the_player_turns_it_on() {
    let mut state = state();
    let mut h = on("wiki", &mut state, Tab::Guide);
    for _ in 0..900 {
        h.frame(&state);
    }
    let o = &mut h.ui.windows.rynth_oracle.state;
    assert!(o.outbox.is_empty(), "{:?}", o.outbox);
    o.set_wiki(true);
    assert!(matches!(o.outbox[..], [WebAsk::Wiki { .. }]));
    o.answered(WebAnswer::Wiki(Err("no network".into())));
    assert!(o.wiki_status.contains("no network"));
    assert!(!o.guide.is_empty(), "the copy saved stays");
}

#[test]
fn a_raise_is_sent_once_and_training_is_asked_first() {
    let mut state = state();
    let mut h = on("raise", &mut state, Tab::Skills);
    let sent = |out: &[UiRequest]| {
        let raises = |r: &&UiRequest| {
            matches!(
                r,
                UiRequest::TrainSkill {
                    skill: 6,
                    xp: 4_000
                }
            )
        };
        out.iter().filter(raises).count()
    };
    assert_eq!(sent(&click(&mut h, &state, "raise Melee Defense +1")), 1);
    assert_eq!(sent(&click(&mut h, &state, "raise Melee Defense +1")), 0);
    let mut credits = state.clone();
    credits.skills[3].cost = 6;
    h.frame(&credits);
    let out = click(&mut h, &credits, "train Life Magic");
    let trains = |r: &UiRequest| matches!(r, UiRequest::TrainSkillAdvancementClass { .. });
    assert!(!out.iter().any(trains));
    assert!(h.ui.windows.questions_open());
}

/// A clock set back leaves the waits standing, and the Void window opens behind the one in use.
#[test]
fn the_clock_may_go_back_and_the_void_window_opens_behind() {
    let mut state = state();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::VoidTimers), "off at first");
    let mut h = Harness::with_built_in_art();
    h.ui.windows.rynth_oracle.state.settings.auto_void_window = true;
    h.ui.windows.open(WindowId::Character, 0.0);
    h.frame(&state);
    let front = |h: &Harness| h.ui.windows.rects(1.0).last().map(|(w, _)| *w);
    assert!(h.ui.windows.is_open(WindowId::VoidTimers));
    assert_eq!(front(&h), Some(WindowId::Character));
    let o = &mut h.ui.windows.rynth_oracle.state;
    o.follow(&state, 0.0, Panes::default());
    state.wall = 5;
    o.follow(&state, 0.0, Panes::default());
}

/// Its settings are RynthSuite Settings' own pages, which the gear and `/ro about` open. All start
/// off, and what is set there is written to its own file, with no character needed.
#[test]
fn its_settings_are_in_rynthsuite_settings_and_start_off() {
    use pyreal_horizon::ui::panels::rynth_settings::{tabs, Bind, OracleField, Val};
    let mut state = state();
    let mut h = on("settings", &mut state, Tab::Quests);
    let opened = |h: &Harness| tabs()[h.ui.windows.rynth_settings.tab].name;
    for (tab, page) in [
        (Tab::Guide, "Guide"),
        (Tab::Ask, "Ask"),
        (Tab::Void, "Timers"),
        (Tab::Quests, "Quests"),
    ] {
        h.ui.windows.close(WindowId::RynthSettings);
        h.ui.windows.rynth_oracle.state.show_tab(tab);
        h.frame(&state);
        click(&mut h, &state, "settings");
        assert!(h.ui.windows.is_open(WindowId::RynthSettings));
        assert_eq!(opened(&h), page, "{tab:?}");
    }
    h.ui.windows.rynth_oracle.commands.push("about".into());
    h.frame(&state);
    assert_eq!(opened(&h), "About");
    let away = GameState::default();
    let mut switches = 0;
    for port in ports::PORTS {
        let Bind::Oracle(field) = port.bind else {
            continue;
        };
        let id = port.id;
        let to = match field {
            OracleField::AiUrl => Val::Text("https://ai.example/v1".into()),
            OracleField::AiModel => Val::Text("some/model".into()),
            OracleField::AiKey => continue,
            _ => {
                switches += 1;
                let now = h.ui.windows.rynth_live(&away).get(id).cloned();
                assert_eq!(now, Some(Val::Bool(false)), "{id}");
                Val::Bool(true)
            }
        };
        let mut out = Outcome::default();
        h.ui.windows.rynth_write(&away, id, &to, 0.0, &mut out);
        assert_eq!(h.ui.windows.rynth_live(&away).get(id), Some(&to), "{id}");
    }
    assert_eq!(switches, 9);
    let o = &h.ui.windows.rynth_oracle.state;
    let file = o.files.as_ref().expect("its files").settings();
    let kept = Settings::parse(&std::fs::read_to_string(file).expect("the file is written"));
    assert_eq!(kept, o.settings);
}

/// The API key goes to the secret store, and neither the page nor the file holds it.
#[test]
fn the_api_key_is_kept_in_the_secret_store_and_never_shown() {
    use pyreal_horizon::ui::panels::rynth_settings::Val;
    use pyreal_horizon::ui::panels::translate::{KeyAnswer, KeyAsk};
    const KEY: &str = "sk-not-a-key";
    let mut state = state();
    let mut h = on("key", &mut state, Tab::Quests);
    h.ui.windows.rynth_settings.show_tab("Ask");
    h.ui.windows.open(WindowId::RynthSettings, 0.0);
    h.frame(&state);
    let asked = std::mem::take(&mut h.ui.windows.rynth_oracle.state.outbox);
    assert!(
        matches!(asked[..], [WebAsk::Key(KeyAsk::Read)]),
        "{asked:?}"
    );
    let write = |h: &mut Harness, id: &str, val: &Val| {
        let mut out = Outcome::default();
        h.ui.windows.rynth_write(&state, id, val, 0.0, &mut out);
        std::mem::take(&mut h.ui.windows.rynth_oracle.state.outbox)
    };
    let id = "ask/ai-answers/api-key";
    let sent = write(&mut h, id, &Val::Text(KEY.into()));
    assert!(matches!(&sent[..], [WebAsk::Key(KeyAsk::Keep(k))] if k == KEY));
    let kept = KeyAnswer::Kept(KEY.into(), Ok(()));
    h.ui.windows
        .rynth_oracle
        .state
        .answered(WebAnswer::Key(kept));
    h.frame(&state);
    let texts = &h.ui.windows.rynth_settings.texts;
    assert!(
        texts
            .iter()
            .any(|t| t.contains("is saved in this computer")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains(KEY)));
    let live = h.ui.windows.rynth_live(&state);
    assert_eq!(live.get(id), Some(&Val::Text(String::new())));
    assert!(!h
        .ui
        .windows
        .rynth_oracle
        .state
        .settings
        .to_json()
        .contains(KEY));
    let sent = write(&mut h, "ask/ai-answers/saved-key", &Val::Bool(true));
    assert!(matches!(&sent[..], [WebAsk::Key(KeyAsk::Keep(k))] if k.is_empty()));
}

/// Old flags are read again by themselves only while the replies stay out of the chat.
#[test]
fn it_reads_the_quests_again_by_itself_only_with_its_replies_hidden() {
    let mut state = state();
    state.player_id = Some(ObjectId(0x5000_0001));
    let mut h = on("again", &mut state, Tab::Quests);
    let asks = |h: &mut Harness, state: &GameState| {
        let o = &mut h.ui.windows.rynth_oracle.state;
        // Past the window's own wait between two requests.
        o.follow(
            state,
            1_000.0,
            Panes {
                main: true,
                ..Panes::default()
            },
        );
        let quests = |w: &Want| matches!(w, Want::Quests { quiet: true });
        std::mem::take(&mut o.wants).iter().any(quests)
    };
    state.wall += 11 * 60;
    assert!(!asks(&mut h, &state), "off");
    h.ui.windows.rynth_oracle.state.settings.hide_replies = true;
    assert!(asks(&mut h, &state));
}

#[test]
fn slash_ro_opens_shuts_and_answers() {
    let mut state = state();
    let mut h = on("command", &mut state, Tab::Quests);
    let run = |h: &mut Harness, words: &str| {
        h.ui.windows.rynth_oracle.commands.push(words.into());
        printed(&h.frame(&state).requests)
    };
    assert!(run(&mut h, "").contains("hidden"));
    assert!(!h.ui.windows.is_open(WindowId::RynthOracle));
    run(&mut h, "character");
    assert!(h.ui.windows.is_open(WindowId::RynthOracle));
    assert_eq!(h.ui.windows.rynth_oracle.state.tab(), Tab::Character);
    run(&mut h, "timers");
    assert!(h.ui.windows.is_open(WindowId::QuestTimers));
    assert!(run(&mut h, "status").contains("6 quest flags read"));
}

#[test]
fn a_drawn_page_stays_in_its_window_at_each_size() {
    let mut state = state();
    let mut h = on("sizes", &mut state, Tab::Quests);
    for size in [(420, 260), (700, 600), (1100, 800)] {
        h.ui.windows.rynthai.state.prefs.oracle[0] = Some(size);
        for tab in Tab::ALL {
            h.ui.windows.rynth_oracle.state.show_tab(tab);
            h.frame(&state);
            h.frame(&state);
            assert!(!lines(&h, Pane::Main).is_empty(), "{tab:?} at {size:?}");
        }
    }
}

/// Each tab at two sizes, and the two small windows, into `<PYREAL_UI_SHOTS>/oracle-*.png`. With
/// `PYREAL_TEST_DAT_DIR` the cantrips come from the game's own spells.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_rynth_oracle_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let spells = std::env::var_os("PYREAL_TEST_DAT_DIR").map(|d| {
        let store =
            pyreal_dat::RetailDatStore::open_dir(&PathBuf::from(d)).expect("the data files");
        let id = DataId(0x0E00_000E);
        let bytes = store.read(id).expect("the spell table");
        Arc::new(SpellTable::decode_payload(id, &bytes).expect("the spells"))
    });
    for (name, size) in [("own", (700, 600)), ("narrow", (420, 420))] {
        let pieces = pyreal_horizon::pieces::Pieces::built_in();
        let art = Arc::new(Art::new(Arc::new(pieces)));
        let options = HorizonOptions {
            rynthsuite: true,
            ..HorizonOptions::default()
        };
        let h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), options),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (1100.0, 700.0),
        };
        let mut state = state();
        state.spell_table.clone_from(&spells);
        let mut h = settled(harness(name, h), &mut state, Tab::Quests);
        h.ui.windows.rynthai.state.prefs.oracle[0] = Some(size);
        for (id, x, y) in [
            (WindowId::QuestTimers, 760.0, 20.0),
            (WindowId::VoidTimers, 760.0, 300.0),
        ] {
            h.ui.windows.open(id, 0.0);
            let mut s = h.ui.windows.state(id);
            s.pos = Some((x, y));
            h.ui.windows.set_state(id, s);
        }
        for _ in 0..90 {
            h.frame(&state);
        }
        for flag in [FLETCH, "graverobbercompleted_0213"] {
            h.ui.windows.rynth_oracle.state.book.set_tracked(flag, true);
        }
        h.ui.windows
            .rynth_oracle
            .state
            .guide_page
            .show(GuideList::All, Some("w:Lady Aerfalle Quest".into()));
        for tab in Tab::ALL {
            h.ui.windows.rynth_oracle.state.show_tab(tab);
            if tab == Tab::Ask {
                h.ui.windows.rynth_oracle.state.ask("Aerfalle");
                std::thread::sleep(std::time::Duration::from_millis(600));
            }
            for _ in 0..6 {
                h.frame(&state);
            }
            let file = format!("oracle-{name}-{}.png", tab.name().to_lowercase());
            crate::ui_shots::write(&dir.join(file), &h, &art);
        }
        h.ui.windows.rynth_oracle.state.show_quest(FLETCH, "");
        for _ in 0..6 {
            h.frame(&state);
        }
        crate::ui_shots::write(&dir.join(format!("oracle-{name}-quest.png")), &h, &art);
    }
}
