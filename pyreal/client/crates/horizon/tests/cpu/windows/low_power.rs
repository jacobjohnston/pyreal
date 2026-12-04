//! Low-Power Mode's card and the Client Monitor: the card drawn alone with the character, their
//! vitals, what runs, the last tell, the running feature's own rows and the client's use; the
//! monitor window opened from the Automation window's Log tab with its four figures; the Log
//! tab's switch kept for the character; and every line of them held to the text rules.

use pyreal_client_runtime::monitor::Figures;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState, Vital};
use pyreal_horizon::ui::low_power::FOOT;
use pyreal_horizon::ui::panels::automation::{self, FeatureView, RunState, Tab};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_plugin_api::BotFeature;

use pyreal_client_contract::actions::pyreal::TOGGLE_AUTOMATION;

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

/// Aldric running Buff Others in Low-Power, a tell from Kaelis this frame.
fn buff_bot(h: &mut Harness) -> GameState {
    h.ui.windows.automation.view.features.insert(
        BotFeature::BuffBot,
        FeatureView {
            on: true,
            doing: Some("Taking requests, Kaelis then Borin in line".into()),
            ..FeatureView::default()
        },
    );
    h.ui.low_power.rows = vec![
        ("Components".into(), "Enough for about 5 players".into()),
        ("AI today".into(), "4 cents".into()),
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

/// The card shows the character where they stand, their three vitals, what Buff Others is doing,
/// the last tell, the feature's own rows and the client's CPU, memory and power, and says how to
/// see the world. Nothing else is drawn: no window, no HUD, no blur over a world.
#[test]
fn the_card_shows_the_character_what_runs_the_last_tell_and_the_clients_use_alone() {
    let mut h = Harness::with_built_in_art();
    let plain = in_world();
    h.frame(&plain);
    h.input.actions.push(TOGGLE_AUTOMATION.0);
    h.frame(&plain);
    h.frame(&plain);
    assert!(h.ui.windows.is_open(WindowId::Automation));
    let full = h.list.quads.len();

    let state = buff_bot(&mut h);
    h.frame(&state);
    let texts = h.ui.low_power.texts.clone();
    for want in [
        "Low-Power Mode",
        "Aldric at 42.1N, 33.6E",
        BotFeature::BuffBot.name(),
        "Taking requests, Kaelis then Borin in line",
        "Last tell",
        "Kaelis, just now",
        "Components",
        "Enough for about 5 players",
        "AI today",
        "4 cents",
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

    let line = "Buff Others paused because you moved. It carries on in 3 seconds.";
    h.ui.windows.automation.view.features.insert(
        BotFeature::BuffBot,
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

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .automation
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?}"))
        .1
}

fn click(h: &mut Harness, state: &GameState, label: &str) {
    let r = control(h, label);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.frame(state);
}

/// The Automation window at its Log tab.
fn at_log(state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.input.actions.push(TOGGLE_AUTOMATION.0);
    h.frame(state);
    h.frame(state);
    click(&mut h, state, &format!("tab {}", Tab::Log.name()));
    assert_eq!(h.ui.windows.automation.tab, Tab::Log);
    h
}

/// Client Monitor opens from the Log tab and by its name, and reads CPU now and over ten minutes,
/// memory in use, frames each second and power, with who and how long Low-Power has run; an
/// estimate says it is one.
#[test]
fn the_client_monitor_opens_from_the_log_tab_and_reads_its_four_figures() {
    assert_eq!(
        WindowId::from_name("client-monitor"),
        Some(WindowId::ClientMonitor)
    );
    let state = GameState {
        monitor: Some(Figures {
            cpu_now: 0.09,
            cpu_kept: 0.08,
            kept_secs: 600,
            memory: 880 << 20,
            frames: 1,
            watts: 0.2,
            estimated: false,
            normal_watts: Some(2.0),
            low_power: true,
        }),
        name: "Borin".into(),
        world: Some("Leafcull".into()),
        ..in_world()
    };
    let mut h = at_log(&state);
    assert!(!h.ui.windows.is_open(WindowId::ClientMonitor));
    click(&mut h, &state, "Client Monitor");
    assert!(h.ui.windows.is_open(WindowId::ClientMonitor));
    let texts = h.ui.windows.automation.texts.clone();
    for want in [
        "Borin on Leafcull.",
        "CPU",
        "9% of one core now, 8% over ten minutes",
        "Memory",
        "880 MB in use",
        "Frames",
        "1 each second",
        "Power",
        "Low, about a tenth of normal play",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want:?} not in {texts:?}");
    }
    // In Low-Power for six hours (the window draws over the card only once Low-Power ends, but
    // its words follow the state either way).
    let six_hours = GameState {
        low_power_for: Some(6.0 * 3_600.0 + 30.0),
        ..state.clone()
    };
    let mut h2 = at_log(&state);
    click(&mut h2, &state, "Client Monitor");
    h2.ui.windows.automation.begin_frame();
    h2.frame(&six_hours);
    assert!(h2
        .ui
        .windows
        .automation
        .texts
        .iter()
        .any(|t| t == "Borin on Leafcull, in Low-Power Mode for the last 6 hours."));

    // An estimate says so, and before the first sample the window says when figures come.
    let estimate = GameState {
        monitor: state.monitor.map(|f| Figures {
            estimated: true,
            low_power: false,
            ..f
        }),
        ..state.clone()
    };
    h.frame(&estimate);
    let texts = h.ui.windows.automation.texts.clone();
    assert!(texts.iter().any(|t| t == "Estimated power"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Low"), "{texts:?}");
    h.frame(&GameState {
        monitor: None,
        ..state
    });
    assert!(h
        .ui
        .windows
        .automation
        .texts
        .iter()
        .any(|t| t == pyreal_horizon::ui::panels::client_monitor::WAITING));
}

/// The Log tab's Low-Power switch turns on and off with a click, is kept for the character in the
/// window's place file, and another character starts with it off. The log is still shown under
/// it.
#[test]
fn the_low_power_switch_is_kept_for_the_character() {
    let dir = std::env::temp_dir().join(format!("pyreal-low-power-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a settings folder");
    let state = in_world();
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.clone());
    h.frame(&state);
    h.input.actions.push(TOGGLE_AUTOMATION.0);
    h.frame(&state);
    h.frame(&state);
    click(&mut h, &state, &format!("tab {}", Tab::Log.name()));
    assert!(!h.ui.windows.automation.low_power_switch);
    click(&mut h, &state, "low-power switch");
    assert!(h.ui.windows.automation.low_power_switch);
    let file = dir.join(automation::file_name(&state.address, &state.name));
    let saved = std::fs::read_to_string(&file).expect("kept");
    assert!(saved.contains("lowpower\tyes"), "{saved}");
    assert!(automation::parse_low_power(&saved));
    let texts = h.ui.windows.automation.texts.clone();
    assert!(texts
        .iter()
        .any(|t| t == "Nothing has run yet. What automation does shows here."));
    // The switch sits over the log.
    assert!(control(&h, "low-power switch").y < control(&h, "Client Monitor").bottom());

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

    click(&mut h, &state, "low-power switch");
    assert!(!h.ui.windows.automation.low_power_switch);
    let saved = std::fs::read_to_string(&file).expect("kept");
    assert!(!automation::parse_low_power(&saved), "{saved}");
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

/// Every line of the card, the monitor window, the Log tab's switch and their tooltips follows
/// the text rules; the names and notes also name no unit.
#[test]
fn every_line_of_the_card_and_the_monitor_follows_the_text_rules() {
    let mut all: Vec<String> = Vec::new();
    let mut h = Harness::with_built_in_art();
    let state = buff_bot(&mut h);
    h.frame(&state);
    all.extend(h.ui.low_power.texts.clone());

    let plain = GameState {
        monitor: Some(low_power_figures()),
        low_power_for: None,
        ..in_world()
    };
    let mut h = at_log(&plain);
    for label in ["low-power switch", "Client Monitor"] {
        let r = control(&h, label);
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&plain);
        h.frame(&plain);
        all.extend(h.ui.windows.automation.texts.clone());
    }
    click(&mut h, &plain, "Client Monitor");
    all.extend(h.ui.windows.automation.texts.clone());
    for f in [
        Figures {
            estimated: true,
            ..low_power_figures()
        },
        Figures {
            kept_secs: 90,
            cpu_now: 0.001,
            ..low_power_figures()
        },
    ] {
        h.frame(&GameState {
            monitor: Some(f),
            ..plain.clone()
        });
        all.extend(h.ui.windows.automation.texts.clone());
    }
    assert!(all.len() > 40, "{} lines", all.len());
    for t in &all {
        if let Some(why) = breaks_text_rules(t) {
            panic!("{t:?} has {why}");
        }
    }
    for t in [
        automation::LOW_POWER_SWITCH,
        automation::LOW_POWER_NOTE,
        automation::LOW_POWER_TIP,
        automation::CLIENT_MONITOR_TIP,
        FOOT,
    ] {
        let lower = format!(" {} ", t.to_lowercase());
        for unit in ["%", " mb", " gb", " ms ", " fps", " w "] {
            assert!(!lower.contains(unit), "{t:?} names a unit");
        }
    }
}

/// The card's longest names, Buff Others' AI answers and advertising among them, and a row name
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
        BotFeature::BuffBot,
        BotFeature::BuffBotAi,
        BotFeature::BuffBotAdvertise,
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
            .any(|t| t == "AI answers for Buff Others"));
        assert!(memory
            .texts
            .iter()
            .any(|t| t == "Advertising for Buff Others"));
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
