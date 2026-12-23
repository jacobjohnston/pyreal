//! RynthSuite as the player changes character or world: what the last character's automation had
//! queued, walking or on its way never acts for the next.

use super::*;
use crate::actions::plan_for;
use crate::automation::NATIVE;
use pyreal_client_contract::view::InventoryIntent;
use pyreal_client_contract::UiRequest;
use pyreal_client_model::Weenie;

const FIRST: u32 = 0x5000_0001;
const SECOND: u32 = 0x5000_0002;
const DAGGER: ObjectId = ObjectId(0x8000_0010);

fn harness() -> Harness {
    let mut h = Harness::new(Vec::new());
    h.host.set_world_policy(
        crate::policy_doc::parse("policy_version = 1\n[automation]\ndefault = \"allow\"\n")
            .expect("a policy"),
    );
    h
}

/// `id`, called `name`, in the world with a dagger in its pack.
fn enter(h: &mut Harness, id: u32, name: &str) {
    h.world = World::new();
    h.world.player = Some(ObjectId(id));
    let mut w = Weenie::new(DAGGER);
    w.pwd.name = "Dagger".into();
    w.pwd.container_id = Some(ObjectId(id));
    w.valid = true;
    h.world.tables.weenies.insert(DAGGER, w);
    h.view.player = Some(id);
    h.view.name = Some(name.into());
    h.view.health = (50, 100);
    h.frame();
}

fn leave(h: &mut Harness) {
    h.world = World::new();
    h.view = View::default();
    h.frame();
}

fn queued(h: &mut Harness, action: &str, args: &Value) {
    let p = {
        let f = HookFrame::new(&h.view, &h.world, &h.table, h.time, h.time, &[], &[]);
        plan_for(NATIVE, action, args, &f).expect("planned")
    };
    h.host
        .shared
        .actions
        .push(NATIVE, p, h.time)
        .expect("queued");
}

fn drops(h: &Harness) -> usize {
    h.requests
        .iter()
        .filter(|(r, _)| matches!(r, UiRequest::Inventory(InventoryIntent::Drop { .. })))
        .count()
}

/// Two characters on two worlds can hold different items under one object id.
#[test]
fn what_automation_queued_for_one_character_is_never_done_by_the_next() {
    let mut h = harness();
    enter(&mut h, FIRST, "Alba");
    // A selection the client never makes holds the drop behind it.
    queued(
        &mut h,
        "act.select",
        &Value::map().with("id", 0x8000_0F02_i64),
    );
    queued(
        &mut h,
        "items.drop",
        &Value::map().with("id", i64::from(DAGGER.0)),
    );
    h.frame();
    assert_eq!(drops(&h), 0);
    leave(&mut h);
    assert_eq!(drops(&h), 0);
    enter(&mut h, SECOND, "Bryn");
    for _ in 0..200 {
        h.frame();
        assert_eq!(drops(&h), 0, "Alba's drop, done by Bryn");
    }
    assert!(h.host.shared.actions.is_idle());
}

#[test]
fn a_walk_of_one_characters_automation_does_not_go_on_with_the_next() {
    let mut h = harness();
    enter(&mut h, FIRST, "Alba");
    let id = h.host.shared.actions.allocate();
    let goal = crate::nav::Goal::Motion {
        key: pyreal_client_runtime::frame_hook::NavKey::Forward,
        also: None,
        walk: false,
        secs: None,
    };
    let now = h.time;
    assert!(h.host.shared.nav.start(NATIVE, id, goal, now).is_none());
    assert_eq!(h.host.shared.nav.owner(), Some(NATIVE));
    leave(&mut h);
    assert_eq!(h.host.shared.nav.owner(), None);
    enter(&mut h, SECOND, "Bryn");
    assert_eq!(h.host.shared.nav.owner(), None);
}

/// Settings read again: what the last ones judged is not carried out under the new.
#[test]
fn what_automation_queued_is_dropped_when_its_settings_are_read_again() {
    let mut h = harness();
    enter(&mut h, FIRST, "Alba");
    queued(
        &mut h,
        "act.select",
        &Value::map().with("id", 0x8000_0F02_i64),
    );
    queued(
        &mut h,
        "items.drop",
        &Value::map().with("id", i64::from(DAGGER.0)),
    );
    h.frame();
    h.host.reload_automation();
    assert!(h.host.shared.actions.is_idle());
}

