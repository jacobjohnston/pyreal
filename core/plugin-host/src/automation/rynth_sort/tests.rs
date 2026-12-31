//! RynthSort in the game: its file read and written, its words, and its moves carried out by a
//! pretend server.

use std::collections::BTreeMap;
use std::path::PathBuf;

use pyreal_automation::rynth_sort::{kinds, JobKind, Scope, ScreenAsk, SortRule};
use pyreal_automation::Mark;
use pyreal_client_contract::view::SellSafety;
use pyreal_client_contract::InventoryIntent;
use pyreal_client_contract::{GameView, UiRequest};
use pyreal_client_model::cmd::CommandInterp;
use pyreal_client_model::{Weenie, World};
use pyreal_client_runtime::frame_hook::{HookFrame, Outcome};
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use super::store::{file_stem, parse, text_of, Store};
use super::{WindowAsk, SAVE_AFTER};
use crate::actions::ActionQueue;
use crate::automation::Native;
use crate::botwords::{read, Word};

const ME: ObjectId = ObjectId(0x5000_0001);
const SACK: ObjectId = ObjectId(0x8000_0010);
const POUCH: ObjectId = ObjectId(0x8000_0011);
const FOCUS: ObjectId = ObjectId(0x8000_0005);

/// A folder of the test's own, taken away with it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let p =
            std::env::temp_dir().join(format!("pyreal-rynthsort-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("a folder");
        Self(p)
    }

    fn store(&self) -> Store {
        Store::new(&self.0.join("RynthSuite"), "Thistledown", "Mira")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Default)]
struct View {
    contents: BTreeMap<ObjectId, Vec<ObjectId>>,
    column: Vec<ObjectId>,
}

impl GameView for View {
    fn player(&self) -> Option<ObjectId> {
        Some(ME)
    }
    fn container_contents(&self, id: ObjectId) -> &[ObjectId] {
        self.contents.get(&id).map_or(&[], Vec::as_slice)
    }
    fn contained_containers(&self, id: ObjectId) -> &[ObjectId] {
        if id == ME {
            &self.column
        } else {
            &[]
        }
    }
    fn sell_safety(&self, _: ObjectId) -> SellSafety {
        SellSafety {
            appraised: true,
            value: Some(100),
            ..SellSafety::default()
        }
    }
}

/// The character's client with a server that does what it is asked, or refuses it.
struct Rig {
    native: Native,
    actions: ActionQueue,
    view: View,
    world: World,
    table: CommandInterp,
    time: f64,
    /// The server's reason for the next refusal.
    refuses: Option<u32>,
    outcomes: Vec<Outcome>,
    asked: Vec<UiRequest>,
}

impl Rig {
    fn new(folder: &Folder) -> Self {
        let dir = folder.0.as_path();
        let native = Native::open_in(
            Some(dir),
            Some(&dir.join("RynthSuite")),
            "Thistledown",
            "Mira",
            Some(0),
        );
        let mut r = Self {
            native,
            actions: ActionQueue::default(),
            view: View::default(),
            world: World::new(),
            table: CommandInterp::new(),
            time: 0.0,
            refuses: None,
            outcomes: Vec::new(),
            asked: Vec::new(),
        };
        r.world.player = Some(ME);
        r.weenie(ME, "Mira", item_type::CREATURE, None)
            .pwd
            .items_capacity = Some(102);
        for (id, name, slots) in [
            (FOCUS, "Foci of Strife", 24),
            (SACK, "Sack", 24),
            (POUCH, "Pouch", 2),
        ] {
            r.weenie(id, name, item_type::CONTAINER, Some(ME))
                .pwd
                .items_capacity = Some(slots);
            r.view.column.push(id);
        }
        r
    }

