//! The world's services follow the game: the housing window opens with a deed's house profile
//! and pays through the game's lists and question, the Game Center follows the chess game and
//! moves on a press, the barber opens with its start notice, and what the world's era lacks is
//! not offered.

use pyreal_client_contract::panels::slumlord::{
    HouseOp, PaymentAction, PaymentItem, PaymentListsView,
};
use pyreal_client_contract::view::{BarberView, MiniGameView, SlumlordPayment, SlumlordView};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::{EraFeatures, ObjectId};

use crate::Harness;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    }
}

/// The game's deed offering an unowned cottage, its price on the list and paid in full.
fn at_a_deed() -> GameState {
    let mut state = in_world();
    let w = &mut state.world_services;
    w.features = EraFeatures::ALL;
    w.payments = PaymentListsView {
        op: HouseOp::Buy,
        buy: vec![PaymentItem {
            id: ObjectId(0x5000_0010),
            wcid: 273,
            amount: 1,
            trade_note_value: None,
        }],
        buy_payment: SlumlordPayment {
            requirements: "1 Pyreal".into(),
            paid_in_full: true,
        },
        visible: true,
        ..PaymentListsView::default()
    };
    w.slumlord = Some(SlumlordView {
        slumlord: ObjectId(0x7000_0001),
        house_type: 1,
        ..SlumlordView::default()
    });
    w.slumlord_notices = 1;
    state
}

fn click(h: &mut Harness, x: f32, y: f32, state: &GameState) -> pyreal_horizon::ui::Outcome {
    h.move_to(x, y);
    h.press();
    let out = h.frame(state);
    h.release();
    let rest = h.frame(state);
    let mut all = out;
    all.requests.extend(rest.requests);
    all
}

#[test]
fn a_deed_s_profile_opens_the_housing_window_and_a_purchase_is_asked_then_paid() {
    let mut h = Harness::new(Default::default());
    let state = at_a_deed();
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Maintenance));
    // Buy: the body is the window's (700, 260) less its frame; the button sits at its lower right.
    let out = click(&mut h, 1093.0, 526.0, &state);
    assert!(
        out.requests
            .contains(&UiRequest::HousePaymentConfirmation { rent: false }),
        "{:?}",
        out.requests
    );
    // A second press while the question is up asks nothing more.
    let again = click(&mut h, 1093.0, 526.0, &state);
    assert!(!again
        .requests
        .contains(&UiRequest::HousePaymentConfirmation { rent: false }));
    h.ui.windows.world.answers.push((false, Some(true)));
    let out = h.frame(&state);
    assert!(
        out.requests
            .contains(&UiRequest::PaymentList(PaymentAction::Submit)),
        "{:?}",
        out.requests
    );
}

#[test]
fn a_no_to_the_purchase_question_closes_the_lists() {
    let mut h = Harness::new(Default::default());
    let state = at_a_deed();
    h.frame(&state);
    h.ui.windows.world.answers.push((false, Some(false)));
    let out = h.frame(&state);
    assert!(out
        .requests
        .contains(&UiRequest::PaymentList(PaymentAction::Close)));
    assert!(!out
        .requests
        .contains(&UiRequest::PaymentList(PaymentAction::Submit)));
}

#[test]
fn closing_the_housing_window_closes_the_lists_and_stops_watching_the_deed() {
    let mut h = Harness::new(Default::default());
    let mut state = at_a_deed();
    h.frame(&state);
    h.ui.windows.close(WindowId::Maintenance);
    let out = h.frame(&state);
    assert!(out
        .requests
        .contains(&UiRequest::PaymentList(PaymentAction::Close)));
    assert!(out.requests.contains(&UiRequest::UnregisterSlumlordRange));
    // The game takes the lists down, and the window stays shut.
    state.world_services.payments.visible = false;
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Maintenance));
}

#[test]
fn the_game_center_follows_the_game_and_a_press_on_a_square_moves() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    let mut slots = [None; 64];
    slots[0] = Some(3);
    state.world_services.minigame = Some(MiniGameView {
        visible: true,
        team: 0,
        game: ObjectId(9),
        piece_slots: slots,
        ..MiniGameView::default()
    });
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::GameCenter));
    // The board's first square, in the window at (720, 140) less its frame.
    let out = click(&mut h, 760.0, 213.0, &state);
    assert!(
        out.requests.contains(&UiRequest::MiniGameBoardPress(0)),
        "{:?}",
        out.requests
    );
    let out = click(&mut h, 800.0, 597.0, &state);
    assert!(
        out.requests
            .contains(&UiRequest::MiniGameButton(0x1000_0175)),
        "{:?}",
        out.requests
    );
    state.world_services.minigame = Some(MiniGameView::default());
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::GameCenter));
}

