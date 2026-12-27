//! The Journal's deaths stay until the player removes them: over a logout, a restart and another
//! character, however old, with what became of the corpse on them; and Remove Death and Clear All
//! ask before they take any away.

use std::path::{Path, PathBuf};

use pyreal_client_model::chat::text_type;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::death_recap::{file_name, Asked, CorpseState, Recap};
use pyreal_horizon::ui::game::{ChatLine, GameState, Vital};
use pyreal_horizon::ui::panels::{JournalTab, WindowId};

use crate::Harness;

const WALL: u64 = 1_798_000_000;
const ADDRESS: &str = "127.0.0.1:9000";

/// A settings folder of a test's own, gone when the test ends.
struct Folder(PathBuf);

impl std::ops::Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(test: &str) -> Folder {
    let dir = std::env::temp_dir().join(format!("pyreal-deaths-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    Folder(dir)
}

/// The client started with its settings in `dir`.
fn client(dir: &Path) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.to_path_buf());
    h
}

fn world(name: &str, deaths: i32) -> GameState {
    GameState {
        in_world: true,
        name: name.into(),
        address: ADDRESS.into(),
        here: Some((40.4, 34.5)),
        health: Vital {
            current: 80,
            max: 100,
        },
        deaths: Some(deaths),
        wall: WALL,
        ..GameState::default()
    }
}

fn say(h: &mut Harness, state: &mut GameState, chat_type: u32, text: &str) {
    state.new_chat = vec![ChatLine {
        chat_type: u8::try_from(chat_type).unwrap(),
        text: text.into(),
        window: 0,
    }];
    h.frame(state);
    state.new_chat.clear();
}

/// A blow from `killer`, and the death it brings.
fn die(h: &mut Harness, state: &mut GameState, killer: &str) {
    h.frame(state);
    let blow = format!("{killer} slashes your chest for 25 points of slashing damage!");
    say(h, state, text_type::COMBAT_ENEMY, &blow);
    state.deaths = state.deaths.map(|n| n + 1);
    h.frame(state);
}

/// `seconds` of frames, a second each.
fn wait(h: &mut Harness, state: &mut GameState, seconds: u32) {
    for _ in 0..seconds {
        state.wall += 1;
        h.ui.time += 1.0;
        h.frame(state);
    }
}

fn killers(h: &Harness) -> Vec<String> {
    let deaths = h.ui.windows.death_recap.deaths();
    deaths
        .map(|r| r.killer().unwrap_or_default().to_owned())
        .collect()
}

fn newest(h: &Harness) -> &Recap {
    h.ui.windows.death_recap.last.as_ref().expect("a death")
}

#[test]
fn a_death_is_still_there_after_a_logout() {
    let dir = folder("logout");
    let mut h = client(&dir);
    let mut state = world("Ardent", 3);
    die(&mut h, &mut state, "Drudge Skulker");
    h.frame(&GameState::default());
    h.frame(&state);
    let last = h.ui.windows.death_recap.last.as_ref();
    assert_eq!(last.and_then(Recap::killer), Some("Drudge Skulker"));
}

