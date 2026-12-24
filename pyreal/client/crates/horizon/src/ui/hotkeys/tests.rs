//! The hotkeys' model, as RynthCore's `tools/HotkeyTests` checks its own, and the file kept for
//! the PC.

use super::*;

fn combo(text: &str) -> KeyCombo {
    parse(text).expect("a combo")
}

fn bind(text: &str, action: &str) -> HotkeyBinding {
    HotkeyBinding::new(combo(text), action, "")
}

#[test]
fn keys_have_rynthcores_names_and_aliases() {
    assert_eq!(key_name(0x41), "A");
    assert_eq!(key_name(0x35), "5");
    assert_eq!(key_name(VK_F1), "F1");
    assert_eq!(key_name(VK_F24), "F24");
    assert_eq!(key_name(VK_NUMPAD0 + 7), "Num7");
    assert_eq!(key_name(VK_ADD), "Num+");
    assert_eq!(key_name(VK_PRIOR), "PageUp");
    assert_eq!(key_name(VK_OEM_3), "`");
    assert_eq!(key_name(0xBA), ";");
    assert_eq!(key_name(0xE9), "Key 0xE9");
    for (name, vk) in [
        ("PgUp", VK_PRIOR),
        ("pgdn", VK_NEXT),
        ("PageDn", VK_NEXT),
        ("Ins", VK_INSERT),
        ("Del", VK_DELETE),
        ("Return", VK_RETURN),
        ("Spacebar", VK_SPACE),
        ("Back", VK_BACK),
        ("Plus", 0xBB),
        ("Tilde", VK_OEM_3),
        ("NumPlus", VK_ADD),
        ("Numpad4", VK_NUMPAD0 + 4),
        ("kp9", VK_NUMPAD0 + 9),
        ("Scroll", VK_SCROLL),
        ("scrolllock", VK_SCROLL),
    ] {
        assert_eq!(combo(name), KeyCombo::new(vk, Mods::NONE), "{name}");
    }
}

#[test]
fn combos_read_and_write_as_rynthcore_writes_them() {
    let c = combo("Ctrl+Shift+F1");
    assert_eq!(c, KeyCombo::new(VK_F1, Mods::CTRL | Mods::SHIFT));
    assert_eq!(c.to_string(), "Ctrl+Shift+F1");
    // Spaces and case don't matter, and the modifiers are written in one order.
    assert_eq!(combo("shift + alt + num+").to_string(), "Alt+Shift+Num+");
    assert_eq!(combo("control+ctl+X").to_string(), "Ctrl+X");
    // A `+` at the end is the key's own.
    assert_eq!(combo("Ctrl+Num+"), KeyCombo::new(VK_ADD, Mods::CTRL));
    assert_eq!(KeyCombo::default().to_string(), "(none)");
    for text in [
        "Ctrl+F1",
        "Alt+Shift+Num3",
        "Shift+PageDown",
        "Ctrl+Alt+Shift+`",
        "F24",
    ] {
        assert_eq!(combo(text).to_string(), text);
    }
}

#[test]
fn a_combo_that_is_no_key_is_refused_with_why() {
    assert_eq!(parse("  ").unwrap_err(), "No key given.");
    assert!(parse("Ctrl")
        .unwrap_err()
        .contains("Add a key to the modifier"));
    assert!(parse("Ctrl+Shift")
        .unwrap_err()
        .contains("Add a key to the modifier"));
    assert!(parse("Ctrl+Banana")
        .unwrap_err()
        .starts_with("Unknown key 'Banana'."));
    assert!(parse("Esc")
        .unwrap_err()
        .starts_with("Esc can't be a hotkey."));
    assert!(parse("Shift+Escape").unwrap_err().starts_with("Esc can't"));
}

