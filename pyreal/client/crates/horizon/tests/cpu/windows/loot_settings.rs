//! The settings under Auto-Loot's and Auto-Sell's rows: the profile picker with None for the
//! Keep marks only, the range, each switch, the profile's rules read out, what Auto-Sell sells,
//! when it goes and its restock list. Each control asks once with the setting as it now stands;
//! where the world does not allow the feature each is greyed, asks nothing and says the server's
//! words; and every line keeps to the text rules.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::automation::loot::{
    LOOT_SWITCHES, NO_PROFILE, NO_PROFILES, NO_RESTOCK, SELL_SWITCHES,
};
use pyreal_horizon::ui::panels::automation::{
    AutomationRequest, LootAsk, LootView, RuleLine, SellAsk, SellView, Tab,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_plugin_api::{BotFeature, BotRule};

use super::automation::{breaks_text_rules, click_rect, ruled, texts};
use crate::Harness;

fn loot_view() -> LootView {
    LootView {
        profiles: vec!["Loot.utl".into(), "Rares.utl".into()],
        profile: Some("Loot.utl".into()),
        fellows: false,
        chests: true,
        salvage: true,
        combine_bags: true,
        tidy: false,
        keep_unlearned: true,
        viii_components: true,
        range: 20,
        rules: vec![
            RuleLine {
                name: "Valuable".into(),
                action: "Keep".into(),
                conditions: vec!["its value at least 5000".into()],
            },
            RuleLine {
                name: "Melee salvage".into(),
                action: "Salvage".into(),
                conditions: vec!["its class is melee weapon".into()],
            },
            RuleLine {
                name: "Scrolls".into(),
                action: "Keep up to 5".into(),
                conditions: Vec::new(),
            },
        ],
    }
}

fn sell_view() -> SellView {
    SellView {
        junk: true,
        profile: false,
        free_slots: 2,
        restock: vec![("Mana Scarab".into(), 10), ("Healing Kit".into(), 1)],
    }
}

/// The Play Assistance tab with both rows' settings, on the world `state`.
fn showing(state: &GameState, loot: LootView, sell: SellView) -> Harness {
    let mut h = super::automation::opened(state, Tab::PlayAssistance);
    h.ui.windows.automation.view.loot = Some(loot);
    h.ui.windows.automation.view.sell = Some(sell);
    h.move_to(0.0, 0.0);
    h.frame(state);
    h.frame(state);
    h
}

fn allowed() -> GameState {
    ruled(&[
        (BotFeature::Loot, BotRule::Allow),
        (BotFeature::VendorTrip, BotRule::Allow),
    ])
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .automation
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", h.ui.windows.automation.controls))
        .1
}

/// Scroll the tab until `label` stands inside the window, clear of its edges.
fn into_view(h: &mut Harness, state: &GameState, label: &str) -> Rect {
    let w =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Automation)
            .map(|(_, r)| r)
            .expect("open");
    for _ in 0..80 {
        let r = control(h, label);
        let wheel = if r.bottom() > w.bottom() - 60.0 {
            -1.0
        } else if r.y < w.y + 110.0 {
            1.0
        } else {
            return r;
        };
        h.move_to(w.x + w.w / 2.0, w.y + w.h / 2.0);
        h.input.wheel = wheel;
        h.frame(state);
        h.frame(state);
    }
    panic!("{label} never came into view");
}

/// Click `label` after scrolling to it; the game's requests.
fn press(h: &mut Harness, state: &GameState, label: &str) -> Vec<UiRequest> {
    let r = into_view(h, state, label);
    click_rect(h, state, r)
}

/// Click the right arrow, or the left, of the stepper `label`.
fn step(h: &mut Harness, state: &GameState, label: &str, right: bool) {
    let r = into_view(h, state, label);
    let x = if right { r.right() - 6.0 } else { r.x + 6.0 };
    click_rect(
        h,
        state,
        Rect::new(x - 2.0, r.y + r.h / 2.0 - 2.0, 4.0, 4.0),
    );
}

