//! Combat procs: every line of the recognition table read, a Dirty Fighting line placed on the
//! body whose look came, the player's Dirty Fighting time on the attack heights, and each proc's
//! words over the one it landed on.

use pyreal_client_contract::combat_mode::MELEE;
use pyreal_client_model::chat::text_type;
use pyreal_client_model::combat::{attack_conditions, attacker_notification_line, damage_type};
use pyreal_horizon::ui::combat_numbers::{words, CombatNumbers, Shown, Side};
use pyreal_horizon::ui::game::{BlipKind, ChatLine, GameState, Nameplate, Relation, Skill, Target};
use pyreal_horizon::ui::procs::{
    flagged, openers, recognise, Dirty, Line, LineKind, Proc, Procs, DIRTY_COLOUR, DIRTY_SECONDS,
    LINES, SPELLS,
};
use pyreal_primitives::ObjectId;

use crate::Harness;

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const DRUDGE: ObjectId = ObjectId(0x8300_0701);
const OTHER_DRUDGE: ObjectId = ObjectId(0x8300_0702);

fn chat(ty: u32, text: &str) -> ChatLine {
    ChatLine {
        chat_type: u8::try_from(ty).unwrap(),
        text: text.into(),
        window: 0,
    }
}

fn plate(id: ObjectId, at: (f32, f32), selected: bool) -> Nameplate {
    Nameplate {
        id,
        name: "Drudge Skulker".into(),
        x: at.0,
        y: at.1,
        kind: if selected {
            BlipKind::Selected
        } else {
            BlipKind::Creature
        },
        selected,
        bounds: pyreal_horizon::draw::Rect::new(at.0 - 40.0, at.1, 80.0, 160.0),
        distance: Some(4.0),
        nearness: 1.0,
    }
}

/// The player "Tester" in melee with Dirty Fighting trained: two Drudge Skulkers near, the
/// further one selected.
fn fight() -> GameState {
    let mut state = GameState::preview();
    state.in_world = true;
    state.connected = true;
    state.name = "Tester".into();
    state.player_id = Some(PLAYER);
    state.combat_mode = MELEE;
    state.combat_bar.requested_attack_height = 2;
    state.combat_bar.desired_power = 0.5;
    state.skills = vec![Skill {
        name: "Dirty Fighting".into(),
        id: 52,
        training: 2,
        ..Skill::default()
    }];
    state.target = Some(Target {
        id: OTHER_DRUDGE,
        name: "Drudge Skulker".into(),
        relation: Relation::Engaged,
        ..Target::default()
    });
    state.nameplates = vec![
        plate(DRUDGE, (700.0, 420.0), false),
        plate(OTHER_DRUDGE, (1200.0, 400.0), true),
    ];
    state
}

/// The game's line for a Dirty Fighting effect, as the server words it.
fn dirty(by: &str, spell: &str, on: &str) -> ChatLine {
    chat(
        text_type::COMBAT,
        &format!("Dirty Fighting! {by} delivers a {spell} to {on}!"),
    )
}

