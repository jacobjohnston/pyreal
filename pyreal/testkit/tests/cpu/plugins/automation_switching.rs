//! Two characters on two worlds, one after the other, each switched at a random moment of what its
//! automation is doing: nothing one left goes on with the next, and each finds its own again. And
//! a setting changed in the middle of a salvage, a sale, a corpse, a fight or a round of buffs.

use std::collections::BTreeMap;

use pyreal_automation::Phase;
use pyreal_plugin_api::{BotFeature, BotRule, WorldPolicy};
use pyreal_plugin_host::automation::away::StaySafe;
use pyreal_plugin_host::automation::files::named::{Act, Kind};
use pyreal_plugin_host::automation::metas::MetaAsk;
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::item_type;
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, ScriptedPregame, SCRIPTED_PLAYER};

const BRYN: u32 = 0x5000_0002;
/// Leafcull allows all; Thistledown refuses Auto-Combat.
const WORLDS: [&str; 2] = ["Leafcull", "Thistledown"];
const NAMES: [&str; 2] = ["Alba", "Bryn"];

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn secs(&mut self, most: f64) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let x = self.below(1000) as f64 / 1000.0;
        x * most
    }
}

fn mace(id: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: "Iron Mace".into(),
        obj_type: item_type::MELEE_WEAPON,
        container: Some(SCRIPTED_PLAYER),
        value: 200,
        material: Some(64),
        workmanship: Some(5.0),
        class: 0x0302,
        burden: Some(50),
        ..ScriptedObject::default()
    }
}

/// A loot profile whose one rule does `action` with melee weapons.
fn melee(action: i32) -> String {
    format!("UTL\r\n1\r\n1\r\nMelee\r\n\r\n0;{action};7\r\n3\r\n1\r\n")
}

/// A meta that says `words` again and again.
fn saying(words: &str) -> String {
    format!(
        "STATE: {{Default}}\n\tIF:\tAlways\n\t\tDO:\tChat {{/e {words}}}\n\tIF:\tAlways\n\t\tDO:\tSetState {{Again}}\n\
         STATE: {{Again}}\n\tIF:\tAlways\n\t\tDO:\tSetState {{Default}}\n"
    )
}

/// What one character on one world had when it left.
#[derive(Debug, Clone, Default, PartialEq)]
struct Left {
    on: Vec<BotFeature>,
    paused: bool,
    meta: bool,
    /// A safety stop's line kept: Start Macro On Login leaves that run paused.
    safety: bool,
}

impl Left {
    /// As it comes back: Alba has Start Macro On Login on, Bryn off.
    fn at_login(mut self, starts: bool) -> Self {
        let any = self.paused || self.meta || !self.on.is_empty();
        self.paused = self.safety || (any && !starts);
        self
    }
}

struct Trip {
    run: PluginRun,
    rng: Rng,
    left: BTreeMap<(usize, usize), Left>,
    at: (usize, usize),
    /// The lines sent before this character came.
    sent: usize,
    notes: Vec<String>,
}

impl Trip {
    fn mark(at: (usize, usize)) -> String {
        format!("{} of {}", NAMES[at.1], WORLDS[at.0])
    }

    fn now(&mut self) -> Left {
        let n = self.run.host().automation().expect("an engine");
        Left {
            on: BotFeature::ALL
                .into_iter()
                .filter(|f| n.engine.is_on(*f))
                .collect(),
            paused: matches!(n.engine.phase(), Phase::Paused { until: None }),
            meta: n.engine.meta().is_some(),
            safety: false,
        }
    }

    /// Everything said since this character came is its own, and only one whose loot profile
    /// salvages maces salvages them.
    fn check(&mut self) {
        let mine = Self::mark(self.at);
        for l in &self.run.sent()[self.sent..] {
            for w in 0..2 {
                for c in 0..2 {
                    let other = Self::mark((w, c));
                    assert!(
                        other == mine || !l.contains(&other),
                        "{mine} sent {l:?}: {:#?}",
                        self.notes
                    );
                }
            }
            assert!(
                self.at.1 == 0 || !l.contains("CreateTinkeringTool"),
                "{mine} salvaged ({l:?}): {:#?}",
                self.notes
            );
        }
    }

