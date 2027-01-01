//! Auto-Loot and Auto-Sell through the real client over a scripted world: kills told apart by
//! object id from the server's own death messages, a profile from the settings folder and the player's marks, an item the server
//! refuses left once, salvage and bags, a vendor trip with its walks, and a full pack.

use std::collections::BTreeMap;

use pyreal_automation::{LineKind, Mark, Phase};
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, ScriptedVendor, SCRIPTED_PLAYER};

/// Where the character stands, and the drudges by it (a hundredth of a map unit is 2.4 m).
const HERE: (f64, f64) = (42.10, 33.60);

/// A creature of `name` a few metres off.
fn creature(id: u32, name: &str, off: (f64, f64)) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::ATTACKABLE,
        place: Some((HERE.0 + off.0, HERE.1 + off.1)),
        ..ScriptedObject::default()
    }
}

/// The corpse of `name` where it fell.
fn corpse_of(id: u32, name: &str, off: (f64, f64)) -> ScriptedObject {
    ScriptedObject {
        id,
        name: format!("Corpse of {name}"),
        obj_type: item_type::CONTAINER,
        bitfield: bitfield::CORPSE | bitfield::OPENABLE | bitfield::STUCK,
        place: Some((HERE.0 + off.0, HERE.1 + off.1)),
        ..ScriptedObject::default()
    }
}

fn item(id: u32, name: &str, container: u32, value: u32, obj_type: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        container: Some(container),
        value,
        class: id & 0xFFFF,
        burden: Some(50),
        ..ScriptedObject::default()
    }
}

/// A version-1 loot profile: value at least 5,000 kept, melee weapons salvaged, value at least
/// 1,000 sold.
fn profile() -> String {
    let rule = |name: &str, action: i32, ty: i32, lines: &[&str]| {
        let body: String = lines.iter().map(|l| format!("{l}\r\n")).collect();
        format!("{name}\r\n\r\n0;{action};{ty}\r\n{}\r\n{body}", body.len())
    };
    format!(
        "UTL\r\n1\r\n3\r\n{}{}{}",
        rule("Valuable", 1, 3, &["5000", "19"]),
        rule("Melee salvage", 2, 7, &["1"]),
        rule("Sell", 3, 3, &["1000", "19"]),
    )
}

/// A scripted character in a settings folder with `files` in its automation folder.
fn rig(
    name: &str,
    files: &[(&str, &str)],
    objects: Vec<ScriptedObject>,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let auto = dir.path().join("automation");
    std::fs::create_dir_all(&auto).expect("the automation folder");
    for (f, text) in files {
        std::fs::write(auto.join(f), text).expect("a settings file");
    }
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world("Alba", objects);
    run.place_player(HERE.0, HERE.1);
    run.advance(0.5);
    (run, dir)
}

/// The character swings at what is near for `tenths` tenths of a second.
fn fight(run: &mut PluginRun, tenths: u32) {
    for _ in 0..tenths {
        run.world_mut().combat.repeat_attacking = true;
        run.advance(0.1);
    }
    run.world_mut().combat.repeat_attacking = false;
}

/// Creature `id` dies to the character's blow, as the server tells it: the killer's notice and
/// the death motion, which the fights' events take for the character's kill.
fn kill(run: &mut PluginRun, id: u32) {
    let name = run
        .world_mut()
        .weenie(pyreal_primitives::ObjectId(id))
        .map(|w| w.pwd.name.clone())
        .unwrap_or_default();
    run.server_says(&[
        pyreal_testkit::plugins::ui_event(&pyreal_protocol::combat::VictimNotificationOther {
            message: format!("You killed {name}!"),
        }),
        pyreal_testkit::scripted_fights::death_motion(id),
    ]);
}

/// Creature `id` dies to someone else: the death motion with no notice for the character.
fn dies_to_another(run: &mut PluginRun, id: u32) {
    run.server_says(&[pyreal_testkit::scripted_fights::death_motion(id)]);
    run.advance(pyreal_plugin_host::combat_events::KILL_WAIT + 0.2);
}

fn switch(run: &mut PluginRun, f: BotFeature) {
    run.host().ask_automation(Ask::Switch(f, true));
    run.advance(0.2);
}

fn lines(run: &mut PluginRun, kind: LineKind) -> Vec<String> {
    run.host()
        .automation()
        .expect("an engine for the character")
        .engine
        .log()
        .lines()
        .filter(|l| l.kind == kind)
        .map(|l| l.text.clone())
        .collect()
}

/// Items moved from a corpse into the pack, as the client sent them.
fn picked(run: &PluginRun) -> Vec<String> {
    run.sent()
        .into_iter()
        .filter(|s| s.starts_with("put_item_in_container") || s.starts_with("stackable_merge"))
        .collect()
}

fn in_pack(run: &PluginRun, id: u32) -> bool {
    run.container_of(id) == Some(SCRIPTED_PLAYER)
}

