//! The examine window follows the game: an examine opens it, a new selection while it is open is
//! examined in turn, and clearing the selection closes it.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::game::{GameState, Relation, Target};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use crate::Harness;

fn selecting(id: u32) -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        target: Some(Target {
            id: ObjectId(id),
            name: "Drudge".into(),
            label: String::new(),
            relation: Relation::Hostile,
            health: None,
            level: None,
            icon: None,
            look: None,
            loot: None,
        }),
        ..GameState::default()
    }
}

#[test]
fn an_examine_opens_the_window_and_a_new_selection_is_examined_in_turn() {
    let mut h = Harness::new(Default::default());
    let mut state = selecting(1);
    state.examine_opened = true;
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Examine));
    state.examine_opened = false;
    h.frame(&state);
    let next = selecting(2);
    let out = h.frame(&next);
    assert!(
        out.requests.contains(&UiRequest::Examine(ObjectId(2))),
        "{:?}",
        out.requests
    );
}

#[test]
fn clearing_the_selection_closes_the_window() {
    let mut h = Harness::new(Default::default());
    let mut state = selecting(1);
    state.examine_opened = true;
    h.frame(&state);
    let none = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    h.frame(&none);
    assert!(!h.ui.windows.is_open(WindowId::Examine));
}

#[test]
fn the_examine_key_again_closes_the_window() {
    let mut h = Harness::new(Default::default());
    let mut state = selecting(1);
    state.examine_opened = true;
    h.frame(&state);
    state.examine_opened = false;
    state.examine_closed = true;
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Examine));
}

#[test]
fn an_inscription_takes_several_lines_as_typed_and_is_sent_when_the_box_lets_go() {
    use pyreal_horizon::ui::game::{ExaminePane, Examined};
    use pyreal_horizon::ui::input::vk;
    let mut h = Harness::new(Default::default());
    let mut state = selecting(0x8000_0001);
    state.examine_opened = true;
    state.examined = Some(Examined {
        id: ObjectId(0x8000_0001),
        pane: ExaminePane::Item,
        title: "Sword".into(),
        inscription_editable: true,
        ..Examined::default()
    });
    h.frame(&state);
    state.examine_opened = false;
    let w =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Examine)
            .map(|(_, r)| r)
            .expect("the examine window is open");
    // A press in the box gives it the keyboard.
    h.move_to(w.x + 60.0, w.bottom() - 80.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    // Two lines of a drawing, the second starting with spaces.
    h.input.chars = vec!['/', '\\'];
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    h.input.chars = vec![' ', '|'];
    let typing = h.frame(&state).requests;
    assert!(
        !typing
            .iter()
            .any(|r| matches!(r, UiRequest::SetInscription { .. })),
        "Enter starts a line and sends nothing"
    );
    // A press elsewhere lets the box go, and the lines are sent as typed.
    h.move_to(w.x + 60.0, w.y + 60.0);
    h.press();
    let sent = h.frame(&state).requests;
    assert!(
        sent.contains(&UiRequest::SetInscription {
            object: ObjectId(0x8000_0001),
            text: "/\\\n |".into()
        }),
        "{sent:?}"
    );
    // The box keeps what was committed, before the server answers: in and out again unchanged
    // sends nothing.
    h.release();
    h.frame(&state);
    h.move_to(w.x + 60.0, w.bottom() - 80.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.move_to(w.x + 60.0, w.y + 60.0);
    h.press();
    let again = h.frame(&state).requests;
    assert!(
        !again
            .iter()
            .any(|r| matches!(r, UiRequest::SetInscription { .. })),
        "{again:?}"
    );
}

#[test]
fn a_creature_is_examined_under_its_own_name_with_its_kind_beside_its_level() {
    use pyreal_client_contract::snapshot::{GameSnapshot, ObjectSnapshot};
    use pyreal_client_contract::view::AppraisalView;
    use pyreal_horizon::ui::game::ExaminePane;
    let golem = ObjectId(0x8000_09D9);
    let mut view = GameSnapshot::default();
    view.objects.insert(
        golem,
        ObjectSnapshot {
            name: Some("Sparring Golem".into()),
            appraisal: Some(AppraisalView {
                creature: true,
                level: Some(1),
                creature_display_name: Some("Golem".into()),
                ..AppraisalView::default()
            }),
            ..ObjectSnapshot::default()
        },
    );
    let e = pyreal_horizon::state::examined(&view, golem).expect("an appraisal");
    assert_eq!(e.pane, ExaminePane::Creature);
    assert_eq!(e.title, "Sparring Golem");
    assert_eq!(e.kind.as_deref(), Some("Golem"));
    assert_eq!(e.level, "1");
}

/// The game clearing the selection while the player writes on the item (sold, given away) closes
/// the window, and the keyboard goes back to the game: Escape closes windows again.
#[test]
fn the_window_closing_under_an_inscription_lets_the_keyboard_go() {
    use pyreal_horizon::ui::game::{ExaminePane, Examined};
    let mut h = Harness::new(Default::default());
    let mut state = selecting(0x8000_0001);
    state.examine_opened = true;
    state.examined = Some(Examined {
        id: ObjectId(0x8000_0001),
        pane: ExaminePane::Item,
        title: "Sword".into(),
        inscription_editable: true,
        ..Examined::default()
    });
    h.frame(&state);
    state.examine_opened = false;
    let w =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Examine)
            .map(|(_, r)| r)
            .expect("the examine window is open");
    h.move_to(w.x + 60.0, w.bottom() - 80.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.input.chars = vec!['M', 'i', 'n', 'e'];
    h.frame(&state);
    assert!(
        h.ui.windows.has_text_focus(),
        "premise: the box has the keyboard"
    );
    state.target = None;
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Examine));
    assert!(
        !h.ui.windows.has_text_focus(),
        "the closed window still holds the keyboard"
    );
}

