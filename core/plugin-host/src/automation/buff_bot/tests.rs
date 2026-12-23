//! The buff bot against a fake game: the keyword, who may ask, the line's order and replies, the
//! wait while fighting, and never a cast on someone who walked away. Ported from RynthSuite's
//! `BuffBotTests`; replies here go at most one each 1.2 seconds, so the clock moves between asks.

use std::collections::{BTreeMap, BTreeSet};

use super::manager::{self, is_keyword, not_allowed, BuffBot, Cast, Ended, Game, TELL_GAP_MS};
use super::{cast_ended, other_cast_spells, BuffBotHost, BuffBotSettings};

struct Fake {
    now: u64,
    players: BTreeMap<String, (u32, f64)>,
    fellows: BTreeSet<String>,
    allegiance: BTreeSet<u32>,
    fight: String,
    spells: Vec<u32>,
    casts: Vec<(u32, u32)>,
    tells: Vec<(String, String)>,
    next: Cast,
    out: bool,
}

impl Fake {
    fn new() -> Self {
        let mut players = BTreeMap::new();
        for (n, id, d) in [
            ("alpha", 0x5000_0001, 5.0),
            ("bravo", 0x5000_0002, 10.0),
            ("charlie fox", 0x5000_0003, 15.0),
            ("faraway", 0x5000_0009, 45.0),
        ] {
            players.insert(n.to_owned(), (id, d));
        }
        Self {
            now: 1_000_000,
            players,
            fellows: BTreeSet::new(),
            allegiance: BTreeSet::new(),
            fight: String::new(),
            spells: vec![1337, 1317],
            casts: Vec::new(),
            tells: Vec::new(),
            next: Cast::Sent,
            out: false,
        }
    }

    fn last_to(&self, name: &str) -> String {
        self.tells
            .iter()
            .rev()
            .find(|(t, _)| t == name)
            .map(|(_, m)| m.clone())
            .unwrap_or_default()
    }

    fn told(&self, name: &str) -> usize {
        self.tells.iter().filter(|(t, _)| t == name).count()
    }
}

impl Game for Fake {
    fn now_ms(&self) -> u64 {
        self.now
    }

    fn find_player(&self, name: &str) -> u32 {
        self.players
            .get(&name.to_ascii_lowercase())
            .map_or(0, |p| p.0)
    }

    fn distance_to(&self, id: u32) -> Option<f64> {
        self.players.values().find(|p| p.0 == id).map(|p| p.1)
    }

    fn is_fellow(&self, name: &str) -> bool {
        self.fellows.contains(&name.to_ascii_lowercase())
    }

    fn is_allegiance_member(&self, id: u32) -> bool {
        self.allegiance.contains(&id)
    }

    fn fight_reason(&self) -> String {
        self.fight.clone()
    }

    fn spells_to_cast(&mut self) -> Vec<u32> {
        self.spells.clone()
    }

    fn cast(&mut self, target: u32, spell: u32) -> (Cast, String) {
        if self.next == Cast::Sent {
            self.casts.push((target, spell));
            return (Cast::Sent, String::new());
        }
        (self.next, "fake".into())
    }

    fn cast_out(&self) -> bool {
        self.out
    }

    fn spell_name(&self, spell: u32) -> String {
        format!("spell {spell}")
    }

    fn tell(&mut self, to: &str, text: &str) {
        self.tells.push((to.into(), text.into()));
    }

    fn log(&mut self, _: String) {}
}

struct Rig {
    bot: BuffBot,
    g: Fake,
    s: BuffBotSettings,
}

impl Rig {
    fn new() -> Self {
        Self {
            bot: BuffBot::default(),
            g: Fake::new(),
            s: BuffBotSettings {
                enabled: true,
                ..BuffBotSettings::default()
            },
        }
    }

    /// A tell of the bot's, and its answer said.
    fn tell(&mut self, who: &str, words: &str) {
        self.line(&format!("{who} tells you, \"{words}\""));
    }