#[test]
fn auto_loot_takes_its_own_kill_by_the_profile_and_the_keep_marks_through_the_client() {
    let opal = item(
        0x5000_0201,
        "Black Opal",
        SCRIPTED_PLAYER,
        10,
        item_type::GEM,
    );
    let (mut run, mut dir) = rig(
        "auto-loot-profile",
        &[
            (
                "auto-loot.toml",
                "profile = \"Loot.utl\"\nrynth_loot_like_kept = true\n",
            ),
            ("Loot.utl", &profile()),
        ],
        vec![opal, creature(0x8000_0501, "Drudge Skulker", (0.0, 0.01))],
    );
    run.host()
        .set_automation_marks(BTreeMap::from([(0x5000_0201, Mark::Keep)]));
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    kill(&mut run, 0x8000_0501);
    run.remove(0x8000_0501);
    let c = 0x8000_0601;
    let mut spoils = vec![corpse_of(c, "Drudge Skulker", (0.0, 0.01))];
    let mut another_opal = item(0x8000_0701, "Black Opal", c, 10, item_type::GEM);
    another_opal.class = 0x0201;
    spoils.push(another_opal);
    spoils.push(item(
        0x8000_0702,
        "Diamond Ring",
        c,
        9000,
        item_type::JEWELRY,
    ));
    spoils.push(item(
        0x8000_0703,
        "Gold Bracelet",
        c,
        1500,
        item_type::JEWELRY,
    ));
    spoils.push(item(0x8000_0704, "Torn Cloak", c, 5, item_type::CLOTHING));
    run.spawn(spoils);
    run.advance(15.0);
    assert_eq!(
        run.sent().first(),
        Some(&format!("use {c:#x}")),
        "the corpse opened first"
    );
    for id in [0x8000_0701, 0x8000_0702, 0x8000_0703] {
        assert!(in_pack(&run, id), "{id:#x} taken: {:#?}", picked(&run));
    }
    assert!(!in_pack(&run, 0x8000_0704), "no rule takes the cloak");
    let notes = lines(&mut run, LineKind::Note);
    assert!(
        notes.contains(
            &"Auto-Loot: Took 3 items from the Corpse of Drudge Skulker (#1).".to_owned()
        ),
        "{notes:#?}"
    );
    let row = run.host().automation().expect("engine").status();
    let row = row.feature(BotFeature::Loot).expect("row");
    assert_eq!(
        row.report.settings.as_deref(),
        Some("RynthAi's looter with Loot.utl. My kills.")
    );
    dir.cleanup().expect("cleaned up");
}

/// Mark Sell Loot As Junk: the Sell rule's item is handed over to be marked, the Keep rule's not,
/// and once marked, the next of its kind is still taken.
#[test]
fn auto_loot_hands_over_what_a_sell_rule_took_and_goes_on_taking_its_kind() {
    let (mut run, mut dir) = rig(
        "auto-loot-mark-sell",
        &[
            (
                "auto-loot.toml",
                "profile = \"Loot.utl\"\nrynth_mark_sell_junk = true\n",
            ),
            ("Loot.utl", &profile()),
        ],
        vec![
            creature(0x8000_0501, "Drudge Skulker", (0.0, 0.01)),
            creature(0x8000_0502, "Drudge Slinker", (0.0, 0.01)),
        ],
    );
    switch(&mut run, BotFeature::Loot);
    let bracelet = |id, corpse| {
        let mut t = item(id, "Gold Bracelet", corpse, 1500, item_type::JEWELRY);
        t.class = 0x0703;
        t
    };
    fight(&mut run, 20);
    kill(&mut run, 0x8000_0501);
    run.remove(0x8000_0501);
    let c = 0x8000_0601;
    run.spawn(vec![
        corpse_of(c, "Drudge Skulker", (0.0, 0.01)),
        bracelet(0x8000_0703, c),
        item(0x8000_0702, "Diamond Ring", c, 9000, item_type::JEWELRY),
    ]);
    run.advance(15.0);
    assert!(in_pack(&run, 0x8000_0702) && in_pack(&run, 0x8000_0703));
    assert_eq!(run.host().take_automation_junk(), [0x8000_0703]);
    run.host()
        .set_automation_marks(BTreeMap::from([(0x8000_0703, Mark::Junk)]));
    fight(&mut run, 20);
    kill(&mut run, 0x8000_0502);
    run.remove(0x8000_0502);
    let c = 0x8000_0602;
    run.spawn(vec![
        corpse_of(c, "Drudge Slinker", (0.0, 0.01)),
        bracelet(0x8000_0704, c),
    ]);
    run.advance(15.0);
    assert!(in_pack(&run, 0x8000_0704), "{:#?}", picked(&run));
    assert_eq!(run.host().take_automation_junk(), [0x8000_0704]);
    dir.cleanup().expect("cleaned up");
}

#[test]
fn auto_loot_leaves_items_like_a_keep_item_to_the_profile_while_loot_items_marked_keep_is_off() {
    let opal = item(
        0x5000_0201,
        "Black Opal",
        SCRIPTED_PLAYER,
        10,
        item_type::GEM,
    );
    let (mut run, mut dir) = rig(
        "auto-loot-like-kept-off",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
        ],
        vec![opal, creature(0x8000_0501, "Drudge Skulker", (0.0, 0.01))],
    );
    run.host()
        .set_automation_marks(BTreeMap::from([(0x5000_0201, Mark::Keep)]));
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    kill(&mut run, 0x8000_0501);
    run.remove(0x8000_0501);
    let c = 0x8000_0601;
    let mut another_opal = item(0x8000_0701, "Black Opal", c, 10, item_type::GEM);
    another_opal.class = 0x0201;
    run.spawn(vec![
        corpse_of(c, "Drudge Skulker", (0.0, 0.01)),
        another_opal,
        item(0x8000_0702, "Diamond Ring", c, 9000, item_type::JEWELRY),
    ]);
    run.advance(15.0);
    assert!(in_pack(&run, 0x8000_0702), "the profile takes the ring");
    assert!(
        !in_pack(&run, 0x8000_0701),
        "no rule takes the opal, and the carried one's Keep mark is its own: {:#?}",
        picked(&run)
    );
    dir.cleanup().expect("cleaned up");
}