#[test]
fn the_barber_opens_with_its_start_and_closing_it_sends_nothing() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    state.world_services.barber = Some(BarberView {
        generation: 1,
        heritage: 1,
        gender: 1,
        ..BarberView::default()
    });
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Barber));
    h.ui.windows.close(WindowId::Barber);
    let out = h.frame(&state);
    assert!(
        !out.requests
            .iter()
            .any(|r| matches!(r, UiRequest::BarberFinish(_))),
        "{:?}",
        out.requests
    );
    assert!(!h.ui.windows.is_open(WindowId::Barber));
    // The same notice does not open it again; a new one does.
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Barber));
    state.world_services.barber = Some(BarberView {
        generation: 2,
        heritage: 1,
        gender: 1,
        ..BarberView::default()
    });
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Barber));
}

#[test]
fn a_world_without_housing_or_chess_offers_neither_window() {
    let mut h = Harness::new(Default::default());
    let mut state = in_world();
    state.world_services.features = EraFeatures::ALL;
    h.frame(&state);
    assert!(h.ui.windows.offers(WindowId::House));
    state.world_services.features.housing = false;
    state.world_services.features.chess = false;
    h.frame(&state);
    assert!(!h.ui.windows.offers(WindowId::House));
    assert!(!h.ui.windows.offers(WindowId::GameCenter));
    assert!(h.ui.windows.offers(WindowId::Map));
}

/// Everything on but what `off` takes away.
fn without(off: fn(&mut EraFeatures)) -> GameState {
    let mut state = in_world();
    state.world_services.features = EraFeatures::ALL;
    off(&mut state.world_services.features);
    state
}

/// A window of a system the world lacks stays shut through the one place that opens windows:
/// directly, by its key, and from the game's own notice. One open as the system goes closes.
#[test]
fn a_window_of_a_system_the_world_lacks_stays_shut_whatever_asks() {
    let mut h = Harness::new(Default::default());
    let mut state = without(|f| {
        f.housing = false;
        f.apartments = false;
    });
    h.frame(&state);
    h.ui.windows.open(WindowId::House, 0.0);
    assert!(!h.ui.windows.is_open(WindowId::House), "asked directly");
    // The house key.
    h.input.actions.push(0x1000_0018);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::House), "by its key");
    // A deed's profile from the game.
    let mut deed = at_a_deed();
    deed.world_services.features.housing = false;
    deed.world_services.features.apartments = false;
    h.frame(&deed);
    assert!(!h.ui.windows.is_open(WindowId::Maintenance), "by the game");

    state.world_services.features = EraFeatures::ALL;
    h.frame(&state);
    h.ui.windows.open(WindowId::House, 0.0);
    assert!(h.ui.windows.is_open(WindowId::House));
    state.world_services.features.housing = false;
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::House), "closes as it goes");
}

/// The trade the game holds open on a world without trade opens no window and sends no close,
/// frame after frame; the same for the salvage list.
#[test]
fn a_refused_trade_or_salvage_window_does_not_answer_the_game_every_frame() {
    use pyreal_client_contract::panels::salvage::SalvageAction;
    let mut h = Harness::new(Default::default());
    let mut state = without(|f| {
        f.trade = false;
        f.tinkering = false;
    });
    state.trade = Some(pyreal_client_contract::view::TradeView {
        open: true,
        ..Default::default()
    });
    state.salvage = Some(Default::default());
    for _ in 0..4 {
        let out = h.frame(&state);
        assert!(!out.requests.contains(&UiRequest::TradeClose));
        assert!(!out
            .requests
            .contains(&UiRequest::SalvageList(SalvageAction::Close)));
        assert!(!h.ui.windows.is_open(WindowId::Trade));
        assert!(!h.ui.windows.is_open(WindowId::Salvage));
    }
}

