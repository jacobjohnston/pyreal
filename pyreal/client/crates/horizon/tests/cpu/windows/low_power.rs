//! Low-Power Mode's card: drawn alone with the character, their vitals, what runs, the last tell,
//! the running feature's own rows and the client's use; the Low-Power switch kept for the
//! character; and every line held to the text rules.

use pyreal_client_runtime::monitor::Figures;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState, Vital};
use pyreal_horizon::ui::low_power::FOOT;
use pyreal_horizon::ui::panels::automation::{self, FeatureView, RunState};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_plugin_api::BotFeature;

use crate::Harness;

const WALL: u64 = 1_800_000_000;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Aldric".into(),
        address: "127.0.0.1:9000".into(),
        world: Some("Thistledown".into()),
        wall: WALL,
        coords: Some((42.1, 33.6)),
        health: Vital {
            current: 400,
            max: 400,
        },
        stamina: Vital {
            current: 336,
            max: 400,
        },
        mana: Vital {
            current: 252,
            max: 400,
        },
        ..GameState::default()
    }
}

/// The figures of a buff bot in Low-Power, as a recorded run gave them: 2% of a core, 610 MB, one
/// card a second, a tenth of normal play's power.
fn low_power_figures() -> Figures {
    Figures {
        cpu_now: 0.02,
        cpu_kept: 0.08,
        kept_secs: 600,
        memory: 610 << 20,
        frames: 1,
        watts: 0.24,
        estimated: false,
        normal_watts: Some(2.4),
        low_power: true,
    }
}

/// Aldric keeping on hunting in Low-Power, a tell from Kaelis this frame.
fn keep_hunting(h: &mut Harness) -> GameState {
    h.ui.windows.automation.view.features.insert(
        BotFeature::CombatUnattended,
        FeatureView {
            on: true,
            doing: Some("Hunting round the Holtburg Lifestone".into()),
            ..FeatureView::default()
        },
    );
    h.ui.low_power.rows = vec![
        ("Components".into(), "Enough for about 5 hours".into()),
        ("Note".into(), "This round is short of Hyssop.".into()),
    ];
    GameState {
        low_power_for: Some(60.0),
        monitor: Some(low_power_figures()),
        new_chat: vec![ChatLine {
            chat_type: 3,
            text: "Kaelis tells you, \"Strength VII please\"".into(),
            window: 0,
        }],
        ..in_world()
    }
}

/// The card's rectangle: the second quad, after the screen's dark ground.
fn card_rect(h: &Harness) -> Rect {
    h.list.quads[1].dst
}

/// The card shows the character where they stand, their three vitals, what Keep Hunting is doing,
/// the last tell, the feature's own rows and the client's CPU, memory and power, and says how to
/// see the world. Nothing else is drawn: no window, no HUD, no blur over a world.
#[test]
fn the_card_shows_the_character_what_runs_the_last_tell_and_the_clients_use_alone() {
    let mut h = Harness::with_built_in_art();
    let plain = in_world();
    h.frame(&plain);
    for id in [WindowId::Character, WindowId::Inventory, WindowId::Options] {
        h.ui.windows.open(id, 0.0);
    }
    h.frame(&plain);
    h.frame(&plain);
    assert!(h.ui.windows.is_open(WindowId::Options));
    let full = h.list.quads.len();

    let state = keep_hunting(&mut h);
    h.frame(&state);
    let texts = h.ui.low_power.texts.clone();
    for want in [
        "Low-Power Mode",
        "Aldric at 42.1N, 33.6E",
        BotFeature::CombatUnattended.name(),
        "Hunting round the Holtburg Lifestone",
        "Last tell",
        "Kaelis, just now",
        "Components",
        "Enough for about 5 hours",
        "Note",
        "This round is short of Hyssop.",
        "CPU",
        "2% of one core",
        "Memory",
        "610 MB",
        "Power",
        "Low, about a tenth of normal play",
        FOOT,
    ] {
        assert!(
            texts.iter().any(|t| t == want),
            "{want:?} not on the card: {texts:?}"
        );
    }
    let quads = &h.list.quads;
    assert!(
        quads.len() < full / 2,
        "the card is small: {} quads against {full}",
        quads.len()
    );
    assert_eq!(
        quads[0].dst,
        Rect::new(0.0, 0.0, 1920.0, 1080.0),
        "the dark ground"
    );
    let card = card_rect(&h);
    assert!(
        card.w <= 440.0 && card.x > 600.0 && card.y > 100.0,
        "{card:?}"
    );
    for q in &quads[1..] {
        let r = q.dst;
        assert!(
            r.x >= card.x - 1.0
                && r.y >= card.y - 1.0
                && r.right() <= card.right() + 1.0
                && r.bottom() <= card.bottom() + 1.0,
            "{r:?} is drawn outside the card {card:?}"
        );
    }
    assert!(
        h.list.backdrops.is_empty(),
        "nothing blurs a world that isn't drawn"
    );

    // A minute on, the tell reads as a minute ago; the card stays alone.
    let later = GameState {
        wall: WALL + 75,
        new_chat: Vec::new(),
        ..state
    };
    h.frame(&later);
    assert!(h
        .ui
        .low_power
        .texts
        .iter()
        .any(|t| t == "Kaelis, a minute ago"));

    // Low-Power over, the interface is drawn again.
    h.frame(&plain);
    assert!(h.list.quads.len() >= full, "the full view is back");
}