/// Each row of the line table read from a line the server sends, and the spells of each kind.
#[test]
fn every_proc_line_reads_its_proc_and_who_it_shows_over() {
    let line = |proc, by: Option<&str>, on: Option<&str>| Line {
        proc,
        by: by.map(str::to_owned),
        on: on.map(str::to_owned),
    };
    let rows: [(&str, Line); 5] = [
        (
            "Dirty Fighting! Tester delivers a Bleeding Assault to Drudge Skulker!",
            line(
                Proc::Dirty(Dirty::Bleed, "Bleeding Assault"),
                Some("Tester"),
                Some("Drudge Skulker"),
            ),
        ),
        (
            "The cloak of Tester weaves the magic of Halo of Frost!",
            line(Proc::Cloak("Halo of Frost"), None, Some("Tester")),
        ),
        (
            "Your cloak reduced the damage from 120 down to 60!",
            line(Proc::CloakReduced, None, None),
        ),
        (
            "The cloak of Lord Dread reduced the damage from 88 down to 44!",
            line(Proc::CloakReduced, None, Some("Lord Dread")),
        ),
        (
            "Aetheria surges on Drudge Skulker with the power of Surge of Affliction!",
            line(
                Proc::Surge("Surge of Affliction"),
                None,
                Some("Drudge Skulker"),
            ),
        ),
    ];
    assert_eq!(rows.len(), LINES.len());
    for (text, want) in &rows {
        for ty in [text_type::COMBAT, text_type::MAGIC] {
            assert_eq!(
                recognise(u8::try_from(ty).unwrap(), text).as_ref(),
                Some(want)
            );
        }
        // The timestamp the game puts in front changes nothing.
        let stamped = format!("14:02:31 {text}");
        assert_eq!(recognise(6, &stamped).as_ref(), Some(want), "{stamped}");
        // Speech that says the same is not the game's line.
        assert_eq!(recognise(2, text), None, "{text}");
    }
    // Every spell of the table, in the line of its kind and in no other.
    for (spell, proc) in SPELLS {
        let kind = match proc {
            Proc::Dirty(..) => LineKind::Dirty,
            Proc::Cloak(_) => LineKind::Cloak,
            Proc::Surge(_) => LineKind::Surge,
            _ => unreachable!("{spell}"),
        };
        assert_eq!(proc.words(), spell);
        for (template, k) in LINES.iter().filter(|(_, k)| *k != LineKind::Reduced) {
            let text = template
                .replace("{by}", "Aun Tester")
                .replace("{on}", "Mu-miyah Grappler")
                .replace("{spell}", spell);
            let read = recognise(6, &text);
            if *k == kind {
                assert_eq!(read.map(|l| l.proc), Some(proc), "{text}");
            } else {
                assert_eq!(read, None, "{text}");
            }
        }
    }
    // A spell the table does not know, and lines that are not the template's.
    for text in [
        "Dirty Fighting! Tester delivers a Rusty Spoon to Drudge Skulker!",
        "Dirty Fighting! Tester delivers a Bleeding Blow to !",
        "Your cloak reduced the damage from many down to 60!",
        "You cast Bleeding Blow on Drudge Skulker.",
    ] {
        assert_eq!(recognise(6, text), None, "{text}");
    }
}

/// Each Dirty Fighting effect answers to its attack height and its look, as the server sends them.
#[test]
fn each_dirty_fighting_effect_has_its_height_and_its_look() {
    let of = |d: Dirty| (d.height(), d.script());
    assert_eq!(of(Dirty::Attack), (1, 171));
    assert_eq!(of(Dirty::Healing), (1, 170));
    assert_eq!(of(Dirty::Bleed), (2, 173));
    assert_eq!(of(Dirty::Defense), (3, 172));
    assert_eq!(pyreal_horizon::ui::procs::at_height(2), [Dirty::Bleed]);
}

/// Sneak Attack and Overpower come from the line's openers and from a world's hit flags; a
/// critical hit and Recklessness are not procs.
#[test]
fn sneak_attack_and_overpower_come_from_the_hit_and_nothing_else_does() {
    let line = |conditions| {
        attacker_notification_line("Drudge", damage_type::SLASH, 0.3, 9, true, conditions)
    };
    let all = attack_conditions::OVERPOWER
        | attack_conditions::SNEAK_ATTACK
        | attack_conditions::RECKLESSNESS;
    assert_eq!(openers(&line(all)), [Proc::Overpower, Proc::SneakAttack]);
    assert_eq!(openers(&line(attack_conditions::RECKLESSNESS)), []);
    assert_eq!(
        openers("Sneak Attack! You scorch Drudge for 80 points with Flame Bolt VI."),
        [Proc::SneakAttack]
    );
    assert_eq!(
        openers("You slash Drudge for 9 points of slashing damage!"),
        []
    );

    use pyreal_client_model::combat::DamageHit;
    let mut h = DamageHit {
        flags: DamageHit::FLAG_SNEAK | DamageHit::FLAG_OVERPOWER | DamageHit::FLAG_CRIT,
        ..DamageHit::default()
    };
    assert_eq!(flagged(&h), [Proc::Overpower, Proc::SneakAttack]);
    h.flags = DamageHit::FLAG_CRIT | DamageHit::FLAG_KILLING_BLOW;
    assert_eq!(flagged(&h), []);
}