fn asked(h: &mut Harness) -> Vec<AutomationRequest> {
    h.ui.windows.automation.take_requests()
}

#[test]
fn the_profile_picker_steps_through_the_folders_profiles_and_none_for_the_keep_marks() {
    let state = allowed();
    let mut h = showing(&state, loot_view(), sell_view());
    assert!(
        texts(&h).contains(&"Loot.utl".to_owned()),
        "{:?}",
        texts(&h)
    );
    step(&mut h, &state, "loot profile", true);
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Loot(LootAsk::Profile(Some(
            "Rares.utl".into()
        )))]
    );
    // Past the last profile it comes round to None: the Keep marks only.
    step(&mut h, &state, "loot profile", true);
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Loot(LootAsk::Profile(None))]
    );
    assert!(texts(&h).contains(&NO_PROFILE.to_owned()));
    step(&mut h, &state, "loot profile", false);
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Loot(LootAsk::Profile(Some(
            "Rares.utl".into()
        )))]
    );
    // A folder with no profiles says how to bring one in.
    let mut h = showing(
        &state,
        LootView {
            profiles: Vec::new(),
            profile: None,
            rules: Vec::new(),
            ..loot_view()
        },
        sell_view(),
    );
    let t = texts(&h);
    assert!(t.contains(&NO_PROFILES.to_owned()) && t.contains(&NO_PROFILE.to_owned()));
    step(&mut h, &state, "loot profile", true);
    assert!(asked(&mut h).is_empty(), "one choice, nothing to change");
}

#[test]
fn the_range_and_each_auto_loot_switch_ask_once_with_the_setting_as_it_now_stands() {
    let state = allowed();
    let mut h = showing(&state, loot_view(), sell_view());
    step(&mut h, &state, "loot range", true);
    assert_eq!(asked(&mut h), [AutomationRequest::Loot(LootAsk::Range(25))]);
    step(&mut h, &state, "loot range", false);
    step(&mut h, &state, "loot range", false);
    assert_eq!(
        asked(&mut h),
        [
            AutomationRequest::Loot(LootAsk::Range(20)),
            AutomationRequest::Loot(LootAsk::Range(15)),
        ]
    );
    let was = [false, true, true, true, false, true, true];
    for ((name, _, _), on) in LOOT_SWITCHES.iter().zip(was) {
        press(&mut h, &state, name);
        let want = match *name {
            "loot fellows" => LootAsk::Fellows(!on),
            "loot chests" => LootAsk::Chests(!on),
            "loot salvage" => LootAsk::Salvage(!on),
            "loot combine bags" => LootAsk::CombineBags(!on),
            "loot tidy" => LootAsk::Tidy(!on),
            "loot unlearned scrolls" => LootAsk::KeepUnlearned(!on),
            _ => LootAsk::ViiiComponents(!on),
        };
        assert_eq!(asked(&mut h), [AutomationRequest::Loot(want)], "{name}");
    }
    let v = h.ui.windows.automation.view.loot.clone().expect("the view");
    assert!(v.fellows && !v.chests && !v.salvage && !v.combine_bags && v.tidy);
    assert!(!v.keep_unlearned && !v.viii_components);
}

#[test]
fn show_rules_reads_out_the_profiles_rules_in_order_and_asks_nothing() {
    let state = allowed();
    let mut h = showing(&state, loot_view(), sell_view());
    assert!(!texts(&h).contains(&"Valuable: Keep.".to_owned()));
    press(&mut h, &state, "loot rules");
    h.frame(&state);
    let t = texts(&h);
    let lines = [
        "The rules of Loot.utl, first to last. The first rule an item meets decides it.",
        "Valuable: Keep.",
        "Its value at least 5000.",
        "Melee salvage: Salvage.",
        "Its class is melee weapon.",
        "Scrolls: Keep up to 5.",
        "Any item.",
    ];
    let at: Vec<usize> = lines
        .iter()
        .map(|l| {
            t.iter()
                .position(|x| x == l)
                .unwrap_or_else(|| panic!("{l} in {t:#?}"))
        })
        .collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "in order: {at:?}");
    assert!(asked(&mut h).is_empty());
    press(&mut h, &state, "loot rules");
    h.frame(&state);
    assert!(!texts(&h).contains(&"Valuable: Keep.".to_owned()));
}