    fn line(&mut self, line: &str) {
        self.bot.on_tell(&mut self.g, &self.s, line);
        self.say();
    }

    /// The time passes for the replies waiting to go.
    fn say(&mut self) {
        for _ in 0..12 {
            self.g.now += TELL_GAP_MS;
            self.bot.drain(&mut self.g);
        }
    }

    fn tick(&mut self) -> bool {
        self.g.now += 10;
        self.bot.tick(&mut self.g, &self.s)
    }
}

#[test]
fn the_keyword_is_the_whole_tell_and_only_a_tell_to_the_character_asks() {
    assert!(is_keyword("buffs", "buffs"));
    assert!(is_keyword("  BUFFS ", "buffs"));
    assert!(is_keyword("!buffs", "buffs"));
    assert!(is_keyword("buffs please?", "buffs please"));
    assert!(!is_keyword("buffs pls", "buffs"));
    assert!(!is_keyword("can I get buffs", "buffs"));
    assert!(!is_keyword("", "buffs"));
    let mut r = Rig::new();
    r.bot.on_tell(&mut r.g, &r.s, "Alpha tells you, \"buffs\"");
    assert_eq!(r.bot.line().len(), 1);
    r.bot.on_tell(
        &mut r.g,
        &r.s,
        "<Tell:IIDString:1342177282:Bravo>Bravo<\\Tell> tells you, \"Buffs\"",
    );
    assert!(r.bot.line().contains(&"Bravo".to_owned()));
    for line in [
        "Charlie Fox says, \"buffs\"",
        "You tell Alpha, \"buffs\"",
        "Charlie Fox tells you, \"Charlie Fox tells you, \"buffs\"\"",
    ] {
        r.bot.on_tell(&mut r.g, &r.s, line);
    }
    assert_eq!(r.bot.line().len(), 2);
    r.s.enabled = false;
    r.tell("Charlie Fox", "buffs");
    assert!(!r.bot.line().contains(&"Charlie Fox".to_owned()));
    assert_eq!(r.g.told("Charlie Fox"), 0);
}

#[test]
fn anyone_may_ask_by_default_and_otherwise_the_names_listed_fellows_and_the_allegiance() {
    let mut s = BuffBotSettings::default();
    let no_fellow = |_: &str| false;
    assert_eq!(not_allowed(&s, "Anyone", &no_fellow, &|| false), None);
    s.anyone_may_ask = false;
    s.allow_fellowship = false;
    assert!(not_allowed(&s, "Stranger", &no_fellow, &|| false).is_some());
    s.allow.push("Friend Name".into());
    assert_eq!(not_allowed(&s, "friend name", &no_fellow, &|| false), None);
    s.allow_fellowship = true;
    assert_eq!(
        not_allowed(&s, "Fellow", &|n| n == "Fellow", &|| false),
        None
    );
    assert!(not_allowed(&s, "Monarchmate", &no_fellow, &|| true).is_some());
    s.allow_allegiance = true;
    assert_eq!(not_allowed(&s, "Monarchmate", &no_fellow, &|| true), None);

    let mut r = Rig::new();
    r.s.anyone_may_ask = false;
    r.g.fellows.insert("bravo".into());
    r.tell("Alpha", "buffs");
    assert!(r.bot.line().is_empty());
    let said = r.g.last_to("Alpha");
    assert!(
        said.starts_with("Request declined") && said.contains("not authorized"),
        "{said}"
    );
    r.tell("Bravo", "buffs");
    assert!(r.bot.line().contains(&"Bravo".to_owned()));
}