/// The journal's key opens the Journal in every world, the notebook being the client's own; the
/// contract key follows the contracts.
#[test]
fn the_journal_key_opens_it_everywhere_and_the_contract_key_follows_the_contracts() {
    const JOURNAL: u32 = 0x1000_0128;
    const CONTRACTS: u32 = 0x1000_012E;
    for (state, key, opens) in [
        (without(|f| f.journal = false), JOURNAL, true),
        (without(|f| f.journal = false), CONTRACTS, true),
        (without(|f| f.contracts = false), CONTRACTS, false),
        (without(|f| f.contracts = false), JOURNAL, true),
    ] {
        let mut h = Harness::new(Default::default());
        h.frame(&state);
        h.input.actions.push(key);
        h.frame(&state);
        assert_eq!(h.ui.windows.is_open(WindowId::Journal), opens, "{key:x}");
    }
}

/// The notebook is the client's own, so every world has it; the contracts come first where the
/// world has them.
#[test]
fn the_journal_window_has_the_notebook_in_every_world() {
    use pyreal_client_contract::journal::JournalAction;
    let shows_notebook = |state: &GameState| {
        let mut h = Harness::new(Default::default());
        h.frame(state);
        h.ui.windows.open(WindowId::Journal, 0.0);
        h.frame(state)
            .requests
            .contains(&UiRequest::Journal(JournalAction::Visibility(true)))
    };
    assert!(
        shows_notebook(&without(|f| {
            f.contracts = false;
            f.journal = false;
        })),
        "the notebook is the first page there is"
    );
    assert!(!shows_notebook(&without(|_| {})), "the contracts first");
}

/// The Allegiance window's Swear button, at a layout scale of one.
fn swear_button() -> (f32, f32) {
    let ((w, h), (x, y)) = WindowId::Allegiance.geometry();
    let (bx, bw) = (x + 12.0, w - 24.0);
    let foot = y + h - 10.0 - 30.0;
    (bx + (bw - 12.0) / 6.0, foot + 14.0)
}

/// The Swear button follows the shared rule the other two interfaces read, not only the selection:
/// a player the rule refuses (short of the experience an oath costs) is no one to swear to.
#[test]
fn the_swear_button_follows_the_shared_rule_for_whom_the_character_may_swear_to() {
    use pyreal_horizon::ui::game::{Relation, Target};
    let someone = ObjectId(0x5000_0002);
    let at = |swear_target| {
        let mut state = in_world();
        state.target = Some(Target {
            id: someone,
            name: "Someone".into(),
            label: String::new(),
            relation: Relation::Player,
            health: None,
            level: None,
            icon: None,
            look: None,
            loot: None,
        });
        state.swear_target = swear_target;
        let mut h = Harness::new(Default::default());
        h.frame(&state);
        h.ui.windows.open(WindowId::Allegiance, 0.0);
        h.frame(&state);
        let (x, y) = swear_button();
        h.move_to(x, y);
        h.press();
        let out = h.frame(&state);
        h.release();
        out.allegiance_question
    };
    assert_eq!(at(None), None, "short of experience, the button is off");
    let asked = at(Some(someone)).expect("asked");
    assert_eq!(asked.1, someone);
}

/// A world without open fellowships has no Open button: the buttons after it close up, and its
/// place is Quit's.
#[test]
fn the_fellowship_window_has_an_open_button_only_with_open_fellowships() {
    use pyreal_client_contract::view::{FellowEntry, FellowshipView};
    let me = ObjectId(0x5000_0001);
    let press_fourth_button = |fellowship_open: bool| {
        let mut state = without(|_| {});
        state.era = Some(EraFeatures {
            fellowship_open,
            ..EraFeatures::ALL
        });
        state.player_id = Some(me);
        state.fellowship_view = Some(FellowshipView {
            leader: me,
            members: vec![FellowEntry {
                id: me,
                ..FellowEntry::default()
            }],
            ..FellowshipView::default()
        });
        let mut h = Harness::new(Default::default());
        h.frame(&state);
        h.ui.windows.open(WindowId::Social, 0.0);
        h.frame(&state);
        let ((w, height), (x, y)) = WindowId::Social.geometry();
        let bw = (w - 24.0 - 30.0) / 6.0;
        let foot = y + height - 10.0 - 30.0;
        h.move_to(x + 12.0 + 3.0 * (bw + 6.0) + bw / 2.0, foot + 14.0);
        h.press();
        let mut asked = h.frame(&state).requests;
        h.release();
        asked.extend(h.frame(&state).requests);
        asked
    };
    assert!(press_fourth_button(true).contains(&UiRequest::FellowshipToggleOpenness));
    let without_it = press_fourth_button(false);
    assert!(!without_it.contains(&UiRequest::FellowshipToggleOpenness));
    assert!(without_it.contains(&UiRequest::FellowshipQuit { disband: false }));
}