#[test]
fn which_keys_type_nothing_bind_and_are_modifiers() {
    assert!(types_nothing(VK_F1) && types_nothing(VK_PAUSE) && types_nothing(VK_SCROLL));
    assert!(!types_nothing(0x41) && !types_nothing(VK_RETURN));
    assert!(is_modifier_key(VK_LSHIFT) && is_modifier_key(VK_RMENU) && is_modifier_key(VK_LWIN));
    assert!(!is_bindable(VK_ESCAPE) && !is_bindable(0xE9) && is_bindable(VK_F5()));
    assert_eq!(normalize_vk(VK_RCONTROL, true), VK_CONTROL);
    assert_eq!(normalize_vk(VK_RETURN, true), 0, "the numpad's Enter");
    assert_eq!(normalize_vk(VK_RETURN, false), VK_RETURN);
}

#[allow(non_snake_case)]
const fn VK_F5() -> u32 {
    VK_F1 + 4
}

#[test]
fn every_rynthcore_action_is_kept_with_its_id_and_those_pyreal_lacks_say_why() {
    let ids: Vec<&str> = built_ins().map(|a| a.id).collect();
    for id in [
        "macro",
        "combat",
        "buffing",
        "navigation",
        "looting",
        "meta",
        "forcerebuff",
        "heal",
        "stamina",
        "mana",
        "patrol",
        "autosort",
        "reload",
        "panel:RynthAi",
        "panel:Radar",
        "panel:Dungeon Map",
        "panel:Damage",
        "panel:Loot Editor",
        "panel:Bounties",
        "vt:metastate",
        "vt:targetlock",
        "vt:cancelforcebuff",
        "vt:meleemid",
        "vt:lootthiscont",
    ] {
        assert!(ids.contains(&id), "{id}");
    }
    assert_eq!(ids.len(), 49);
    for a in built_ins() {
        if let Err(why) = a.does {
            assert!(why.ends_with('.'), "{}: {why}", a.id);
        }
    }
    let offered = |id: &str| find(id).expect(id).offered();
    for id in ["reload", "vt:targetlock", "panel:Radar"] {
        assert!(!offered(id), "{id}");
    }
    for id in [
        "macro",
        "meta",
        "patrol",
        "heal",
        "stamina",
        "mana",
        "vt:recharge",
        "vt:navprio",
        "vt:meleehigh",
        "panel:Settings",
        "panel:Lua",
    ] {
        assert!(offered(id), "{id}");
    }
}

#[test]
fn actions_resolve_loosely_and_folded_ids_find_their_action() {
    let id = |t: &str| resolve(t).map(|a| a.id);
    assert_eq!(id("combat"), Some("combat"));
    assert_eq!(id("Toggle Combat"), Some("combat"));
    assert_eq!(id("panel dungeonmap"), Some("panel:Dungeon Map"));
    assert_eq!(id("dungeon map"), Some("panel:Dungeon Map"));
    assert_eq!(id("meleemid"), Some("vt:meleemid"));
    assert_eq!(id("Start/Stop"), Some("macro"));
    assert_eq!(id("vt:startstop"), Some("macro"));
    assert_eq!(id("forcebuff"), Some("forcerebuff"));
    // Pyreal has nothing for these, so they are not offered.
    assert_eq!(id("reload"), None);
    assert_eq!(id("monsters"), None);
    assert_eq!(resolve_any("monsters").map(|a| a.id), Some("panel:Damage"));
    assert_eq!(find("vt:combat").map(|a| a.id), Some("combat"));
    assert_eq!(find("panel:Monsters").map(|a| a.id), Some("panel:Damage"));
    let (a, p) = resolve_with_param("metastate Hunting Mobs").expect("a param");
    assert_eq!((a.id, p.as_str()), (META_STATE_ID, "Hunting Mobs"));
    assert!(resolve_with_param("combat now").is_none());
}