/// What the box committed stands in for the game's inscription only until the game's changes:
/// after that the game's is the one the box compares with.
#[test]
fn a_committed_inscription_gives_way_to_what_the_game_says_next() {
    use pyreal_horizon::ui::game::{ExaminePane, Examined};
    let mut h = Harness::new(Default::default());
    let mut state = selecting(0x8000_0001);
    state.examine_opened = true;
    state.examined = Some(Examined {
        id: ObjectId(0x8000_0001),
        pane: ExaminePane::Item,
        title: "Sword".into(),
        inscription_editable: true,
        ..Examined::default()
    });
    h.frame(&state);
    state.examine_opened = false;
    let w =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Examine)
            .map(|(_, r)| r)
            .expect("the examine window is open");
    let in_and_out = |h: &mut Harness, state: &GameState, chars: Vec<char>| {
        h.move_to(w.x + 60.0, w.bottom() - 80.0);
        h.press();
        h.frame(state);
        h.release();
        h.frame(state);
        h.input.chars = chars;
        h.frame(state);
        h.move_to(w.x + 60.0, w.y + 60.0);
        h.press();
        let sent = h.frame(state).requests;
        h.release();
        h.frame(state);
        sent
    };
    let first = in_and_out(&mut h, &state, vec!['a', 'b']);
    assert!(first
        .iter()
        .any(|r| matches!(r, UiRequest::SetInscription { .. })));
    // The game says otherwise (someone else's words): the same text again is a change.
    if let Some(e) = state.examined.as_mut() {
        e.inscription_value = "Mine".into();
        e.scribe = "Other".into();
    }
    h.frame(&state);
    let again = in_and_out(&mut h, &state, Vec::new());
    assert!(
        again.contains(&UiRequest::SetInscription {
            object: ObjectId(0x8000_0001),
            text: "ab".into()
        }),
        "{again:?}"
    );
}

