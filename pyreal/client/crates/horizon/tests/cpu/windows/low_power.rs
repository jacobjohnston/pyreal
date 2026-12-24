//! Low-Power Mode's card: drawn alone with the character, their vitals, their experience and its
//! rate, their burden, what runs, the last tell, and the client's use; the Low-Power switch kept for the character; and every line held to the
//! text rules.

use pyreal_client_contract::overlay::{OverlayItem, PreviewSpace};
use pyreal_client_runtime::monitor::Figures;
use pyreal_client_runtime::present::NullPresentation;
use pyreal_horizon::draw::{Overlay, Rect};
use pyreal_horizon::ui::game::{ChatLine, GameState, Vital};
use pyreal_horizon::ui::low_power::{FOOT, LEAVE};
use pyreal_horizon::ui::panels::automation::{self, FeatureView, RunState};
use pyreal_horizon::ui::panels::{WindowId, OVER_BURDEN};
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
/// card a second, a tenth of normal play's power; graphics memory as the rest left it at Ultra
/// 2560x1440, 1,620 MB down to 431 MB.
fn low_power_figures() -> Figures {
    Figures {
        cpu_now: 0.02,
        cpu_kept: 0.08,
        kept_secs: 600,
        memory: 610 << 20,
        graphics: Some(431 << 20),
        graphics_freed: Some(1_189 << 20),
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
/// the last tell and the client's CPU, RAM, VRAM and power, and says how to see the world. Nothing else is drawn: no window, no HUD, no blur over a world.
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
        "Last Tell",
        "Kaelis, just now",
        "CPU",
        "2% of one core",
        "RAM",
        "610 MB",
        "VRAM",
        "431 MB, 1.2 GB freed",
        "Power",
        "Low, about a tenth of normal play",
        FOOT,
    ] {
        assert!(
            texts.iter().any(|t| t == want),
            "{want:?} not on the card: {texts:?}"
        );
    }
    // Every glyph is a few quads, so the card's lines count: well under the full interface.
    let quads = &h.list.quads;
    assert!(
        quads.len() < full * 3 / 5,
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

/// The overlay this frame's list makes with the paper doll where the interface placed it, as the
/// runtime composes it: whether a preview is drawn in it.
fn composes_a_preview(h: &Harness) -> bool {
    let doll =
        h.ui.windows
            .doll
            .map(|(r, at)| (PreviewSpace::PaperDoll, r, at));
    let mut present = NullPresentation::new(1920, 1080);
    let mut overlay = Overlay::default();
    overlay.compose(
        &mut present,
        &h.ui.art,
        &h.list,
        false,
        &Vec::from_iter(doll),
    );
    overlay
        .items()
        .iter()
        .any(|i| matches!(i, OverlayItem::Preview { .. }))
}

/// With the Character window open, the doll the window placed before the card cleared the list is
/// not drawn over the card; the window shows it again once Low-Power is over.
#[test]
fn the_character_windows_doll_is_not_drawn_over_the_card() {
    let mut h = Harness::with_built_in_art();
    let plain = in_world();
    h.frame(&plain);
    h.ui.windows.open(WindowId::Character, 0.0);
    h.frame(&plain);
    h.frame(&plain);
    assert!(h.ui.windows.doll.is_some(), "the window places the doll");
    assert!(composes_a_preview(&h), "the doll is drawn in the window");

    let card = GameState {
        low_power_for: Some(60.0),
        ..in_world()
    };
    h.frame(&card);
    assert!(h.ui.windows.is_open(WindowId::Character));
    assert_eq!(h.ui.windows.doll, None, "no doll is placed under the card");
    assert!(!composes_a_preview(&h), "nothing is drawn over the card");

    h.frame(&plain);
    assert!(composes_a_preview(&h), "the doll is back in the window");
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
    assert!(!texts.iter().any(|t| t == "Last Tell"), "{texts:?}");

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

/// The VRAM row follows the device's figure: the figure alone before the rest, what the
/// rest freed after it, and no row where the device gives no figure.
#[test]
fn the_card_shows_vram_where_the_device_gives_a_figure() {
    let rows = |figures: Figures| {
        let mut h = Harness::with_built_in_art();
        h.frame(&GameState {
            low_power_for: Some(30.0),
            monitor: Some(figures),
            ..in_world()
        });
        let texts = h.ui.low_power.texts.clone();
        let at = texts.iter().position(|t| t == "VRAM");
        (texts, at)
    };
    let before = Figures {
        graphics: Some(1_620 << 20),
        graphics_freed: None,
        ..low_power_figures()
    };
    let (texts, at) = rows(before);
    assert!(at.is_some(), "{texts:?}");
    assert!(texts.iter().any(|t| t == "1.6 GB"), "{texts:?}");
    let memory = texts.iter().position(|t| t == "RAM").expect("a RAM row");
    assert_eq!(at, Some(memory + 1), "next to RAM: {texts:?}");

    let (texts, at) = rows(low_power_figures());
    assert!(at.is_some(), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == "431 MB, 1.2 GB freed"),
        "{texts:?}"
    );

    let (texts, at) = rows(Figures {
        graphics: None,
        graphics_freed: None,
        ..low_power_figures()
    });
    assert_eq!(at, None, "no device figure, no row: {texts:?}");
    assert!(texts.iter().any(|t| t == "RAM"), "{texts:?}");
}

/// The Low-Power switch (Low-Power Background Mode) is kept for the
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

/// Aldric halfway through level 60, as the level table gives it.
fn levelling() -> GameState {
    GameState {
        level: 60,
        total_xp: 1_000_000,
        xp_this: Some(50_000),
        xp_next: Some(100_000),
        low_power_for: Some(60.0),
        ..in_world()
    }
}

/// The card's line that starts with `start`.
fn line_from(h: &Harness, start: &str) -> String {
    let texts = &h.ui.low_power.texts;
    texts
        .iter()
        .find(|t| t.starts_with(start))
        .cloned()
        .unwrap_or_else(|| panic!("no line starting {start:?}: {texts:?}"))
}

/// The meter under the vitals is filled to the level's share: half of level 60, its gold fill
/// half the track's width, with the figures grouped as the HUD's EXP bar groups them.
#[test]
fn the_card_fills_the_xp_meter_to_the_levels_share() {
    let mut h = Harness::with_built_in_art();
    h.frame(&levelling());
    let texts = h.ui.low_power.texts.clone();
    assert!(texts.iter().any(|t| t == "Level 60"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == "50,000 / 100,000 XP"),
        "{texts:?}"
    );
    let (track, fill) = h.ui.low_power.xp_meter.expect("the meter");
    assert!(
        (fill.w - track.w / 2.0).abs() < 0.01,
        "{fill:?} of {track:?}"
    );
    let (_, _, health) = h.ui.low_power.vitals[0];
    assert!(track.y > health.bottom(), "under the vitals");
    let card = card_rect(&h);
    assert!(track.x >= card.x && track.right() <= card.right());
    let leave = h.ui.low_power.leave.expect("the button");
    assert!(leave.y > track.bottom(), "above the button");
}

/// Over a known gain and time the card gives the session's XP an hour: 100,000 XP in half an
/// hour reads 200,000 XP an hour, with the next level's time at that rate.
#[test]
fn the_card_gives_the_sessions_xp_an_hour() {
    let mut h = Harness::with_built_in_art();
    let mut state = levelling();
    h.frame(&state);
    let began = h.ui.time;
    assert_eq!(
        line_from(&h, "XP an hour"),
        "XP an hour shows after the first minute."
    );
    // Half an hour on, a gain of 100,000 takes the character into level 61, 50,000 into it.
    h.ui.time = began + 1_800.0 - 1.0 / 60.0;
    state.total_xp += 100_000;
    state.level = 61;
    state.xp_this = Some(50_000);
    state.xp_next = Some(150_000);
    h.frame(&state);
    let rates =
        h.ui.windows
            .session_rates(&state, h.ui.time)
            .expect("rates");
    assert!((rates.elapsed - 1_800.0).abs() < 1e-6, "{}", rates.elapsed);
    assert_eq!(
        line_from(&h, "200,000"),
        "200,000 XP an hour. Level 62 in about 30 minutes."
    );
    // A minute more and nothing gained, the session's rate falls with the time.
    h.ui.time = began + 2_400.0 - 1.0 / 60.0;
    h.frame(&state);
    assert_eq!(
        line_from(&h, "150,000"),
        "150,000 XP an hour. Level 62 in about 40 minutes."
    );
}

/// With no experience gained the card says so, once the session has run a minute.
#[test]
fn the_card_says_when_no_xp_has_come() {
    let mut h = Harness::with_built_in_art();
    let state = levelling();
    h.frame(&state);
    h.ui.time += 600.0;
    h.frame(&state);
    let texts = h.ui.low_power.texts.clone();
    assert!(texts.iter().any(|t| t == "No XP gained yet."), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("an hour")), "{texts:?}");
}

/// At the last level the meter is full and says the character is at the highest level, and the
/// rate names no next level.
#[test]
fn the_card_at_the_level_cap_has_a_full_meter_and_no_next_level() {
    let mut h = Harness::with_built_in_art();
    let mut state = GameState {
        level: 275,
        total_xp: 191_226_310_247,
        xp_this: Some(0),
        xp_next: Some(0),
        xp_capped: true,
        ..levelling()
    };
    h.frame(&state);
    let began = h.ui.time;
    h.ui.time = began + 3_600.0 - 1.0 / 60.0;
    state.total_xp += 4_000_000;
    h.frame(&state);
    let texts = h.ui.low_power.texts.clone();
    assert!(texts.iter().any(|t| t == "Level 275"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Highest level"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == "4,000,000 XP an hour."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains("Level 276")), "{texts:?}");
    let (track, fill) = h.ui.low_power.xp_meter.expect("the meter");
    assert!(
        (fill.w - track.w).abs() < 0.01,
        "full: {fill:?} of {track:?}"
    );
}

/// A world that turns the Experience Tracker off gives the card no rate; the meter stays.
#[test]
fn a_world_without_the_tracker_gives_the_card_no_rate() {
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
    policy.features.insert("tracker".into(), FeatureRule::Deny);
    let state = GameState {
        world_policy: std::sync::Arc::new(policy),
        ..levelling()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.time += 600.0;
    h.frame(&state);
    let texts = h.ui.low_power.texts.clone();
    assert!(texts.iter().any(|t| t == "Level 60"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("XP an hour")), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("No XP")), "{texts:?}");
}

/// The Burden row's value on the card, and whether it is drawn in the over-burden colour.
fn burden_on_card(h: &Harness) -> Option<(String, bool)> {
    let texts = &h.ui.low_power.texts;
    texts.iter().find(|t| *t == "Burden")?;
    let value = texts.iter().find(|t| t.ends_with('%'))?;
    let over = h.list.quads.iter().any(|q| q.colour == OVER_BURDEN);
    Some((value.clone(), over))
}

/// The burden is the first row, worded as the Character window's, and follows what is carried from
/// frame to frame; from the load the burden lamp lights at, it takes the inventory gauge's colour.
#[test]
fn the_card_shows_the_burden_and_colours_it_over_what_can_be_carried() {
    let mut h = Harness::with_built_in_art();
    let mut state = keep_hunting(&mut h);
    for (load, want, over) in [
        (0.0, "0%", false),
        (0.64, "64%", false),
        (0.99, "99%", false),
        (1.0, "100%", true),
        (1.42, "142%", true),
        (2.5, "250%", true),
        (0.3, "30%", false),
    ] {
        state.burden = Some(load);
        h.frame(&state);
        assert_eq!(burden_on_card(&h), Some((want.to_owned(), over)), "{load}");
        let texts = &h.ui.low_power.texts;
        let at = |t: &str| texts.iter().position(|x| x == t);
        assert!(
            at("Burden") < at("Keep Hunting While I Am Away"),
            "{texts:?}"
        );
    }

    // Before the character's figures come, and out of the world, there is no row.
    state.burden = None;
    h.frame(&state);
    assert_eq!(burden_on_card(&h), None);
    h.frame(&GameState {
        in_world: false,
        burden: Some(0.5),
        ..state
    });
    assert_eq!(burden_on_card(&h), None);

    // The burden doesn't stand in for automation: with nothing running the card still says so.
    let mut idle = Harness::with_built_in_art();
    idle.frame(&GameState {
        low_power_for: Some(5.0),
        burden: Some(0.5),
        ..in_world()
    });
    let texts = &idle.ui.low_power.texts;
    assert!(texts.iter().any(|t| t == "Nothing is running"), "{texts:?}");
}

/// With a heavy load, a hunt, a tell and every figure, the whole card stands on the screen at the
/// smallest window and at each interface scale on the smallest window that offers it, with the
/// Burden row clear of its value and inside the card.
#[test]
fn the_card_with_a_burden_fits_small_windows_and_large_scales() {
    let mut screens = vec![(800.0, 600.0), (640.0, 480.0), (1280.0, 720.0)];
    for step in pyreal_horizon::scale::STEPS {
        #[allow(clippy::cast_precision_loss)] // a window's size
        let (w, h) = {
            let (w, h) = pyreal_horizon::scale::smallest_window(step);
            (w as f32, h as f32)
        };
        screens.push((w, h));
    }
    for screen in screens {
        for step in pyreal_horizon::scale::STEPS {
            let mut h = Harness::with_built_in_art();
            h.screen = screen;
            h.ui.options.scale = Some(step);
            let state = GameState {
                burden: Some(2.99),
                xp_this: Some(705_000),
                xp_next: Some(1_410_000),
                level: 43,
                ..keep_hunting(&mut h)
            };
            h.frame(&state);
            assert!(burden_on_card(&h).is_some_and(|(_, over)| over));
            let card = card_rect(&h);
            assert!(
                card.x >= 0.0
                    && card.y >= 0.0
                    && card.right() <= screen.0
                    && card.bottom() <= screen.1,
                "{screen:?} at {step}: {card:?}"
            );
            let (name, value) = h.ui.low_power.placed[0];
            assert!(name.right() <= value.x, "{screen:?} at {step}");
            assert!(value.right() <= card.right(), "{screen:?} at {step}");
        }
    }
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
    let state = GameState {
        burden: Some(1.42),
        ..keep_hunting(&mut h)
    };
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
        burden: Some(1.42),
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
        let mut memory = CardMemory::default();
        let mut list = pyreal_horizon::draw::DrawList::default();
        draw_card(
            &mut list,
            &art,
            &colours,
            scale,
            (1280.0 * scale, 900.0 * scale),
            state,
            &view,
            None,
            &mut memory,
            &mut pyreal_horizon::ui::input::InputFrame::default(),
        );
        let leave = memory.leave.expect("the button");
        let card = list.quads[1].dst;
        assert!(
            leave.x >= card.x && leave.right() <= card.right() && leave.bottom() <= card.bottom(),
            "at {scale}x the button is inside the card: {leave:?} {card:?}"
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
        for label in ["Hunting a Route", "Hunting an Area", "RAM", "VRAM"] {
            assert!(
                memory.texts.iter().any(|t| t == label),
                "{label:?} in title case: {:?}",
                memory.texts
            );
        }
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
        assert!(leave.y >= foot, "at {scale}x the button is under the rows");
    }
}

/// A click anywhere but Leave Low-Power Mode, on the card or off it, over where the hidden
/// windows stand, keeps the card up and reaches nothing under it.
#[test]
fn a_click_off_the_button_keeps_the_card_and_reaches_nothing_under_it() {
    let mut h = Harness::with_built_in_art();
    let plain = in_world();
    h.frame(&plain);
    for id in [WindowId::Character, WindowId::Inventory, WindowId::Options] {
        h.ui.windows.open(id, 0.0);
    }
    h.frame(&plain);
    h.frame(&plain);
    let state = keep_hunting(&mut h);
    h.frame(&state);
    let leave = h.ui.low_power.leave.expect("the button");
    let card = card_rect(&h);
    let windows = h.ui.windows.rects(h.ui.layout_scale(h.screen));
    assert!(windows.len() >= 3, "{windows:?}");
    // Every window's corners and middle, the card's, and a grid over the screen.
    let mut spots: Vec<(f32, f32)> = Vec::new();
    for r in windows.iter().map(|(_, r)| *r).chain([card]) {
        for (fx, fy) in [(0.5, 0.5), (0.97, 0.02), (0.03, 0.03), (0.5, 0.97)] {
            spots.push((r.x + r.w * fx, r.y + r.h * fy));
        }
    }
    for i in 0..12_u8 {
        for j in 0..8_u8 {
            spots.push((40.0 + 160.0 * f32::from(i), 40.0 + 130.0 * f32::from(j)));
        }
    }
    spots.retain(|(x, y)| !leave.contains(*x, *y));
    for (x, y) in spots {
        h.move_to(x, y);
        h.press();
        let pressed = h.frame(&state);
        h.release();
        let released = h.frame(&state);
        for out in [&pressed, &released] {
            assert!(!out.leave_low_power, "a click at {x},{y} left Low-Power");
            assert!(
                out.requests.is_empty()
                    && out.actions.is_empty()
                    && out.settings.is_empty()
                    && !out.quit
                    && !out.log_off,
                "a click at {x},{y} reached the interface: {out:?}"
            );
        }
        assert!(
            h.ui.low_power.texts.iter().any(|t| t == "Low-Power Mode"),
            "the card is still drawn after a click at {x},{y}"
        );
    }
    for id in [WindowId::Character, WindowId::Inventory, WindowId::Options] {
        assert!(
            h.ui.windows.is_open(id),
            "{id:?} stayed open under the card"
        );
    }
}

/// The Leave Low-Power Mode button is on the card, in the interface's own button, and a press on
/// it asks to leave Low-Power Mode.
#[test]
fn the_leave_button_leaves_low_power() {
    let mut h = Harness::with_built_in_art();
    h.frame(&in_world());
    let state = keep_hunting(&mut h);
    h.frame(&state);
    assert!(h.ui.low_power.texts.iter().any(|t| t == LEAVE));
    assert_eq!(LEAVE, "Leave Low-Power Mode");
    let leave = h.ui.low_power.leave.expect("the button");
    h.move_to(leave.x + leave.w / 2.0, leave.y + leave.h / 2.0);
    assert!(!h.frame(&state).leave_low_power, "a hover leaves it on");
    h.press();
    assert!(
        h.frame(&state).leave_low_power,
        "a press on the button leaves"
    );
    h.release();
    assert!(!h.frame(&state).leave_low_power, "once");
    // With the card gone, the interface has the pointer back.
    h.frame(&in_world());
    assert!(!h.ui.low_power.showing);
}

/// While the card shows, a press, the wheel and a key reach nothing of the hidden game, and a
/// release still goes on so nothing stays held; with the card gone they go on again.
#[test]
fn the_card_keeps_presses_and_keys_from_the_game() {
    use pyreal_horizon::runtime::HorizonFrontEnd;
    use pyreal_input::host::HostEvent;
    use pyreal_input::keys::{Key, MouseButton};
    let mut h = Harness::with_built_in_art();
    let plain = in_world();
    h.frame(&plain);
    let routed = |h: &mut Harness, events: &[HostEvent]| -> Vec<bool> {
        let mut front = HorizonFrontEnd::new(
            std::sync::Arc::new(pyreal_horizon::art::Art::empty()),
            Default::default(),
            None,
        );
        std::mem::swap(&mut front.ui, &mut h.ui);
        let went = events
            .iter()
            .map(|e| front.host_event(e, 0).forward)
            .collect();
        std::mem::swap(&mut front.ui, &mut h.ui);
        went
    };
    let click = |pressed| HostEvent::MouseInput {
        button: MouseButton::Left,
        pressed,
    };
    let w = |pressed| HostEvent::KeyboardInput {
        key: Key::new(0x57, 0x11),
        pressed,
        text: Some("w".into()),
    };
    let events = [
        HostEvent::CursorMoved { x: 300.0, y: 300.0 },
        click(true),
        click(false),
        HostEvent::MouseWheel { notches: 1.0 },
        w(true),
        w(false),
    ];
    let state = keep_hunting(&mut h);
    h.frame(&state);
    assert!(h.ui.low_power.showing);
    assert_eq!(
        routed(&mut h, &events),
        [true, false, false, false, false, true],
        "the card keeps the press, the wheel and the key; the key's release goes on"
    );
    // The pointer over the middle of the world.
    h.move_to(960.0, 380.0);
    h.frame(&plain);
    h.frame(&plain);
    assert!(!h.ui.low_power.showing);
    assert_eq!(
        routed(&mut h, &events),
        [true, true, true, true, true, true],
        "over the world, with the card gone, they go on"
    );
}