#[test]
fn what_auto_sell_sells_and_when_it_goes_ask_once() {
    let state = allowed();
    let mut h = showing(&state, loot_view(), sell_view());
    press(&mut h, &state, SELL_SWITCHES[0].0);
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Sell(SellAsk::Junk(false))]
    );
    press(&mut h, &state, SELL_SWITCHES[1].0);
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Sell(SellAsk::Profile(true))]
    );
    assert!(texts(&h).contains(&"When 2 slots are free".to_owned()));
    step(&mut h, &state, "sell free slots", true);
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Sell(SellAsk::FreeSlots(3))]
    );
    for _ in 0..3 {
        step(&mut h, &state, "sell free slots", false);
    }
    assert_eq!(
        asked(&mut h),
        [
            AutomationRequest::Sell(SellAsk::FreeSlots(2)),
            AutomationRequest::Sell(SellAsk::FreeSlots(1)),
            AutomationRequest::Sell(SellAsk::FreeSlots(0)),
        ]
    );
    assert!(texts(&h).contains(&"When the pack is full".to_owned()));
}

#[test]
fn the_restock_list_adds_a_ware_by_name_steps_its_count_and_removes_it() {
    let state = allowed();
    let mut h = showing(&state, loot_view(), sell_view());
    let restock = |name: &str, count: u32| {
        AutomationRequest::Sell(SellAsk::Restock {
            name: name.into(),
            count,
        })
    };
    // The count steps along its ladder, and the view follows at once.
    step(&mut h, &state, "restock count Mana Scarab", true);
    step(&mut h, &state, "restock count Mana Scarab", true);
    assert_eq!(
        asked(&mut h),
        [restock("Mana Scarab", 15), restock("Mana Scarab", 20)]
    );
    step(&mut h, &state, "restock count Mana Scarab", false);
    assert_eq!(asked(&mut h), [restock("Mana Scarab", 15)]);
    // A count of one goes no lower.
    step(&mut h, &state, "restock count Healing Kit", false);
    assert!(asked(&mut h).is_empty());
    press(&mut h, &state, "restock remove Healing Kit");
    assert_eq!(asked(&mut h), [restock("Healing Kit", 0)]);
    assert!(!texts(&h).contains(&"Healing Kit".to_owned()));
    // Add stays greyed until a name is typed; Add or Enter adds it at ten.
    press(&mut h, &state, "restock add");
    assert!(asked(&mut h).is_empty());
    press(&mut h, &state, "restock name");
    h.input.chars.extend("Prismatic Taper".chars());
    h.frame(&state);
    press(&mut h, &state, "restock add");
    assert_eq!(asked(&mut h), [restock("Prismatic Taper", 10)]);
    assert!(h.ui.windows.automation.restock_name.is_empty());
    press(&mut h, &state, "restock name");
    h.input.chars.extend("Scarab of Lead".chars());
    h.frame(&state);
    h.input.keys.push(vk::ENTER);
    h.frame(&state);
    assert_eq!(asked(&mut h), [restock("Scarab of Lead", 10)]);
    h.frame(&state);
    let t = texts(&h);
    for w in ["Mana Scarab", "Prismatic Taper", "Scarab of Lead"] {
        assert!(t.contains(&w.to_owned()), "{w} in {t:?}");
    }
    // An empty list says how to fill it.
    let mut h = showing(
        &state,
        loot_view(),
        SellView {
            restock: Vec::new(),
            ..sell_view()
        },
    );
    h.frame(&state);
    assert!(texts(&h).contains(&NO_RESTOCK.to_owned()));
}