/// The leader of a fellowship with an AI Player in it sets its mode with `@aifellow` and gives it
/// orders by tell; its current mode's button does nothing; a member who does not lead has neither.
#[test]
fn the_fellowship_s_leader_sets_an_ai_fellow_s_mode_and_gives_it_orders() {
    use pyreal_client_contract::view::{AiFellowView, FellowEntry, FellowshipView};
    let me = ObjectId(0x5000_0001);
    let aerin = ObjectId(0x5000_0002);
    let state_led_by = |leader: ObjectId| {
        let mut state = without(|_| {});
        state.era = Some(EraFeatures::ALL);
        state.player_id = Some(me);
        state.fellowship_view = Some(FellowshipView {
            leader,
            members: [me, aerin]
                .into_iter()
                .map(|id| FellowEntry {
                    id,
                    ..FellowEntry::default()
                })
                .collect(),
            ..FellowshipView::default()
        });
        state.ai_fellows = vec![AiFellowView {
            id: aerin,
            name: "~Aerin".into(),
            mode: "heal".into(),
            in_fellowship: true,
        }];
        state
    };
    let ((w, height), (x, y)) = WindowId::Social.geometry();
    let foot = y + height - 10.0 - 30.0;
    let (left, room) = (x + 12.0 + 60.0, w - 24.0 - 60.0);
    let mode_at = |i: f32| {
        let bw = (room - 16.0) / 5.0;
        (left + i * (bw + 4.0) + bw / 2.0, foot - 125.0)
    };
    let order_at = |i: f32| {
        let bw = (room - 12.0) / 4.0;
        (left + i * (bw + 4.0) + bw / 2.0, foot - 95.0)
    };
    let press = |state: &GameState, (px, py): (f32, f32)| {
        let mut h = Harness::new(Default::default());
        h.frame(state);
        h.ui.windows.open(WindowId::Social, 0.0);
        h.frame(state);
        h.move_to(px, py);
        h.frame(state);
        click(&mut h, px, py, state).requests
    };
    let led = state_led_by(me);
    assert!(
        press(&led, mode_at(2.0)).contains(&UiRequest::ChatLineOnBehalf {
            text: "@aifellow 0x50000002 assist".into(),
            window: 0,
        })
    );
    let heal = press(&led, mode_at(3.0));
    assert!(
        !heal
            .iter()
            .any(|r| matches!(r, UiRequest::ChatLineOnBehalf { .. })),
        "already healing: {heal:?}"
    );
    assert!(press(&led, order_at(1.0)).contains(&UiRequest::Tell {
        target: aerin,
        text: "follow".into(),
    }));
    let not_led = state_led_by(aerin);
    for at in [mode_at(2.0), order_at(1.0)] {
        let asked = press(&not_led, at);
        assert!(
            !asked.iter().any(|r| matches!(
                r,
                UiRequest::ChatLineOnBehalf { .. } | UiRequest::Tell { .. }
            )),
            "a member who does not lead has no controls: {asked:?}"
        );
    }
}