#[test]
fn a_death_is_read_back_whole_after_a_restart() {
    let dir = folder("restart");
    let mut h = client(&dir);
    let mut state = world("Ardent", 3);
    die(&mut h, &mut state, "Drudge Skulker");
    // Kept as it comes: a client lost here has it.
    let mut lost = client(&dir);
    lost.frame(&state);
    assert_eq!(killers(&lost), ["Drudge Skulker"]);
    // What is learnt after it is kept too.
    state.own_deaths = vec![Some(None)];
    h.frame(&state);
    state.own_deaths.clear();
    say(
        &mut h,
        &mut state,
        text_type::DEFAULT,
        "You've lost 312 Pyreals, and your Short Sword!",
    );
    wait(&mut h, &mut state, 60);
    die(&mut h, &mut state, "Mosswart Elder");
    let before: Vec<Recap> = h.ui.windows.death_recap.deaths().cloned().collect();

    let mut h = client(&dir);
    h.frame(&state);
    let after: Vec<Recap> = h.ui.windows.death_recap.deaths().cloned().collect();
    assert_eq!(after.len(), 2);
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(
            (a.number, a.wall, &a.reported),
            (b.number, b.wall, &b.reported)
        );
        assert_eq!((&a.loss, a.corpse), (&b.loss, b.corpse));
        assert_eq!((a.heading(), a.detail()), (b.heading(), b.detail()));
        assert_eq!(
            (a.taken.len(), a.health.len()),
            (b.taken.len(), b.health.len())
        );
        for (x, y) in a.taken.iter().zip(&b.taken) {
            assert_eq!(
                (&x.by, x.kind, x.amount, x.killing),
                (&y.by, y.kind, y.amount, y.killing)
            );
            assert!(((x.at - a.at) - (y.at - b.at)).abs() < 0.01);
        }
    }
    // Read once, the file holds one line a death.
    let text = std::fs::read_to_string(dir.join(file_name(ADDRESS, "Ardent"))).expect("the file");
    assert_eq!(text.lines().count(), 2);
    // The first frames of a client just started learn nothing onto an old death, and make a new
    // one of their own.
    die(&mut h, &mut state, "Olthoi Soldier");
    assert_eq!(killers(&h), ["Olthoi Soldier", "Mosswart Elder", ""]);
}

#[test]
fn each_character_has_its_own_deaths_on_each_world() {
    let dir = folder("characters");
    let mut h = client(&dir);
    let mut ardent = world("Al'Bram", 3);
    die(&mut h, &mut ardent, "Drudge Skulker");
    h.frame(&GameState::default());
    // A name the same but for its punctuation, which is no letter in either.
    let mut bram = world("Al-Bram", 8);
    h.frame(&bram);
    assert!(killers(&h).is_empty());
    die(&mut h, &mut bram, "Mosswart Elder");
    assert_eq!(killers(&h), ["Mosswart Elder"]);
    h.frame(&GameState::default());
    // Before the next one's name has come, nobody's are shown.
    h.frame(&world("", 3));
    assert!(killers(&h).is_empty());
    h.frame(&ardent);
    assert_eq!(killers(&h), ["Drudge Skulker"]);
    // The same name on another world.
    let elsewhere = GameState {
        address: "127.0.0.1:9010".into(),
        ..ardent.clone()
    };
    h.frame(&GameState::default());
    h.frame(&elsewhere);
    assert!(killers(&h).is_empty());
    h.frame(&GameState::default());
    h.frame(&bram);
    assert_eq!(killers(&h), ["Mosswart Elder"]);
}

#[test]
fn an_old_death_stays_and_is_no_word_on_a_new_one() {
    let dir = folder("old");
    let mut h = client(&dir);
    let mut state = world("Ardent", 3);
    die(&mut h, &mut state, "Drudge Skulker");
    say(
        &mut h,
        &mut state,
        text_type::DEFAULT,
        "You've lost your Short Sword!",
    );
    assert_eq!(newest(&h).corpse, Some(CorpseState::Marked));
    // The marker is forgotten, and a year goes by.
    let id =
        h.ui.windows
            .waypoints
            .corpse
            .shown()
            .next_back()
            .expect("marked")
            .id;
    h.ui.windows.waypoints.corpse.forget(id);
    h.frame(&state);
    assert_eq!(newest(&h).corpse, None);
    state.wall += 400 * 86_400;
    let mut h = client(&dir);
    h.frame(&state);
    assert_eq!(killers(&h), ["Drudge Skulker"]);
    // The old death marks no corpse and sets no waypoint, whatever chat says.
    say(
        &mut h,
        &mut state,
        text_type::DEFAULT,
        "You've lost your Kite Shield!",
    );
    wait(&mut h, &mut state, 40);
    let items = newest(&h).loss.as_ref().map(|l| l.items.clone());
    assert_eq!(items, Some(vec!["Short Sword".to_owned()]));
    assert_eq!(h.ui.windows.waypoints.corpse.newest(), None);
    assert_eq!(h.ui.windows.waypoints.active, None);
}