/// The examined player as the window shows them, with the Tell button's name.
fn examining_a_player(name: &str) -> GameState {
    use pyreal_horizon::ui::game::{ExaminePane, Examined};
    let mut state = selecting(0x5000_0002);
    state.examine_opened = true;
    state.examined = Some(Examined {
        id: ObjectId(0x5000_0002),
        pane: ExaminePane::Character,
        title: name.into(),
        tell: Some(name.into()),
        ..Examined::default()
    });
    state
}

#[test]
fn the_tell_button_starts_a_tell_to_the_examined_player_without_sending_it() {
    use pyreal_client_contract::chat::entry::EntryAction;
    let mut h = Harness::new(Default::default());
    let state = examining_a_player("+Sir Alba");
    h.frame(&state);
    let w =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Examine)
            .map(|(_, r)| r)
            .expect("the examine window is open");
    // The button sits at the top right of the window's body; sweep down the right edge for it.
    let mut found = None;
    for dy in (20..90).step_by(4) {
        h.move_to(w.right() - 30.0, w.y + dy as f32);
        h.press();
        let sent = h.frame(&state).requests;
        h.release();
        h.frame(&state);
        if !sent.is_empty() {
            found = Some(sent);
            break;
        }
    }
    let sent = found.expect("the Tell button was clicked");
    assert!(
        sent.contains(&UiRequest::ChatEntry {
            window: pyreal_client_contract::chat::interface::window::MAIN,
            text: String::new(),
            action: EntryAction::StartTell {
                name: "+Sir Alba".into()
            },
        }),
        "{sent:?}"
    );
    assert!(
        !sent.iter().any(|r| matches!(r, UiRequest::ChatLine { .. })),
        "{sent:?}"
    );
}

#[test]
fn only_another_player_is_examined_with_a_tell_and_by_name() {
    use pyreal_client_contract::snapshot::{GameSnapshot, ObjectSnapshot};
    use pyreal_client_contract::view::{AppraisalView, SelectionQueryFacts};
    let (me, other, golem, sword) = (
        ObjectId(0x5000_0001),
        ObjectId(0x5000_0002),
        ObjectId(0x8000_09D9),
        ObjectId(0x8000_0001),
    );
    let person = |name: &str, is_player: bool| ObjectSnapshot {
        name: Some(name.into()),
        appraisal: Some(AppraisalView {
            creature: true,
            template: is_player,
            ..AppraisalView::default()
        }),
        selection_query_facts: Some(SelectionQueryFacts {
            is_player,
            ..SelectionQueryFacts::default()
        }),
        ..ObjectSnapshot::default()
    };
    let mut view = GameSnapshot {
        player: Some(me),
        ..GameSnapshot::default()
    };
    view.objects.insert(me, person("Tester", true));
    view.objects.insert(other, person("+Sir Alba", true));
    view.objects.insert(golem, person("Sparring Golem", false));
    view.objects.insert(
        sword,
        ObjectSnapshot {
            name: Some("Sword".into()),
            appraisal: Some(AppraisalView::default()),
            ..ObjectSnapshot::default()
        },
    );
    let tell = |id| {
        pyreal_horizon::state::examined(&view, id)
            .expect("an appraisal")
            .tell
    };
    assert_eq!(tell(other).as_deref(), Some("+Sir Alba"));
    assert_eq!(tell(golem), None, "a creature");
    assert_eq!(tell(sword), None, "an item");
    assert_eq!(tell(me), None, "oneself");
    use pyreal_client_model::cmd::admin::Examinee;
    let examinee = |id| {
        pyreal_horizon::state::examined(&view, id)
            .expect("an appraisal")
            .examinee
    };
    assert_eq!(
        examinee(other),
        Examinee::Player {
            name: Some("+Sir Alba".into())
        }
    );
    assert_eq!(examinee(me), Examinee::Player { name: None });
    assert_eq!(
        examinee(golem),
        Examinee::Creature { attackable: false },
        "the golem's facts don't say it can be attacked"
    );
}

