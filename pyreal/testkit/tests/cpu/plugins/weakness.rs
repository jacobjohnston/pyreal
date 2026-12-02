//! The weakness tables in the client: Auto-Combat taking up the weapon Pyreal's table says gets
//! through best, a world's own table outranking it and read again when it changes, the blows
//! landed learned and kept per world, and the selected monster's row for its tooltip.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::weakness::{LEARNED_FILE, REFETCH, WORLD_FILE};
use pyreal_plugin_host::automation::Ask;
use pyreal_plugin_host::{HttpRequest, HttpResponse, PluginNet};
use pyreal_rules::weenie::{bitfield, item_type};
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, SCRIPTED_PLAYER};
use pyreal_testkit::scripted_fights::ScriptedFights;

const HERE: (f64, f64) = (42.10, 33.60);
const SWORD: u32 = 0x5000_0901;
const AXE: u32 = 0x5000_0902;
const GOLEM: u32 = 0x8000_0901;
const PLAYER_NAMED_LIKE_A_SKULKER: u32 = 0x5000_0999;
const MELEE: u32 = 0x0010_0000;
/// Int property 45, a weapon's damage type: slash 1, fire 16.
const DAMAGE_TYPE: u32 = 45;
const URL: &str = "https://alba.example/weakness.tsv";

/// The world's table server: what it answers at each address, changed as a test goes.
#[derive(Debug, Clone, Default)]
struct WorldServer {
    files: Rc<RefCell<BTreeMap<String, String>>>,
    asked: Rc<RefCell<Vec<String>>>,
    ended: Vec<(i64, String)>,
}

impl PluginNet for WorldServer {
    fn start(&mut self, id: i64, request: HttpRequest) {
        self.asked.borrow_mut().push(request.url.clone());
        self.ended.push((id, request.url));
    }

    fn poll(&mut self) -> Vec<(i64, Result<HttpResponse, String>)> {
        let files = self.files.borrow();
        self.ended
            .drain(..)
            .map(|(id, url)| {
                let r = files.get(&url).map(|body| HttpResponse {
                    status: 200,
                    content_type: Some("text/tab-separated-values".into()),
                    body: body.as_bytes().to_vec(),
                });
                (id, r.ok_or_else(|| "not found".to_owned()))
            })
            .collect()
    }
}

fn weapon(id: u32, name: &str, damage: i32, worn: bool) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type: item_type::MELEE_WEAPON,
        container: Some(SCRIPTED_PLAYER),
        locations: Some(MELEE),
        worn,
        value: 50,
        ints: vec![(DAMAGE_TYPE, damage)],
        ..ScriptedObject::default()
    }
}

/// An Ice Golem as the End of Retail's database numbers it (wcid 196), or `class`.
fn golem(class: u32, name: &str) -> ScriptedObject {
    ScriptedObject {
        id: GOLEM,
        name: name.into(),
        class,
        obj_type: item_type::CREATURE,
        bitfield: bitfield::ATTACKABLE,
        place: Some((HERE.0, HERE.1 + 0.01)),
        health: Some((300, 300)),
        ..ScriptedObject::default()
    }
}

/// A world table with one row: `name` at `class`, its blows' shares as given.
fn world_table(class: u32, name: &str, slash: f32, fire: f32) -> String {
    let row = [slash, 0.5, 0.5, fire, 0.5, 0.5, 0.5, 0.5]
        .map(|v| v.to_string())
        .join("\t");
    format!(
        "format = 1\nworld = Alba\nera = eor\nmade = 2026-12-01\nsource = Alba's database\n---\n{class}\t{name}\t13\t{row}\t{row}\n"
    )
}

fn rig(
    name: &str,
    server: Option<&WorldServer>,
    objects: Vec<ScriptedObject>,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let auto = dir.path().join("automation");
    std::fs::create_dir_all(&auto).expect("the automation folder");
    std::fs::write(
        auto.join("auto-combat.toml"),
        "[[monster]]\nname = \"Ice Golem\"\npriority = 1\nweapon = \"auto\"\n[[monster]]\nname = \"Hollow Golem\"\npriority = 1\nweapon = \"auto\"\n",
    )
    .expect("the rules");
    let mut run = PluginRun::new().with_fights(ScriptedFights::new(20));
    if let Some(s) = server {
        run = run.with_net(Box::new(s.clone()));
    }
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.host()
        .set_weakness_table(server.map(|_| URL.to_owned()));
    let mut all = vec![
        weapon(SWORD, "Jagged Sword", 1, true),
        weapon(AXE, "Fire Axe", 16, false),
    ];
    all.extend(objects);
    run.scripted_world("Alba", all);
    run.place_player(HERE.0, HERE.1);
    run.set_vitals((400, 400), (400, 400), (400, 400));
    run.advance(0.5);
    (run, dir)
}

fn wielded(run: &PluginRun, id: u32) -> bool {
    run.sent()
        .iter()
        .any(|s| s.contains("wield") && s.contains(&format!("{id:#x}")))
}