#[test]
fn a_binding_is_described_as_the_list_shows_it() {
    let mut b = bind("F5", "combat");
    assert_eq!(describe(&b), "Toggle Combat");
    b.action = "vt:meleelow".into();
    assert_eq!(describe(&b), "MeleeLow (More macro actions)");
    b.action = META_STATE_ID.into();
    assert_eq!(describe(&b), "Meta state (none picked)");
    b.command = "Hunting".into();
    assert_eq!(describe(&b), "Meta state Hunting");
    b.action = COMMAND.into();
    b.command = "/ra start".into();
    assert_eq!(describe(&b), "Chat command /ra start");
    b.action = "vt:spin".into();
    assert_eq!(describe(&b), "Unknown action 'vt:spin'");
    let line = chat_for(
        "/vt setmetastate {0}",
        &HotkeyBinding::new(combo("F2"), META_STATE_ID, " Pull "),
    );
    assert_eq!(line, "/vt setmetastate Pull");
}

#[test]
fn a_press_matches_only_its_exact_modifiers_and_only_what_fires() {
    let mut list = vec![
        bind("Ctrl+F1", "combat"),
        bind("F2", "reload"),
        bind("F2", "meta"),
    ];
    assert_eq!(
        find_binding(&list, combo("Ctrl+F1")).map(|b| b.action.as_str()),
        Some("combat")
    );
    assert!(find_binding(&list, combo("Ctrl+Shift+F1")).is_none());
    assert!(find_binding(&list, combo("F1")).is_none());
    // Reload is kept but never fires, so the next binding on F2 does.
    assert_eq!(
        find_binding(&list, combo("F2")).map(|b| b.action.as_str()),
        Some("meta")
    );
    list[0].enabled = false;
    assert!(find_binding(&list, combo("Ctrl+F1")).is_none());
    assert!(find_binding(&list, KeyCombo::default()).is_none());
}

#[test]
fn typing_holds_back_all_but_the_keys_that_type_nothing() {
    assert_eq!(gate(false, false, combo("F1")), Gate::NotInWorld);
    assert_eq!(gate(true, true, combo("A")), Gate::Typing);
    assert_eq!(gate(true, true, combo("Ctrl+A")), Gate::Typing);
    assert_eq!(gate(true, true, combo("Shift+F3")), Gate::Fire);
    assert_eq!(gate(true, true, combo("Pause")), Gate::Fire);
    assert_eq!(gate(true, true, combo("ScrollLock")), Gate::Fire);
    assert_eq!(gate(true, false, combo("A")), Gate::Fire);
}

#[test]
fn conflicts_are_warned_about_and_the_higher_of_two_fires() {
    let mut list = vec![
        bind("F5", "combat"),
        bind("F5", "meta"),
        bind("F6", "looting"),
    ];
    assert_eq!(shadowed(&list), [1]);
    let w = warnings(&list, combo("F5"), None, None);
    assert_eq!(
        w,
        [
            "F5 is also bound to \"Toggle Combat\". That one fires because it is higher in the list.",
            "F5 is also bound to \"Toggle Meta\". That one fires because it is higher in the list.",
        ]
    );
    // Editing the first: the other is lower, so this one fires.
    let w = warnings(&list, combo("F5"), Some(0), None);
    assert_eq!(
        w,
        ["F5 is also bound to \"Toggle Meta\". This one fires because it is higher in the list."]
    );
    list[0].enabled = false;
    assert!(shadowed(&list).is_empty());
    assert!(warnings(&list, combo("F5"), Some(1), None)[0].ends_with("That one is switched off."));
    // The game's keys, where Pyreal's own key bindings can't be read.
    let w = warnings(&[], combo("W"), None, None);
    assert_eq!(
        w,
        ["The game moves your character with W. While the hotkey is on, the game doesn't get that key."]
    );
    assert!(warnings(&[], combo("Shift+W"), None, None).len() == 1);
    assert!(warnings(&[], combo("Ctrl+W"), None, None).is_empty());
    assert!(warnings(&[], combo("Shift+Space"), None, None).is_empty());
    assert!(warnings(&[], combo("3"), None, None)[0].contains("number keys"));
    // Pyreal's own, where they can be read, in their place.
    let keys = [
        (combo("W"), "Forward".to_owned()),
        (combo("F5"), "Combat Mode".to_owned()),
        (combo("F5"), "Peace Mode".to_owned()),
    ];
    assert!(warnings(&[], combo("W"), None, Some(&keys))[0]
        .starts_with("Pyreal's key bindings use W for Forward."));
    assert_eq!(
        warnings(&[], combo("F5"), None, Some(&keys)),
        ["Pyreal's key bindings use F5 for Combat Mode and Peace Mode. While the hotkey is on, the game doesn't get that key."]
    );
    assert!(warnings(&[], combo("Space"), None, Some(&keys)).is_empty());
}