/// An item examined with the window open, by an administrator or not.
fn examining_an_item(admin: bool, facts: pyreal_client_model::cmd::admin::ItemFacts) -> GameState {
    use pyreal_horizon::ui::game::{ExaminePane, Examined};
    let mut state = selecting(0x8000_0042);
    state.is_admin = admin;
    state.examine_opened = true;
    state.examined = Some(Examined {
        id: ObjectId(0x8000_0042),
        pane: ExaminePane::Item,
        title: "Chest".into(),
        examinee: pyreal_client_model::cmd::admin::Examinee::Item(facts),
        ..Examined::default()
    });
    state
}

/// The lines of the command buttons the window drew, after two frames.
fn command_lines(h: &mut Harness, state: &GameState) -> Vec<String> {
    h.frame(state);
    h.frame(state);
    h.ui.windows
        .examine_commands()
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

/// What a click on the button for `line` asks for.
fn click_command(h: &mut Harness, state: &GameState, line: &str) -> Vec<UiRequest> {
    let r =
        h.ui.windows
            .examine_commands()
            .iter()
            .find(|(l, _)| l == line)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("no button for {line}"));
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.press();
    let sent = h.frame(state).requests;
    h.release();
    h.frame(state);
    sent
}

fn sent_line(text: &str) -> UiRequest {
    UiRequest::ChatLineOnBehalf {
        text: text.into(),
        window: 0,
    }
}

#[test]
fn an_administrator_examining_a_locked_chest_cracks_it_with_a_click() {
    use pyreal_client_model::cmd::admin::ItemFacts;
    let mut h = Harness::new(Default::default());
    let state = examining_an_item(
        true,
        ItemFacts {
            locked: true,
            ..ItemFacts::default()
        },
    );
    let lines = command_lines(&mut h, &state);
    for line in [
        "@getinfo",
        "@propertydump",
        "@crack",
        "@movetome",
        "@delete",
    ] {
        assert!(lines.iter().any(|l| l == line), "{line} in {lines:?}");
    }
    assert!(
        !lines.iter().any(|l| l == "@givemana"),
        "a chest holds no mana: {lines:?}"
    );
    let sent = click_command(&mut h, &state, "@crack");
    let id = ObjectId(0x8000_0042);
    let at = sent
        .iter()
        .position(|r| *r == UiRequest::Appraise(id))
        .expect("the chest is appraised first");
    assert_eq!(
        sent[at.saturating_sub(1)..=at + 1],
        [
            UiRequest::CancelAppraisal,
            UiRequest::Appraise(id),
            sent_line("@crack")
        ],
        "{sent:?}"
    );
}

#[test]
fn only_an_administrator_has_commands() {
    use pyreal_client_model::cmd::admin::ItemFacts;
    let mut h = Harness::new(Default::default());
    let player = examining_an_item(
        false,
        ItemFacts {
            locked: true,
            ..ItemFacts::default()
        },
    );
    assert!(command_lines(&mut h, &player).is_empty());
    let mut h = Harness::new(Default::default());
    let mut other = examining_a_player("+Sir Alba");
    other.examined.as_mut().expect("examined").examinee =
        pyreal_client_model::cmd::admin::Examinee::Player {
            name: Some("+Sir Alba".into()),
        };
    assert!(command_lines(&mut h, &other).is_empty());
}

/// A creature or a player examined by an administrator.
fn admin_examining(
    pane: pyreal_horizon::ui::game::ExaminePane,
    examinee: pyreal_client_model::cmd::admin::Examinee,
) -> GameState {
    use pyreal_horizon::ui::game::Examined;
    let mut state = selecting(0x8000_0077);
    state.is_admin = true;
    state.examine_opened = true;
    state.examined = Some(Examined {
        id: ObjectId(0x8000_0077),
        pane,
        title: "Drudge Skulker".into(),
        examinee,
        ..Examined::default()
    });
    state
}