/// One world's weakness table, asked for as the character left, is not taken for the next
/// world's, which names none.
#[test]
fn a_weakness_table_that_comes_late_is_not_taken_for_the_next_worlds() {
    let net = HeldNet::default();
    let mut h = harness();
    let host = std::mem::replace(
        &mut h.host,
        PluginHost::new(
            HostConfig::new("dereth-test", Vec::new().into_iter().collect()),
            Box::new(LuauEngine),
            Box::new(StaticSource::default()),
            Box::new(MemoryStorage::default()),
        ),
    );
    h.host = host.with_net(Box::new(net.clone()));
    h.host
        .set_weakness_table(Some("https://first.example/weakness.tsv".into()));
    enter(&mut h, FIRST, "Alba");
    let id = net.started.borrow().last().expect("asked for").0;
    leave(&mut h);
    h.host.set_weakness_table(None);
    enter(&mut h, SECOND, "Bryn");
    let row = "Drudge of the First World";
    assert_eq!(h.host.weakness_words(row), None);
    let shares = ["0.5"; 8].join("\t");
    let body = format!(
        "format = 1\nworld = First\nera = eor\nmade = 2026-12-01\nsource = test\n---\n\
         99999\tDrudge of the First World\t13\t{shares}\t{shares}\n"
    );
    net.released.borrow_mut().push((
        id,
        crate::HttpResponse {
            status: 200,
            content_type: None,
            body: body.into_bytes(),
        },
    ));
    h.frame();
    h.frame();
    assert_eq!(h.host.weakness_words(row), None);
}

/// A folder of a test's own, gone with it.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pyreal-switch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_timed_command_edited_just_before_the_logout_is_kept() {
    use crate::automation::timed::TimedScope;
    let dir = Folder::new("timed");
    let mut h = harness();
    h.host.set_automation_dir(Some(dir.0.clone()));
    enter(&mut h, FIRST, "Alba");
    h.frame();
    h.frame_with(0.05, &[], &[typed("ra", "timed add 600 /e waves")]);
    // The window's own edits wait a second to be written.
    h.frame_with(0.05, &[], &[typed("ra", "timed set 1 command /e bows")]);
    let listed = |h: &Harness| {
        let n = h.host.automation().expect("an engine");
        let list = n.timed.list(TimedScope::Character);
        list.iter().map(|c| c.command.clone()).collect::<Vec<_>>()
    };
    assert_eq!(listed(&h), ["/e bows"]);
    leave(&mut h);
    enter(&mut h, SECOND, "Bryn");
    h.frame();
    assert!(listed(&h).is_empty(), "Alba's own list");
    leave(&mut h);
    enter(&mut h, FIRST, "Alba");
    h.frame();
    assert_eq!(listed(&h), ["/e bows"]);
}

/// The player's clients on another world share its object ids and places, not its world.
#[test]
fn a_client_on_another_world_is_no_mate_of_this_one() {
    let bus = crate::LocalBus::new();
    let on = |h: &mut Harness, world: &str, id: u32, name: &str| {
        h.world_name = Some(world.into());
        let old = std::mem::replace(
            &mut h.host,
            PluginHost::new(
                HostConfig::new("dereth-test", Vec::new().into_iter().collect()),
                Box::new(LuauEngine),
                Box::new(StaticSource::default()),
                Box::new(MemoryStorage::default()),
            ),
        );
        h.host = old.with_peers(Box::new(bus.endpoint()));
        enter(h, id, name);
    };
    let (mut here, mut near, mut far) = (harness(), harness(), harness());
    on(&mut here, "Leafcull", FIRST, "Alba");
    on(&mut near, "Leafcull", SECOND, "Bryn");
    on(&mut far, "Thistledown", SECOND, "Hamar");
    for _ in 0..40 {
        near.frame();
        far.frame();
        here.frame();
    }
    let n = here.host.automation().expect("an engine");
    assert_eq!(n.heard_from(), ["Bryn"]);
}