/// A loot profile keeping anything worth a pyreal.
fn everything() -> String {
    let body = "1\r\n19\r\n";
    format!(
        "UTL\r\n1\r\n1\r\nAnything\r\n\r\n0;1;3\r\n{}\r\n{body}",
        body.len()
    )
}

/// The character's own file in the settings folder, as written.
fn character_file(dir: &std::path::Path) -> String {
    super::suite::servers(dir)
        .into_iter()
        .flat_map(|d| {
            std::fs::read_dir(d.join("Character"))
                .into_iter()
                .flatten()
                .flatten()
        })
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "toml"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default()
}

#[test]
fn a_profile_picked_on_the_row_changes_what_the_next_kill_gives_without_logging_out() {
    use pyreal_plugin_host::automation::LootChange;
    let ids = [0x8000_0501, 0x8000_0502, 0x8000_0503];
    let offs = [(0.0, 0.01), (0.01, 0.0), (0.0, -0.01)];
    let (mut run, mut dir) = rig(
        "auto-loot-row-profile",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
            ("Everything.utl", &everything()),
        ],
        ids.iter()
            .zip(offs)
            .map(|(id, off)| creature(*id, "Drudge Skulker", off))
            .collect(),
    );
    run.host().set_automation_marks(BTreeMap::new());
    switch(&mut run, BotFeature::Loot);
    // Each drudge dies with a ring worth 9,000 and a cloak worth 5 on it.
    let die = |run: &mut PluginRun, n: u32| -> (u32, u32) {
        let (id, off) = (ids[n as usize], offs[n as usize]);
        fight(run, 10);
        kill(run, id);
        run.remove(id);
        let c = 0x8000_0601 + n;
        let ring = 0x8000_0701 + 2 * n;
        let cloak = ring + 1;
        run.spawn(vec![
            corpse_of(c, "Drudge Skulker", off),
            item(ring, "Diamond Ring", c, 9000, item_type::JEWELRY),
            item(cloak, "Torn Cloak", c, 5, item_type::CLOTHING),
        ]);
        run.advance(15.0);
        (ring, cloak)
    };
    // Loot.utl keeps what is worth 5,000 or more.
    let (ring, cloak) = die(&mut run, 0);
    assert!(in_pack(&run, ring), "{:#?}", picked(&run));
    assert!(!in_pack(&run, cloak), "Loot.utl leaves the cloak");
    // Everything.utl, picked on the row, keeps the cloak too: no logout, the same engine.
    run.host()
        .set_automation_loot(LootChange::Profile(Some("Everything.utl".into())));
    let file = character_file(dir.path());
    assert!(file.contains("profile = \"Everything.utl\""), "{file}");
    let (ring, cloak) = die(&mut run, 1);
    assert!(
        in_pack(&run, ring) && in_pack(&run, cloak),
        "{:#?}",
        picked(&run)
    );
    let row = run.host().automation().expect("engine").status();
    assert_eq!(
        row.feature(BotFeature::Loot)
            .expect("row")
            .report
            .settings
            .as_deref(),
        Some("RynthAi's looter with Everything.utl. My kills.")
    );
    // None: the Keep marks only, and nothing here is marked.
    run.host().set_automation_loot(LootChange::Profile(None));
    assert!(!character_file(dir.path()).contains("profile ="));
    let (ring, cloak) = die(&mut run, 2);
    assert!(
        !in_pack(&run, ring) && !in_pack(&run, cloak),
        "{:#?}",
        picked(&run)
    );
    let row = run.host().automation().expect("engine").status();
    assert_eq!(
        row.feature(BotFeature::Loot)
            .expect("row")
            .report
            .settings
            .as_deref(),
        Some("RynthAi's looter with no loot profile. My kills.")
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn two_drudges_of_one_name_the_dead_ones_corpse_is_looted_and_the_living_one_fought_on() {
    let a = 0x8000_0501;
    let b = 0x8000_0502;
    let (mut run, mut dir) = rig(
        "auto-loot-two-drudges",
        &[],
        vec![
            creature(a, "Drudge Skulker", (0.0, 0.01)),
            creature(b, "Drudge Skulker", (0.01, 0.0)),
        ],
    );
    run.host().set_automation_marks(BTreeMap::new());
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    // The first dies; the second, of the same name, is still fought.
    kill(&mut run, a);
    run.remove(a);
    let first = 0x8000_0601;
    let mut ring = item(0x8000_0701, "Silver Ring", first, 10, item_type::JEWELRY);
    ring.class = 0x0201;
    run.spawn(vec![corpse_of(first, "Drudge Skulker", (0.0, 0.01))]);
    run.spawn(vec![ring]);
    // Keep marks are by class and name: a carried ring marked Keep.
    let mut carried = item(
        0x5000_0201,
        "Silver Ring",
        SCRIPTED_PLAYER,
        10,
        item_type::JEWELRY,
    );
    carried.class = 0x0201;
    run.spawn(vec![carried]);
    run.host()
        .set_automation_marks(BTreeMap::from([(0x5000_0201, Mark::Keep)]));
    fight(&mut run, 10);
    run.advance(10.0);
    assert!(
        in_pack(&run, 0x8000_0701),
        "the first drudge's corpse looted"
    );
    assert!(
        run.world_mut()
            .weenie(pyreal_primitives::ObjectId(b))
            .is_some(),
        "the second still stands"
    );
    let uses: Vec<String> = run
        .sent()
        .into_iter()
        .filter(|s| s.starts_with("use "))
        .collect();
    // Opened, then closed: a corpse is closed by the same use.
    assert_eq!(uses, vec!["use 0x80000601"; 2], "one corpse opened");
    // The second dies: its corpse, by its own id, is looted too.
    fight(&mut run, 10);
    kill(&mut run, b);
    run.remove(b);
    let second = 0x8000_0602;
    let mut ring2 = item(0x8000_0702, "Silver Ring", second, 10, item_type::JEWELRY);
    ring2.class = 0x0201;
    run.spawn(vec![
        corpse_of(second, "Drudge Skulker", (0.01, 0.0)),
        ring2,
    ]);
    run.advance(10.0);
    assert!(
        in_pack(&run, 0x8000_0702),
        "the second drudge's corpse looted"
    );
    let uses: Vec<String> = run
        .sent()
        .into_iter()
        .filter(|s| s.starts_with("use "))
        .collect();
    assert_eq!(
        uses,
        ["0x80000601", "0x80000601", "0x80000602", "0x80000602"].map(|c| format!("use {c}")),
        "each corpse opened once and closed"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_cleave_killing_three_loots_three_corpses_and_a_corpse_never_fought_for_is_left() {
    let ids = [0x8000_0501, 0x8000_0502, 0x8000_0503];
    let offs = [(0.0, 0.01), (0.01, 0.0), (0.0, -0.01)];
    let mut objects: Vec<ScriptedObject> = ids
        .iter()
        .zip(offs)
        .map(|(id, off)| creature(*id, "Mattekar", off))
        .collect();
    // A mattekar 12 m off, inside the loot range but too far to be fought.
    objects.push(creature(0x8000_0509, "Mattekar", (0.05, 0.0)));
    let (mut run, mut dir) = rig(
        "auto-loot-cleave",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
        ],
        objects,
    );
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    // One swing kills all three.
    let mut spoils = Vec::new();
    for (i, (id, off)) in ids.iter().zip(offs).enumerate() {
        kill(&mut run, *id);
        run.remove(*id);
        let c = 0x8000_0601 + u32::try_from(i).unwrap_or(0);
        spoils.push(corpse_of(c, "Mattekar", off));
        spoils.push(item(
            0x8000_0701 + u32::try_from(i).unwrap_or(0),
            "Mattekar Hide",
            c,
            6000,
            item_type::MISC,
        ));
    }
    dies_to_another(&mut run, 0x8000_0509);
    run.remove(0x8000_0509);
    let far = 0x8000_0609;
    spoils.push(corpse_of(far, "Mattekar", (0.05, 0.0)));
    spoils.push(item(
        0x8000_0709,
        "Mattekar Hide",
        far,
        6000,
        item_type::MISC,
    ));
    run.spawn(spoils);
    run.advance(30.0);
    for id in [0x8000_0701, 0x8000_0702, 0x8000_0703] {
        assert!(in_pack(&run, id), "{id:#x} looted");
    }
    assert!(!in_pack(&run, 0x8000_0709), "not this character's kill");
    let uses: Vec<String> = run
        .sent()
        .into_iter()
        .filter(|s| s.starts_with("use "))
        .collect();
    // Each is opened once, and the last one closed.
    assert_eq!(uses.len(), 4, "{uses:?}");
    assert_eq!(uses[2], uses[3], "{uses:?}");
    dir.cleanup().expect("cleaned up");
}

/// The next corpse is opened while the last pickup's motion still runs: refused, it is no empty
/// corpse and is opened again.
#[test]
fn a_corpse_the_server_is_too_busy_to_open_is_opened_again_and_looted() {
    let ids = [0x8000_0501, 0x8000_0502];
    let offs = [(0.0, 0.01), (0.01, 0.0)];
    let objects = ids
        .iter()
        .zip(offs)
        .map(|(id, off)| creature(*id, "Mattekar", off))
        .collect();
    let (run, mut dir) = rig(
        "auto-loot-too-busy",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
        ],
        objects,
    );
    let mut run = run.with_pickup_motion();
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    let mut spoils = Vec::new();
    for (i, (id, off)) in (0_u32..).zip(ids.iter().zip(offs)) {
        kill(&mut run, *id);
        run.remove(*id);
        let c = 0x8000_0601 + i;
        spoils.push(corpse_of(c, "Mattekar", off));
        spoils.push(item(
            0x8000_0701 + i,
            "Mattekar Hide",
            c,
            6000,
            item_type::MISC,
        ));
    }
    run.spawn(spoils);
    run.advance(30.0);
    let opens = run.sent().iter().filter(|s| s.starts_with("use ")).count();
    assert!(opens > 2, "one open was refused: {opens}");
    for id in [0x8000_0701, 0x8000_0702] {
        assert!(in_pack(&run, id), "{id:#x} looted");
    }
    let said = lines(&mut run, LineKind::Decision);
    assert!(!said.iter().any(|l| l.contains("was wanted")), "{said:#?}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_strangers_corpse_that_comes_before_its_kill_is_told_is_not_taken_for_the_characters_own() {
    let mine = 0x8000_0501;
    let theirs = 0x8000_0502;
    let (mut run, mut dir) = rig(
        "auto-loot-stranger-first",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
        ],
        vec![
            creature(mine, "Drudge Skulker", (0.0, 0.01)),
            creature(theirs, "Drudge Skulker", (0.01, 0.0)),
        ],
    );
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    kill(&mut run, mine);
    // Another's kill 3 m from the character's: its corpse comes before its kill is told.
    run.server_says(&[pyreal_testkit::scripted_fights::death_motion(theirs)]);
    run.advance(1.5);
    run.remove(theirs);
    // As the server describes a corpse: "Killed by" its killer.
    let killed_by = |mut c: ScriptedObject, by: &str| {
        c.strings = vec![(16, format!("Killed by {by}."))];
        c
    };
    run.spawn(vec![
        killed_by(
            corpse_of(0x8000_0602, "Drudge Skulker", (0.01, 0.0)),
            "Stranger",
        ),
        item(
            0x8000_0702,
            "Drudge Charm",
            0x8000_0602,
            6000,
            item_type::MISC,
        ),
    ]);
    run.advance(0.5);
    run.remove(mine);
    run.spawn(vec![
        killed_by(
            corpse_of(0x8000_0601, "Drudge Skulker", (0.0, 0.01)),
            "Alba",
        ),
        item(
            0x8000_0701,
            "Drudge Charm",
            0x8000_0601,
            6000,
            item_type::MISC,
        ),
    ]);
    run.advance(30.0);
    assert!(in_pack(&run, 0x8000_0701), "its own kill looted");
    assert!(!in_pack(&run, 0x8000_0702), "not this character's kill");
    let uses: Vec<String> = run
        .sent()
        .into_iter()
        .filter(|s| s.starts_with("use "))
        .collect();
    assert_eq!(uses, vec!["use 0x80000601"; 2], "opened and closed");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn an_item_the_server_refuses_or_too_heavy_is_left_once_with_its_line() {
    let (mut run, mut dir) = rig(
        "auto-loot-refused",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
        ],
        vec![creature(0x8000_0501, "Drudge Skulker", (0.0, 0.01))],
    );
    run.refuse_moves(&[(0x8000_0701, 0x0584)]);
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    kill(&mut run, 0x8000_0501);
    run.remove(0x8000_0501);
    let c = 0x8000_0601;
    let mut anvil = item(0x8000_0702, "Lugian Anvil", c, 9000, item_type::MISC);
    anvil.burden = Some(60_000);
    run.spawn(vec![
        corpse_of(c, "Drudge Skulker", (0.0, 0.01)),
        item(0x8000_0701, "Quest Key", c, 9000, item_type::MISC),
        anvil,
        item(0x8000_0703, "Diamond Ring", c, 9000, item_type::JEWELRY),
    ]);
    run.advance(20.0);
    let notes = lines(&mut run, LineKind::Note);
    for line in [
        "Auto-Loot: Left the Quest Key in the Corpse of Drudge Skulker (#1) because you can carry only one.",
        "Auto-Loot: Left the Lugian Anvil in the Corpse of Drudge Skulker (#1) because you can't carry any more weight.",
    ] {
        assert_eq!(notes.iter().filter(|l| *l == line).count(), 1, "{line}: {notes:#?}");
    }
    let tries = |run: &PluginRun, id: u32| {
        picked(run)
            .iter()
            .filter(|s| s.contains(&format!("{id:#x}")))
            .count()
    };
    assert_eq!(tries(&run, 0x8000_0701), 1, "{:#?}", picked(&run));
    assert_eq!(tries(&run, 0x8000_0702), 0);
    assert!(in_pack(&run, 0x8000_0703));
    run.advance(20.0);
    assert_eq!(tries(&run, 0x8000_0701), 1, "not tried again");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn salvage_by_the_profile_and_bags_combined_through_the_client() {
    let ust = ScriptedObject {
        id: 0x5000_0301,
        name: "Ust".into(),
        obj_type: item_type::TINKERING_TOOL,
        container: Some(SCRIPTED_PLAYER),
        ..ScriptedObject::default()
    };
    let bag = |id: u32, units: u16| ScriptedObject {
        id,
        name: format!("Salvage ({units})"),
        obj_type: item_type::TINKERING_MATERIAL,
        container: Some(SCRIPTED_PLAYER),
        useability: Some(0x08 | (0x08 << 16)),
        target_type: Some(item_type::TINKERING_MATERIAL),
        material: Some(64),
        workmanship: Some(4.0),
        structure: Some(units),
        value: u32::from(units) * 10,
        ..ScriptedObject::default()
    };
    let (mut run, mut dir) = rig(
        "auto-loot-salvage",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
        ],
        vec![
            ust,
            bag(0x5000_0401, 30),
            bag(0x5000_0402, 40),
            creature(0x8000_0501, "Drudge Skulker", (0.0, 0.01)),
        ],
    );
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    kill(&mut run, 0x8000_0501);
    run.remove(0x8000_0501);
    // The looter salvages what it took by a Salvage rule: a mace from its own kill.
    let c = 0x8000_0601;
    let mut mace = item(0x8000_0702, "Iron Mace", c, 200, item_type::MELEE_WEAPON);
    mace.material = Some(64);
    mace.workmanship = Some(5.0);
    run.spawn(vec![corpse_of(c, "Drudge Skulker", (0.0, 0.01)), mace]);
    run.advance(30.0);
    let sent = run.sent();
    assert!(
        sent.iter().any(|s| s.as_str() == "CreateTinkeringTool"),
        "the mace salvaged: {sent:#?}"
    );
    assert!(!in_pack(&run, 0x8000_0702));
    // Every bag of iron at workmanship 4 or 5 in one now.
    let bags = run.salvage_bags();
    let units: u32 = bags.iter().map(|(_, u, _)| *u).sum();
    assert_eq!(bags.len(), 1, "{bags:?}");
    assert!(units >= 70, "{bags:?}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_salvage_that_leaves_an_item_ends_at_the_servers_result() {
    let ust = ScriptedObject {
        id: 0x5000_0301,
        name: "Ust".into(),
        obj_type: item_type::TINKERING_TOOL,
        container: Some(SCRIPTED_PLAYER),
        ..ScriptedObject::default()
    };
    let (mut run, mut dir) = rig(
        "auto-loot-salvage-left",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
        ],
        vec![ust, creature(0x8000_0501, "Drudge Skulker", (0.0, 0.01))],
    );
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 20);
    kill(&mut run, 0x8000_0501);
    run.remove(0x8000_0501);
    let c = 0x8000_0601;
    let mut mace = item(0x8000_0702, "Iron Mace", c, 200, item_type::MELEE_WEAPON);
    mace.material = Some(64);
    mace.workmanship = Some(5.0);
    // Of no workmanship: the server leaves it in the pack and says so.
    let mut club = item(0x8000_0703, "Club", c, 200, item_type::MELEE_WEAPON);
    club.material = Some(64);
    run.spawn(vec![
        corpse_of(c, "Drudge Skulker", (0.0, 0.01)),
        mace,
        club,
    ]);
    run.advance(60.0);
    let log: Vec<String> = [LineKind::Decision, LineKind::Note]
        .into_iter()
        .flat_map(|k| lines(&mut run, k))
        .collect();
    assert!(!in_pack(&run, 0x8000_0702), "{log:#?}");
    assert!(in_pack(&run, 0x8000_0703), "{log:#?}");
    let said = |text: &str| log.iter().any(|l| l.contains(text));
    assert!(said("salvaging 2 items"), "{log:#?}");
    assert!(!said("had no answer"), "{log:#?}");
    dir.cleanup().expect("cleaned up");
}