    fn enter(&mut self, at: (usize, usize)) {
        self.at = at;
        self.run.set_world_name(WORLDS[at.0]);
        let mut p = WorldPolicy::unpublished();
        p.published = true;
        if at.0 == 1 {
            let key = BotFeature::Combat.key().to_owned();
            p.bots.rules.insert(key, BotRule::Deny);
        }
        self.run.host().set_world_policy(p);
        self.sent = self.run.sent().len();
        self.run.log_on(NAMES[at.1]);
        self.notes.push(format!("{} in", Self::mark(at)));
        self.run.advance(1.5);
        let n = self.run.host().automation().expect("an engine");
        assert_eq!(n.character, NAMES[at.1]);
        let now = self.now();
        let left = self.left.get(&at).cloned().unwrap_or_default();
        let left = Left {
            safety: false,
            ..left.at_login(at.1 == 0)
        };
        assert_eq!(now, left, "{}: {:#?}", Self::mark(at), self.notes);
        self.check();
    }

    fn leave(&mut self) {
        self.run.advance(0.1);
        let mut left = self.now();
        // A timed pause is over at the next login; a stop leaves nothing on.
        let how = self.rng.below(4);
        if how < 2 {
            // The link lost, or quiet for a minute, a stop of automation's own.
            if how == 0 {
                self.run.disconnect();
            } else {
                self.run.set_link_quiet(Some(61_000));
            }
            self.run.advance(2.0);
            let on = self.now().on;
            assert!(on.is_empty(), "{how}: {on:?} {:#?}", self.notes);
        }
        let n = self.run.host().automation().expect("an engine");
        left.safety = n
            .doc()
            .kept("automation")
            .get("paused_why")
            .and_then(toml::Value::as_str)
            .is_some_and(|w| !w.contains("disconnected"));
        assert!(how != 1 || left.on.is_empty() || left.safety);
        self.notes.push(format!("leaving {how}: {left:?}"));
        self.left.insert(self.at, left);
        self.run.set_link_quiet(None);
        self.run.log_off();
        for _ in 0..400 {
            if self.run.host().automation().is_none() {
                break;
            }
            self.run.advance(0.05);
        }
        self.check();
        let sent = self.run.sent().len();
        let wait = self.rng.secs(2.0);
        self.run.advance(wait);
        assert_eq!(self.run.sent().len(), sent, "sent at the character list");
        self.notes.push(format!("out, {wait:.2} s"));
    }

    /// The character's first time on this world: a meta and a timed command that say whose they
    /// are.
    fn furnish(&mut self) {
        self.run.host().set_stay_safe(StaySafe {
            start_on_login: self.at.1 == 0,
            ..StaySafe::default()
        });
        let mine = Self::mark(self.at);
        let n = self.run.host().automation().expect("an engine");
        let folder = n.files().expect("files").metas_dir();
        std::fs::create_dir_all(&folder).expect("the metas folder");
        let file = format!("{}.af", NAMES[self.at.1]);
        std::fs::write(folder.join(&file), saying(&format!("meta {mine}"))).expect("a meta");
        self.run.advance(1.1);
        self.run
            .host()
            .meta_ask(MetaAsk::Choose(file))
            .expect("chosen");
        self.run
            .type_line(&format!("/ra timed add 2 /e timed {mine}"));
        for n in 0..2 {
            let act = Act::SaveAs {
                name: format!("{}{n}", NAMES[self.at.1]),
                replace: true,
            };
            self.run.host().named_file(Kind::Profile, act, None);
        }
        self.run.advance(0.3);
    }

