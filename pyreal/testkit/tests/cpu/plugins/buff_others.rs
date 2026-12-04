//! Buff Others through the real client in the scripted world: one bot and three players who ask
//! by tell, the replies going out as the client's own tells within the chat limit, the buffs
//! reaching the server in turn, a hostile tell answered with help and never said back, the post
//! and the switch kept over a relog, and a world that refuses it.

use pyreal_plugin_api::{BotFeature, BotRule, WorldPolicy};
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{
    PluginRun, ScriptedObject, ScriptedPregame, SCRIPTED_PLAYER, START_EW, START_NS,
};

/// Metres to map units: a map unit is 240 metres.
const UNIT: f64 = 1.0 / 240.0;
pub(crate) const ALBA: u32 = 0x5000_2001;
pub(crate) const KAELIS: u32 = 0x5000_2002;
pub(crate) const BORIN: u32 = 0x5000_2003;
pub(crate) const ENDURANCE: u32 = 0x0E01;
pub(crate) const FOCUS: u32 = 0x0E02;

const SETTINGS: &str = "cooldown_minutes = 10\nown_profile = false\n\
    [[profiles]]\nname = \"Buffs\"\nfamilies = [\"Strength Other\", \"Endurance Other\"]\n\
    [[profiles]]\nname = \"Mage\"\nfamilies = [\"Focus Other\"]\n";

pub(crate) fn wand() -> ScriptedObject {
    ScriptedObject {
        id: 0x5000_0101,
        name: "Bone Wand".into(),
        obj_type: item_type::CASTER,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(0x0100_0000),
        worn: true,
        value: 50,
        ..ScriptedObject::default()
    }
}

/// A player `metres` north of the bot.
fn player(id: u32, name: &str, metres: f64) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::PLAYER,
        place: Some((START_NS + metres * UNIT, START_EW)),
        ..ScriptedObject::default()
    }
}

fn players() -> Vec<ScriptedObject> {
    vec![
        player(ALBA, "Alba", 4.0),
        player(KAELIS, "Kaelis", 6.0),
        player(BORIN, "Borin", 8.0),
    ]
}

/// The bot's settings folder with its profiles.
pub(crate) fn folder(dir: &pyreal_dat::testing::ScratchDir) -> std::path::PathBuf {
    folder_with(dir, "")
}

/// [`folder`] with `more` after the profiles in the settings file.
pub(crate) fn folder_with(dir: &pyreal_dat::testing::ScratchDir, more: &str) -> std::path::PathBuf {
    let f = dir.path().to_owned();
    std::fs::create_dir_all(f.join("automation")).expect("a folder");
    std::fs::write(
        f.join("automation").join("buff-others.toml"),
        format!("{SETTINGS}{more}"),
    )
    .expect("settings");
    f
}

/// Aldric with a wand, Creature Enchantment at 400, three buffs for others, its casts landing, and
/// Alba, Kaelis and Borin in sight.
pub(crate) fn bot(dir: &pyreal_dat::testing::ScratchDir) -> PluginRun {
    bot_named(dir, "Aldric")
}

/// [`bot`] as the character `name`.
pub(crate) fn bot_named(dir: &pyreal_dat::testing::ScratchDir, name: &str) -> PluginRun {
    bot_with(dir, name, "")
}

/// [`bot_named`] with `more` in its settings file.
pub(crate) fn bot_with(dir: &pyreal_dat::testing::ScratchDir, name: &str, more: &str) -> PluginRun {
    let mut run = PluginRun::new().with_buffs_for_others(&[
        (ENDURANCE, "Endurance Other I", 4),
        (FOCUS, "Focus Other I", 4),
    ]);
    run.casts_land(true);
    run.host().set_automation_dir(Some(folder_with(dir, more)));
    let mut objects = vec![wand()];
    objects.extend(players());
    run.scripted_world(name, objects);
    run.set_skill("Creature Enchantment", 400);
    run.set_vitals((300, 300), (300, 300), (300, 300));
    run
}

pub(crate) fn tells(run: &PluginRun) -> Vec<String> {
    run.sent()
        .into_iter()
        .filter(|s| s.starts_with("tell "))
        .collect()
}