fn fight(run: &mut PluginRun) {
    run.host()
        .ask_automation(Ask::Switch(BotFeature::Combat, true));
    run.advance(8.0);
}

#[test]
fn auto_combat_takes_up_the_weapon_pyreals_table_says_gets_through_best() {
    let (mut run, _dir) = rig("weakness-pyreal", None, vec![golem(196, "Ice Golem")]);
    fight(&mut run);
    let sent = run.sent();
    // The weapons' damage is read first, each once, then the axe is taken up.
    let read = |id: u32| {
        sent.iter()
            .filter(|s| **s == format!("appraise {id:#x}"))
            .count()
    };
    assert_eq!((read(SWORD), read(AXE)), (1, 1), "{sent:#?}");
    assert!(wielded(&run, AXE), "fire for the Ice Golem: {sent:#?}");
    let tested = {
        let n = run.host().automation().expect("an engine");
        let field = n.field().expect("the field").clone();
        let m = field.monster(GOLEM).expect("the golem").clone();
        assert_eq!(m.wcid, Some(196));
        n.combat.test(&m, &field, None)
    };
    assert!(
        tested
            .iter()
            .any(|l| l == "Damage: fire, as the weakness table says."),
        "{tested:?}"
    );
}

#[test]
fn a_worlds_own_table_outranks_pyreals_and_is_read_again_when_it_changes() {
    let server = WorldServer::default();
    server
        .files
        .borrow_mut()
        .insert(URL.into(), world_table(196, "Ice Golem", 1.4, 0.5));
    let (mut run, dir) = rig(
        "weakness-world",
        Some(&server),
        vec![golem(196, "Ice Golem")],
    );
    run.advance(0.5);
    assert_eq!(server.asked.borrow().as_slice(), [URL], "fetched at login");
    assert_eq!(
        run.host().weakness_words("Ice Golem").as_deref(),
        Some("Weak to slashing."),
        "the world's row, not Pyreal's"
    );
    let kept = dir
        .path()
        .join("automation")
        .join("unknown")
        .join(WORLD_FILE);
    assert!(kept.exists() || dir.path().join("automation").read_dir().unwrap().count() > 1);
    fight(&mut run);
    assert!(!wielded(&run, AXE), "{:#?}", run.sent());
    // The world changes its table; the client reads it at the next fetch.
    server
        .files
        .borrow_mut()
        .insert(URL.into(), world_table(196, "Ice Golem", 0.5, 1.6));
    run.advance(REFETCH / 2.0);
    assert_eq!(server.asked.borrow().len(), 1);
    run.advance(REFETCH / 2.0 + 1.0);
    assert_eq!(server.asked.borrow().len(), 2, "fetched again");
    assert_eq!(
        run.host().weakness_words("Ice Golem").as_deref(),
        Some("Weak to fire.")
    );
}

#[test]
fn blows_landed_are_learned_per_world_and_used_where_no_table_has_the_creature() {
    let (mut run, dir) = rig(
        "weakness-learned",
        None,
        vec![golem(90_001, "Hollow Golem")],
    );
    assert_eq!(
        run.host().weakness_words("Hollow Golem"),
        None,
        "no table has it"
    );
    fight(&mut run);
    run.advance(5.0);
    let words = run.host().weakness_words("Hollow Golem");
    assert_eq!(
        words.as_deref(),
        Some("No clear weakness. Learned from your own fights."),
        "{:#?}",
        run.sent()
    );
    run.host().flush();
    let world_dirs: Vec<_> = std::fs::read_dir(dir.path().join("automation"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.path().join(LEARNED_FILE).exists())
        .collect();
    assert_eq!(world_dirs.len(), 1, "one world's file");
    let text = std::fs::read_to_string(world_dirs[0].path().join(LEARNED_FILE)).unwrap();
    assert!(text.contains("90001\tHollow Golem\tplay\t"), "{text}");
}

#[test]
fn the_selected_monsters_row_is_ready_for_its_tooltip() {
    let player = ScriptedObject {
        id: PLAYER_NAMED_LIKE_A_SKULKER,
        name: "Drudge Skulker".into(),
        obj_type: item_type::CREATURE,
        bitfield: bitfield::PLAYER | bitfield::ATTACKABLE,
        place: Some((HERE.0 + 0.01, HERE.1)),
        ..ScriptedObject::default()
    };
    let (mut run, _dir) = rig(
        "weakness-selected",
        None,
        vec![golem(196, "Ice Golem"), player],
    );
    assert_eq!(run.host().selected_weakness(), None);
    run.select(GOLEM);
    assert_eq!(
        run.host().selected_weakness(),
        Some((GOLEM, "Weak to fire."))
    );
    run.select(SWORD);
    assert_eq!(run.host().selected_weakness(), None, "not a creature");
    // A player of a creature's name is no creature of the table's.
    run.select(PLAYER_NAMED_LIKE_A_SKULKER);
    assert_eq!(run.host().selected_weakness(), None, "a player");
}