#[test]
fn an_administrator_examining_a_monster_heals_it_and_is_asked_before_smiting_it() {
    use pyreal_client_model::cmd::admin::Examinee;
    use pyreal_horizon::ui::game::ExaminePane;
    use pyreal_horizon::ui::input::vk;
    let mut h = Harness::new(Default::default());
    let state = admin_examining(
        ExaminePane::Creature,
        Examinee::Creature { attackable: true },
    );
    let lines = command_lines(&mut h, &state);
    for line in ["@getinfo", "@heal", "@deathxp", "@smite", "@delete"] {
        assert!(lines.iter().any(|l| l == line), "{line} in {lines:?}");
    }
    let id = ObjectId(0x8000_0077);
    let healed = click_command(&mut h, &state, "@heal");
    let at = healed
        .iter()
        .position(|r| *r == UiRequest::Appraise(id))
        .expect("the monster is appraised first");
    assert_eq!(healed[at + 1], sent_line("@heal"), "{healed:?}");
    let asked = click_command(&mut h, &state, "@smite");
    assert!(!asked.contains(&sent_line("@smite")), "{asked:?}");
    assert!(h.ui.windows.questions_open());
    h.input.keys.push(vk::ENTER);
    let sent = h.frame(&state).requests;
    assert!(sent.contains(&sent_line("@smite")), "{sent:?}");
}

#[test]
fn an_npc_is_offered_no_smite() {
    use pyreal_client_model::cmd::admin::Examinee;
    use pyreal_horizon::ui::game::ExaminePane;
    let mut h = Harness::new(Default::default());
    let state = admin_examining(
        ExaminePane::Creature,
        Examinee::Creature { attackable: false },
    );
    let lines = command_lines(&mut h, &state);
    assert!(lines.iter().any(|l| l == "@vendordump"), "{lines:?}");
    assert!(!lines.iter().any(|l| l == "@smite"), "{lines:?}");
}

#[test]
fn an_administrator_examining_a_player_teleports_to_them_by_name() {
    use pyreal_client_model::cmd::admin::Examinee;
    use pyreal_horizon::ui::game::ExaminePane;
    let mut h = Harness::new(Default::default());
    let state = admin_examining(
        ExaminePane::Character,
        Examinee::Player {
            name: Some("+Sir Alba".into()),
        },
    );
    let lines = command_lines(&mut h, &state);
    for line in ["@teletome +Sir Alba", "@gag +Sir Alba", "@remove-vitae"] {
        assert!(lines.iter().any(|l| l == line), "{line} in {lines:?}");
    }
    let sent = click_command(&mut h, &state, "@teleto +Sir Alba");
    assert_eq!(
        sent.iter()
            .filter(|r| !matches!(r, UiRequest::Examine(_)))
            .cloned()
            .collect::<Vec<_>>(),
        [sent_line("@teleto +Sir Alba")],
        "the name says who, so nothing is appraised"
    );
    let mut h = Harness::new(Default::default());
    let me = admin_examining(ExaminePane::Character, Examinee::Player { name: None });
    let mine = command_lines(&mut h, &me);
    assert!(mine.iter().any(|l| l == "@heal"), "{mine:?}");
    assert!(!mine.iter().any(|l| l.starts_with("@tele")), "{mine:?}");
}

#[test]
fn a_command_that_needs_words_starts_the_line_without_sending_it() {
    use pyreal_client_contract::chat::entry::EntryAction;
    use pyreal_client_model::cmd::admin::ItemFacts;
    let mut h = Harness::new(Default::default());
    let state = examining_an_item(
        true,
        ItemFacts {
            carried: true,
            mana: true,
            spells: true,
            ..ItemFacts::default()
        },
    );
    let lines = command_lines(&mut h, &state);
    assert!(!lines.iter().any(|l| l == "@movetome"), "{lines:?}");
    let sent = click_command(&mut h, &state, "@givemana");
    assert!(
        sent.contains(&UiRequest::ChatEntry {
            window: pyreal_client_contract::chat::interface::window::MAIN,
            text: String::new(),
            action: EntryAction::Start {
                text: "@givemana ".into()
            },
        }),
        "{sent:?}"
    );
    assert!(
        !sent
            .iter()
            .any(|r| matches!(r, UiRequest::ChatLineOnBehalf { .. })),
        "nothing is sent until the administrator finishes the line: {sent:?}"
    );
}

