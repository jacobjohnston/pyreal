//! Ported from RynthAi's `FeatureSearchTests.cs`, with tests of Pyreal's overlay and files.

use super::*;

#[allow(clippy::too_many_arguments)]
fn e(
    id: &str,
    name: &str,
    group: &str,
    summary: &str,
    where_: &[&str],
    command: &str,
    keywords: &[&str],
    plugin: &str,
) -> FeatureEntry {
    FeatureEntry {
        id: id.into(),
        name: name.into(),
        plugin: plugin.into(),
        group: group.into(),
        summary: summary.into(),
        where_: if where_.is_empty() {
            vec!["RynthAi window".into()]
        } else {
            where_.iter().map(|s| (*s).to_owned()).collect()
        },
        command: command.into(),
        keywords: keywords.iter().map(|s| (*s).to_owned()).collect(),
        ..FeatureEntry::default()
    }
}

fn catalog() -> Vec<FeatureEntry> {
    let ai = "RynthAi";
    let mut hunt = e(
        "ai.keep-hunting-after-death",
        "Keep Hunting After Death",
        "Hunting",
        "After a death the Outdoor Hunt starts again once you're back up.",
        &["Outdoor Hunt window > Keep Hunting After Death"],
        "/ra hunt death [on|off]",
        &["die", "respawn", "lifestone"],
        ai,
    );
    hunt.open = "/ra hunt panel".into();
    let mut outdoor = e(
        "ai.outdoor-hunt",
        "Outdoor Hunt",
        "Hunting",
        "Walks from monster to monster outdoors.",
        &["RynthAi window > Hunt"],
        "/ra hunt [start|stop]",
        &["farm", "grind"],
        ai,
    );
    outdoor.open = "/ra hunt panel".into();
    vec![
        hunt,
        outdoor,
        e(
            "ai.recall-on-death",
            "Recall On Death",
            "Death",
            "Recalls after you respawn, then runs back to your corpse.",
            &["Settings > Misc > Recall On Death"],
            "",
            &["portal"],
            ai,
        ),
        e(
            "ai.auto-vendor",
            "Auto Vendor",
            "Vendors",
            "Sells and buys when a vendor opens.",
            &["Settings > Vendoring > Auto Vendor"],
            "/ub autovendor",
            &["merchant", "sell"],
            ai,
        ),
        e(
            "ai.looting",
            "Looting",
            "Looting",
            "Opens corpses and takes what the loot profile keeps.",
            &["RynthAi window > Looting"],
            "",
            &["pickup", "corpse"],
            ai,
        ),
        e(
            "ai.buff-items",
            "Buff Items",
            "Buffs",
            "Uses gems and rations that buff you.",
            &["Spells window > Buff Items"],
            "/ra buffitems list",
            &["gem"],
            ai,
        ),
        // "death" only in where and summary: ranks under the name hits.
        e(
            "ai.death-window",
            "Corpse Finder",
            "Death",
            "Finds your corpse after a death.",
            &["Death window > Corpse Finder"],
            "",
            &[],
            ai,
        ),
        // "death" only in a keyword.
        e(
            "ai.patrol",
            "Dungeon Patrol",
            "Navigation",
            "Walks every room of a dungeon.",
            &[],
            "",
            &["death", "sweep"],
            ai,
        ),
        e(
            "oracle.quests",
            "Quests",
            "Quests",
            "Your quest timers.",
            &["RynthCore bar > Oracle > Quests"],
            "/ro quests",
            &[],
            "RynthOracle",
        ),
    ]
}

fn ids(c: &[FeatureEntry], query: &str) -> Vec<String> {
    search(c, query).iter().map(|(e, _)| e.id.clone()).collect()
}

#[test]
fn every_word_must_match_in_any_order_and_case() {
    let c = catalog();
    let both = ids(&c, "death hunt");
    assert!(
        both.contains(&"ai.keep-hunting-after-death".to_owned()),
        "{both:?}"
    );
    assert!(!both.contains(&"ai.recall-on-death".to_owned()));
    assert!(!both.contains(&"ai.outdoor-hunt".to_owned()));
    assert_eq!(ids(&c, "HUNT Death"), both);
    assert!(ids(&c, "death zzzz").is_empty());
    assert_eq!(ids(&c, "oracle quests"), ["oracle.quests"]);
    assert!(ids(&c, "/ra buffitems").contains(&"ai.buff-items".to_owned()));
    assert!(ids(&c, "vendoring").contains(&"ai.auto-vendor".to_owned()));
}

