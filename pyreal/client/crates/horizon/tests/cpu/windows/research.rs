//! The Spellbook's Research tab of level VIII scrolls: its list under Search and the Unknown and
//! school filters, the chosen spell's next step and steps, and the `/ra scribe` words its buttons
//! ask for.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::AutomationRequest;
use pyreal_horizon::ui::panels::scribe::{ScribeSpell, ScribeView};
use pyreal_horizon::ui::panels::WindowId;

use super::common::{breaks_text_rules, click_rect};
use crate::Harness;

/// An End of Retail character in the world.
pub(crate) fn in_world() -> GameState {
    let mut state = super::common::in_world();
    state.world_services.features.spell_research = false;
    state.world_services.era_ui.spell_level_eight = true;
    state
}

/// A Life Magic spell's parts: the quill, Mana Scarab, Infused Quill, ink, enchanted quill, glyph
/// and scroll carried.
fn parts(spell: &str, ink: &str, glyph: &str, n: [u32; 7]) -> Vec<(String, u32)> {
    let names = [
        "Quill of Introspection".to_owned(),
        "Mana Scarab".to_owned(),
        "Infused Quill of Introspection".to_owned(),
        ink.to_owned(),
        format!(
            "Introspective Quill of {}",
            ink.trim_start_matches("Ink of ")
        ),
        glyph.to_owned(),
        format!("Inscription of {spell}"),
    ];
    names.into_iter().zip(n).collect()
}

fn spell(
    name: &str,
    school: u32,
    known: bool,
    make: u32,
    scrolls: u32,
    missing: &[&str],
) -> ScribeSpell {
    ScribeSpell {
        name: name.to_owned(),
        spell: 4000 + u32::try_from(name.len()).unwrap_or(0),
        spell_name: format!("Incantation of {name}"),
        school,
        spell_icon: [0; 3],
        known,
        make,
        scrolls,
        missing: missing.iter().map(|m| (*m).to_owned()).collect(),
        parts: parts(
            name,
            "Ink of Formation",
            "Glyph of Health",
            [1, 1, 0, 1, 0, 1, scrolls],
        ),
        icons: vec![[0; 3]; 7],
    }
}

pub(crate) fn view() -> ScribeView {
    let mut harm = spell("Harm Other", 2, false, 0, 0, &["Ink of Conveyance"]);
    harm.parts = parts(
        "Harm Other",
        "Ink of Conveyance",
        "Glyph of Health",
        [1, 1, 0, 0, 0, 1, 0],
    );
    ScribeView {
        spells: vec![
            spell("Heal Self", 2, false, 1, 0, &[]),
            spell("Armor Self", 2, true, 0, 0, &["Glyph of Armor"]),
            harm,
            spell(
                "Lightning Bolt",
                1,
                false,
                0,
                0,
                &["Ink of Direction", "Glyph of Lightning"],
            ),
            spell(
                "Regeneration Self",
                2,
                false,
                0,
                1,
                &["Glyph of Regeneration"],
            ),
        ],
        ..ScribeView::default()
    }
}

/// The Spellbook open on its Research tab over `v`.
fn opened(state: &GameState, v: ScribeView) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.windows.automation.view.scribe = Some(v);
    h.frame(state);
    h.ui.windows.open(WindowId::Scribe, 0.0);
    for _ in 0..3 {
        h.frame(state);
    }
    let _ = asked(&mut h);
    h
}

fn texts(h: &Harness) -> &[String] {
    &h.ui.windows.scribe.texts
}

fn shows(h: &Harness, t: &str) -> bool {
    texts(h).iter().any(|l| l == t)
}

/// The list's rows, each "name | tag", in order.
fn rows(h: &Harness) -> Vec<&str> {
    let names: Vec<String> = view().spells.into_iter().map(|s| s.name).collect();
    texts(h)
        .iter()
        .filter(|l| {
            l.split(" | ")
                .next()
                .is_some_and(|n| names.iter().any(|m| m == n))
        })
        .map(String::as_str)
        .collect()
}