    fn something(&mut self) {
        const SWITCHES: [BotFeature; 6] = [
            BotFeature::SelfBuff,
            BotFeature::Vitals,
            BotFeature::Loot,
            BotFeature::VendorTrip,
            BotFeature::Follow,
            BotFeature::Combat,
        ];
        let what = self.rng.below(15);
        let note = match what {
            0..=3 => {
                #[allow(clippy::cast_possible_truncation)]
                let f = SWITCHES[self.rng.below(6) as usize];
                let on = self.rng.chance(70);
                self.run.host().ask_automation(Ask::Switch(f, on));
                format!("{f:?} {on}")
            }
            4 => {
                self.run.host().ask_automation(Ask::Pause);
                "pause".into()
            }
            5 | 6 => {
                self.run.host().ask_automation(Ask::Resume);
                "resume".into()
            }
            7 => {
                self.run.host().ask_automation(Ask::StopAll);
                "stop".into()
            }
            8 => {
                let on = self.rng.chance(70);
                let _ = self.run.host().meta_ask(MetaAsk::Switch(on));
                format!("meta {on}")
            }
            9 => {
                let n = self.rng.below(2);
                let act = Act::Choose(format!("{}{n}", NAMES[self.at.1]));
                self.run.host().named_file(Kind::Profile, act, None);
                "profile".into()
            }
            10 => {
                self.run.host().ask_automation(Ask::PauseFor(1));
                "a timed pause".into()
            }
            11 => {
                self.run.host().ask_automation(Ask::Panic);
                "panic".into()
            }
            12 => {
                self.run.host().set_automations_allowed(false);
                let t = self.rng.secs(0.5);
                self.run.advance(t);
                self.run.host().set_automations_allowed(true);
                "RynthSuite off and on".into()
            }
            _ => {
                let loot = Ask::Switch(BotFeature::Loot, true);
                self.run.host().ask_automation(loot);
                self.run.host().ask_automation(Ask::Resume);
                self.run.advance(0.2);
                self.run.type_line("/ub autosalvage force");
                "salvage".into()
            }
        };
        self.notes.push(note);
        let t = self.rng.secs(if what > 12 { 5.0 } else { 1.0 });
        self.run.advance(t);
    }
}

#[test]
fn nothing_one_character_left_goes_on_with_the_next_at_any_moment() {
    let mut salvaged = 0;
    // 158: a meta's rules due at the next login, a frame before its runner hears of it.
    for seed in (1..=8_u64).chain([158]) {
        let dir = pyreal_dat::testing::ScratchDir::new("switching").expect("a scratch folder");
        for w in WORLDS {
            let server = dir.path().join("RynthSuite").join(w);
            let loot = server.join("Loot");
            std::fs::create_dir_all(&loot).expect("the loot profiles' folder");
            std::fs::write(loot.join("Alba.utl"), melee(2)).expect("a loot profile");
            std::fs::write(loot.join("Bryn.utl"), melee(1)).expect("a loot profile");
            let own = server.join("Character");
            std::fs::create_dir_all(&own).expect("the characters' folder");
            for c in NAMES {
                let text = format!(
                    "format = 1\n[auto_loot]\nlooter = \"rynth\"\nprofile = \"{c}.utl\"\nrynth_salvage_carried = true\n"
                );
                std::fs::write(own.join(format!("{c}.toml")), text).expect("settings");
            }
        }
        let mut run = PluginRun::new();
        run.host().set_automation_dir(Some(dir.path().to_owned()));
        let ust = ScriptedObject {
            id: 0x5000_0301,
            name: "Ust".into(),
            obj_type: item_type::TINKERING_TOOL,
            container: Some(SCRIPTED_PLAYER),
            ..ScriptedObject::default()
        };
        let mut objects = vec![ust];
        objects.extend((0..4).map(|i| mace(0x5000_0310 + i)));
        run.scripted_pregame(ScriptedPregame {
            characters: vec![(SCRIPTED_PLAYER, "Alba".into()), (BRYN, "Bryn".into())],
            still_in_world: Vec::new(),
            objects,
        });
        let mut trip = Trip {
            run,
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
            left: BTreeMap::new(),
            at: (0, 0),
            sent: 0,
            notes: vec![format!("seed {seed}")],
        };
        for _ in 0..8 {
            #[allow(clippy::cast_possible_truncation)]
            let at = (trip.rng.below(2) as usize, trip.rng.below(2) as usize);
            let first = !trip.left.contains_key(&at);
            trip.enter(at);
            if first {
                trip.furnish();
            }
            for _ in 0..=trip.rng.below(5) {
                trip.something();
                trip.check();
            }
            trip.leave();
        }
        let sent = trip.run.sent();
        salvaged += sent
            .iter()
            .filter(|l| l.contains("CreateTinkeringTool"))
            .count();
        let mut dir = dir;
        dir.cleanup().expect("cleaned up");
    }
    assert!(salvaged > 0, "the salvage never went");
}