#[test]
fn a_plural_s_ing_and_ed_are_stemmed() {
    let c = catalog();
    assert_eq!(stem("vendors"), "vendor");
    assert_eq!(stem("looting"), "loot");
    assert_eq!(stem("looted"), "loot");
    assert_eq!(stem("stopped"), "stop");
    assert_eq!(stem("buffs"), "buff");
    assert_eq!(stem("pass"), "pass");
    assert_eq!(stem("status"), "status");
    assert!(ids(&c, "deaths").contains(&"ai.recall-on-death".to_owned()));
    assert!(ids(&c, "hunting").contains(&"ai.outdoor-hunt".to_owned()));
    assert!(ids(&c, "looted corpses").contains(&"ai.looting".to_owned()));
    assert!(ids(&c, "gems").contains(&"ai.buff-items".to_owned()));
}

#[test]
fn the_start_of_a_word_matches_and_the_middle_does_not() {
    let c = catalog();
    assert!(ids(&c, "vend").contains(&"ai.auto-vendor".to_owned()));
    assert!(ids(&c, "merch").contains(&"ai.auto-vendor".to_owned()));
    assert!(ids(&c, "resp").contains(&"ai.keep-hunting-after-death".to_owned()));
    assert!(!ids(&c, "endor").contains(&"ai.auto-vendor".to_owned()));
    assert_eq!(word_match("vend", "vendors"), 1);
    assert_eq!(word_match("vendors", "vendor"), 2);
}

#[test]
fn the_name_ranks_over_the_keywords_over_the_summary_and_where() {
    let c = catalog();
    let hits = search(&c, "death");
    let ids: Vec<&str> = hits.iter().map(|(e, _)| e.id.as_str()).collect();
    let at = |id: &str| ids.iter().position(|i| *i == id).unwrap();
    let (n1, n2) = (at("ai.keep-hunting-after-death"), at("ai.recall-on-death"));
    assert!(n1.max(n2) < at("ai.patrol"), "{ids:?}");
    assert!(at("ai.patrol") < at("ai.death-window"), "{ids:?}");
    assert!(hits.windows(2).all(|w| w[0].1 >= w[1].1));
    assert!(n1 < n2, "a tie goes by name");
    assert!(score(&c[1], &["hunt".into()]) > score(&c[1], &["hun".into()]));
}

#[test]
fn no_words_list_every_feature_by_group_in_its_order() {
    let c = catalog();
    for q in ["", "   ", "--- ..."] {
        assert_eq!(search(&c, q).len(), c.len(), "{q:?}");
    }
    let groups = grouped(&c);
    assert_eq!(
        groups.iter().map(|(_, es)| es.len()).sum::<usize>(),
        c.len()
    );
    let names: Vec<&str> = groups.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "Buffs",
            "Hunting",
            "Navigation",
            "Looting",
            "Vendors",
            "Quests",
            "Death"
        ]
    );
}

#[test]
fn the_count_line_reads_as_rynthais() {
    assert_eq!(count_line(12, "death"), "12 features match 'death'");
    assert_eq!(count_line(1, " death "), "1 feature matches 'death'");
    assert_eq!(count_line(0, "xyz"), "No feature matches 'xyz'");
    assert_eq!(count_line(40, ""), "40 features");
    assert_eq!(count_line(1, "..."), "1 feature");
}

#[test]
fn the_augmentations_window_is_found_by_its_players_words() {
    let c = build(&FILES, OVERLAY);
    for q in [
        "lum auras",
        "lum aug",
        "luminance",
        "aura",
        "seer",
        "nalicana",
        "augs",
    ] {
        let found = search(&c, q);
        assert!(
            found.iter().any(|(f, _)| f.open == "window:augmentations"),
            "{q}"
        );
    }
}

#[test]
fn the_performance_panel_is_found_by_its_detail_s_old_and_new_captions() {
    let c = build(&FILES, OVERLAY);
    for q in ["detailed performance panel", "show detailed info", "fps"] {
        let found = search(&c, q);
        assert!(
            found.iter().any(|(f, _)| f.name == "Performance Panel"),
            "{q}"
        );
    }
}