/// A player in no fellowship sets the mode of an AI Player following them and gives it orders.
#[test]
fn a_player_in_no_fellowship_commands_the_ai_player_following_them() {
    use pyreal_client_contract::view::AiFellowView;
    let tamsin = ObjectId(0x5000_0003);
    let mut state = without(|_| {});
    state.era = Some(EraFeatures::ALL);
    state.player_id = Some(ObjectId(0x5000_0001));
    state.ai_fellows = vec![AiFellowView {
        id: tamsin,
        name: "~Tamsin".into(),
        mode: "defensive".into(),
        in_fellowship: false,
    }];
    let ((w, height), (x, y)) = WindowId::Social.geometry();
    let foot = y + height - 10.0 - 30.0;
    let (left, room) = (x + 12.0 + 60.0, w - 24.0 - 60.0);
    let press = |(px, py): (f32, f32)| {
        let mut h = Harness::new(Default::default());
        h.frame(&state);
        h.ui.windows.open(WindowId::Social, 0.0);
        h.frame(&state);
        h.move_to(px, py);
        h.frame(&state);
        click(&mut h, px, py, &state).requests
    };
    let bw = (room - 16.0) / 5.0;
    assert!(
        press((left + bw / 2.0, foot - 47.0)).contains(&UiRequest::ChatLineOnBehalf {
            text: "@aifellow 0x50000003 aggressive".into(),
            window: 0,
        })
    );
    let bw = (room - 12.0) / 4.0;
    assert!(
        press((left + 2.0 * (bw + 4.0) + bw / 2.0, foot - 17.0)).contains(&UiRequest::Tell {
            target: tamsin,
            text: "stay".into(),
        })
    );
}

/// A fellowship is full at its server's limit: retail's nine, and twenty on DreamWeave.
#[test]
fn a_fellowship_of_nine_recruits_on_dreamweave_and_is_full_on_another_server() {
    use pyreal_client_contract::view::{FellowEntry, FellowshipView};
    use pyreal_horizon::ui::game::{Relation, Target};
    let me = ObjectId(0x5000_0001);
    let stranger = ObjectId(0x5000_0900);
    let ((w, height), (x, y)) = WindowId::Social.geometry();
    let bw = (w - 24.0 - 30.0) / 6.0;
    let foot = y + height - 10.0 - 30.0;
    let recruits = |server: Option<&str>, count: u32| {
        let mut state = without(|_| {});
        state.era = Some(EraFeatures::ALL);
        state.server_id = server.map(Into::into);
        state.player_id = Some(me);
        state.fellowship_view = Some(FellowshipView {
            leader: me,
            members: (0..count)
                .map(|i| FellowEntry {
                    id: ObjectId(me.0 + i),
                    name: format!("Fellow {i}"),
                    ..FellowEntry::default()
                })
                .collect(),
            ..FellowshipView::default()
        });
        state.target = Some(Target {
            id: stranger,
            name: "Stranger".into(),
            label: String::new(),
            relation: Relation::Player,
            health: None,
            level: None,
            icon: None,
            look: None,
            loot: None,
        });
        let mut h = Harness::new(Default::default());
        h.frame(&state);
        h.ui.windows.open(WindowId::Social, 0.0);
        h.frame(&state);
        click(&mut h, x + 12.0 + bw / 2.0, foot + 14.0, &state)
            .requests
            .contains(&UiRequest::FellowshipRecruit { target: stranger })
    };
    assert!(recruits(None, 8), "retail's ninth");
    assert!(!recruits(None, 9), "retail's nine is full");
    assert!(recruits(Some("dreamweave"), 9));
    assert!(recruits(Some("dreamweave"), 19));
    assert!(!recruits(Some("dreamweave"), 20), "the server's twenty");
    // A limit the live server may have changed is left to the server.
    for server in ["infinite-leaftide", "conquest", "hollowtide", "jawntide"] {
        assert!(recruits(Some(server), 20), "{server}");
    }
}

/// A full fellowship's rows keep to the list above the options: Quit, the options and the ground
/// under the window take their own presses, never a member's.
#[test]
fn nine_fellows_keep_to_their_list_and_leave_the_options_and_buttons_their_presses() {
    use pyreal_client_contract::view::{FellowEntry, FellowshipView};
    let me = ObjectId(0x5000_0001);
    let mut state = without(|_| {});
    state.era = Some(EraFeatures::ALL);
    state.player_id = Some(me);
    state.fellowship_view = Some(FellowshipView {
        leader: me,
        members: (0..9)
            .map(|i| FellowEntry {
                id: ObjectId(me.0 + i),
                name: format!("Fellow {i}"),
                ..FellowEntry::default()
            })
            .collect(),
        ..FellowshipView::default()
    });
    let ((w, height), (x, y)) = WindowId::Social.geometry();
    let bw = (w - 24.0 - 30.0) / 6.0;
    let foot = y + height - 10.0 - 30.0;
    let press = |px: f32, py: f32| {
        let mut h = Harness::new(Default::default());
        h.frame(&state);
        h.ui.windows.open(WindowId::Social, 0.0);
        h.frame(&state);
        h.move_to(px, py);
        h.frame(&state);
        h.press();
        let mut asked = h.frame(&state).requests;
        h.release();
        asked.extend(h.frame(&state).requests);
        asked
    };
    let selects = |asked: &[UiRequest]| asked.iter().any(|r| matches!(r, UiRequest::Select(_)));
    let quit = press(x + 12.0 + 4.0 * (bw + 6.0) + bw / 2.0, foot + 14.0);
    assert!(!selects(&quit), "Quit selected a member: {quit:?}");
    assert!(quit.contains(&UiRequest::FellowshipQuit { disband: false }));
    let options = press(x + 40.0, foot - 40.0);
    assert!(
        !selects(&options),
        "the options selected a member: {options:?}"
    );
    let under = press(x + 40.0, y + height + 6.0);
    assert!(
        !selects(&under),
        "under the window selected a member: {under:?}"
    );
}