/// What is in the air over each body, in the order it came.
fn shown(n: &CombatNumbers) -> Vec<(ObjectId, String)> {
    n.numbers.iter().map(|n| (n.id, words(&n.hit))).collect()
}

/// A Sneak Attack's words stand over its number, from the line or from a world's hit, and not
/// while their switch is off.
#[test]
fn a_sneak_attack_shows_its_words_over_the_hit_s_number() {
    let mut state = fight();
    state.combat_lines = vec![chat(
        text_type::COMBAT_SELF,
        "Sneak Attack! You slash Drudge Skulker for 20 points of slashing damage!",
    )];
    let mut n = CombatNumbers::default();
    n.take(&state, 0.0);
    assert_eq!(
        shown(&n),
        [
            (OTHER_DRUDGE, "Sneak Attack".to_owned()),
            (OTHER_DRUDGE, "20".to_owned())
        ]
    );
    assert_eq!(n.numbers[0].hit.side, Side::Outgoing);

    // A world's hit names the body, and a Drudge's Overpower on the player shows over them.
    use pyreal_client_model::combat::DamageHit;
    let mut state = fight();
    state.damage_feed = true;
    state.damage_hits = vec![DamageHit {
        attacker: DRUDGE.0,
        target: PLAYER.0,
        vital: DamageHit::HEALTH,
        source: DamageHit::SOURCE_MELEE,
        flags: DamageHit::FLAG_OVERPOWER,
        amount: 31,
        damage_type: 0x4,
        spell_id: 0,
    }];
    let mut n = CombatNumbers::default();
    n.take(&state, 0.0);
    assert_eq!(
        shown(&n),
        [(PLAYER, "Overpower".to_owned()), (PLAYER, "31".to_owned())]
    );
    assert_eq!(n.numbers[0].hit.side, Side::Incoming);

    n = CombatNumbers::default();
    n.switches.procs = false;
    n.take(&state, 0.0);
    assert_eq!(shown(&n), [(PLAYER, "31".to_owned())]);
}

/// The player's Dirty Fighting line goes on the Drudge Skulker whose look came, though another of
/// that name is the selection.
#[test]
fn a_dirty_fighting_line_goes_on_the_body_whose_look_came() {
    let mut state = fight();
    state.new_chat = vec![dirty("Tester", "Bleeding Blow", "Drudge Skulker")];
    state.proc_scripts = vec![(DRUDGE, 173)];
    let mut procs = Procs::default();
    procs.take(&state, 0.0);
    assert_eq!(procs.landed.len(), 1);
    let l = procs.landed[0];
    assert_eq!(
        (l.on, l.proc, l.side),
        (
            DRUDGE,
            Proc::Dirty(Dirty::Bleed, "Bleeding Blow"),
            Side::Outgoing
        )
    );
    // A look of another effect does not place it: the line waits, then goes on the selection.
    let mut state = fight();
    state.new_chat = vec![dirty("Tester", "Unbalancing Blow", "Drudge Skulker")];
    state.proc_scripts = vec![(DRUDGE, 173)];
    let mut procs = Procs::default();
    procs.take(&state, 0.0);
    assert!(procs.landed.is_empty(), "waits for its look");
    state.new_chat.clear();
    state.proc_scripts.clear();
    procs.take(&state, 0.1);
    assert!(procs.landed.is_empty(), "still waits");
    procs.take(&state, 0.3);
    assert_eq!(
        procs.landed.iter().map(|l| l.on).collect::<Vec<_>>(),
        [OTHER_DRUDGE]
    );
    // A look that comes a frame after its line still places it.
    let mut state = fight();
    state.new_chat = vec![dirty("Tester", "Unbalancing Blow", "Drudge Skulker")];
    let mut procs = Procs::default();
    procs.take(&state, 0.0);
    state.new_chat.clear();
    state.proc_scripts = vec![(DRUDGE, 172)];
    procs.take(&state, 0.05);
    assert_eq!(
        procs.landed.iter().map(|l| l.on).collect::<Vec<_>>(),
        [DRUDGE]
    );
}