/// What automation is in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Salvage,
    Sell,
    Loot,
}

/// What the player changes meanwhile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// A loot profile that keeps maces.
    Profile,
    /// The Keep mark on each mace.
    Keep,
    Pause,
    StopAll,
    Panic,
    FeatureOff,
    /// Enable RynthSuite off.
    AllOff,
}

const VENDOR: u32 = 0x8000_0901;
const CORPSE: u32 = 0x8000_0601;

/// A character at `job`: the run, its folder, the job's feature and how the request that takes
/// the maces (salvaged, sold or taken from the corpse) begins.
fn at_work(
    job: Job,
) -> (
    PluginRun,
    pyreal_dat::testing::ScratchDir,
    BotFeature,
    &'static str,
) {
    use pyreal_rules::weenie::bitfield;
    use pyreal_testkit::plugins::ScriptedVendor;
    let dir = pyreal_dat::testing::ScratchDir::new("changing").expect("a scratch folder");
    let auto = dir.path().join("automation");
    std::fs::create_dir_all(&auto).expect("the automation folder");
    let (first, then) = match job {
        Job::Salvage => (2, 1),
        Job::Sell => (3, 1),
        // The second profile has no rule for maces.
        Job::Loot => (1, 0),
    };
    std::fs::write(auto.join("First.utl"), melee(first)).expect("a loot profile");
    let kept = if then == 0 {
        "UTL\r\n1\r\n0\r\n".to_owned()
    } else {
        melee(then)
    };
    std::fs::write(auto.join("Then.utl"), kept).expect("a loot profile");
    std::fs::write(
        auto.join("auto-loot.toml"),
        "looter = \"rynth\"\nprofile = \"First.utl\"\nrynth_salvage_carried = true\n",
    )
    .expect("settings");
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    let here = (42.10, 33.60);
    let mut objects: Vec<_> = (0..3).map(|i| mace(0x5000_0310 + i)).collect();
    let (feature, act) = match job {
        Job::Salvage => {
            objects.push(ScriptedObject {
                id: 0x5000_0301,
                name: "Ust".into(),
                obj_type: item_type::TINKERING_TOOL,
                container: Some(SCRIPTED_PLAYER),
                ..ScriptedObject::default()
            });
            (BotFeature::Loot, "CreateTinkeringTool")
        }
        Job::Sell => {
            objects.push(ScriptedObject {
                id: VENDOR,
                name: "Thomas the Shopkeeper".into(),
                obj_type: item_type::CREATURE,
                place: Some((here.0 + 0.02, here.1)),
                vendor: Some(ScriptedVendor {
                    buys: u32::MAX,
                    ..ScriptedVendor::default()
                }),
                ..ScriptedObject::default()
            });
            objects.extend((0..97).map(|i| ScriptedObject {
                id: 0x5000_1000 + i,
                name: "Pebble".into(),
                obj_type: item_type::MISC,
                container: Some(SCRIPTED_PLAYER),
                value: 1,
                ..ScriptedObject::default()
            }));
            (BotFeature::VendorTrip, "vendor_sell")
        }
        Job::Loot => {
            objects.clear();
            objects.push(ScriptedObject {
                id: 0x8000_0501,
                name: "Drudge Skulker".into(),
                obj_type: item_type::CREATURE,
                bitfield: bitfield::ATTACKABLE,
                place: Some((here.0, here.1 + 0.01)),
                ..ScriptedObject::default()
            });
            (BotFeature::Loot, "put_item_in_container")
        }
    };
    run.scripted_world("Alba", objects);
    run.place_player(here.0, here.1);
    run.advance(0.5);
    run.set_coins(100);
    run.host().ask_automation(Ask::Switch(feature, true));
    run.advance(0.2);
    match job {
        Job::Salvage => run.type_line("/ub autosalvage force"),
        Job::Sell => {}
        Job::Loot => {
            for _ in 0..10 {
                run.world_mut().combat.repeat_attacking = true;
                run.advance(0.1);
            }
            run.world_mut().combat.repeat_attacking = false;
            run.server_says(&[
                pyreal_testkit::plugins::ui_event(
                    &pyreal_protocol::combat::VictimNotificationOther {
                        message: "You killed Drudge Skulker!".into(),
                    },
                ),
                pyreal_testkit::scripted_fights::death_motion(0x8000_0501),
            ]);
            run.remove(0x8000_0501);
            let mut spoils = vec![ScriptedObject {
                id: CORPSE,
                name: "Corpse of Drudge Skulker".into(),
                obj_type: item_type::CONTAINER,
                bitfield: bitfield::CORPSE | bitfield::OPENABLE | bitfield::STUCK,
                place: Some((here.0, here.1 + 0.01)),
                ..ScriptedObject::default()
            }];
            spoils.extend((0..3).map(|i| ScriptedObject {
                container: Some(CORPSE),
                ..mace(0x8000_0710 + i)
            }));
            run.spawn(spoils);
        }
    }
    (run, dir, feature, act)
}

