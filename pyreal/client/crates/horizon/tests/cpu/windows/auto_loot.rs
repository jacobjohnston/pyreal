//! Auto-Loot's and Auto-Sell's rows on the Play Assistance tab, fed by the sample engine's real
//! status in each state: what each loots or sells, what it is doing, what it left and why, and
//! none of the engine's lines while the server does not allow it.

use pyreal_automation::inventory::{Mark, Verdict};
use pyreal_automation::sample_loot::{
    add_corpse, corpse, inventory, judged, put, thing, vendor, Errands, ME,
};
use pyreal_automation::{LootSettings, SellSettings, Settings};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::automation::{self, description, Tab};
use pyreal_plugin_api::{BotFeature, BotRule};

use super::automation::{breaks_text_rules, in_world, opened, row_of, ruled, texts};
use crate::Harness;

const CORPSE: u32 = 0x8000_2000;

/// The rows of `features` as the shell hands them over from the sample's status.
fn showing(e: &Errands, state: &GameState) -> Harness {
    let mut h = opened(state, Tab::PlayAssistance);
    let status = e.status();
    for f in [BotFeature::Loot, BotFeature::VendorTrip] {
        let s = status.feature(f).expect("a row");
        h.ui.windows.automation.view.features.insert(f, row_of(s));
    }
    h.frame(state);
    h.frame(state);
    h
}

/// The colour the row drew `line` in, as what its feature is doing.
fn doing_colour(h: &Harness, line: &str) -> Option<u32> {
    h.ui.windows
        .automation
        .doing_colours
        .iter()
        .find(|(l, _)| l == line)
        .map(|(_, c)| *c)
}

fn has(t: &[String], want: &str) {
    assert!(t.contains(&want.to_owned()), "{want:?} in {t:#?}");
    assert!(breaks_text_rules(want).is_none(), "{want}");
}

/// A corpse of three rings, one too heavy, and the engine with Auto-Loot on.
fn looting() -> Errands {
    let mut inv = inventory(20);
    let mut heavy = judged(
        thing(0x8000_0001, "Lugian Hammer", CORPSE),
        Verdict::Keep,
        "All",
    );
    heavy.burden = 5000;
    let items = vec![
        heavy,
        judged(
            thing(0x8000_0002, "Silver Ring", CORPSE),
            Verdict::Keep,
            "All",
        ),
        judged(
            thing(0x8000_0003, "Gold Ring", CORPSE),
            Verdict::Keep,
            "All",
        ),
        judged(
            thing(0x8000_0004, "Diamond Ring", CORPSE),
            Verdict::Keep,
            "All",
        ),
    ];
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 4.0),
        items,
    );
    let mut e = Errands::new(
        LootSettings::default(),
        SellSettings::default(),
        inv,
        Settings::default(),
    );
    e.switch(BotFeature::Loot, true).expect("allowed");
    e
}

/// A pack with junk in it, two slots left, and Auto-Sell on.
fn selling() -> Errands {
    let mut inv = inventory(4);
    for (i, name) in ["Rusty Sword", "Cracked Shield"].iter().enumerate() {
        let mut t = thing(0x5000_0101 + u32::try_from(i).unwrap_or(0), name, ME);
        t.mark = Some(Mark::Junk);
        put(&mut inv, t);
    }
    inv.vendors.push(vendor(30.0));
    let mut e = Errands::new(
        LootSettings::default(),
        SellSettings::default(),
        inv,
        Settings::default(),
    );
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e
}

#[test]
fn the_auto_loot_row_says_what_it_loots_what_it_is_doing_and_what_it_left() {
    let mut e = looting();
    e.serving = false;
    e.run(1);
    let t = texts(&showing(&e, &in_world()));
    has(&t, "Items you marked Keep, and Loot.utl.");
    has(&t, "Opening the Corpse of Drudge Skulker (#1).");
    assert!(
        !t.contains(&description(BotFeature::Loot).to_owned()),
        "its settings take the description's place"
    );
    e.serve();
    e.run(1);
    let h = showing(&e, &in_world());
    let t = texts(&h);
    let looting = "Looting the Corpse of Drudge Skulker (#1): 1 of 3 items.";
    has(&t, looting);
    assert_eq!(doing_colour(&h, looting), Some(automation::OK));
    has(
        &t,
        "Left the Lugian Hammer in the Corpse of Drudge Skulker (#1) because it is too heavy to carry.",
    );
    e.serving = true;
    e.run(30);
    let t = texts(&showing(&e, &in_world()));
    has(&t, "Waiting for a kill.");
    for l in &t {
        assert!(breaks_text_rules(l).is_none(), "{l}");
    }
}