fn find(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .scribe
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn click(h: &mut Harness, state: &GameState, name: &str) {
    let r = find(h, name).unwrap_or_else(|| {
        let all: Vec<&String> =
            h.ui.windows
                .scribe
                .controls
                .iter()
                .map(|(n, _)| n)
                .collect();
        panic!("no control {name:?} in {all:?}")
    });
    click_rect(h, state, r);
}

/// The words asked since the last call.
fn asked(h: &mut Harness) -> Vec<String> {
    h.ui.windows
        .automation
        .take_requests()
        .into_iter()
        .filter_map(|r| match r {
            AutomationRequest::Word(w) => Some(w.join(" ")),
            _ => None,
        })
        .collect()
}

#[test]
fn the_level_viii_scrolls_window_opens_the_spellbook_on_research() {
    let state = in_world();
    let h = opened(&state, view());
    assert!(h.ui.windows.is_open(WindowId::Actions));
    assert!(!h.ui.windows.is_open(WindowId::Scribe));
    assert!(shows(&h, "You have the components to research 1 spell."));
}

#[test]
fn the_list_gives_the_readiest_first_and_unknown_hides_the_spells_known() {
    let state = in_world();
    let mut h = opened(&state, view());
    assert_eq!(
        rows(&h),
        [
            "Regeneration Self | In your pack",
            "Heal Self | Ready",
            "Harm Other | Needs 1",
            "Lightning Bolt | Needs 2",
        ]
    );
    click(&mut h, &state, "scribe filter Unknown");
    assert_eq!(rows(&h).last(), Some(&"Armor Self | Known"));
    click(&mut h, &state, "scribe filter War");
    assert_eq!(rows(&h), ["Lightning Bolt | Needs 2"]);
}

#[test]
fn research_and_read_and_research_ask_to_make_it_with_and_without_reading() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "scribe spell Heal Self");
    assert!(shows(
        &h,
        "Research it. You have all of the required components."
    ));
    // Only the first step can be taken now; the others follow it.
    assert!(shows(&h, "Infuse the quill | Ready"));
    assert!(shows(&h, "Dip it in ink | After step 1"));
    assert!(shows(&h, "Make the scroll | After step 2"));
    assert!(shows(&h, "Read it | After step 3"));
    click(&mut h, &state, "scribe Research and Read");
    assert_eq!(
        asked(&mut h),
        ["scribe readafter on", "scribe make Heal Self"]
    );
    click(&mut h, &state, "scribe Research");
    assert_eq!(
        asked(&mut h),
        ["scribe readafter off", "scribe make Heal Self"]
    );
}

#[test]
fn a_scroll_in_the_pack_is_read_first() {
    let state = in_world();
    let mut h = opened(&state, view());
    // The readiest is chosen first.
    assert!(shows(
        &h,
        "Read the Inscription of Regeneration Self in your pack."
    ));
    click(&mut h, &state, "scribe Read");
    assert_eq!(asked(&mut h), ["scribe read Regeneration Self"]);
}

#[test]
fn a_spell_short_of_a_component_names_it_and_where_each_step_stands() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "scribe spell Harm Other");
    assert!(shows(&h, "You need Ink of Conveyance."));
    assert!(shows(&h, "Infuse the quill | Ready"));
    assert!(shows(&h, "Dip it in ink | Needs Ink of Conveyance"));
    assert!(shows(&h, "Make the scroll | After step 2"));
    assert!(find(&h, "scribe Research").is_none() && find(&h, "scribe Read").is_none());
}

#[test]
fn while_a_step_runs_the_buttons_wait_and_stop_asks_to_stop() {
    let state = in_world();
    let mut v = view();
    v.step = Some("infusing the Quill of Introspection".to_owned());
    let mut h = opened(&state, v);
    click(&mut h, &state, "scribe spell Heal Self");
    assert!(shows(&h, "Now: infusing the Quill of Introspection."));
    click(&mut h, &state, "scribe Research");
    assert!(asked(&mut h).is_empty());
    click(&mut h, &state, "scribe stop");
    assert_eq!(asked(&mut h), ["scribe stop"]);
}

#[test]
fn its_words_keep_the_text_rules_and_say_components() {
    let state = in_world();
    let mut h = opened(&state, view());
    let mut seen: Vec<String> = Vec::new();
    for name in [
        "Heal Self",
        "Harm Other",
        "Regeneration Self",
        "Lightning Bolt",
    ] {
        click(&mut h, &state, &format!("scribe spell {name}"));
        seen.extend(texts(&h).iter().cloned());
    }
    for t in seen {
        assert!(
            breaks_text_rules(&t).is_none(),
            "{t:?}: {:?}",
            breaks_text_rules(&t)
        );
        let lower = t.to_lowercase();
        assert!(
            !lower.contains("every") && !lower.contains("piece"),
            "{t:?}"
        );
    }
}

#[test]
fn a_long_school_line_wraps_inside_the_pane() {
    let state = in_world();
    let mut v = view();
    v.spells[0].school = 4;
    let mut h = opened(&state, v);
    click(&mut h, &state, "scribe spell Heal Self");
    assert!(shows(&h, "Creature Enchantment. You don't know it yet."));
    let pane_right =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Actions)
            .map(|(_, r)| r.right())
            .expect("the Spellbook");
    for (name, r) in &h.ui.windows.scribe.controls {
        assert!(r.right() <= pane_right, "{name} runs past the window");
    }
}

#[test]
fn the_tags_take_the_timers_colours() {
    use pyreal_horizon::ui::panels::scribe::{
        Stands, NEEDS_MORE_COLOUR, READY_COLOUR, RUNNING_COLOUR,
    };
    assert_eq!(Stands::Ready.colour(), Some(READY_COLOUR));
    assert_eq!(Stands::InPack.colour(), Some(READY_COLOUR));
    assert_eq!(Stands::Needs(1).colour(), Some(RUNNING_COLOUR));
    assert_eq!(Stands::Needs(3).colour(), Some(NEEDS_MORE_COLOUR));
    assert_eq!(Stands::Known.colour(), None);
}

#[test]
fn the_steps_show_the_components_they_use_with_how_many_you_carry() {
    let state = in_world();
    let mut h = opened(&state, view());
    click(&mut h, &state, "scribe spell Harm Other");
    for part in [
        "Quill of Introspection x1",
        "Mana Scarab x1",
        "Ink of Conveyance x0",
        "Glyph of Health x1",
        "Inscription of Harm Other x0",
    ] {
        assert!(shows(&h, part), "{part}");
    }
}