/// An open Allegiance window asks again every 30 seconds, so a world that answers asks and
/// pushes nothing after them still shows what the player has passed up since it opened.
#[test]
fn an_open_allegiance_window_asks_again_every_thirty_seconds() {
    use pyreal_horizon::ui::panels::ALLEGIANCE_REFRESH_SECONDS;
    let on = |r: &UiRequest| matches!(r, UiRequest::AllegianceUpdateRequest { on: true });
    let off = |r: &UiRequest| matches!(r, UiRequest::AllegianceUpdateRequest { on: false });
    let mut state = in_world();
    state.clock = 100.0;
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows.open(WindowId::Allegiance, 0.0);
    let opened = h.frame(&state).requests;
    assert_eq!(opened.iter().filter(|r| on(r)).count(), 1, "{opened:?}");
    state.clock += ALLEGIANCE_REFRESH_SECONDS - 1.0;
    let early = h.frame(&state).requests;
    assert!(!early.iter().any(on), "{early:?}");
    state.clock += 1.0;
    let again = h.frame(&state).requests;
    assert_eq!(again.iter().filter(|r| on(r)).count(), 1, "{again:?}");
    let next = h.frame(&state).requests;
    assert!(!next.iter().any(on), "{next:?}");
    // A clock that went back (a new session) asks at once rather than waiting.
    state.clock = 5.0;
    let reset = h.frame(&state).requests;
    assert_eq!(reset.iter().filter(|r| on(r)).count(), 1, "{reset:?}");
    h.ui.windows.close(WindowId::Allegiance);
    state.clock += 2.0 * ALLEGIANCE_REFRESH_SECONDS;
    let closed = h.frame(&state).requests;
    assert!(closed.iter().any(off), "{closed:?}");
    let later = h.frame(&state).requests;
    assert!(!later.iter().any(on) && !later.iter().any(off), "{later:?}");
}

/// The HUD's party bars are kept live while the character is in a fellowship, whatever window
/// is open; leaving the fellowship stops the updates, and with the bars hidden none are asked.
#[test]
fn the_party_bars_keep_the_fellowship_updates_on_while_in_a_fellowship() {
    use pyreal_horizon::ui::game::Vital;
    let on = |r: &UiRequest| matches!(r, UiRequest::FellowshipUpdateRequest { on: true });
    let off = |r: &UiRequest| matches!(r, UiRequest::FellowshipUpdateRequest { on: false });
    let mut state = in_world();
    state.fellowship = vec![(
        "Someone".into(),
        Vital::default(),
        Vital::default(),
        Vital::default(),
        true,
    )];
    let mut h = Harness::new(Default::default());
    let mut asked = h.frame(&state).requests;
    asked.extend(h.frame(&state).requests);
    assert_eq!(asked.iter().filter(|r| on(r)).count(), 1, "{asked:?}");
    state.fellowship.clear();
    let left = h.frame(&state).requests;
    assert!(left.iter().any(off), "{left:?}");

    let mut hidden = Harness::new(Default::default());
    hidden.ui.hud.retail_hidden.insert("party");
    state.fellowship = vec![(
        "Someone".into(),
        Vital::default(),
        Vital::default(),
        Vital::default(),
        true,
    )];
    let asked = hidden.frame(&state).requests;
    assert!(!asked.iter().any(on), "{asked:?}");
}