/// A character at `job`, the change `change` made after its seconds: when the maces went, if they
/// did.
fn change_at(job: Job, change: Option<(f64, Change)>, most: f64) -> Option<f64> {
    use pyreal_plugin_host::automation::LootChange;
    let (mut run, mut dir, feature, act) = at_work(job);
    let marks: BTreeMap<u32, _> = (0..3)
        .map(|i| (0x5000_0310 + i, pyreal_automation::Mark::Keep))
        .collect();
    let start = run.now();
    let mut change = change;
    let mut went = None;
    while run.now() - start < most && went.is_none() {
        if let Some((_, c)) = change.filter(|(at, _)| run.now() - start >= *at) {
            change = None;
            let host = run.host();
            match c {
                Change::Profile => {
                    host.set_automation_loot(LootChange::Profile(Some("Then.utl".into())));
                }
                Change::Keep => host.set_automation_marks(marks.clone()),
                Change::Pause => host.ask_automation(Ask::Pause),
                Change::StopAll => host.ask_automation(Ask::StopAll),
                Change::Panic => host.ask_automation(Ask::Panic),
                Change::FeatureOff => host.ask_automation(Ask::Switch(feature, false)),
                Change::AllOff => host.set_automations_allowed(false),
            }
        }
        let before = run.sent().len();
        run.advance(0.05);
        if run.sent()[before..].iter().any(|l| l.starts_with(act)) {
            went = Some(run.now() - start);
        }
    }
    dir.cleanup().expect("cleaned up");
    went
}