/// With nothing running and no figures yet, the card says nothing runs and leaves the client's use
/// out; a pause or a stop is said in the run's own line.
#[test]
fn the_card_says_when_nothing_runs_and_follows_a_pause() {
    let mut h = Harness::with_built_in_art();
    let idle = GameState {
        low_power_for: Some(5.0),
        ..in_world()
    };
    h.frame(&idle);
    let texts = h.ui.low_power.texts.clone();
    assert!(texts.iter().any(|t| t == "Nothing is running"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "CPU"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Last tell"), "{texts:?}");

    let line = "Keep Hunting While I Am Away paused because you moved. It carries on in 3 seconds.";
    h.ui.windows.automation.view.features.insert(
        BotFeature::CombatUnattended,
        FeatureView {
            on: true,
            doing: None,
            ..FeatureView::default()
        },
    );
    h.ui.windows.automation.view.run = RunState::Paused;
    h.ui.windows.automation.view.run_line = line.into();
    h.frame(&idle);
    let texts = h.ui.low_power.texts.clone();
    assert!(texts.iter().any(|t| t == "On"), "{texts:?}");
    assert!(texts.iter().any(|t| t == line), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Nothing is running"));

    // Out of the world, the card names the client.
    let mut out = Harness::with_built_in_art();
    out.frame(&GameState {
        low_power_for: Some(5.0),
        ..GameState::default()
    });
    assert!(out.ui.low_power.texts.iter().any(|t| t == "Pyreal"));
}

/// The Low-Power switch (the RynthSuite Settings window's Video patch row) is kept for the
/// character in its file, and another character starts with it off.
#[test]
fn the_low_power_switch_is_kept_for_the_character() {
    let dir = std::env::temp_dir().join(format!("pyreal-low-power-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a settings folder");
    let state = in_world();
    let file = dir.join(automation::file_name(&state.address, &state.name));
    // A file the Automation window wrote, with its place and tab, keeps the player's choice.
    std::fs::write(&file, "place\t60\t80\nshown\tyes\ntab\t5\nlowpower\tyes\n").expect("written");
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&state);
    assert!(
        h.ui.windows.automation.low_power_switch,
        "read from the old file"
    );
    h.ui.windows.automation.set_low_power_switch(false);
    let saved = std::fs::read_to_string(&file).expect("kept");
    assert_eq!(saved, "lowpower\tno\n");
    h.ui.windows.automation.set_low_power_switch(true);
    let saved = std::fs::read_to_string(&file).expect("kept");
    assert!(automation::parse_low_power(&saved), "{saved}");

    let mut again = Harness::with_built_in_art();
    again.ui.hud.settings_dir = Some(dir.clone());
    again.frame(&state);
    assert!(again.ui.windows.automation.low_power_switch, "kept");
    let mut other = Harness::with_built_in_art();
    other.ui.hud.settings_dir = Some(dir.clone());
    other.frame(&GameState {
        name: "Someone Else".into(),
        ..in_world()
    });
    assert!(!other.ui.windows.automation.low_power_switch);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Why `text` breaks the interface's text rules: an em-dash or en-dash, or contrast framing.
/// Figures read as figures ("2% of one core", "610 MB"), as the mockup shows them.
fn breaks_text_rules(text: &str) -> Option<&'static str> {
    let lower = format!(" {} ", text.to_lowercase());
    if text.contains('\u{2014}') || text.contains('\u{2013}') || text.contains(" - ") {
        return Some("a dash");
    }
    for frame in [", not ", " rather than ", " instead of ", " but not "] {
        if lower.contains(frame) {
            return Some("contrast framing");
        }
    }
    None
}

/// Every line of the card follows the text rules; its foot also names no unit.
#[test]
fn every_line_of_the_card_follows_the_text_rules() {
    let mut all: Vec<String> = Vec::new();
    let mut h = Harness::with_built_in_art();
    let state = keep_hunting(&mut h);
    h.frame(&state);
    all.extend(h.ui.low_power.texts.clone());

    assert!(all.len() > 10, "{} lines", all.len());
    for t in &all {
        if let Some(why) = breaks_text_rules(t) {
            panic!("{t:?} has {why}");
        }
    }
    let lower = format!(" {} ", FOOT.to_lowercase());
    for unit in ["%", " mb", " gb", " ms ", " fps", " w "] {
        assert!(!lower.contains(unit), "{FOOT:?} names a unit");
    }
}

/// The card's longest names, Keep Hunting While I Am Away and the hunts among them, and a row name
/// too long for half the card: at the interface's scale of one and of two, no name runs under its
/// value, and no row runs into the next. The vitals go Health, Mana, Stamina as on the HUD, each
/// labelled with its numbers inside its own third, above its bar.
#[test]
fn no_name_on_the_card_runs_under_its_value_at_either_scale() {
    use pyreal_horizon::ui::low_power::{draw_card, CardMemory};
    let art = pyreal_horizon::art::Art::new(std::sync::Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    ));
    let colours = pyreal_horizon::ui::colours::Colours::retail_plain();
    let mut view = automation::AutomationView::default();
    for f in [
        BotFeature::CombatUnattended,
        BotFeature::CombatRoute,
        BotFeature::CombatRoam,
    ] {
        view.features.insert(
            f,
            FeatureView {
                on: true,
                ..FeatureView::default()
            },
        );
    }
    let small = GameState {
        low_power_for: Some(60.0),
        monitor: Some(low_power_figures()),
        ..in_world()
    };
    let big = GameState {
        health: Vital {
            current: 12_590,
            max: 14_000,
        },
        stamina: Vital {
            current: 13_360,
            max: 14_000,
        },
        mana: Vital {
            current: 12_520,
            max: 14_000,
        },
        ..small.clone()
    };
    for (scale, state) in [(1.0_f32, &small), (2.0, &small), (1.0, &big), (2.0, &big)] {
        let mut memory = CardMemory {
            rows: vec![
                ("Components".into(), "Enough for about 5 players".into()),
                (
                    "A feature's own row with a name too long to sit beside its value".into(),
                    "On".into(),
                ),
            ],
            ..CardMemory::default()
        };
        let mut list = pyreal_horizon::draw::DrawList::default();
        draw_card(
            &mut list,
            &art,
            &colours,
            scale,
            (1280.0 * scale, 900.0 * scale),
            state,
            &view,
            &mut memory,
        );
        let names: Vec<&str> = memory.vitals.iter().map(|(n, ..)| n.as_str()).collect();
        assert_eq!(names, ["Health", "Mana", "Stamina"]);
        let mut left = 0.0_f32;
        for (n, label, bar) in &memory.vitals {
            assert!(label.w > 0.0, "{n}");
            assert!(
                label.x >= bar.x && label.right() <= bar.right() + 0.01,
                "at {scale}x {n}'s label leaves its third: {label:?} {bar:?}"
            );
            assert!(label.bottom() <= bar.y, "{n}'s label is above its bar");
            assert!(bar.x >= left, "the bars don't overlap");
            left = bar.right();
        }
        assert!(
            memory.texts.iter().any(|t| t.contains("Health")
                && t.contains(&format!("{} / {}", state.health.current, state.health.max)))
                || memory
                    .texts
                    .iter()
                    .any(|t| *t == format!("{} / {}", state.health.current, state.health.max))
        );
        assert!(memory
            .texts
            .iter()
            .any(|t| t == "Keep Hunting While I Am Away"));
        assert!(memory.placed.len() >= 5, "{:?}", memory.placed);
        let mut foot = 0.0_f32;
        for (name, value) in &memory.placed {
            assert!(name.w > 0.0 && value.w > 0.0, "{name:?} {value:?}");
            assert!(
                name.right() <= value.x,
                "at {scale}x a name runs under its value: {name:?} {value:?}"
            );
            assert!(name.y >= foot - 0.01, "at {scale}x rows overlap");
            foot = name.bottom().max(value.bottom());
        }
    }
}