#[test]
fn the_overlay_hides_changes_and_adds_entries() {
    let file = r#"{"area":"RynthAi","features":[
        {"id":"ai.a","name":"A","plugin":"RynthAi","group":"Help","summary":"s","where":["x"],"keywords":["k"]},
        {"id":"ai.b","name":"B","plugin":"RynthAi","group":"Help","summary":"s","where":["x"]},
        {"id":"","name":"No id"}]}"#;
    let overlay = r#"{"changes":[
        {"id":"ai.a","where":["Pyreal's place"],"open":"window:crafting","keywords_add":["kit"]},
        {"id":"ai.b","hide":"Pyreal has none"}],
      "extras":[{"id":"py.c","name":"C","plugin":"Pyreal","group":"Windows","summary":"s"}]}"#;
    let c = build(&[("rynthai", file)], overlay);
    let got: Vec<&str> = c.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(got, ["ai.a", "py.c"]);
    assert_eq!(c[0].where_, ["Pyreal's place"]);
    assert_eq!(c[0].open, "window:crafting");
    assert_eq!(c[0].keywords, ["k", "kit"]);
    // The author's own Open, a RynthCore command, is dropped.
    let rc = r#"{"features":[{"id":"ai.d","name":"D","open":"/rc ui open x"}]}"#;
    assert!(build(&[("rynthai", rc)], "{}")[0].open.is_empty());
    // A file that doesn't read is left out, and a bad overlay leaves the entries as they are.
    assert_eq!(build(&[("x", "not json")], overlay).len(), 1);
    assert_eq!(build(&[("rynthai", file)], "not json").len(), 2);
}

#[test]
fn the_files_kept_read_and_every_change_names_an_entry_of_them() {
    let overlay: Overlay = serde_json::from_str(OVERLAY).expect("the overlay reads");
    let mut ids = std::collections::BTreeSet::new();
    for (name, text) in FILES {
        let f: FeatureFile = serde_json::from_str(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!f.features.is_empty(), "{name}");
        for e in f.features {
            assert!(ids.insert(e.id.clone()), "{} twice", e.id);
        }
    }
    for c in &overlay.changes {
        assert!(
            ids.contains(&c.id),
            "the overlay changes {}, which no file has",
            c.id
        );
    }
    for x in &overlay.extras {
        assert!(
            x.id.starts_with("py.") && ids.insert(x.id.clone()),
            "{}",
            x.id
        );
    }
    assert!(!CATALOG.is_empty());
}

#[test]
fn the_dashboard_keys_the_font_lacks_are_named() {
    let files = [(
        "a.json",
        r#"{"features":[{"id":"a","name":"Clear Busy","summary":"Waits\u2026","where":["RynthSuite dashboard \u22ef > Clear Busy","Mini Remote > \u2699 > Translate"]}]}"#,
    )];
    let c = build(&files, "{}");
    assert_eq!(c[0].summary, "Waits...");
    assert_eq!(
        c[0].where_,
        [
            "RynthSuite dashboard > Options > Clear Busy",
            "Mini Remote > Translate"
        ]
    );
    for e in &*CATALOG {
        let text = [e.name.as_str(), e.summary.as_str()]
            .into_iter()
            .chain(e.where_.iter().map(String::as_str));
        for t in text {
            assert!(
                !t.contains(['\u{22ef}', '\u{2699}', '\u{2026}']),
                "{}: {t}",
                e.id
            );
        }
    }
}

#[test]
fn the_author_s_british_words_show_and_are_found_the_american_way() {
    for e in CATALOG.iter() {
        for text in [&e.name, &e.summary].into_iter().chain(&e.where_) {
            assert_eq!(*text, american(text), "{}", e.id);
        }
    }
    for (british, american) in [
        ("colour line", "color line"),
        ("favourite spells", "favorite spells"),
        ("debuff grey", "debuff gray"),
        ("colou", "colo"),
    ] {
        let found = search(&CATALOG, british);
        assert!(!found.is_empty(), "{british}");
        assert_eq!(found, search(&CATALOG, american), "{british}");
    }
}