    fn weenie(&mut self, id: ObjectId, name: &str, ty: u32, into: Option<ObjectId>) -> &mut Weenie {
        let mut w = Weenie::new(id);
        w.valid = true;
        w.pwd.name = name.into();
        w.pwd.obj_type = ty;
        w.pwd.container_id = into;
        self.world.tables.weenies.insert(id, w);
        self.world.tables.weenies.get_mut(id).expect("just put")
    }

    fn item(&mut self, id: u32, name: &str, ty: u32, pack: ObjectId) -> &mut Weenie {
        let id = ObjectId(id);
        self.view.contents.entry(pack).or_default().push(id);
        self.weenie(id, name, ty, Some(pack))
    }

    fn rule(&mut self, pack: usize, classes: &[u16], names: &[&str]) {
        let rule = SortRule::of(pack, classes, names);
        self.native.rynth_sort.desk.sorter.data.rules.push(rule);
    }

    fn within(&self, pack: ObjectId) -> Vec<u32> {
        self.view
            .container_contents(pack)
            .iter()
            .map(|i| i.0)
            .collect()
    }

    fn frame(&mut self) {
        self.time += 0.05;
        let outcomes = std::mem::take(&mut self.outcomes);
        let mut frame = HookFrame::new(
            &self.view,
            &self.world,
            &self.table,
            self.time,
            self.time,
            &[],
            &[],
        );
        frame.outcomes = &outcomes;
        for s in self.actions.settle(&frame) {
            self.native.settle(s.id, s.result.map(|_| ()));
        }
        self.native.rynth_sort_step(&frame, &mut self.actions);
        self.actions.start(&mut frame);
        for (r, _) in frame.into_output().take_marked_requests() {
            self.serve(&r);
            self.asked.push(r);
        }
    }

    fn run(&mut self, secs: f64) {
        let until = self.time + secs;
        while self.time < until {
            self.frame();
        }
    }

    fn take_out(&mut self, item: ObjectId) {
        for c in self.view.contents.values_mut() {
            c.retain(|i| *i != item);
        }
    }

    fn serve(&mut self, r: &UiRequest) {
        let UiRequest::Inventory(intent) = r else {
            return;
        };
        let item = match intent {
            InventoryIntent::PutInContainer { item, .. } | InventoryIntent::Merge { item, .. } => {
                *item
            }
            _ => panic!("{intent:?}"),
        };
        if let Some(reason) = self.refuses.take() {
            self.outcomes.push(Outcome::AttemptFailed {
                object: item,
                reason,
            });
            return;
        }
        match *intent {
            InventoryIntent::PutInContainer {
                container, place, ..
            } => {
                self.take_out(item);
                let into = self.view.contents.entry(container).or_default();
                let at = usize::try_from(place).expect("a slot").min(into.len());
                into.insert(at, item);
                let w = self.world.tables.weenies.get_mut(item).expect("an item");
                w.pwd.container_id = Some(container);
            }
            InventoryIntent::Merge { target, amount, .. } => {
                let amount = u16::try_from(amount).expect("a stack");
                let to = self.world.tables.weenies.get_mut(target).expect("a stack");
                let there = to.pwd.stack_size.unwrap_or(1) + amount;
                assert!(
                    there <= to.pwd.max_stack_size.unwrap_or(1),
                    "more than fits"
                );
                to.pwd.stack_size = Some(there);
                let from = self.world.tables.weenies.get_mut(item).expect("a stack");
                let left = from.pwd.stack_size.unwrap_or(1) - amount;
                from.pwd.stack_size = Some(left);
                if left == 0 {
                    self.world.tables.weenies.remove(item);
                    self.take_out(item);
                }
            }
            _ => {}
        }
    }
}

fn stack(w: &mut Weenie, wcid: u32, n: u16, most: u16) {
    w.pwd.wcid = wcid;
    w.pwd.stack_size = Some(n);
    w.pwd.max_stack_size = Some(most);
}

fn sort(n: &mut Native, words: &str) -> Result<String, String> {
    let words: Vec<String> = words.split_whitespace().map(str::to_owned).collect();
    let word = read("rsort", &words).expect("reads");
    n.answer_word("rsort", word, false)
}