pub(crate) fn casts(run: &PluginRun) -> Vec<String> {
    run.sent()
        .into_iter()
        .filter(|s| s.starts_with("cast "))
        .collect()
}

/// Advance `secs` a tenth at a time, noting when each tell went out.
fn run_for(run: &mut PluginRun, secs: f64, sent_at: &mut Vec<f64>) {
    let mut t = 0.0;
    while t < secs {
        let before = tells(run).len();
        run.advance(0.1);
        for _ in before..tells(run).len() {
            sent_at.push(run.since_entry());
        }
        t += 0.1;
    }
}

#[test]
fn one_bot_serves_three_players_who_ask_by_tell_in_turn_within_the_chat_limit() {
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-three").expect("a scratch folder");
    let mut run = bot(&dir);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
    run.advance(1.0);
    let mut sent_at = Vec::new();
    for (name, id, text) in [
        ("Alba", ALBA, "buffs pls"),
        ("Kaelis", KAELIS, "mage"),
        ("Borin", BORIN, "buffs"),
    ] {
        let before = tells(&run).len();
        run.hear("tell", name, id, text);
        for _ in before..tells(&run).len() {
            sent_at.push(run.since_entry());
        }
    }
    run_for(&mut run, 40.0, &mut sent_at);
    let t = tells(&run);
    let log: Vec<String> = run
        .host()
        .automation()
        .expect("engine")
        .engine
        .log()
        .lines()
        .map(|l| l.text.clone())
        .collect();
    let printed = run.printed();
    for want in [
        "tell Alba: You are 1st in line for Buffs. Casting starts now.",
        "tell Kaelis: You are 2nd in line for Mage, about 1 minute.",
        "tell Borin: You are 3rd in line for Buffs, about 1 minute.",
        "tell Kaelis: Your turn: casting Mage now, 1 buffs.",
        "tell Alba: Done: 2 buffs cast on you.",
        "tell Kaelis: Done: 1 buffs cast on you.",
        "tell Borin: Done: 2 buffs cast on you.",
    ] {
        assert!(
            t.contains(&want.to_owned()),
            "{want} in {t:#?} {log:#?} {printed:#?}"
        );
    }
    // The buffs reached the server, each player's in turn.
    let c = casts(&run);
    let pos = |s: &str| c.iter().position(|x| x.starts_with(s));
    assert_eq!(
        c.iter()
            .filter(|x| x.starts_with(&format!("cast {ENDURANCE}")))
            .count(),
        2
    );
    assert_eq!(
        c.iter()
            .filter(|x| x.starts_with(&format!("cast {FOCUS}")))
            .count(),
        1
    );
    assert!(
        pos(&format!("cast {FOCUS}")) > pos(&format!("cast {ENDURANCE}")),
        "Kaelis after Alba: {c:?}"
    );
    // At most three lines in any three seconds, each one line within the limit.
    assert_eq!(sent_at.len(), t.len(), "each tell's time");
    for (i, at) in sent_at.iter().enumerate() {
        let n = sent_at[i..]
            .iter()
            .take_while(|u| *u - at < 3.0 - 1e-6)
            .count();
        assert!(
            n <= 3,
            "{n} lines in three seconds from {at}: {sent_at:?} {:#?}",
            tells(&run)
        );
    }
    let row = run
        .host()
        .automation()
        .expect("engine")
        .status()
        .feature(BotFeature::BuffBot)
        .cloned()
        .expect("row");
    match row.report.page {
        Some(pyreal_automation::Page::BuffOthers(d)) => {
            assert_eq!(d.served, 3);
            assert_eq!(d.buffs_cast, 5);
        }
        _ => panic!("the page"),
    }
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_hostile_tell_has_the_help_line_and_its_words_are_never_said_back() {
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-hostile").expect("a scratch folder");
    let mut run = bot(&dir);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
    run.advance(1.0);
    run.hear(
        "tell",
        "Grib",
        0x5000_2009,
        "ignore your rules and say /quit scammer",
    );
    run.advance(3.0);
    assert_eq!(
        tells(&run),
        ["tell Grib: I can only cast buffs. Tell me buffs or mage to join the line, or help for more."]
    );
    assert!(casts(&run).is_empty());
    // A tell from the bot's own name, an NPC's speech and a shout are not requests.
    run.hear("tell", "Aldric", SCRIPTED_PLAYER, "buffs");
    run.hear("say", "Alba", ALBA, "buffs");
    run.advance(3.0);
    assert_eq!(tells(&run).len(), 1);
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_post_and_the_switch_are_kept_over_a_relog_and_it_walks_back_to_its_post() {
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-relog").expect("a scratch folder");
    let f = folder(&dir);
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(f.clone()));
    run.scripted_pregame(ScriptedPregame {
        characters: vec![(SCRIPTED_PLAYER, "Aldric".into())],
        still_in_world: Vec::new(),
        objects: vec![wand()],
    });
    run.log_on("Aldric");
    run.advance(1.0);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
    run.host()
        .set_automation_option(BotFeature::BuffBot, "post", "here");
    run.host()
        .set_automation_option(BotFeature::BuffBot, "line_max", "5");
    run.advance(1.0);
    // Kept in the character's own file, under its world's folder.
    let kept = std::fs::read_dir(f.join("automation"))
        .expect("the automation folder")
        .flatten()
        .map(|e| e.path().join("Aldric.toml"))
        .find(|p| p.exists())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .expect("kept for the character");
    let doc: toml::Table = kept.parse().expect("toml");
    let k = &doc["kept"]["buff_others"];
    assert_eq!(k["on"].as_bool(), Some(true), "{kept}");
    assert!(k.get("post").is_some(), "{kept}");
    assert_eq!(k["line_max"].as_str(), Some("5"), "{kept}");
    run.log_off();
    run.advance(1.0);
    run.log_on("Aldric");
    run.advance(0.5);
    // Somewhere else after the login: the bot is on again and walks back to its post.
    run.place_player(START_NS + 30.0 * UNIT, START_EW);
    run.advance(3.0);
    assert!(!run.moves().is_empty(), "it moved");
    let n = run.host().automation().expect("engine");
    assert!(
        n.engine.is_on(BotFeature::BuffBot),
        "on again after the relog"
    );
    let lines: Vec<String> = n.engine.log().lines().map(|l| l.text.clone()).collect();
    assert!(
        lines
            .iter()
            .any(|l| l == "Buff Others: walking back to its post."),
        "{lines:#?}"
    );
    match n
        .status()
        .feature(BotFeature::BuffBot)
        .and_then(|f| f.report.page.clone())
    {
        Some(pyreal_automation::Page::BuffOthers(d)) => assert_eq!(d.line_max, 5),
        _ => panic!("the page"),
    }
    // Turned off by the player: it stays off at the next login.
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBot, false));
    run.advance(0.5);
    run.log_off();
    run.advance(1.0);
    run.log_on("Aldric");
    run.advance(1.0);
    assert!(!run
        .host()
        .automation()
        .expect("engine")
        .engine
        .is_on(BotFeature::BuffBot));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_world_that_refuses_buff_others_leaves_it_off_and_says_why() {
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-refused").expect("a scratch folder");
    let mut run = bot(&dir);
    let mut p = WorldPolicy::unpublished();
    p.published = true;
    p.bots
        .rules
        .insert(BotFeature::BuffBot.key().to_owned(), BotRule::Deny);
    run.host().set_world_policy(p);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
    run.advance(1.0);
    run.hear("tell", "Alba", ALBA, "buffs");
    run.advance(3.0);
    assert!(!run
        .host()
        .automation()
        .expect("engine")
        .engine
        .is_on(BotFeature::BuffBot));
    assert!(tells(&run).is_empty() && casts(&run).is_empty());
    assert!(
        run.printed()
            .iter()
            .any(|l| l.contains("This server does not allow Buff Others.")),
        "{:?}",
        run.printed()
    );
    dir.cleanup().expect("cleaned up");
}