#[test]
fn the_line_tells_each_their_place_and_buffs_them_in_turn() {
    let mut r = Rig::new();
    r.tell("Alpha", "buffs");
    assert!(r.g.last_to("Alpha").contains("has started"));
    // A second ask within a few seconds gets no second reply.
    r.bot.on_tell(&mut r.g, &r.s, "Bravo tells you, \"buffs\"");
    r.g.now += 1;
    r.bot.on_tell(&mut r.g, &r.s, "Bravo tells you, \"buffs\"");
    r.say();
    assert!(r.g.last_to("Bravo").contains("position is 2"));
    assert_eq!(r.g.told("Bravo"), 1);
    r.tell("Charlie Fox", "buffs");
    assert!(r.g.last_to("Charlie Fox").contains("position is 3"));
    r.g.now += manager::REPEAT_TELL_MS + 1;
    r.tell("Bravo", "buffs");
    assert!(r
        .g
        .last_to("Bravo")
        .contains("already in the queue at position 2"));
    assert_eq!(r.bot.line().len(), 3);
    r.tell("Faraway", "buffs");
    assert!(r.g.last_to("Faraway").contains("must be within"));
    r.g.players.insert("near miss".into(), (0x5000_0008, 20.2));
    r.tell("Near Miss", "buffs");
    assert_eq!(
        r.g.last_to("Near Miss"),
        "Request declined because you are 21 m away and must be within 20 m."
    );
    r.tell("Nobody", "buffs");
    assert!(r.g.last_to("Nobody").contains("location is unavailable"));
    r.s.max_queue = 3;
    r.g.players.insert("delta".into(), (0x5000_0004, 3.0));
    r.tell("Delta", "buffs");
    assert!(r.g.last_to("Delta").contains("queue is full"));
    // Alpha first: both spells, on Alpha, then done.
    assert!(r.tick());
    assert!(r.tick());
    assert_eq!(r.g.casts.len(), 2);
    assert!(r.g.casts.iter().all(|c| c.0 == 0x5000_0001));
    assert_eq!(r.g.casts[0].1, 1337);
    assert!(!r.tick());
    r.say();
    assert!(r
        .g
        .last_to("Alpha")
        .starts_with("Buffing complete. Buffs sent: 2."));
    // Bravo next, and Charlie Fox moves up and is told.
    assert!(r.tick());
    r.say();
    assert!(r
        .g
        .tells
        .iter()
        .any(|(t, m)| t == "Charlie Fox" && m.contains("position is now 2")));
    assert_eq!(r.g.casts[2].0, 0x5000_0002);
    // A cast that waits stays on its spell; a failed one is skipped and counted.
    r.g.next = Cast::Wait;
    r.tick();
    assert_eq!(r.g.casts.len(), 3);
    r.g.next = Cast::Failed;
    r.tick();
    r.tick();
    r.say();
    assert!(
        r.g.last_to("Bravo").contains("Failed or skipped: 1"),
        "{}",
        r.g.last_to("Bravo")
    );
    r.g.next = Cast::Sent;
    r.tick();
    r.tick();
    r.tick();
    r.say();
    assert!(r.g.casts[3..].iter().all(|c| c.0 == 0x5000_0003));
    assert!(r.g.last_to("Charlie Fox").starts_with("Buffing complete"));
    assert!(r.bot.line().is_empty());
    assert!(!r.tick());
    // Turning it off tells those waiting.
    r.tell("Alpha", "buffs");
    r.s.enabled = false;
    r.tick();
    r.say();
    assert!(r.g.last_to("Alpha").contains("has been disabled"));
    assert!(r.bot.line().is_empty());
}

#[test]
fn it_waits_while_automation_fights_and_refuses_an_ask_in_the_fight() {
    let mut r = Rig::new();
    r.tell("Alpha", "buffs");
    r.tell("Bravo", "buffs");
    r.tick();
    assert_eq!(r.g.casts.len(), 1);
    r.g.fight = "automation is in combat".into();
    assert!(!r.tick());
    assert!(!r.tick());
    assert_eq!(r.g.casts.len(), 1);
    assert!(r.bot.status().starts_with("Waiting"));
    assert_eq!(r.bot.line().len(), 2);
    r.g.players.insert("charlie fox".into(), (0x5000_0003, 2.0));
    r.tell("Charlie Fox", "buffs");
    assert!(r.g.last_to("Charlie Fox").contains("combat is in progress"));
    assert_eq!(r.bot.line().len(), 2);
    r.g.fight.clear();
    assert!(r.tick());
    assert_eq!(r.g.casts.len(), 2);
    assert_eq!(r.g.casts[1].0, 0x5000_0001);
}