#[test]
fn sort_now_moves_the_items_by_the_servers_slots_and_skips_foci() {
    let folder = Folder::new("sort");
    let mut r = Rig::new(&folder);
    r.item(0x100, "Opal", item_type::GEM, ME);
    r.item(0x101, "Azurite", item_type::GEM, ME);
    r.item(0x102, "Sword", item_type::MELEE_WEAPON, ME);
    // Pack 1 is the top side pack: a focus above it is no pack.
    r.rule(1, &[kinds::GEM], &[]);
    r.run(4.0);
    assert!(r.asked.is_empty(), "Auto-sort starts off");
    assert_eq!(
        sort(&mut r.native, "now").as_deref(),
        Ok("Sorting all packs now.")
    );
    r.run(8.0);
    assert_eq!(r.within(SACK), [0x101, 0x100], "A to Z");
    assert_eq!(r.within(ME), [0x102]);
    assert!(!r.native.rynth_sort.desk.sorter.busy());
    assert_eq!(r.native.rynth_sort.desk.sorter.failed, 0);
    // And back again.
    sort(&mut r.native, "back").expect("something to put back");
    r.run(6.0);
    assert!(r.within(SACK).is_empty(), "{:?}", r.view.contents);
}

#[test]
fn it_says_it_is_moving_through_a_run_of_moves_and_a_moment_after() {
    let folder = Folder::new("moving");
    let mut r = Rig::new(&folder);
    r.item(0x100, "Opal", item_type::GEM, ME);
    r.item(0x101, "Azurite", item_type::GEM, ME);
    r.rule(1, &[kinds::GEM], &[]);
    r.run(4.0);
    assert!(!r.native.sort_moving());
    // The dashboard's key plays for a sort asked for by hand too, Auto-sort off.
    sort(&mut r.native, "now").expect("starts");
    while r.within(SACK).is_empty() {
        r.frame();
    }
    while r.within(SACK).len() < 2 {
        assert!(r.native.sort_moving(), "between two moves");
        r.frame();
    }
    r.run(1.0);
    assert!(r.native.sort_moving(), "the last one landed just now");
    r.run(4.0);
    assert!(!r.native.sort_moving() && !r.native.auto_sort_on());
}

#[test]
fn a_stack_joins_only_as_many_as_fit() {
    let folder = Folder::new("stack");
    let mut r = Rig::new(&folder);
    stack(
        r.item(0x100, "Lead Scarab", item_type::SPELL_COMPONENTS, SACK),
        691,
        90,
        100,
    );
    stack(
        r.item(0x101, "Lead Scarab", item_type::SPELL_COMPONENTS, ME),
        691,
        30,
        100,
    );
    r.rule(1, &[kinds::SPELL_COMPONENT], &[]);
    r.run(4.0);
    sort(&mut r.native, "now").expect("starts");
    r.run(8.0);
    let stacks: Vec<_> = r
        .within(SACK)
        .iter()
        .map(|i| r.world.weenie(ObjectId(*i)).and_then(|w| w.pwd.stack_size))
        .collect();
    assert_eq!(stacks, [Some(100), Some(20)]);
    assert!(r.within(ME).is_empty());
}

#[test]
fn a_refused_item_is_left_and_a_busy_server_is_asked_again() {
    let folder = Folder::new("refused");
    let mut r = Rig::new(&folder);
    r.item(0x100, "Opal", item_type::GEM, ME);
    r.rule(1, &[kinds::GEM], &[]);
    r.run(4.0);
    // Too busy: the same item goes a little later.
    r.refuses = Some(0x1D);
    sort(&mut r.native, "now").expect("starts");
    r.run(1.0);
    assert_eq!(r.asked.len(), 1);
    assert!(r.within(SACK).is_empty());
    r.run(8.0);
    assert_eq!(r.within(SACK), [0x100]);
    // Refused for the item itself: it is left alone for a while.
    r.item(0x101, "Azurite", item_type::GEM, ME);
    let asked = r.asked.len();
    r.refuses = Some(0x29);
    sort(&mut r.native, "now").expect("starts");
    r.run(20.0);
    assert_eq!(r.asked.len(), asked + 1);
    assert_eq!(r.within(ME), [0x101]);
}