#[test]
fn delete_asks_in_a_box_first_and_cancel_sends_nothing() {
    use pyreal_client_model::cmd::admin::ItemFacts;
    use pyreal_horizon::ui::input::vk;
    let mut h = Harness::new(Default::default());
    let state = examining_an_item(
        true,
        ItemFacts {
            carried: true,
            ..ItemFacts::default()
        },
    );
    command_lines(&mut h, &state);
    let asked = click_command(&mut h, &state, "@delete");
    assert!(!asked.contains(&sent_line("@delete")), "{asked:?}");
    assert!(h.ui.windows.questions_open(), "the question is up");
    assert!(
        command_lines(&mut h, &state).iter().any(|l| l == "@delete"),
        "the window keeps its buttons under the box"
    );
    h.input.keys.push(vk::ESCAPE);
    let cancelled = h.frame(&state).requests;
    assert!(!cancelled.contains(&sent_line("@delete")), "{cancelled:?}");
    assert!(!h.ui.windows.questions_open());
    click_command(&mut h, &state, "@delete");
    assert!(h.ui.windows.questions_open());
    h.input.keys.push(vk::ENTER);
    let sent = h.frame(&state).requests;
    assert!(sent.contains(&sent_line("@delete")), "{sent:?}");
    assert!(!h.ui.windows.questions_open());
}

#[test]
fn an_items_appraisal_tells_the_commands_what_it_is() {
    use pyreal_client_contract::snapshot::{GameSnapshot, ObjectSnapshot};
    use pyreal_client_contract::view::{AppraisalView, MagicInfoView};
    let (door, wand) = (ObjectId(0x8000_0101), ObjectId(0x8000_0102));
    let mut view = GameSnapshot::default();
    view.objects.insert(
        door,
        ObjectSnapshot {
            name: Some("Door".into()),
            appraisal: Some(AppraisalView {
                locked: Some(true),
                ..AppraisalView::default()
            }),
            ..ObjectSnapshot::default()
        },
    );
    view.objects.insert(
        wand,
        ObjectSnapshot {
            name: Some("Wand".into()),
            appraisal: Some(AppraisalView {
                owned_by_player: true,
                magic: MagicInfoView {
                    max_mana: Some(800),
                    ..MagicInfoView::default()
                },
                ..AppraisalView::default()
            }),
            ..ObjectSnapshot::default()
        },
    );
    let facts = |id| match pyreal_horizon::state::examined(&view, id)
        .expect("an appraisal")
        .examinee
    {
        pyreal_client_model::cmd::admin::Examinee::Item(f) => f,
        other => panic!("{other:?}"),
    };
    let d = facts(door);
    assert!(d.locked && d.door && !d.mana);
    let w = facts(wand);
    assert!(w.carried && w.mana && !w.locked && !w.door && !w.spells);
}