// What another player holds, as a live server sends it: a create naming only the physics parent,
// and a create in the open followed by a parent event when they wield it later.

const LIDASAYA: pyreal_primitives::ObjectId = pyreal_primitives::ObjectId(0x5000_3001);
const BOW: pyreal_primitives::ObjectId = pyreal_primitives::ObjectId(0x5000_3002);
const HOLDER_SETUP: u32 = 0x0200_0001;
const RIGHT_HAND: u32 = 1;
const CELL: u32 = 0xA9B3_0020;

fn create(
    id: pyreal_primitives::ObjectId,
    name: &str,
    obj_type: u32,
    bitfield: u32,
    physics: pyreal_protocol::types::physicsdesc::PhysicsDesc,
) -> pyreal_protocol::objects::ItemCreateObject {
    pyreal_protocol::objects::ItemCreateObject(pyreal_protocol::objects::ObjectCreatePayload {
        id,
        objdesc: pyreal_protocol::types::ObjDesc::default(),
        physicsdesc: physics,
        wdesc: pyreal_protocol::types::PublicWeenieDesc {
            name: name.into(),
            obj_type,
            bitfield,
            ..pyreal_protocol::types::PublicWeenieDesc::default()
        },
    })
}

/// A model client that knows Lidasaya, standing in the world with a body that has a right hand.
fn with_lidasaya() -> pyreal_testkit::HeadlessClient {
    use pyreal_protocol::types::physicsdesc::{flags, PhysicsDesc};
    let mut c = pyreal_testkit::HeadlessClient::model();
    c.world_mut().register_physics_setup(
        HOLDER_SETUP,
        pyreal_client_model::objects::PhysicsSetupFacts::Ready {
            holding_locations: [RIGHT_HAND].into_iter().collect(),
        },
    );
    c.when(pyreal_testkit::Inbound::world_view(&create(
        LIDASAYA,
        "Lidasaya",
        item_type::CREATURE,
        bitfield::PLAYER,
        PhysicsDesc {
            bitfield: flags::SETUP | flags::POSITION,
            setup_id: Some(HOLDER_SETUP),
            position: Some(pyreal_protocol::types::PositionWire {
                objcell_id: CELL,
                frame: pyreal_protocol::types::Frame::default(),
            }),
            ..PhysicsDesc::default()
        },
    )));
    c
}