/// Made just before the maces would go, each change keeps them.
#[test]
fn a_change_in_the_middle_of_a_salvage_a_sale_or_a_corpse_holds_at_once() {
    let mut wrong = Vec::new();
    for job in [Job::Salvage, Job::Sell, Job::Loot] {
        let goes = change_at(job, None, 40.0).unwrap_or_else(|| panic!("{job:?} did not go"));
        for c in [
            Change::Profile,
            Change::Keep,
            Change::Pause,
            Change::StopAll,
            Change::Panic,
            Change::FeatureOff,
            Change::AllOff,
        ] {
            if job == Job::Loot && c == Change::Keep {
                continue;
            }
            for before in [0.1, 0.8] {
                let at = f64::max(goes - before, 0.0);
                // What was already on its way in that very frame goes.
                let went = change_at(job, Some((at, c)), goes + 6.0);
                if let Some(t) = went.filter(|t| t - at > 0.06) {
                    wrong.push(format!("{job:?} {c:?} at {at:.2}: went at {t:.2}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What the player changes in the middle of a fight or a round of buffs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Midway {
    /// The creature's rule says to leave it alone.
    LeaveAlone,
    Pause,
    StopAll,
    FeatureOff,
    /// Enable RynthSuite off.
    AllOff,
    /// The buff profile chosen in place.
    Profile,
}

/// Make the change `c` while `feature` is at work.
fn change(run: &mut PluginRun, feature: BotFeature, c: Midway) {
    use pyreal_automation::{MonsterRule, MonsterRules};
    let host = run.host();
    match c {
        Midway::LeaveAlone => host.set_combat_rules(MonsterRules::new(vec![MonsterRule {
            name: "Training Dummy".into(),
            priority: -1,
            ..MonsterRule::default()
        }])),
        Midway::Pause => host.ask_automation(Ask::Pause),
        Midway::StopAll => host.ask_automation(Ask::StopAll),
        Midway::FeatureOff => host.ask_automation(Ask::Switch(feature, false)),
        Midway::AllOff => host.set_automations_allowed(false),
        Midway::Profile => host.set_automation_buff_profile("Then"),
    }
}

/// How many lines sent since `from` begin with `what`.
fn begun(run: &PluginRun, from: usize, what: &str) -> usize {
    run.sent()[from..]
        .iter()
        .filter(|l| l.starts_with(what))
        .count()
}

#[test]
fn a_fight_ends_with_the_change_made_in_the_middle_of_it() {
    use pyreal_rules::weenie::bitfield;
    use pyreal_testkit::scripted_fights::ScriptedFights;
    let mut wrong = Vec::new();
    for c in [
        Midway::LeaveAlone,
        Midway::Pause,
        Midway::StopAll,
        Midway::FeatureOff,
        Midway::AllOff,
    ] {
        for step in 0..12_u32 {
            let repeating = step % 2 == 0;
            let mut run = PluginRun::new().with_fights(ScriptedFights::new(1));
            if repeating {
                run = run.with_repeating_attacks();
            }
            let sword = ScriptedObject {
                worn: true,
                locations: Some(0x0010_0000),
                ..mace(0x5000_0301)
            };
            let dummy = ScriptedObject {
                id: 0x8000_0501,
                name: "Training Dummy".into(),
                obj_type: item_type::CREATURE,
                bitfield: bitfield::ATTACKABLE,
                place: Some((42.10, 33.62)),
                health: Some((1_000_000, 1_000_000)),
                ..ScriptedObject::default()
            };
            run.scripted_world("Alba", vec![sword, dummy]);
            run.place_player(42.10, 33.60);
            run.set_vitals((400, 400), (400, 400), (400, 400));
            run.advance(0.5);
            run.world_mut().always_repeat_attacks(repeating);
            run.host()
                .ask_automation(Ask::Switch(BotFeature::Combat, true));
            run.advance(3.0 + f64::from(step) * 0.17);
            let swung = begun(&run, 0, "melee_attack");
            change(&mut run, BotFeature::Combat, c);
            run.advance(0.05);
            let from = run.sent().len();
            run.advance(6.0);
            let after = begun(&run, from, "melee_attack");
            // Repeating attacks go on by themselves until the client aborts them.
            let repeats = run.world_mut().combat.repeat_attacking;
            if swung == 0 || after > 0 || repeats {
                wrong.push(format!(
                    "{c:?} {step}: {swung} before, {after} after, repeating: {repeats}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_round_of_buffs_ends_with_the_change_made_in_the_middle_of_it() {
    let mut wrong = Vec::new();
    for c in [
        Midway::Pause,
        Midway::StopAll,
        Midway::FeatureOff,
        Midway::AllOff,
        Midway::Profile,
    ] {
        for step in (0..30_u32).step_by(3) {
            let mut dir = pyreal_dat::testing::ScratchDir::new("midway").expect("a folder");
            let auto = dir.path().join("automation");
            std::fs::create_dir_all(&auto).expect("a folder");
            std::fs::write(
                auto.join("auto-buff.toml"),
                "profile = \"First\"\n[[profiles]]\nname = \"First\"\nfamilies = [\"Strength Self\", \"Armor Self\", \"Blade Protection Self\"]\n[[profiles]]\nname = \"Then\"\nfamilies = [\"Strength Self\"]\n",
            )
            .expect("the settings");
            let mut run = PluginRun::new();
            run.casts_land(true);
            run.host().set_automation_dir(Some(dir.path().to_owned()));
            let wand = ScriptedObject {
                obj_type: item_type::CASTER,
                locations: Some(0x0100_0000),
                worn: true,
                name: "Bone Wand".into(),
                ..mace(0x5000_0302)
            };
            run.scripted_world("Alba", vec![wand]);
            run.set_skill("Creature Enchantment", 400);
            run.host()
                .ask_automation(Ask::Switch(BotFeature::SelfBuff, true));
            let mut n = 0;
            while begun(&run, 0, "cast ") == 0 && n < 400 {
                run.advance(0.05);
                n += 1;
            }
            run.advance(f64::from(step) * 0.11);
            let cast = begun(&run, 0, "cast ");
            change(&mut run, BotFeature::SelfBuff, c);
            run.advance(0.05);
            let from = run.sent().len();
            run.advance(15.0);
            let after: Vec<_> = run.sent()[from..]
                .iter()
                .filter(|l| l.starts_with("cast "))
                .cloned()
                .collect();
            // The spell already next goes; the profile's others don't.
            let most = usize::from(c == Midway::Profile);
            if cast == 0 || after.len() > most {
                wrong.push(format!("{c:?} {step}: {cast} before, {after:?} after"));
            }
            dir.cleanup().expect("cleaned up");
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The monster left alone, the next is fought at once.
#[test]
fn a_rule_changed_in_a_fight_turns_auto_combat_to_the_next_monster() {
    use pyreal_rules::weenie::bitfield;
    use pyreal_testkit::scripted_fights::ScriptedFights;
    for step in 0..12_u32 {
        let repeating = step % 2 == 0;
        let mut run = PluginRun::new().with_fights(ScriptedFights::new(1));
        if repeating {
            run = run.with_repeating_attacks();
        }
        let sword = ScriptedObject {
            worn: true,
            locations: Some(0x0010_0000),
            ..mace(0x5000_0301)
        };
        let monster = |id, name: &str, north: f64| ScriptedObject {
            id,
            name: name.into(),
            obj_type: item_type::CREATURE,
            bitfield: bitfield::ATTACKABLE,
            place: Some((42.10 + north, 33.60)),
            health: Some((1_000_000, 1_000_000)),
            ..ScriptedObject::default()
        };
        let dummy = monster(0x8000_0501, "Training Dummy", 0.005);
        let drudge = monster(0x8000_0502, "Drudge Skulker", 0.01);
        run.scripted_world("Alba", vec![sword, dummy, drudge]);
        run.place_player(42.10, 33.60);
        run.set_vitals((400, 400), (400, 400), (400, 400));
        run.advance(0.5);
        run.world_mut().always_repeat_attacks(repeating);
        run.host()
            .ask_automation(Ask::Switch(BotFeature::Combat, true));
        run.advance(3.0 + f64::from(step) * 0.17);
        assert!(
            begun(&run, 0, "melee_attack 0x80000501") > 0,
            "{:?}",
            run.sent()
        );
        change(&mut run, BotFeature::Combat, Midway::LeaveAlone);
        run.advance(0.05);
        let from = run.sent().len();
        let mut waited = 0.05;
        while begun(&run, from, "melee_attack 0x80000502") == 0 && waited < 20.0 {
            run.advance(0.05);
            waited += 0.05;
        }
        assert!(
            waited < 4.0,
            "{step}: {waited:.2} s {:?}",
            &run.sent()[from..]
        );
        assert_eq!(begun(&run, from, "melee_attack 0x80000501"), 0, "{step}");
    }
}

/// Pauses and switches off and on at random moments: the work still gets done, and once.
#[test]
fn work_paused_and_switched_at_random_moments_is_done_once() {
    let mut wrong = Vec::new();
    for job in [Job::Salvage, Job::Sell, Job::Loot] {
        // 54: a pause on the way to the vendor.
        for seed in (1..=4_u64).chain([54]) {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let (mut run, mut dir, feature, act) = at_work(job);
            let mut notes = Vec::new();
            for _ in 0..rng.below(8) {
                let on = rng.chance(50);
                let a = if rng.chance(50) {
                    Ask::Switch(feature, on)
                } else if on {
                    Ask::Resume
                } else {
                    Ask::Pause
                };
                notes.push(format!("{:.2} {a:?}", run.now()));
                run.host().ask_automation(a);
                let t = rng.secs(1.5);
                run.advance(t);
            }
            for a in [Ask::Switch(feature, true), Ask::Resume] {
                run.host().ask_automation(a);
            }
            if job == Job::Salvage && begun(&run, 0, act) == 0 {
                run.advance(0.2);
                run.type_line("/ub autosalvage force");
            }
            run.advance(45.0);
            let did: Vec<_> = run
                .sent()
                .into_iter()
                .filter(|l| l.starts_with(act))
                .collect();
            // The maces go together but from a corpse.
            let once = if job == Job::Loot { 3 } else { 1 };
            if did.len() != once {
                wrong.push(format!("{job:?} {seed}: {did:?} {notes:?}"));
            }
            dir.cleanup().expect("cleaned up");
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Alba with six maces and a meta that has just begun to give them away: the run and its folder.
fn giving() -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    const GIVES: &str = "STATE: {Default}\n\tIF:\tAlways\n\t\tDO:\tDoAll\n\t\t\tChat {/ub give Iron Mace to Trainer}\n\t\t\tSetState {Rest}\nSTATE: {Rest}\n\tIF:\tNever\n\t\tDO:\tNone\n";
    let dir = pyreal_dat::testing::ScratchDir::new("giving").expect("a scratch folder");
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    let mut objects = vec![ScriptedObject {
        id: 0x8000_0901,
        name: "Trainer".into(),
        obj_type: item_type::CREATURE,
        place: Some((42.11, 33.60)),
        ..ScriptedObject::default()
    }];
    objects.extend((0..6).map(|i| mace(0x5000_0310 + i)));
    run.scripted_pregame(ScriptedPregame {
        characters: vec![(SCRIPTED_PLAYER, "Alba".into()), (BRYN, "Bryn".into())],
        still_in_world: Vec::new(),
        objects,
    });
    run.log_on("Alba");
    run.place_player(42.10, 33.60);
    run.advance(1.0);
    let n = run.host().automation().expect("an engine");
    let folder = n.files().expect("files").metas_dir();
    std::fs::create_dir_all(&folder).expect("the metas folder");
    std::fs::write(folder.join("Gives.af"), GIVES).expect("a meta");
    run.advance(1.1);
    for a in [MetaAsk::Choose("Gives.af".into()), MetaAsk::Switch(true)] {
        run.host().meta_ask(a).expect("asked");
    }
    for _ in 0..200 {
        if begun(&run, 0, "give ") > 0 {
            break;
        }
        run.advance(0.05);
    }
    assert_eq!(begun(&run, 0, "give "), 1);
    (run, dir)
}

/// The give waits to be sent again as Alba leaves: Bryn's maces stay Bryn's.
#[test]
fn what_one_characters_meta_was_giving_away_is_not_given_by_the_next() {
    let (mut run, mut dir) = giving();
    run.server_says(&[pyreal_testkit::plugins::ui_event(
        &pyreal_protocol::objects::CharacterServerSaysAttemptFailed {
            object: pyreal_primitives::ObjectId(0x5000_0310),
            reason: 0x36,
        },
    )]);
    run.advance(0.06);
    run.log_off();
    run.advance(5.0);
    run.log_on("Bryn");
    run.place_player(42.10, 33.60);
    run.advance(8.0);
    assert_eq!(begun(&run, 0, "give "), 1, "{:?}", run.sent());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_stop_ends_what_a_meta_was_giving_away() {
    // None: RynthSuite turned off and on again.
    for how in [Some(Ask::StopAll), Some(Ask::Panic), None] {
        let (mut run, mut dir) = giving();
        if let Some(a) = how {
            run.host().ask_automation(a);
        } else {
            run.host().set_automations_allowed(false);
            run.advance(0.2);
            run.host().set_automations_allowed(true);
        }
        run.advance(5.0);
        assert_eq!(begun(&run, 0, "give "), 1, "{how:?}");
        // Turned on again, the meta gives again.
        run.host().meta_ask(MetaAsk::Switch(true)).expect("on");
        run.host()
            .meta_ask(MetaAsk::GoTo("Default".into()))
            .expect("asked");
        run.advance(8.0);
        assert!(begun(&run, 0, "give ") >= 6, "{how:?}: {:?}", run.sent());
        dir.cleanup().expect("cleaned up");
    }
}