#[test]
fn a_fight_or_automation_having_the_turn_skips_no_spell() {
    let mut r = Rig::new();
    r.tell("Alpha", "buffs");
    r.tick();
    assert_eq!(r.g.casts.len(), 1);
    r.g.fight = "automation is in combat".into();
    r.tick();
    r.g.now += manager::SPELL_WAIT_MS * 2;
    r.tick();
    // The fight over, the wand is coming out, then Auto-Buff has the turn a while.
    r.g.fight.clear();
    r.g.next = Cast::Wait;
    r.tick();
    r.g.next = Cast::Held;
    r.tick();
    r.g.now += manager::SPELL_WAIT_MS * 2;
    r.tick();
    r.g.next = Cast::Wait;
    r.tick();
    r.g.next = Cast::Sent;
    r.tick();
    assert_eq!(r.g.casts.len(), 2);
    r.tick();
    r.say();
    assert_eq!(r.g.last_to("Alpha"), "Buffing complete. Buffs sent: 2.");
    // A spell that waits on its own that long is still skipped.
    r.g.now += manager::REPEAT_TELL_MS;
    r.tell("Alpha", "buffs");
    r.g.next = Cast::Wait;
    r.tick();
    r.g.now += manager::SPELL_WAIT_MS;
    r.tick();
    r.g.next = Cast::Sent;
    r.tick();
    r.tick();
    r.say();
    assert!(r.g.last_to("Alpha").ends_with("Failed or skipped: 1."));
}

#[test]
fn a_spell_refused_for_mana_is_cast_again_and_not_counted_until_it_went() {
    let mut r = Rig::new();
    r.tell("Alpha", "buffs");
    r.tick();
    r.bot.answered(r.g.now, Ended::Went);
    // The last spell is refused twice, and goes once the mana is back.
    for casts in [2, 3] {
        r.tick();
        assert_eq!(r.g.casts.len(), casts);
        r.g.out = true;
        assert!(r.tick(), "its answer is waited for");
        r.g.out = false;
        r.bot.answered(r.g.now, Ended::NoMana);
        r.tick();
        assert_eq!(r.g.casts.len(), casts, "not at once");
        r.g.now += manager::MANA_AGAIN_MS;
    }
    r.tick();
    r.bot.answered(r.g.now, Ended::Went);
    r.tick();
    r.say();
    assert_eq!(r.g.casts.len(), 4);
    assert!(r.g.casts[1..].iter().all(|c| c.1 == 1317));
    assert_eq!(r.g.last_to("Alpha"), "Buffing complete. Buffs sent: 2.");
    // Refused for as long as a spell waits, it is skipped.
    r.g.spells = vec![1337];
    r.g.now += manager::REPEAT_TELL_MS;
    r.tell("Alpha", "buffs");
    let start = r.g.now;
    while !r.bot.line().is_empty() {
        let casts = r.g.casts.len();
        r.tick();
        if r.g.casts.len() > casts {
            r.bot.answered(r.g.now, Ended::NoMana);
        }
        r.g.now += 500;
    }
    assert!((manager::SPELL_WAIT_MS..manager::SPELL_WAIT_MS + 5_000).contains(&(r.g.now - start)));
    r.say();
    assert_eq!(
        r.g.last_to("Alpha"),
        "Buffing complete. Buffs sent: 0. Failed or skipped: 1."
    );
}