#[test]
fn the_key_bindings_pages_names_read_as_combos() {
    assert_eq!(read_game_key("Ctrl + W"), Some(combo("Ctrl+W")));
    assert_eq!(read_game_key("Up Arrow"), Some(combo("Up")));
    assert_eq!(read_game_key("Page Up"), Some(combo("PageUp")));
    assert_eq!(read_game_key("Mouse Wheel"), None);
}

#[test]
fn the_rc_hotkey_words_read_as_rynthcore_reads_them() {
    assert_eq!(parse_command(""), Verb::Help);
    assert_eq!(parse_command("ls"), Verb::List);
    assert_eq!(parse_command("ON"), Verb::On);
    assert_eq!(parse_command("off"), Verb::Off);
    assert_eq!(parse_command("off F5"), Verb::Disable(combo("F5")));
    assert_eq!(parse_command("on ctrl+1"), Verb::Enable(combo("Ctrl+1")));
    assert_eq!(parse_command("rm Alt+F2"), Verb::Remove(combo("Alt+F2")));
    assert_eq!(
        parse_command("add F5 macro"),
        Verb::Add {
            combo: combo("F5"),
            action: "macro".into(),
            command: String::new()
        }
    );
    assert_eq!(
        parse_command("bind Ctrl+F1 /ra start"),
        Verb::Add {
            combo: combo("Ctrl+F1"),
            action: COMMAND.into(),
            command: "/ra start".into()
        }
    );
    assert_eq!(
        parse_command("add F3 metastate Pull Here"),
        Verb::Add {
            combo: combo("F3"),
            action: META_STATE_ID.into(),
            command: "Pull Here".into()
        }
    );
    let error = |t: &str| match parse_command(t) {
        Verb::Error(e) => e,
        v => panic!("{t}: {v:?}"),
    };
    assert!(error("add F3 vt:metastate").contains("needs a state"));
    assert!(error("add F3").starts_with("/rc hotkey add <combo>"));
    assert!(error("add F6 reload").starts_with("Pyreal can't do Reload the engine."));
    assert!(error("add F6 dance").starts_with("Unknown action 'dance'."));
    assert!(error("remove").starts_with("Which key?"));
    assert!(error("spin").starts_with("Unknown hotkey command /rc hotkey spin."));
    assert!(error("add Esc macro").starts_with("Esc can't"));
}

/// RynthCore's own file, as its Settings and `/rc hotkey` write it.
const RYNTHCORE_FILE: &str = "# RynthCore hotkeys (Settings > Hotkeys, /rc hotkey). Shared by every client on this PC.\r\n# One per line: on|off <TAB> combo <TAB> action <TAB> chat command (action \"command\").\r\nenabled=1\r\ndefaults=1\r\non\tF6\theal\t\r\non\tCtrl+F1\tcommand\t/ra start\r\noff\tAlt+Shift+Num3\tvt:metastate\tPull\r\non\tF9\tpanel:Dungeon Map\t\r\nbad line\r\non\tCtrl+Banana\tcombat\t\r\non\tF10\t\t\r\n";