#[test]
fn nothing_moves_at_a_vendor_and_auto_cram_stands_aside_for_auto_sort() {
    let folder = Folder::new("gate");
    let mut r = Rig::new(&folder);
    r.item(0x100, "Opal", item_type::GEM, ME);
    r.rule(1, &[kinds::GEM], &[]);
    r.run(4.0);
    let aside = r.native.rynth_sort.cram_aside.clone();
    let held = || aside.load(std::sync::atomic::Ordering::Relaxed);
    assert!(!held());
    r.world.shop.vendor_id = Some(ObjectId(0x7000_0001));
    sort(&mut r.native, "on").expect("turns on");
    r.run(10.0);
    assert!(held() && r.native.auto_sort_on());
    assert!(r.asked.is_empty());
    r.world.shop.vendor_id = None;
    r.run(10.0);
    assert_eq!(r.within(SACK), [0x100]);
    sort(&mut r.native, "off").expect("turns off");
    r.run(1.0);
    assert!(!held());
}

#[test]
fn the_automations_switch_and_the_worlds_word_both_hold_it() {
    let folder = Folder::new("off");
    let mut r = Rig::new(&folder);
    r.item(0x100, "Opal", item_type::GEM, ME);
    r.rule(1, &[kinds::GEM], &[]);
    r.native.engine.set_allowed(&mut r.native.world, false);
    assert_eq!(
        sort(&mut r.native, "now"),
        Err(pyreal_automation::AUTOMATIONS_OFF.to_owned())
    );
    r.native.engine.set_allowed(&mut r.native.world, true);
    sort(&mut r.native, "on").expect("turns on");
    r.native.world.policy =
        crate::policy_doc::parse("policy_version = 1\n[features]\nauto_sort = \"deny\"\n")
            .expect("a policy");
    r.run(12.0);
    assert!(r.asked.is_empty());
    assert!(sort(&mut r.native, "now").is_err());
    assert!(!r.native.auto_sort_on());
}

#[test]
fn changes_are_written_a_moment_later_and_read_at_the_next_login() {
    let folder = Folder::new("file");
    let own = folder.store().own;
    let mut r = Rig::new(&folder);
    assert_eq!(
        r.native.take_sort_window(),
        None,
        "a new character's stays shut"
    );
    r.run(1.0);
    r.native.sort_ask(ScreenAsk::SendKind {
        pack: 2,
        class: kinds::GEM,
        overflow: false,
    });
    r.native.sort_ask(ScreenAsk::SettleSecs(9));
    r.native.set_sort_shown(true);
    r.run(0.5);
    assert!(!own.exists());
    r.run(SAVE_AFTER + 0.1);
    assert!(own.ends_with("RynthSuite/RynthSort/characters/Thistledown_Mira.json"));
    let read = folder.store().load().data;
    assert_eq!(read.settings.settle_secs, 9);
    assert_eq!((read.rules[0].pack, read.rules[0].pack_id), (2, POUCH.0));
    let mut again = Rig::new(&folder);
    assert_eq!(again.native.take_sort_window(), Some(WindowAsk::Show));
    again.native.set_sort_shown(true);
    again.run(1.0);
    let screen = again.native.sort_screen().expect("the window is open");
    assert_eq!(screen.packs.len(), 2);
    assert_eq!(screen.packs[1].chips[0].label, "Gems");
    again.native.set_sort_shown(false);
    again.frame();
    assert!(again.native.sort_screen().is_none());
    // RynthSuite Settings shows them with the window shut.
    assert_eq!(again.native.sort_settings().settle_secs, 9);
}