/// A buff that fizzled, or that a dead player couldn't take, was counted as sent.
#[test]
fn a_cast_that_did_not_go_is_cast_again_and_skipped_after_a_few_refusals() {
    let mut r = Rig::new();
    r.tell("Alpha", "buffs");
    // The first fizzles once, and goes.
    r.tick();
    r.bot.answered(r.g.now, Ended::Soft);
    r.g.now += manager::SOFT_AGAIN_MS;
    r.tick();
    r.bot.answered(r.g.now, Ended::Went);
    assert_eq!(r.g.casts[0], r.g.casts[1]);
    // The second is refused each time.
    let start = r.g.now;
    while !r.bot.line().is_empty() {
        let casts = r.g.casts.len();
        r.tick();
        if r.g.casts.len() > casts {
            r.bot.answered(r.g.now, Ended::Refused);
        }
        r.g.now += 500;
    }
    assert!(r.g.now - start >= 10_000, "time to come back to life");
    r.say();
    assert_eq!(r.g.casts.len(), 2 + 5);
    assert_eq!(
        r.g.last_to("Alpha"),
        "Buffing complete. Buffs sent: 1. Failed or skipped: 1."
    );
}

/// The game answers a cast that its caster's death cut short as done.
#[test]
fn a_cast_cut_short_by_death_did_not_go() {
    assert_eq!(cast_ended(Ended::Went, false, true), Ended::Refused);
    assert_eq!(cast_ended(Ended::Went, false, false), Ended::Went);
    assert_eq!(cast_ended(Ended::Soft, true, false), Ended::NoMana);
}

#[test]
fn it_never_casts_on_someone_who_walked_away() {
    let mut r = Rig::new();
    r.tell("Alpha", "buffs");
    r.tell("Bravo", "buffs");
    r.tick();
    r.g.players.insert("alpha".into(), (0x5000_0001, 40.0));
    r.tick();
    r.say();
    assert_eq!(r.g.casts.iter().filter(|c| c.0 == 0x5000_0001).count(), 1);
    let said = r.g.last_to("Alpha");
    assert!(
        said.starts_with("Buffing stopped") && said.contains("must be within"),
        "{said}"
    );
    r.g.players.remove("bravo");
    r.tick();
    r.say();
    assert!(!r.g.casts.iter().any(|c| c.0 == 0x5000_0002));
    assert!(r.g.last_to("Bravo").contains("Your turn was skipped"));
    assert!(r.bot.line().is_empty());
}

#[test]
fn replies_go_at_most_thirty_a_minute_however_many_ask() {
    let mut r = Rig::new();
    r.s.max_queue = 50;
    for i in 0..60u8 {
        let name = format!(
            "P{}{}",
            char::from(b'a' + i % 26),
            char::from(b'a' + i / 26)
        );
        r.g.players
            .insert(name.to_ascii_lowercase(), (0x5100_0000 + u32::from(i), 3.0));
        r.bot
            .on_tell(&mut r.g, &r.s, &format!("{name} tells you, \"buffs\""));
    }
    let start = r.g.now;
    while r.g.now < start + 60_000 {
        r.g.now += 100;
        r.bot.drain(&mut r.g);
    }
    assert!(r.g.tells.len() <= 30, "{}", r.g.tells.len());
}

#[test]
fn it_is_off_by_default_and_its_settings_are_kept() {
    let d = BuffBotSettings::default();
    assert!(!d.enabled);
    assert_eq!(d.keyword(), "buffs");
    assert!(d.anyone_may_ask && d.buffs.is_empty());
    let s = BuffBotSettings {
        enabled: true,
        keyword: "bb".into(),
        anyone_may_ask: false,
        allow: vec!["Friend".into()],
        buffs: vec!["Strength Self".into()],
        range: 33.0,
        max_queue: 4,
        ..BuffBotSettings::default()
    };
    assert_eq!(BuffBotSettings::from_table(&s.to_table()), s);
    assert!(BuffBotSettings::default().to_table().is_empty());
    assert_eq!(
        BuffBotSettings {
            range: 500.0,
            ..d.clone()
        }
        .range(),
        60.0
    );
    assert_eq!(
        BuffBotSettings {
            keyword: " ".into(),
            ..d
        }
        .keyword(),
        "buffs"
    );
}