/// A Drudge's Dirty Fighting on the player shows over the player and keeps no time on the attack
/// heights, which the player's own effects show for twenty seconds, renewed by a new one.
#[test]
fn the_player_s_own_dirty_fighting_keeps_time_and_one_on_the_player_does_not() {
    let mut state = fight();
    state.new_chat = vec![dirty("Drudge Skulker", "Unbalancing Blow", "Tester")];
    let mut procs = Procs::default();
    procs.take(&state, 0.0);
    let l = procs.landed[0];
    assert_eq!((l.on, l.side), (PLAYER, Side::Incoming));
    assert!(procs.dirty.is_empty());

    // A high attack sets off two effects, which the high attack height shows together.
    state.new_chat = vec![
        dirty("Tester", "Blinding Blow", "Drudge Skulker"),
        dirty("Tester", "Traumatic Blow", "Drudge Skulker"),
    ];
    state.proc_scripts = vec![(OTHER_DRUDGE, 171), (OTHER_DRUDGE, 170)];
    procs.take(&state, 1.0);
    let (spells, left) = procs.up(OTHER_DRUDGE, 1, 1.0).expect("high is up");
    assert_eq!(spells, ["Blinding Blow", "Traumatic Blow"]);
    assert!((left - DIRTY_SECONDS).abs() < 1e-9);
    assert_eq!(procs.up(OTHER_DRUDGE, 2, 1.0), None);
    assert_eq!(procs.up(DRUDGE, 1, 1.0), None);

    state.new_chat.clear();
    state.proc_scripts.clear();
    procs.take(&state, 16.0);
    assert!((procs.up(OTHER_DRUDGE, 1, 16.0).unwrap().1 - 5.0).abs() < 1e-9);
    // Another Blinding Blow renews its own time only.
    state.new_chat = vec![dirty("Tester", "Blinding Blow", "Drudge Skulker")];
    state.proc_scripts = vec![(OTHER_DRUDGE, 171)];
    procs.take(&state, 16.0);
    state.new_chat.clear();
    state.proc_scripts.clear();
    procs.take(&state, 21.5);
    let (spells, left) = procs.up(OTHER_DRUDGE, 1, 21.5).expect("renewed");
    assert_eq!(spells, ["Blinding Blow"]);
    assert!((left - 14.5).abs() < 1e-9);
    procs.take(&state, 36.5);
    assert_eq!(procs.up(OTHER_DRUDGE, 1, 36.5), None);
}

/// A cloak's or a surge's broadcast shows over the player or the selection alone; a cloak's
/// reduction always over the player.
#[test]
fn cloak_and_surge_lines_show_only_over_the_player_or_the_selection() {
    let landed = |text: &str| {
        let mut state = fight();
        state.new_chat = vec![chat(text_type::MAGIC, text)];
        let mut procs = Procs::default();
        procs.take(&state, 0.0);
        procs
            .landed
            .iter()
            .map(|l| (l.on, l.side))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        landed("Aetheria surges on Tester with the power of Surge of Destruction!"),
        [(PLAYER, Side::Incoming)]
    );
    assert_eq!(
        landed("Aetheria surges on Drudge Skulker with the power of Surge of Festering!"),
        [(OTHER_DRUDGE, Side::Outgoing)]
    );
    assert_eq!(
        landed("Aetheria surges on Someone Else with the power of Surge of Protection!"),
        []
    );
    assert_eq!(
        landed("The cloak of Someone Else weaves the magic of Cloaked in Skill!"),
        []
    );
    assert_eq!(
        landed("Your cloak reduced the damage from 120 down to 60!"),
        [(PLAYER, Side::Incoming)]
    );
}