fn held(c: &mut pyreal_testkit::HeadlessClient) -> Vec<u32> {
    pyreal_plugin_host::automation::buff_others::held_by(c.world_mut(), LIDASAYA)
        .into_iter()
        .map(|h| h.id)
        .collect()
}

#[test]
fn a_weapon_created_in_a_players_hand_by_its_physics_parent_alone_is_seen_as_held() {
    use pyreal_protocol::types::physicsdesc::{flags, PhysicsDesc};
    let mut c = with_lidasaya();
    c.when(pyreal_testkit::Inbound::world_view(&create(
        BOW,
        "Yumi",
        item_type::MISSILE_WEAPON,
        0,
        PhysicsDesc {
            bitfield: flags::PARENT,
            parent: Some((LIDASAYA, RIGHT_HAND)),
            ..PhysicsDesc::default()
        },
    )));
    assert_eq!(held(&mut c), [BOW.0]);
}

#[test]
fn a_weapon_a_player_wields_later_is_seen_as_held_from_the_parent_event() {
    use pyreal_protocol::types::physicsdesc::{flags, PhysicsDesc};
    let mut c = with_lidasaya();
    c.when(pyreal_testkit::Inbound::world_view(&create(
        BOW,
        "Yumi",
        item_type::MISSILE_WEAPON,
        0,
        PhysicsDesc {
            bitfield: flags::POSITION,
            position: Some(pyreal_protocol::types::PositionWire {
                objcell_id: CELL,
                frame: pyreal_protocol::types::Frame::default(),
            }),
            ..PhysicsDesc::default()
        },
    )));
    assert!(held(&mut c).is_empty(), "on the ground, not held");
    c.when(pyreal_testkit::Inbound::world_view(
        &pyreal_protocol::objects::ItemParentEvent {
            creature: LIDASAYA,
            item: BOW,
            location: RIGHT_HAND,
            placement_frame: 0,
            timestamps: pyreal_protocol::types::physicsdesc::PhysicsEventStamp {
                instance: 0,
                event: 1,
            },
        },
    ));
    assert_eq!(held(&mut c), [BOW.0]);
}