#[test]
fn what_became_of_the_corpse_is_kept_on_its_own_death() {
    let dir = folder("corpse");
    let mut h = client(&dir);
    let mut state = world("Ardent", 3);
    die(&mut h, &mut state, "Drudge Skulker");
    say(
        &mut h,
        &mut state,
        text_type::DEFAULT,
        "You've lost your Short Sword!",
    );
    // A second death, elsewhere, that cost nothing leaves the marker with the first.
    state.here = Some((40.4, 33.0));
    wait(&mut h, &mut state, 60);
    die(&mut h, &mut state, "Mosswart Elder");
    let retained = "You have retained all your items. You do not need to recover your corpse!";
    say(&mut h, &mut state, text_type::DEFAULT, retained);
    let corpses = |h: &Harness| -> Vec<_> {
        let deaths = h.ui.windows.death_recap.deaths();
        deaths.map(|r| r.corpse).collect()
    };
    assert_eq!(corpses(&h), [None, Some(CorpseState::Marked)]);
    // Back at the first, after a restart, no corpse is there.
    let mut h = client(&dir);
    h.frame(&state);
    assert_eq!(corpses(&h), [None, Some(CorpseState::Marked)]);
    state.here = Some((40.4, 34.5));
    wait(&mut h, &mut state, 30);
    assert!(h.ui.windows.waypoints.corpse.newest().is_some());
    assert_eq!(corpses(&h), [None, Some(CorpseState::Gone)]);
    let mut h = client(&dir);
    h.frame(&state);
    assert_eq!(corpses(&h), [None, Some(CorpseState::Gone)]);
    assert_eq!(killers(&h), ["Mosswart Elder", "Drudge Skulker"]);
}

/// Two deaths with a corpse each: opening the first's says so on that death alone.
#[test]
fn each_death_follows_its_own_corpse() {
    let dir = folder("corpses");
    let mut h = client(&dir);
    let mut state = world("Ardent", 3);
    let first = state.here;
    for killer in ["Drudge Skulker", "Mosswart Elder"] {
        die(&mut h, &mut state, killer);
        let lost = "You've lost your Short Sword!";
        say(&mut h, &mut state, text_type::DEFAULT, lost);
        state.here = Some((42.0, 33.0));
        wait(&mut h, &mut state, 60);
    }
    let corpses = |h: &Harness| -> Vec<_> {
        let deaths = h.ui.windows.death_recap.deaths();
        deaths.map(|r| r.corpse).collect()
    };
    let marked = Some(CorpseState::Marked);
    // Where the second fell no corpse is seen, and its marker stays.
    let gone = Some(CorpseState::Gone);
    assert_eq!(corpses(&h), [gone, marked]);
    let mut h = client(&dir);
    h.frame(&state);
    assert_eq!(corpses(&h), [gone, marked]);
    assert_eq!(h.ui.windows.waypoints.corpse.shown().count(), 2);
    let open = GameState {
        here: first,
        loot: Some((
            pyreal_primitives::ObjectId(0x8000_0001),
            "Corpse of Ardent".into(),
            Vec::new(),
        )),
        ..state.clone()
    };
    h.frame(&open);
    assert_eq!(corpses(&h), [gone, Some(CorpseState::Opened)]);
    let mut h = client(&dir);
    h.frame(&state);
    assert_eq!(corpses(&h), [gone, Some(CorpseState::Opened)]);
    assert_eq!(h.ui.windows.waypoints.corpse.shown().count(), 1);
}

/// The Journal's place, open at Deaths.
fn journal(h: &mut Harness, state: &GameState) -> Rect {
    h.ui.windows.open(WindowId::Journal, h.ui.time);
    h.ui.windows.show_journal_tab(JournalTab::Deaths);
    for _ in 0..40 {
        h.frame(state);
    }
    let k = h.ui.layout_scale(h.screen);
    let rects = h.ui.windows.rects(k);
    let found = rects.into_iter().find(|(id, _)| *id == WindowId::Journal);
    found.expect("the Journal").1
}