/// The Examine window draws a graded run in its rarity color while Color Items by Rarity is on,
/// the default, and in the plain text color with the same glyphs while it is off.
#[test]
fn the_examine_window_s_rarity_colors_follow_color_items_by_rarity() {
    use pyreal_horizon::ui::game::{ExaminePane, Examined};
    /// Superior's and Legendary's colors, without their alpha.
    const SUPERIOR: u32 = 0x0040_BEFD;
    const LEGENDARY: u32 = 0x00E7_8C08;
    let mut h = Harness::with_built_in_art();
    let mut state = selecting(0x8000_0001);
    state.examine_opened = true;
    state.examined = Some(Examined {
        id: ObjectId(0x8000_0001),
        pane: ExaminePane::Item,
        title: "Tachi".into(),
        runs: vec![
            ("Damage: 70, Slash".into(), false, 9),
            ("Value: 1,200".into(), false, 0),
            ("Spells: Blood Drinker VII".into(), false, 7),
        ],
        pieces: vec![vec![
            ("Spells: ".into(), 0),
            ("Blood Drinker VII".into(), 7),
        ]],
        ..Examined::default()
    });
    let drawn = |h: &Harness, rgb: u32| {
        h.list
            .quads
            .iter()
            .filter(|q| q.tex.is_some() && q.colour & 0x00FF_FFFF == rgb)
            .count()
    };
    let glyphs = |h: &Harness| h.list.quads.iter().filter(|q| q.tex.is_some()).count();
    for _ in 0..30 {
        h.frame(&state);
    }
    state.examine_opened = false;
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Examine));
    assert!(
        drawn(&h, LEGENDARY) > 0 && drawn(&h, SUPERIOR) > 0,
        "on by default"
    );
    let all = glyphs(&h);
    h.ui.options.rarity_colours = false;
    h.frame(&state);
    assert_eq!((drawn(&h, LEGENDARY), drawn(&h, SUPERIOR)), (0, 0));
    assert_eq!(glyphs(&h), all, "the same glyphs, plain");
    h.ui.options.rarity_colours = true;
    h.frame(&state);
    assert!(drawn(&h, LEGENDARY) > 0 && drawn(&h, SUPERIOR) > 0);
}

/// The examine window on a Drudge Charm at the 1999 launch, the player near Holtburg.
fn examining_a_charm(h: &mut Harness) -> GameState {
    use pyreal_horizon::ui::game::{ExaminePane, Examined, Item};
    let mut state = selecting(0x8000_0001);
    state.era_id = pyreal_primitives::EraId::Launch;
    state.here = Some((42.1, 33.6));
    state.examine_opened = true;
    state.examined = Some(Examined {
        id: ObjectId(0x8000_0001),
        pane: ExaminePane::Item,
        title: "Drudge Charm".into(),
        look: Some(Item {
            id: ObjectId(0x8000_0001),
            name: "Drudge Charm".into(),
            wcid: 3669,
            ..Item::default()
        }),
        ..Examined::default()
    });
    h.frame(&state);
    state.examine_opened = false;
    for _ in 0..500 {
        h.frame(&state);
        if !h.ui.windows.taker_links.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    state
}

#[test]
fn a_click_on_who_takes_the_item_sets_a_waypoint_to_the_nearest_of_them() {
    let mut h = Harness::with_built_in_art();
    let state = examining_a_charm(&mut h);
    let links = h.ui.windows.taker_links.clone();
    let named = |n: &str| links.iter().find(|(_, w)| w.name.as_deref() == Some(n));
    let (r, way) = named("Hardunna").expect("a link").clone();
    assert!(named("Lou Ka").is_some());
    assert!(h.ui.windows.waypoints.active.is_none());
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.frame(&state);
    let (title, says) = h.ui.windows.tip().expect("a tooltip");
    assert!(title.starts_with("Hardunna at "), "{title}");
    assert_eq!(says[..], ["Click to set a waypoint here."]);
    super::common::click_rect(&mut h, &state, r);
    assert_eq!(h.ui.windows.waypoints.active, Some(way));
    let (_, says) = h.ui.windows.tip().expect("a tooltip");
    assert_eq!(says[..], ["This is your waypoint."]);
}

#[test]
fn who_takes_the_item_is_no_link_in_exploration_mode() {
    let mut h = Harness::with_built_in_art();
    let mut state = examining_a_charm(&mut h);
    assert!(!h.ui.windows.taker_links.is_empty());
    state.explore = Some(pyreal_client_runtime::explore::ExploreView::default());
    h.frame(&state);
    assert!(h.ui.windows.taker_links.is_empty());
}