#[test]
fn the_words_open_the_window_and_read_utility_belts() {
    let folder = Folder::new("words");
    let mut r = Rig::new(&folder);
    assert_eq!(sort(&mut r.native, "").as_deref(), Ok(""));
    assert_eq!(r.native.take_sort_window(), Some(WindowAsk::Toggle));
    assert!(sort(&mut r.native, "help")
        .expect("help")
        .starts_with("/rsort ["));
    assert!(sort(&mut r.native, "juggle").is_err());
    let ub = |w: &str| read("ub", &[w.to_owned()]);
    assert_eq!(ub("packsort"), Ok(Word::RynthSort("now".into())));
    assert_eq!(ub("packsortlist"), Ok(Word::RynthSort("status".into())));
    assert!(ub("packsortreload").is_err());
}

#[test]
fn a_salvage_pack_takes_what_the_loot_profile_marks() {
    let folder = Folder::new("jobs");
    let mut r = Rig::new(&folder);
    r.item(0x100, "Opal", item_type::GEM, ME);
    r.item(0x101, "Sword", item_type::MELEE_WEAPON, ME);
    r.run(4.0);
    r.native.sort_ask(ScreenAsk::SetJob {
        pack: 1,
        kind: Some(JobKind::Salvage),
        mule: String::new(),
    });
    r.native.sort_ask(ScreenAsk::Sort(Scope::All));
    r.native.set_sort_shown(true);
    r.run(4.0);
    assert!(r.asked.is_empty(), "no profile, so nothing is known");
    let job = |r: &Rig| {
        let s = r.native.sort_screen().expect("open");
        s.packs[0].job.clone().expect("a job")
    };
    assert!(job(&r).problem, "{:?}", job(&r));
    let profile = "UTL\r\n1\r\n1\r\nMelt\r\n\r\n0;2;1\r\n10\r\n^Sword$\r\n1\r\n";
    r.native.looting.set_profile("Melt.utl", Some(profile));
    assert_eq!(r.native.looting.profile_trouble(), None);
    r.run(4.0);
    r.native.sort_ask(ScreenAsk::Sort(Scope::All));
    r.run(8.0);
    assert_eq!(r.within(SACK), [0x101], "{:?}", job(&r));
    assert_eq!(r.within(ME), [0x100]);
}

#[test]
fn a_sell_pack_takes_what_auto_vendor_sells_but_for_what_is_marked_keep() {
    let folder = Folder::new("sells");
    let mut r = Rig::new(&folder);
    for (id, name) in [(0x101, "Sword"), (0x102, "Sword"), (0x103, "Mace")] {
        r.item(id, name, item_type::MELEE_WEAPON, ME).pwd.value = Some(100);
    }
    let vendor = folder.0.join("RynthSuite/AutoVendor");
    std::fs::create_dir_all(&vendor).expect("the folder");
    let profile = "UTL\r\n1\r\n1\r\nSpare\r\n\r\n0;3;1\r\n10\r\n^Sword$\r\n1\r\n";
    std::fs::write(vendor.join("default.utl"), profile).expect("written");
    r.native.set_marks(BTreeMap::from([(0x102, Mark::Keep)]));
    r.run(4.0);
    r.native.sort_ask(ScreenAsk::SetJob {
        pack: 1,
        kind: Some(JobKind::Sell),
        mule: String::new(),
    });
    r.native.sort_ask(ScreenAsk::Sort(Scope::All));
    r.run(8.0);
    assert_eq!(r.within(SACK), [0x101]);
}