#[test]
fn autosalvage_by_command_takes_only_what_nothing_protects_through_the_client() {
    const NUM_TIMES_TINKERED: u32 = 171;
    const BONDED: u32 = 33;
    const GOOD: u32 = 0x5000_0302;
    let ust = ScriptedObject {
        id: 0x5000_0301,
        name: "Ust".into(),
        obj_type: item_type::TINKERING_TOOL,
        container: Some(SCRIPTED_PLAYER),
        ..ScriptedObject::default()
    };
    let mace = |id: u32, name: &str, value: u32, ints: Vec<(u32, i32)>| {
        let mut m = item(id, name, SCRIPTED_PLAYER, value, item_type::MELEE_WEAPON);
        m.material = Some(64);
        m.workmanship = Some(5.0);
        m.ints = ints;
        m
    };
    let (mut run, mut dir) = rig(
        "auto-loot-autosalvage",
        &[
            (
                "auto-loot.toml",
                "looter = \"rynth\"
profile = \"Loot.utl\"
rynth_salvage_carried = true
",
            ),
            ("Loot.utl", &profile()),
        ],
        vec![
            ust,
            mace(GOOD, "Iron Mace", 200, Vec::new()),
            mace(
                0x5000_0303,
                "Tinkered Mace",
                200,
                vec![(NUM_TIMES_TINKERED, 1)],
            ),
            mace(0x5000_0304, "Bonded Mace", 200, vec![(BONDED, 1)]),
            mace(0x5000_0305, "Prize Mace", 6000, Vec::new()),
        ],
    );
    switch(&mut run, BotFeature::Loot);
    run.advance(10.0);
    // Nothing carried is salvaged on its own.
    assert!(in_pack(&run, GOOD));
    run.type_line("/ub autosalvage force");
    run.advance(30.0);
    let printed = run.printed();
    assert!(!in_pack(&run, GOOD), "{printed:#?}");
    for id in [0x5000_0303, 0x5000_0304, 0x5000_0305] {
        assert!(in_pack(&run, id), "{id:#x} {printed:#?}");
    }
    assert!(
        printed
            .iter()
            .any(|l| l == "Salvage would take 1 item you carry. Iron Mace."),
        "{printed:#?}"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn auto_sell_walks_to_the_vendor_when_two_slots_are_left_sells_junk_and_walks_back() {
    let vendor = ScriptedObject {
        id: 0x8000_0901,
        name: "Thomas the Shopkeeper".into(),
        obj_type: item_type::CREATURE,
        place: Some((HERE.0 + 0.05, HERE.1)),
        vendor: Some(ScriptedVendor {
            buys: u32::MAX,
            ..ScriptedVendor::default()
        }),
        ..ScriptedObject::default()
    };
    let junk = item(
        0x5000_0501,
        "Rusty Sword",
        SCRIPTED_PLAYER,
        120,
        item_type::MELEE_WEAPON,
    );
    let bracelet = item(
        0x5000_0502,
        "Gold Bracelet",
        SCRIPTED_PLAYER,
        1500,
        item_type::JEWELRY,
    );
    let keep = item(
        0x5000_0503,
        "Silver Bracelet",
        SCRIPTED_PLAYER,
        1500,
        item_type::JEWELRY,
    );
    let (mut run, mut dir) = rig(
        "auto-sell-trip",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
            // An older file's settings are passed over: the trip waits for 2 free slots.
            ("auto-sell.toml", "free_slots = 200\n"),
        ],
        vec![vendor, junk, bracelet, keep],
    );
    // The pack of 102 holds the three and 97 pebbles: 2 slots left.
    let fill: Vec<ScriptedObject> = (0..97)
        .map(|i| {
            item(
                0x5000_1000 + i,
                "Pebble",
                SCRIPTED_PLAYER,
                1,
                item_type::MISC,
            )
        })
        .collect();
    run.spawn(fill);
    run.host().set_automation_marks(BTreeMap::from([
        (0x5000_0501, Mark::Junk),
        (0x5000_0503, Mark::Keep),
    ]));
    run.set_coins(100);
    let start = run.player_place().expect("a place");
    switch(&mut run, BotFeature::VendorTrip);
    run.advance(60.0);
    let sent = run.sent();
    let sale: Vec<&String> = sent
        .iter()
        .filter(|s| s.starts_with("vendor_sell"))
        .collect();
    assert_eq!(sale.len(), 1, "{sent:#?}");
    // Each item to sell is appraised before it goes.
    for id in ["0x50000501", "0x50000502"] {
        let asked = sent.iter().position(|s| *s == format!("appraise {id}"));
        let sold = sent.iter().position(|s| s.starts_with("vendor_sell"));
        assert!(asked.is_some() && asked < sold, "{id}: {sent:#?}");
    }
    assert!(
        !run.held_items().iter().any(|(id, _, _)| *id == 0x5000_0501),
        "the junk sold"
    );
    assert!(
        !run.held_items().iter().any(|(id, _, _)| *id == 0x5000_0502),
        "the profile's sell item sold"
    );
    assert!(
        run.held_items().iter().any(|(id, _, _)| *id == 0x5000_0503),
        "the Keep-marked one kept"
    );
    assert!(
        !sent.iter().any(|s| s.starts_with("vendor_buy")),
        "nothing bought: {sent:#?}"
    );
    let end = run.player_place().expect("a place");
    let d = ((end.0 - start.0).powi(2) + (end.1 - start.1).powi(2)).sqrt();
    assert!(d < 3.0, "walked back: {start:?} to {end:?}");
    let done: Vec<String> = lines(&mut run, LineKind::Decision)
        .into_iter()
        .filter(|l| l.starts_with("Auto-Sell finished"))
        .collect();
    assert_eq!(done.len(), 1, "{done:?}");
    assert!(
        done[0].contains("Sold 2 items to Thomas the Shopkeeper"),
        "{done:?}"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_full_pack_with_no_vendor_trip_allowed_stops_looting_and_the_run_goes_on() {
    let (mut run, mut dir) = rig("auto-loot-full", &[], Vec::new());
    // A pack with no room: the scripted main pack holds as many items as its capacity says.
    let fill: Vec<ScriptedObject> = (0..102)
        .map(|i| {
            item(
                0x5000_1000 + i,
                "Pebble",
                SCRIPTED_PLAYER,
                1,
                item_type::MISC,
            )
        })
        .collect();
    run.spawn(fill);
    switch(&mut run, BotFeature::Loot);
    run.advance(3.0);
    let status = run.host().automation().expect("engine").status();
    assert_eq!(status.phase, Phase::Running);
    assert!(lines(&mut run, LineKind::Note).contains(
        &"Your pack is full and Auto-Sell can't make room, so Auto-Loot stops looting until there is room. The rest of automation goes on."
            .to_owned()
    ));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_big_corpse_is_judged_a_few_items_a_frame_and_looted_once_all_are_judged() {
    let (mut run, mut dir) = rig(
        "auto-loot-big-corpse",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &profile()),
        ],
        vec![creature(0x8000_0501, "Drudge Skulker", (0.0, 0.01))],
    );
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 10);
    kill(&mut run, 0x8000_0501);
    run.remove(0x8000_0501);
    let c = 0x8000_0601;
    let mut spoils = vec![corpse_of(c, "Drudge Skulker", (0.0, 0.01))];
    for i in 0..40 {
        spoils.push(item(
            0x8000_0700 + i,
            "Torn Cloak",
            c,
            5,
            item_type::CLOTHING,
        ));
    }
    spoils.push(item(
        0x8000_0800,
        "Diamond Ring",
        c,
        9000,
        item_type::JEWELRY,
    ));
    run.spawn(spoils);
    // Frame by frame until the corpse is open and everything in it judged.
    let mut most = 0;
    let mut frames_judging = 0;
    for _ in 0..600 {
        run.advance(1.0 / pyreal_testkit::plugins::FRAME_RATE + 1e-9);
        let l = &run.host().automation().expect("engine").looting;
        most = most.max(l.judged);
        if l.judged > 0 {
            frames_judging += 1;
        }
        if in_pack(&run, 0x8000_0800) {
            break;
        }
    }
    assert!(in_pack(&run, 0x8000_0800), "the ring looted");
    assert!(most <= 8, "at most 8 judged a frame, saw {most}");
    assert!(
        frames_judging >= 5,
        "41 items spread over frames: {frames_judging}"
    );
    let takes = picked(&run).len();
    assert_eq!(takes, 1, "{:#?}", picked(&run));
    dir.cleanup().expect("cleaned up");
}

#[test]
#[ignore = "an instrument: run in release under the quiet lock"]
fn auto_loot_snapshot_timings_over_a_big_corpse() {
    // Twenty rules, the last one keeping what is worth 5,000 or more.
    let rule = |name: &str, action: i32, ty: i32, lines: &[&str]| {
        let body: String = lines.iter().map(|l| format!("{l}\r\n")).collect();
        format!("{name}\r\n\r\n0;{action};{ty}\r\n{}\r\n{body}", body.len())
    };
    let mut rules = String::new();
    for i in 0..19 {
        rules.push_str(&rule(
            &format!("Rule {i}"),
            1,
            3,
            &[&format!("{}", 100_000 + i), "19"],
        ));
    }
    rules.push_str(&rule("Valuable", 1, 3, &["5000", "19"]));
    let text = format!("UTL\r\n1\r\n20\r\n{rules}");
    // Sixty items carried, room left for the loot.
    let carried: Vec<ScriptedObject> = (0..60)
        .map(|i| {
            item(
                0x5000_1000 + i,
                "Pebble",
                SCRIPTED_PLAYER,
                1,
                item_type::MISC,
            )
        })
        .collect();
    let mut objects = carried;
    objects.push(creature(0x8000_0501, "Drudge Skulker", (0.0, 0.01)));
    let (mut run, mut dir) = rig(
        "auto-loot-timings",
        &[
            ("auto-loot.toml", "profile = \"Loot.utl\"\n"),
            ("Loot.utl", &text),
        ],
        objects,
    );
    switch(&mut run, BotFeature::Loot);
    fight(&mut run, 10);
    kill(&mut run, 0x8000_0501);
    run.remove(0x8000_0501);
    let c = 0x8000_0601;
    let mut spoils = vec![corpse_of(c, "Drudge Skulker", (0.0, 0.01))];
    for i in 0..300 {
        let value = if i % 30 == 0 { 9000 } else { 5 };
        spoils.push(item(
            0x8000_1000 + i,
            "Torn Cloak",
            c,
            value,
            item_type::CLOTHING,
        ));
    }
    run.spawn(spoils);
    let mut took = Vec::new();
    let mut judging = Vec::new();
    let mut builds = 0;
    let mut frames = 0;
    for _ in 0..3000 {
        run.advance(1.0 / pyreal_testkit::plugins::FRAME_RATE + 1e-9);
        frames += 1;
        let l = &run.host().automation().expect("engine").looting;
        if l.builds == builds {
            continue;
        }
        builds = l.builds;
        took.push(l.took);
        if l.judged > 0 {
            judging.push(l.took);
        }
        if (0..10).all(|i| in_pack(&run, 0x8000_1000 + i * 30)) {
            break;
        }
    }
    let report = |name: &str, t: &[std::time::Duration]| {
        let total: std::time::Duration = t.iter().sum();
        let most = t.iter().max().copied().unwrap_or_default();
        let mean = total / u32::try_from(t.len().max(1)).unwrap_or(1);
        println!(
            "{name}: {} frames, mean {mean:?}, slowest {most:?}",
            t.len()
        );
    };
    println!("{frames} frames, {} builds", took.len());
    report("each build while looting", &took);
    report("builds that judged items", &judging);
    println!(
        "looted {} of 10 kept items",
        (0..10)
            .filter(|i| in_pack(&run, 0x8000_1000 + i * 30))
            .count()
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn auto_stack_leaves_a_stack_on_the_sell_list_alone_through_the_client() {
    const FULLER: u32 = 0x5000_0701;
    const LISTED: u32 = 0x5000_0702;
    let pea = |id: u32, stack: u16| ScriptedObject {
        stack: Some(stack),
        max_stack: Some(100),
        class: 77,
        ..item(id, "Lead Pea", SCRIPTED_PLAYER, 1, item_type::MISC)
    };
    let (mut run, mut dir) = rig(
        "auto-stack-sell-list",
        &[("auto-loot.toml", "looter = \"rynth\"\n")],
        vec![pea(FULLER, 90), pea(LISTED, 30)],
    );
    run.world_mut()
        .shop
        .sell_list
        .push((pyreal_primitives::ObjectId(LISTED), 1));
    switch(&mut run, BotFeature::Loot);
    run.advance(6.0);
    let merges = |run: &PluginRun| {
        run.sent()
            .into_iter()
            .filter(|s| s.starts_with("Stackable"))
            .count()
    };
    assert_eq!(merges(&run), 0, "{:#?}", run.sent());
    run.world_mut().shop.sell_list.clear();
    run.advance(6.0);
    assert_eq!(merges(&run), 1, "{:#?}", run.sent());
    dir.cleanup().expect("cleaned up");
}