/// The quads drawn this frame in `colour`.
fn in_colour(h: &Harness, colour: u32) -> Vec<pyreal_horizon::draw::Rect> {
    h.list
        .quads
        .iter()
        .filter(|q| q.colour == colour)
        .map(|q| q.dst)
        .collect()
}

/// The middle of the medium attack height's button at 1920 by 1080, as the power bar's tests
/// find it.
const MEDIUM: (f32, f32) = (
    685.0 + 550.0 - 104.0 + 52.0,
    1080.0 - 138.0 + 8.0 - 34.5 - 26.0,
);

/// The Bleeding Blow's words rise over the Drudge it landed on, the medium attack height shows a
/// strip that shortens as its time runs out, and its tip says what Dirty Fighting does there and
/// how long is left. With the switch off none of it shows.
#[test]
fn a_dirty_fighting_effect_shows_over_its_body_and_on_its_attack_height() {
    let mut h = Harness::with_built_in_art();
    let mut state = fight();
    h.frame(&state);
    state.new_chat = vec![dirty("Tester", "Bleeding Blow", "Drudge Skulker")];
    state.proc_scripts = vec![(OTHER_DRUDGE, 173)];
    h.frame(&state);
    state.new_chat.clear();
    state.proc_scripts.clear();
    h.frame(&state);
    let words: Vec<_> =
        h.ui.hud
            .combat_numbers
            .numbers
            .iter()
            .filter(|n| matches!(n.hit.shown, Shown::Proc(_)))
            .map(|n| (n.id, words(&n.hit)))
            .collect();
    assert_eq!(words, [(OTHER_DRUDGE, "Bleeding Blow".to_owned())]);
    let first = in_colour(&h, DIRTY_COLOUR);
    // The words (their quads) and the strip.
    let strip = first
        .iter()
        .filter(|r| r.h <= 3.0 && r.w > 20.0)
        .copied()
        .max_by(|a, b| a.w.total_cmp(&b.w))
        .expect("the strip on the medium height");
    assert!((strip.y - MEDIUM.1).abs() < 16.0, "{strip:?}");
    for _ in 0..120 {
        h.frame(&state);
    }
    let later = in_colour(&h, DIRTY_COLOUR)
        .into_iter()
        .filter(|r| r.h <= 3.0 && r.w > 1.0 && (r.y - strip.y).abs() < 0.5)
        .map(|r| r.w)
        .fold(0.0_f32, f32::max);
    assert!(
        later < strip.w * 0.95 && later > strip.w * 0.8,
        "{later} of {}",
        strip.w
    );

    h.move_to(MEDIUM.0, MEDIUM.1);
    h.frame(&state);
    h.frame(&state);
    let (title, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    assert_eq!(title, "Attack Medium");
    assert_eq!(
        lines[1],
        "Dirty Fighting at this height makes the target bleed."
    );
    assert_eq!(
        lines[2],
        "Bleeding Blow is on your target for 18 more seconds."
    );

    // Without Dirty Fighting trained the tip says nothing of it.
    state.skills.clear();
    h.frame(&state);
    let (_, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    assert!(!lines.iter().any(|l| l.contains("Dirty")), "{lines:?}");

    h.ui.hud.combat_numbers.switches.procs = false;
    h.frame(&state);
    assert!(in_colour(&h, DIRTY_COLOUR).is_empty());
}

/// The spells the table knows are the End of Retail data's, and Dirty Fighting's last as long as
/// the attack heights show.
#[test]
#[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
fn the_table_s_spells_are_the_data_s() {
    use pyreal_assets::Decode as _;
    use pyreal_primitives::AssetSource as _;
    let store = pyreal_dat::testing::open_store_or_fail();
    let id = pyreal_primitives::DataId(0x0E00_000E);
    let table = pyreal_assets::tables::SpellTable::decode_payload(id, &store.read(id).unwrap())
        .expect("the spell table");
    for (name, proc) in SPELLS {
        let spell = table
            .spells
            .values()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name} in the data"));
        if let Proc::Dirty(..) = proc {
            let lasts = spell.duration.map(|d| d.0);
            assert_eq!(lasts, Some(DIRTY_SECONDS), "{name}");
        }
    }
}