#[test]
fn the_file_keeps_rynthsorts_shape_and_reads_its_earlier_versions() {
    let version_1 = r#"{ // by hand
        "rules": [
            {"kind": "class", "class": 11.0, "text": "", "pack": 2, "on": true},
            {"kind": "name", "class": 12, "text": "Pea, \"Lead\"", "pack": 99, "on": false,},
            {"kind": "class", "pack": 0},
        ], /* the rest */
        "settings": {"auto": true, "settleSec": 400, "gapMs": 5, "orderInPacks": false},
    }"#;
    let d = parse(version_1).expect("reads");
    assert_eq!(d.rules[0].classes, [kinds::GEM]);
    assert_eq!(d.rules[1].names, ["Pea, \"Lead\""]);
    assert!(!d.rules[1].on);
    assert_eq!(d.rules[1].pack, 32);
    assert_eq!(
        (d.rules[2].classes[0], d.rules[2].pack),
        (kinds::SPELL_COMPONENT, 1)
    );
    let s = &d.settings;
    assert!(s.auto && !s.order_in_packs && !d.packs_fixed && !s.handy_front);
    assert_eq!((s.settle_secs, s.gap_ms, s.hold_mins), (30, 100, 3));

    let mut d = d;
    d.rules[0].pack_id = SACK.0;
    d.rules[0].pack_note = "Sack - Gems".into();
    d.packs_fixed = true;
    d.settings.set_collapsed(SACK.0, true);
    d.settings.handy.names.clear();
    let text = text_of(&d);
    let mut back = parse(&text).expect("reads its own");
    for (a, b) in back.rules.iter_mut().zip(&d.rules) {
        a.uid = b.uid;
    }
    assert_eq!(back, d);
    let v: serde_json::Value = serde_json::from_str(&text).expect("plain JSON");
    assert_eq!(v["version"], 3);
    assert_eq!(v["rules"][1]["kind"], "name");
    assert_eq!(v["rules"][0]["class"], 11);
    assert!(parse("[]").is_err());
    assert!(parse("{\"rules\": {}}")
        .expect("the script's empty list")
        .rules
        .is_empty());
}

#[test]
fn a_file_that_does_not_read_is_kept_and_the_scripts_rules_are_taken_over() {
    let folder = Folder::new("kept");
    let store = folder.store();
    std::fs::create_dir_all(store.own.parent().expect("a folder")).expect("made");
    std::fs::write(&store.own, "{ broken").expect("written");
    let mut r = Rig::new(&folder);
    r.run(1.0);
    r.native.sort_ask(ScreenAsk::SettleSecs(9));
    r.run(1.0);
    let bak = store.own.with_file_name("Thistledown_Mira.json.bak");
    assert_eq!(std::fs::read_to_string(bak).expect("kept"), "{ broken");

    let folder = Folder::new("script");
    let store = folder.store();
    std::fs::create_dir_all(store.script.parent().expect("a folder")).expect("made");
    // The script counted the focus as pack 1, by object id.
    let text = r#"{"rules":[{"on":true,"kind":"class","class":11,"text":"","pack":2}],"settings":{"auto":false}}"#;
    std::fs::write(&store.script, text).expect("written");
    let mut r = Rig::new(&folder);
    r.item(0x100, "Opal", item_type::GEM, ME);
    r.run(6.0);
    let told = r.native.world.told.join("\n");
    assert!(
        told.contains("Took over the RynthSort script's rules for Mira (1 rules, auto-sort off)."),
        "{told}"
    );
    let kept = store.load().data;
    assert!(kept.packs_fixed);
    assert_eq!((kept.rules[0].pack, kept.rules[0].pack_id), (1, SACK.0));
    assert!(store.script.exists());
}

#[test]
fn files_are_named_as_rynthsort_names_them() {
    assert_eq!(file_stem("Thistledown", "Mira"), "Thistledown_Mira");
    assert_eq!(
        file_stem("127.0.0.1:9000", "+Ethangar"),
        "127.0.0.1_9000_+Ethangar"
    );
    assert_eq!(file_stem("A", "Ends. "), "A_Ends");
    assert_eq!(file_stem("", &"x".repeat(200)).chars().count(), 80);
}