#[test]
fn rynthcores_file_reads_as_it_is_and_writes_back_the_same() {
    let f = parse_file(RYNTHCORE_FILE);
    assert!(f.enabled);
    assert_eq!(f.defaults_applied, 1);
    assert_eq!(
        f.bindings,
        [
            HotkeyBinding::new(combo("F6"), "heal", ""),
            HotkeyBinding::new(combo("Ctrl+F1"), COMMAND, "/ra start"),
            HotkeyBinding {
                enabled: false,
                ..HotkeyBinding::new(combo("Alt+Shift+Num3"), META_STATE_ID, "Pull")
            },
            HotkeyBinding::new(combo("F9"), "panel:Dungeon Map", ""),
        ]
    );
    let text = serialize(&f);
    assert!(text.contains("enabled=1\ndefaults=1\n"));
    assert!(text.contains("on\tF6\theal\t\n"));
    assert!(text.contains("on\tCtrl+F1\tcommand\t/ra start\n"));
    assert!(text.contains("off\tAlt+Shift+Num3\tvt:metastate\tPull\n"));
    assert_eq!(parse_file(&text), f);
    // An action that keeps no text writes none, and a tab in a command is a space.
    let mut f = HotkeyFile {
        enabled: false,
        ..HotkeyFile::default()
    };
    f.bindings
        .push(HotkeyBinding::new(combo("F2"), "combat", "stray"));
    f.bindings
        .push(HotkeyBinding::new(combo("F3"), COMMAND, "/a\tb"));
    let text = serialize(&f);
    assert!(text.contains("enabled=0\n") && !text.contains("defaults="));
    assert!(text.contains("on\tF2\tcombat\t\n"));
    assert!(text.contains("on\tF3\tcommand\t/a b\n"));
    assert_eq!(parse_file(""), HotkeyFile::default());
}

#[test]
fn the_editor_saves_only_what_it_can_and_opens_a_binding_as_it_is() {
    let mut e = Editor::open(None, None);
    assert!(e.waiting && e.action == "macro" && e.enabled);
    assert_eq!(e.binding(), Err("Pick a key first."));
    e.waiting = false;
    e.combo = combo("F5");
    assert_eq!(
        e.binding(),
        Ok(HotkeyBinding::new(combo("F5"), "macro", ""))
    );
    e.action = COMMAND.into();
    e.command = "ra start".into();
    assert!(e.binding().is_err());
    e.command = " /ra start ".into();
    assert_eq!(e.binding().map(|b| b.command), Ok("/ra start".into()));
    e.action = META_STATE_ID.into();
    assert_eq!(e.binding(), Err("Pick the state first."));
    e.param = "Pull".into();
    assert_eq!(e.binding().map(|b| b.command), Ok("Pull".into()));
    e.action = "reload".into();
    assert!(e.binding().is_err(), "Pyreal can't do it");
    // An old id opens as the action it is now.
    let old = HotkeyBinding {
        enabled: false,
        ..HotkeyBinding::new(combo("F7"), "vt:startstop", "")
    };
    let e = Editor::open(Some(2), Some(&old));
    assert_eq!(
        (e.action.as_str(), e.index, e.enabled, e.waiting),
        ("macro", Some(2), false, false)
    );
}

/// A folder of its own for one test, under the build's temporary folder.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-hotkeys-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