#[test]
fn the_auto_loot_row_says_when_the_pack_is_full_and_when_the_profile_does_not_read() {
    let mut inv = inventory(1);
    let items = (0..3)
        .map(|i| {
            judged(
                thing(0x8000_0001 + i, "Silver Ring", CORPSE),
                Verdict::Keep,
                "All",
            )
        })
        .collect();
    add_corpse(
        &mut inv,
        corpse(CORPSE, "Corpse of Drudge Skulker", 4.0),
        items,
    );
    inv.profile = None;
    inv.profile_error = Some("Loot.utl could not be read: line 3 is not a number.".into());
    let mut e = Errands::new(
        LootSettings {
            fellows: true,
            reserve: 0,
            ..LootSettings::default()
        },
        SellSettings::default(),
        inv,
        Settings::default(),
    );
    e.switch(BotFeature::Loot, true).expect("allowed");
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.run(30);
    let h = showing(&e, &in_world());
    let t = texts(&h);
    has(&t, "Items you marked Keep. Fellows' kills too.");
    has(&t, "Loot.utl could not be read: line 3 is not a number.");
    // The full pack is said once, naming the corpse and the count, in the colour the At the
    // keyboard lines use.
    let full = "Your pack is full, so 2 items were left in the Corpse of Drudge Skulker (#1).";
    has(&t, full);
    assert_eq!(
        t.iter().filter(|l| l.contains("pack is full")).count(),
        1,
        "{t:#?}"
    );
    assert_eq!(doing_colour(&h, full), Some(automation::AT));
    // Auto-Sell can't make room: a warning too.
    let stuck = "Nothing carried is marked to sell, so no trip is made.";
    has(&t, stuck);
    assert_eq!(doing_colour(&h, stuck), Some(automation::AT));
    // The same colour as an At the keyboard line.
    let h = showing(&e, &ruled(&[(BotFeature::Loot, BotRule::Attended)]));
    assert_eq!(doing_colour(&h, full), Some(automation::AT));
}

#[test]
fn the_auto_sell_row_follows_its_trip_from_waiting_to_walking_back() {
    let mut e = selling();
    e.serving = false;
    let mut seen = Vec::new();
    for _ in 0..40 {
        e.run(1);
        let t = texts(&showing(&e, &in_world()));
        for want in [
            "Walking to Thomas the Shopkeeper to sell 2 items.",
            "Asking Thomas the Shopkeeper for their wares.",
            "Selling 2 items to Thomas the Shopkeeper.",
            "Closing Thomas the Shopkeeper's wares.",
            "Walking back.",
        ] {
            if t.contains(&want.to_owned()) && !seen.contains(&want) {
                seen.push(want);
            }
        }
        e.serve();
    }
    assert_eq!(
        seen,
        [
            "Walking to Thomas the Shopkeeper to sell 2 items.",
            "Asking Thomas the Shopkeeper for their wares.",
            "Selling 2 items to Thomas the Shopkeeper.",
            "Closing Thomas the Shopkeeper's wares.",
            "Walking back.",
        ]
    );
    e.serving = true;
    e.run(10);
    let h = showing(&e, &in_world());
    let t = texts(&h);
    has(
        &t,
        "Sells Junk-marked items and Loot.utl's sell items at the nearest vendor and walks back.",
    );
    // With the pack's room back, nothing to sell is no problem.
    has(&t, "Nothing carried is marked to sell.");
    assert_eq!(
        doing_colour(&h, "Nothing carried is marked to sell."),
        Some(automation::OK)
    );
    has(&t, "Sold 2 items to Thomas the Shopkeeper for 200 pyreals.");
    for l in &t {
        assert!(breaks_text_rules(l).is_none(), "{l}");
    }
}

#[test]
fn the_auto_sell_row_says_when_it_goes_and_when_no_vendor_is_in_sight() {
    let mut e = selling();
    e.inv.packs[0].slots = 10;
    e.run(5);
    let h = showing(&e, &in_world());
    let goes = "Goes when the pack has 2 free slots or fewer.";
    has(&texts(&h), goes);
    assert_eq!(doing_colour(&h, goes), Some(automation::OK));
    e.inv.packs[0].slots = 4;
    e.inv.vendors.clear();
    e.run(5);
    let h = showing(&e, &in_world());
    let none = "No vendor is in sight, so nothing was sold.";
    has(&texts(&h), none);
    assert_eq!(doing_colour(&h, none), Some(automation::AT));
}

#[test]
fn both_rows_show_the_engines_lines_only_while_on_and_allowed() {
    let mut e = looting();
    e.switch(BotFeature::VendorTrip, true).expect("allowed");
    e.serving = false;
    e.run(1);
    let opening = "Opening the Corpse of Drudge Skulker (#1).";
    // At the keyboard only: what it does, and when it pauses.
    let attended = ruled(&[(BotFeature::Loot, BotRule::Attended)]);
    let t = texts(&showing(&e, &attended));
    assert!(t.contains(&opening.to_owned()), "{t:#?}");
    assert!(t
        .iter()
        .any(|l| l.contains("only while you are at the keyboard")));
    // Not allowed: the server's words, none of the engine's, its description back.
    let denied = ruled(&[
        (BotFeature::Loot, BotRule::Deny),
        (BotFeature::VendorTrip, BotRule::Deny),
    ]);
    let t = texts(&showing(&e, &denied));
    assert!(!t.contains(&opening.to_owned()));
    assert!(!t.iter().any(|l| l.starts_with("Items you marked Keep")));
    assert!(!t
        .iter()
        .any(|l| l.starts_with("Sells Junk-marked items and")));
    has(&t, description(BotFeature::Loot));
    has(&t, description(BotFeature::VendorTrip));
    // Off: the descriptions.
    e.switch(BotFeature::Loot, false).expect("off");
    e.switch(BotFeature::VendorTrip, false).expect("off");
    e.run(1);
    let t = texts(&showing(&e, &in_world()));
    has(&t, description(BotFeature::Loot));
    assert!(!t.contains(&opening.to_owned()));
}