/// Every control of both rows.
fn every_control(h: &Harness) -> Vec<String> {
    h.ui.windows
        .automation
        .controls
        .iter()
        .map(|(l, _)| l.clone())
        .filter(|l| l.starts_with("loot ") || l.starts_with("sell ") || l.starts_with("restock "))
        .collect()
}

#[test]
fn where_the_world_refuses_them_every_control_is_greyed_asks_nothing_and_says_the_servers_words() {
    let state = ruled(&[
        (BotFeature::Loot, BotRule::Deny),
        (BotFeature::VendorTrip, BotRule::Deny),
    ]);
    let mut h = showing(&state, loot_view(), sell_view());
    // Reading the profile's rules changes nothing, so it stays.
    let controls: Vec<String> = every_control(&h)
        .into_iter()
        .filter(|l| l != "loot rules")
        .collect();
    assert!(controls.len() >= 13, "{controls:?}");
    for label in &controls {
        let feature = if label.starts_with("loot ") {
            BotFeature::Loot
        } else {
            BotFeature::VendorTrip
        };
        let sentence = format!("This server does not allow {}.", feature.name());
        let r = into_view(&mut h, &state, label);
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.frame(&state);
        let tip = h.ui.windows.tip().cloned().unwrap_or_default();
        assert!(
            tip.1.first() == Some(&sentence)
                && tip.1.iter().any(|l| l.starts_with("Thistledown says: ")),
            "{label}: {tip:?}"
        );
        // The left end too, where a stepper's arrow would be.
        let requests = click_rect(
            &mut h,
            &state,
            Rect::new(r.x + 4.0, r.y + r.h / 2.0 - 2.0, 4.0, 4.0),
        );
        assert!(asked(&mut h).is_empty(), "{label} asked");
        assert!(
            matches!(&requests[..], [UiRequest::DisplayChatText { text, .. }] if *text == sentence),
            "{label}: {requests:?}"
        );
    }
    // Nothing typed reaches the name box.
    press(&mut h, &state, "restock name");
    h.input.chars.extend("Taper".chars());
    h.frame(&state);
    assert!(h.ui.windows.automation.restock_name.is_empty());
    // Allowed, the same controls ask.
    let state = allowed();
    let mut h = showing(&state, loot_view(), sell_view());
    press(&mut h, &state, "loot fellows");
    assert_eq!(
        asked(&mut h),
        [AutomationRequest::Loot(LootAsk::Fellows(true))]
    );
}

#[test]
fn every_line_and_tooltip_of_both_rows_settings_follows_the_text_rules() {
    let mut all = Vec::new();
    for state in [
        allowed(),
        ruled(&[
            (BotFeature::Loot, BotRule::Deny),
            (BotFeature::VendorTrip, BotRule::Attended),
        ]),
    ] {
        for (loot, sell) in [
            (loot_view(), sell_view()),
            (
                LootView {
                    profiles: Vec::new(),
                    profile: None,
                    rules: Vec::new(),
                    ..loot_view()
                },
                SellView {
                    restock: Vec::new(),
                    free_slots: 0,
                    ..sell_view()
                },
            ),
        ] {
            let mut h = showing(&state, loot, sell);
            if h.ui
                .windows
                .automation
                .controls
                .iter()
                .any(|(l, _)| l == "loot rules")
            {
                press(&mut h, &state, "loot rules");
                h.frame(&state);
            }
            all.extend(texts(&h));
            for label in every_control(&h) {
                let r = into_view(&mut h, &state, &label);
                h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
                h.frame(&state);
                h.frame(&state);
                all.extend(texts(&h));
            }
        }
    }
    assert!(
        all.iter().any(|l| l == "Valuable: Keep."),
        "the rules were read"
    );
    for l in &all {
        assert!(
            breaks_text_rules(l).is_none(),
            "{l:?}: {:?}",
            breaks_text_rules(l)
        );
    }
}