#[test]
fn the_file_is_read_at_start_written_on_every_change_and_read_again_when_another_client_changes_it()
{
    let dir = scratch("file");
    let path = dir.join(FILE_NAME);
    std::fs::write(&path, RYNTHCORE_FILE).expect("written");
    let mut h = Hotkeys::default();
    h.load(Some(path.clone()));
    assert_eq!(h.bindings().len(), 4);
    h.add(bind("F11", "looting"));
    h.set_enabled(false);
    assert!(!h.write_failed);
    let read = parse_file(&std::fs::read_to_string(&path).expect("read"));
    assert!(!read.enabled);
    assert_eq!(read.bindings.len(), 5);
    assert!(h.move_by(4, -1));
    assert!(!h.move_by(0, -1));
    assert!(h.remove_at(0));
    let read = parse_file(&std::fs::read_to_string(&path).expect("read"));
    assert_eq!(read.bindings[2].action, "looting");
    // Another client writes the file: it is read again on the next look.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let mut other = HotkeyFile::default();
    other.bindings.push(bind("F12", "meta"));
    std::fs::write(&path, serialize(&other)).expect("written");
    h.follow(10.0);
    assert_eq!(h.bindings(), other.bindings.as_slice());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_saved_in_another_text_or_with_a_byte_order_mark_loses_no_hotkey() {
    let dir = scratch("text");
    let path = dir.join(FILE_NAME);
    std::fs::write(
        &path,
        b"enabled=0\non\tF5\tcommand\t/say caf\xE9\non\tF6\tmeta\t\n",
    )
    .expect("written");
    let mut h = Hotkeys::default();
    h.load(Some(path.clone()));
    h.add(bind("F11", "looting"));
    let read = parse_file(&std::fs::read_to_string(&path).expect("read"));
    assert_eq!(read.bindings.len(), 3);
    assert_eq!(read.bindings[0].command, "/say caf\u{e9}");
    assert!(!parse_file("\u{feff}enabled=0\n").enabled);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The press of `text`'s key, as the host gives it, with the modifiers held.
fn press(h: &mut Hotkeys, text: &str, typing: bool) -> bool {
    let c = combo(text);
    h.key(c.vk as usize, 0, true, c.mods, true, typing, true)
}

fn release(h: &mut Hotkeys, text: &str) -> bool {
    let c = combo(text);
    h.key(c.vk as usize, 0, false, c.mods, true, false, true)
}

#[test]
fn a_fresh_press_fires_once_and_its_repeats_are_taken_too() {
    let mut h = Hotkeys::default();
    h.add(bind("F5", "combat"));
    assert!(press(&mut h, "F5", false));
    assert_eq!(h.fired.len(), 1);
    assert!(press(&mut h, "F5", false), "a repeat is the hotkey's");
    assert!(press(&mut h, "F5", false));
    assert_eq!(h.fired.len(), 1, "fires once");
    assert!(!release(&mut h, "F5"), "the release goes on");
    assert!(press(&mut h, "F5", false));
    assert_eq!(h.fired.len(), 2, "the next press fires");
    release(&mut h, "F5");
    // Held before the binding fired nothing: its repeats stay the game's.
    assert!(!press(&mut h, "F6", false));
    h.add(bind("F6", "meta"));
    assert!(!press(&mut h, "F6", false), "a repeat never fires");
    // Unbound, off, or with other modifiers: the game's.
    assert!(!press(&mut h, "Ctrl+F5", false));
    h.set_enabled(false);
    release(&mut h, "F5");
    assert!(!press(&mut h, "F5", false));
    assert_eq!(h.fired.len(), 2);
}

#[test]
fn typing_holds_a_key_back_but_an_f_key_and_says_why() {
    let mut h = Hotkeys::default();
    h.add(bind("Q", "combat"));
    h.add(bind("F4", "meta"));
    assert!(!press(&mut h, "Q", true));
    assert_eq!(h.last_gate, Gate::Typing);
    release(&mut h, "Q");
    assert!(press(&mut h, "F4", true));
    assert_eq!(h.fired.len(), 1);
    assert!(
        !h.key(0x51, 0, true, Mods::NONE, false, false, true),
        "not in the world"
    );
    assert_eq!(h.last_gate, Gate::NotInWorld);
    h.key(0x51, 0, false, Mods::NONE, false, false, true);
    assert!(
        !h.key(0x51, 0, true, Mods::NONE, true, false, false),
        "nothing fires while laying out"
    );
}

#[test]
fn a_capture_takes_the_next_key_with_its_modifiers_and_esc_cancels() {
    let mut h = Hotkeys::default();
    h.begin_capture();
    assert!(
        !h.key(
            VK_LCONTROL as usize,
            0x1D,
            true,
            Mods::CTRL,
            true,
            false,
            true
        ),
        "a modifier goes on"
    );
    assert!(h.key(0xE9, 0, true, Mods::CTRL, true, false, true));
    assert_eq!(h.capture_note(), "Key 0xE9 can't be a hotkey.");
    assert!(h.key(
        VK_RETURN as usize,
        0xE01C,
        true,
        Mods::CTRL,
        true,
        false,
        true
    ));
    assert!(h.capture_note().contains("numpad's Enter"));
    assert_eq!(h.take_capture(), None, "still waiting");
    assert!(h.key(0x47, 0, true, Mods::CTRL, true, false, true));
    assert_eq!(h.take_capture(), Some(Some(combo("Ctrl+G"))));
    assert_eq!(h.take_capture(), None);
    assert!(h.fired.is_empty());
    h.begin_capture();
    assert!(
        h.key(VK_ESCAPE as usize, 1, true, Mods::NONE, true, false, true),
        "Esc is the capture's"
    );
    assert_eq!(h.take_capture(), Some(None));
    // One that waits too long ends.
    h.follow(1.0);
    h.begin_capture();
    h.follow(20.0);
    assert!(!h.capturing());
}

#[test]
fn rc_hotkey_answers_and_changes_the_hotkeys() {
    let mut h = Hotkeys::default();
    let say = |h: &mut Hotkeys, args: &str| h.command(args, None);
    assert_eq!(say(&mut h, "")[0], USAGE);
    assert!(say(&mut h, "list")[0].starts_with("No hotkeys assigned."));
    assert_eq!(
        say(&mut h, "add F5 combat"),
        ["Hotkey added. F5 runs Toggle Combat."]
    );
    let added = say(&mut h, "add F5 /ra start");
    assert_eq!(added[0], "Hotkey added. F5 runs Chat command /ra start.");
    assert!(added[1].starts_with("F5 is also bound to \"Toggle Combat\"."));
    assert_eq!(
        say(&mut h, "list"),
        [
            "Your hotkeys, which are on.",
            "  F5 runs Toggle Combat",
            "  F5 runs Chat command /ra start (never fires, as an earlier hotkey has this key)",
        ]
    );
    assert_eq!(say(&mut h, "disable F5"), ["F5 is switched off."]);
    assert_eq!(say(&mut h, "off F5"), ["No hotkey on F5 to switch off."]);
    assert_eq!(
        say(&mut h, "off")[0],
        "Hotkeys disabled. Your bindings are saved. Type /rc hotkey on to enable them."
    );
    assert!(!h.enabled());
    assert_eq!(
        say(&mut h, "add F7 meta").last().map(String::as_str),
        Some("Hotkeys are off. /rc hotkey on turns them on.")
    );
    assert_eq!(say(&mut h, "on"), ["Hotkeys on."]);
    assert_eq!(say(&mut h, "remove F5"), ["Removed 2 hotkeys on F5."]);
    assert_eq!(say(&mut h, "remove F5"), ["No hotkey on F5."]);
    let status = say(&mut h, "status");
    assert_eq!(
        status[0],
        "Hotkeys on, 1 bound, kept nowhere, as Pyreal has no settings folder here."
    );
    assert_eq!(status[1], "No hotkey was held back.");
    let actions = say(&mut h, "actions");
    assert_eq!(
        actions[0],
        "Built-in actions, or any chat command starting with /."
    );
    assert!(actions[1].starts_with("  macro, combat, buffing"));
    assert!(!actions.concat().contains("reload"), "{actions:?}");
    assert!(actions.iter().any(
        |l| l.starts_with("  More macro actions are vt:metastate <state>, vt:cancelforcebuff")
    ));
}