/// A character who knows Strength Self I to III, Strength Other I and II, an Armor Self family
/// whose Other form has another name, and an item buff.
fn character() -> pyreal_automation::Character {
    use pyreal_automation::character::{Aim, FamilyKey, School, Skill, Spell, Spellbook};
    use pyreal_automation::Catalogue;
    let spell = |id: u32, name: &str, stem: u32, category: u32, aim: Aim, level: u32| Spell {
        id,
        name: name.into(),
        family: FamilyKey {
            category,
            school: School::Creature,
            aim,
            stem,
        },
        level,
        difficulty: 50 * (level - 1) + 1,
        duration: Some(std::time::Duration::from_secs(1800)),
        item_types: if aim == Aim::Item { 1 } else { 0 },
        mana: 10,
        component_loss: 0,
        on_all_armor: false,
    };
    let spells = vec![
        spell(1, "Strength Self I", 1, 1, Aim::Caster, 1),
        spell(2, "Strength Self II", 1, 1, Aim::Caster, 2),
        spell(3, "Strength Self III", 1, 1, Aim::Caster, 3),
        spell(11, "Strength Other I", 11, 1, Aim::Other, 1),
        spell(12, "Strength Other II", 11, 1, Aim::Other, 2),
        spell(13, "Strength Other III", 11, 1, Aim::Other, 3),
        spell(21, "Armor Self I", 21, 5, Aim::Caster, 1),
        spell(31, "Shell of Armor I", 31, 5, Aim::Other, 1),
        spell(41, "Impenetrability I", 41, 9, Aim::Item, 1),
    ];
    let mut c = pyreal_automation::Character {
        book: std::sync::Arc::new(Spellbook {
            catalogue: std::sync::Arc::new(Catalogue::new(spells, BTreeMap::new())),
            known: [1, 2, 3, 11, 12, 21, 31, 41].into_iter().collect(),
            formulas: BTreeMap::new(),
        }),
        ..pyreal_automation::Character::default()
    };
    c.skills.insert(
        School::Creature.skill(),
        Skill {
            name: "Creature Enchantment".into(),
            current: 300,
            trained: true,
        },
    );
    c
}

#[test]
fn each_buff_is_cast_in_its_other_version_the_best_known_and_an_item_buff_has_none() {
    let c = character();
    let names: Vec<String> = [
        "Strength Self",
        "Impenetrability",
        "Strength Self",
        "Armor Self",
    ]
    .map(str::to_owned)
    .to_vec();
    let (ids, missing) = other_cast_spells(&c, &names, &pyreal_automation::BuffSettings::default());
    // Strength Other II, the best known; Shell of Armor by its category.
    assert_eq!(ids, vec![12, 31]);
    assert_eq!(missing, vec!["Impenetrability".to_owned()]);
    let (ids, _) = other_cast_spells(
        &c,
        &["Strength Other".to_owned()],
        &pyreal_automation::BuffSettings::default(),
    );
    assert_eq!(ids, vec![12], "an other-cast buff is kept");
}

#[test]
fn buffs_with_no_version_for_another_are_logged_once_until_they_change() {
    let mut h = BuffBotHost::default();
    let none = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert!(!h.newly_missing(&[]));
    assert!(h.newly_missing(&none(&["Blood Drinker"])));
    assert!(!h.newly_missing(&none(&["Blood Drinker"])));
    assert!(h.newly_missing(&none(&["Blood Drinker", "Impenetrability"])));
    assert!(!h.newly_missing(&[]));
    assert!(h.newly_missing(&none(&["Blood Drinker"])));
}