/// Press up the foot of the Journal at `x` until something is asked.
fn press_foot(h: &mut Harness, state: &GameState, w: Rect, x: f32) -> Option<Asked> {
    let mut y = w.bottom() - 6.0;
    while y > w.bottom() - 70.0 {
        click(h, state, (x, y));
        if let Some(asked) = h.ui.windows.death_recap.asked {
            return Some(asked);
        }
        y -= 5.0;
    }
    None
}

fn click(h: &mut Harness, state: &GameState, at: (f32, f32)) {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// Answer the question with its first button, or its second.
fn answer(h: &mut Harness, state: &GameState, yes: bool) {
    let x = h.screen.0 / 2.0 + if yes { -60.0 } else { 60.0 };
    let mut y = h.screen.1 / 2.0 + 60.0;
    while h.ui.windows.death_recap.asked.is_some() && y > h.screen.1 / 4.0 {
        click(h, state, (x, y));
        y -= 5.0;
    }
    assert_eq!(h.ui.windows.death_recap.asked, None, "answered");
}

#[test]
fn remove_death_and_clear_all_ask_and_then_take_them_from_the_file_too() {
    let dir = folder("clearing");
    let mut h = client(&dir);
    let mut state = world("Ardent", 3);
    for killer in ["Drudge Skulker", "Mosswart Elder", "Olthoi Soldier"] {
        die(&mut h, &mut state, killer);
        wait(&mut h, &mut state, 60);
    }
    let w = journal(&mut h, &state);
    let (list_x, pane_x) = (w.x + w.w * 0.15, w.x + w.w * 0.4);
    let newest_number = newest(&h).number;
    assert_eq!(
        press_foot(&mut h, &state, w, pane_x),
        Some(Asked::One(newest_number))
    );
    answer(&mut h, &state, false);
    assert_eq!(killers(&h).len(), 3, "kept");
    assert!(press_foot(&mut h, &state, w, pane_x).is_some());
    answer(&mut h, &state, true);
    let left = ["Mosswart Elder", "Drudge Skulker"];
    assert_eq!(killers(&h), left);
    let mut again = client(&dir);
    again.frame(&state);
    assert_eq!(killers(&again), left);

    assert_eq!(press_foot(&mut h, &state, w, list_x), Some(Asked::All));
    answer(&mut h, &state, false);
    assert_eq!(killers(&h), left);
    assert!(press_foot(&mut h, &state, w, list_x).is_some());
    answer(&mut h, &state, true);
    assert!(killers(&h).is_empty());
    assert!(!dir.join(file_name(ADDRESS, "Ardent")).exists());
    let mut again = client(&dir);
    again.frame(&state);
    assert!(killers(&again).is_empty());
    // The next death is listed as ever.
    die(&mut h, &mut state, "Drudge Skulker");
    assert_eq!(killers(&h), ["Drudge Skulker"]);
}

/// A death removed just after it came is not made anew by the game's later word of it.
#[test]
fn a_death_removed_at_once_does_not_come_back() {
    let dir = folder("at-once");
    let mut h = client(&dir);
    let mut state = world("Ardent", 3);
    die(&mut h, &mut state, "Drudge Skulker");
    h.ui.windows.death_recap.remove(Asked::All);
    say(
        &mut h,
        &mut state,
        text_type::DEFAULT,
        "Drudge Skulker splits you apart!",
    );
    assert!(killers(&h).is_empty());
}

#[test]
fn a_file_cut_short_gives_the_deaths_before_the_cut() {
    let dir = folder("cut");
    let mut h = client(&dir);
    let mut state = world("Ardent", 3);
    die(&mut h, &mut state, "Drudge Skulker");
    let path = dir.join(file_name(ADDRESS, "Ardent"));
    let text = std::fs::read_to_string(&path).expect("the file");
    std::fs::write(&path, format!("{text}{}", &text[..text.len() / 2])).expect("cut short");
    let mut h = client(&dir);
    h.frame(&state);
    assert_eq!(killers(&h), ["Drudge Skulker"]);
    die(&mut h, &mut state, "Mosswart Elder");
    let mut h = client(&dir);
    h.frame(&state);
    assert_eq!(killers(&h), ["Mosswart Elder", "Drudge Skulker"]);
}
