//! AutoTrade's rules and steps: what is never given, how a `Keep #` splits and counts, whose
//! accept is answered, and that a change to the trade stops an accept.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::seen::{Offered, TradeSeen};
use pyreal_plugin_api::{PolicyOrigin, WorldPolicy};

use super::rules::{listed, name_pattern, Counts, Facts, Move, Say};
use super::session::{Acceptor, Item, Options, Out, Reply, Session, STOPPED};
use super::{trusted, TradeSettings};
use crate::automation::Native;

const PARTNER: u32 = 0x5000_0002;
const ACCEPTS: Options = Options {
    test_mode: false,
    only_main_pack: false,
    auto_accept: true,
    trusted: true,
};

fn safe() -> Facts {
    Facts {
        appraised: true,
        ..Facts::default()
    }
}

fn gives(rule: &str, up_to: Option<i32>) -> Say {
    Say::Give {
        rule: rule.to_owned(),
        key: rule.to_owned(),
        up_to,
    }
}

fn item(id: u32, name: &str, stack: u32, say: Say) -> Item {
    Item {
        id,
        name: name.to_owned(),
        stack,
        main_pack: true,
        facts: safe(),
        say,
    }
}

fn offered(id: u32, stack: u32) -> Offered {
    Offered {
        id,
        class: 7,
        name: String::new(),
        stack,
    }
}

fn open() -> TradeSeen {
    TradeSeen {
        open: true,
        partner: Some(PARTNER),
        partner_name: "Mule".to_owned(),
        ..TradeSeen::default()
    }
}

/// A run over a scripted pack and window: every add goes in, every split makes its stack.
struct Rig {
    session: Session,
    trade: TradeSeen,
    pack: Vec<Item>,
    opts: Options,
    now: f64,
    said: Vec<String>,
    added: Vec<u32>,
    accepted: bool,
    done: bool,
}

impl Rig {
    fn new(pack: Vec<Item>, opts: Options) -> Self {
        let trade = open();
        Self {
            session: Session::new(&trade, 0.0).expect("a partner"),
            trade,
            pack,
            opts,
            now: 0.0,
            said: Vec::new(),
            added: Vec::new(),
            accepted: false,
            done: false,
        }
    }

    fn step(&mut self) -> Vec<Out> {
        self.now += 0.1;
        let pack = self.pack.clone();
        let outs = self
            .session
            .step(self.now, &self.trade, false, self.opts, &mut || {
                pack.clone()
            });
        for o in &outs {
            match o {
                Out::Line(l) => self.said.push(l.clone()),
                Out::Accept => self.accepted = true,
                Out::Done => self.done = true,
                Out::Appraise(_) | Out::Split { .. } | Out::Add(_) => {}
            }
        }
        outs
    }

    /// The client does what was asked.
    fn answer(&mut self, o: &Out) {
        match o {
            Out::Appraise(id) => {
                for i in self.pack.iter_mut().filter(|i| i.id == *id) {
                    i.facts.appraised = true;
                }
            }
            Out::Add(id) => {
                let stack = self.pack.iter().find(|i| i.id == *id).expect("held").stack;
                self.trade.mine.push(offered(*id, stack));
                self.added.push(*id);
            }
            Out::Split { item, count } => {
                let from = self.pack.iter_mut().find(|i| i.id == *item).expect("held");
                from.stack -= count;
                let mut part = from.clone();
                part.id = item + 1000;
                part.stack = *count;
                part.facts = Facts::default();
                part.say = Say::No;
                self.pack.push(part);
            }
            _ => return,
        }
        self.session.answered(self.now, &Ok(()));
    }

    fn run(&mut self) {
        for _ in 0..400 {
            for o in self.step() {
                self.answer(&o);
            }
            if self.done {
                return;
            }
        }
        panic!("the run did not end: {:?}", self.said);
    }

    /// Step until the window holds what was asked and the run is about to accept.
    fn until_accepting(&mut self) {
        for _ in 0..100 {
            for o in self.step() {
                self.answer(&o);
            }
            if self.session.doing().starts_with("about to accept") {
                return;
            }
        }
        panic!("it never got to accepting: {:?}", self.said);
    }

    /// The stacks put in the window, in order.
    fn stacks(&self) -> Vec<(u32, u32)> {
        self.added
            .iter()
            .map(|id| {
                let n = self
                    .trade
                    .mine
                    .iter()
                    .find(|o| o.id == *id)
                    .map(|o| o.stack);
                (*id, n.unwrap_or(0))
            })
            .collect()
    }
}

#[test]
fn nothing_unsafe_is_ever_put_in() {
    assert_eq!(safe().held_back(), None);
    assert_eq!(Facts::default().held_back(), Some("not identified"));
    type Set = fn(&mut Facts);
    let unsafe_ones: [(Set, &str); 11] = [
        (|f| f.worn = true, "equipped"),
        (|f| f.pack = true, "a pack or focus"),
        (|f| f.keep_marked = true, "marked Keep"),
        (|f| f.in_use = true, "on your weapon or consumable lists"),
        (|f| f.attuned = true, "attuned"),
        (|f| f.bonded = true, "bonded"),
        (|f| f.retained = true, "retained"),
        (|f| f.rare = true, "a rare"),
        (|f| f.tinkered = true, "tinkered"),
        (|f| f.imbued = true, "imbued"),
        (|f| f.inscribed = true, "inscribed"),
    ];
    for (i, (set, why)) in unsafe_ones.into_iter().enumerate() {
        let mut held = item(1, "Sword", 1, gives("All", None));
        set(&mut held.facts);
        assert_eq!(held.facts.held_back(), Some(why));
        let mut r = Rig::new(vec![held, item(2, "Ring", 1, gives("All", None))], ACCEPTS);
        r.run();
        assert_eq!(r.added, [2], "{i}: {why}");
    }
}

#[test]
fn only_what_a_keep_rule_surely_decides_goes_in_smallest_stacks_first() {
    let mut r = Rig::new(
        vec![
            item(1, "Key", 30, gives("Keys", None)),
            item(2, "Junk", 1, Say::No),
            item(3, "Odd", 1, Say::Unsure("Colour".to_owned())),
            item(4, "Key", 5, gives("Keys", None)),
        ],
        Options::default(),
    );
    r.run();
    assert_eq!(r.added, [4, 1]);
    assert!(!r.accepted, "auto accept is off");
}

#[test]
fn keep_a_number_gives_that_many_splitting_the_last_stack() {
    let mut c = Counts::default();
    assert_eq!(c.decide("a", Some(12), 5), Move::Add);
    assert_eq!(c.decide("a", Some(12), 10), Move::Split(7));
    assert_eq!(c.decide("a", Some(12), 1), Move::Stay);
    assert_eq!(c.decide("b", Some(0), 4), Move::Stay);
    assert_eq!(c.decide("c", None, 4), Move::Add);

    let mut r = Rig::new(
        vec![
            item(1, "Taper", 100, gives("Tapers", Some(30))),
            item(2, "Taper", 20, gives("Tapers", Some(30))),
        ],
        ACCEPTS,
    );
    r.run();
    assert_eq!(r.stacks(), [(2, 20), (1001, 10)]);
    assert!(r.accepted);
}

#[test]
fn keep_a_number_under_nought_keeps_that_many_and_gives_the_rest() {
    let mut c = Counts::default();
    assert_eq!(c.decide("a", Some(-12), 5), Move::Stay);
    assert_eq!(c.decide("a", Some(-12), 10), Move::Split(3));
    assert_eq!(c.decide("a", Some(-12), 10), Move::Add);

    let mut r = Rig::new(
        vec![
            item(1, "Taper", 100, gives("Tapers", Some(-30))),
            item(2, "Taper", 20, gives("Tapers", Some(-30))),
        ],
        ACCEPTS,
    );
    r.run();
    // The 20 are kept, and 10 of the 100 with them.
    assert_eq!(r.stacks(), [(1001, 90)]);
}

#[test]
fn what_is_on_the_table_already_counts_towards_what_a_rule_gives() {
    let mut c = Counts::default();
    c.offered("a", Some(5), 5);
    assert_eq!(c.decide("a", Some(5), 1), Move::Stay);
    // For a rule that keeps, what is on the table is not kept.
    c.offered("b", Some(-5), 5);
    assert_eq!(c.decide("b", Some(-5), 5), Move::Stay);
}

#[test]
fn only_the_main_pack_is_traded_from_when_set() {
    let mut side = item(1, "Key", 1, gives("Keys", None));
    side.main_pack = false;
    let mut r = Rig::new(
        vec![side, item(2, "Key", 1, gives("Keys", None))],
        Options {
            only_main_pack: true,
            ..Options::default()
        },
    );
    r.run();
    assert_eq!(r.added, [2]);
}

#[test]
fn an_item_is_identified_before_it_is_judged_safe_and_given_up_on_after_three_tries() {
    let mut unread = item(1, "Key", 1, gives("Keys", None));
    unread.facts.appraised = false;
    let mut r = Rig::new(vec![unread.clone()], Options::default());
    r.run();
    assert_eq!(r.added, [1]);
    assert!(r.said[0].contains("identifying 1 item(s)"), "{:?}", r.said);

    // The appraisal never comes: it stays unidentified and is never added.
    let mut r = Rig::new(vec![unread], Options::default());
    let mut asked = 0;
    for _ in 0..50 {
        for o in r.step() {
            if matches!(o, Out::Appraise(_)) {
                asked += 1;
                r.session.answered(r.now, &Err("timeout".to_owned()));
            } else {
                r.answer(&o);
            }
        }
    }
    assert_eq!(asked, 3);
    assert!(r.done);
    assert!(r.added.is_empty());
}

#[test]
fn test_mode_names_what_would_go_in_and_adds_nothing() {
    let mut worn = item(2, "Helm", 1, gives("Armour", None));
    worn.facts.worn = true;
    let mut r = Rig::new(
        vec![item(1, "Key", 3, gives("Keys", Some(2))), worn],
        Options {
            test_mode: true,
            auto_accept: true,
            ..Options::default()
        },
    );
    r.run();
    assert!(r.added.is_empty() && !r.accepted);
    let said = r.said.join("\n");
    assert!(said.contains("Key x3 - Keys (Keep # 2)"), "{said}");
    assert!(said.contains("Helm - equipped"), "{said}");
    assert!(said.contains("nothing was added"), "{said}");
}

#[test]
fn test_mode_asks_the_server_nothing() {
    let mut unread = item(1, "Key", 1, gives("Keys", None));
    unread.facts.appraised = false;
    let mut r = Rig::new(
        vec![unread],
        Options {
            test_mode: true,
            ..ACCEPTS
        },
    );
    let outs = r.step();
    assert!(
        outs.iter().all(|o| matches!(o, Out::Line(_) | Out::Done)),
        "{outs:?}"
    );
    assert!(r.done);
    assert!(
        r.said.join("\n").contains("can't judge Key"),
        "{:?}",
        r.said
    );
}

#[test]
fn a_stranger_served_by_the_default_profile_is_never_accepted_for_you() {
    let mut r = Rig::new(
        vec![item(1, "Key", 1, gives("Keys", None))],
        Options {
            trusted: false,
            ..ACCEPTS
        },
    );
    r.run();
    assert_eq!(r.added, [1]);
    assert!(!r.accepted);
    assert!(
        r.said.join("\n").contains("you need to accept"),
        "{:?}",
        r.said
    );

    let path = |n: &str| PathBuf::from("AutoTrade").join(n);
    let listed = ["Mule".to_owned()];
    assert!(trusted(&path("Mule.utl"), "Mule", &[]));
    assert!(trusted(&path("mule.utl"), "Mule", &[]));
    assert!(trusted(&path("default.utl"), "Mule", &listed));
    assert!(!trusted(&path("default.utl"), "Mule", &[]));
    assert!(!trusted(&path("default.utl"), "Default", &[]));
    assert!(!trusted(&path("Other.utl"), "Mule", &[]));
}

#[test]
fn it_accepts_only_after_everything_it_added_shows_and_a_second_has_passed() {
    let mut r = Rig::new(vec![item(1, "Key", 1, gives("Keys", None))], ACCEPTS);
    r.until_accepting();
    assert!(!r.accepted, "not at once");
    r.run();
    assert!(r.accepted);
    assert!(
        r.said
            .iter()
            .any(|l| l.contains("accepted the trade with Mule (1 item(s) added)")),
        "{:?}",
        r.said
    );
}

#[test]
fn a_partner_who_changes_their_side_is_not_accepted() {
    let mut r = Rig::new(vec![item(1, "Key", 1, gives("Keys", None))], ACCEPTS);
    r.until_accepting();
    r.trade.theirs.push(offered(99, 1));
    r.run();
    assert!(!r.accepted);
    assert!(r.said.iter().any(|l| l.contains("changed their side")));
}

#[test]
fn anything_else_on_the_players_side_stops_the_accept() {
    let mut r = Rig::new(vec![item(1, "Key", 1, gives("Keys", None))], ACCEPTS);
    r.until_accepting();
    r.trade.mine.push(offered(55, 1));
    r.run();
    assert!(!r.accepted);
    assert!(r.said.iter().any(|l| l.contains("your side")));
}

#[test]
fn auto_accept_turned_off_in_the_last_moment_is_not_made() {
    let mut r = Rig::new(vec![item(1, "Key", 1, gives("Keys", None))], ACCEPTS);
    r.until_accepting();
    r.opts.auto_accept = false;
    r.run();
    assert!(!r.accepted);
}

#[test]
fn a_run_that_added_nothing_accepts_nothing() {
    let mut r = Rig::new(vec![item(1, "Junk", 1, Say::No)], ACCEPTS);
    r.run();
    assert!(!r.accepted);
}

#[test]
fn a_refused_item_stops_the_accept() {
    let mut r = Rig::new(
        vec![
            item(1, "Key", 1, gives("Keys", None)),
            item(2, "Ring", 1, gives("Rings", None)),
        ],
        ACCEPTS,
    );
    for _ in 0..200 {
        for o in r.step() {
            if o == Out::Add(1) {
                r.session.answered(r.now, &Err("refused".to_owned()));
            } else {
                r.answer(&o);
            }
        }
    }
    assert!(r.done && !r.accepted);
    assert_eq!(r.added, [2]);
    assert!(r.said.iter().any(|l| l.contains("didn't accept")));
}

#[test]
fn an_action_the_client_dropped_is_asked_again() {
    let mut r = Rig::new(
        vec![item(1, "Key", 1, gives("Keys", None))],
        Options::default(),
    );
    let mut adds = 0;
    for _ in 0..50 {
        for o in r.step() {
            if o == Out::Add(1) {
                adds += 1;
                if adds == 1 {
                    r.session.answered(r.now, &Err(STOPPED.to_owned()));
                    continue;
                }
            }
            r.answer(&o);
        }
    }
    assert_eq!(adds, 2);
    assert_eq!(r.added, [1]);
}

#[test]
fn it_stops_when_the_trade_closes_is_cleared_or_stalls() {
    let pack = vec![
        item(1, "Key", 1, gives("Keys", None)),
        item(2, "Ring", 1, gives("Rings", None)),
    ];
    let mut r = Rig::new(pack.clone(), ACCEPTS);
    r.trade.partner = None;
    r.run();
    assert!(r.added.is_empty());

    let mut r = Rig::new(pack.clone(), ACCEPTS);
    r.until_accepting();
    r.trade.mine.clear();
    r.run();
    assert!(!r.accepted);
    assert!(r.said.iter().any(|l| l.contains("was cleared")));

    // Nothing answers.
    let mut r = Rig::new(pack, ACCEPTS);
    for _ in 0..200 {
        r.step();
    }
    assert!(r.done);
    assert!(r.said.iter().any(|l| l.contains("timed out")));
}

#[test]
fn a_name_pattern_names_whole_names_only() {
    let names = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert!(listed("Bob", &names(&["bob"])).is_some());
    for other in ["Bobby", "Jim Bob", "Bob's Mule", "Bo"] {
        assert_eq!(listed(other, &names(&["Bob"])), None, "{other}");
    }
    assert!(listed("Mule Three", &names(&["Mule .*"])).is_some());
    assert_eq!(listed("My Mule Three", &names(&["Mule .*"])), None);
    // Each side of a choice is held to the whole name.
    assert_eq!(listed("Annabel", &names(&["Anna|Bel"])), None);
    assert!(listed("Bel", &names(&["Anna|Bel"])).is_some());
    // Blank patterns name no one, and neither does an empty list or a nameless partner.
    assert_eq!(listed("Bob", &names(&["", "   "])), None);
    assert_eq!(listed("Bob", &[]), None);
    assert_eq!(listed("", &names(&[".*"])), None);
    // A broken pattern names no one, and can't break out of the anchors.
    for broken in ["a)|(.*", "(", "+Bob", "(?x)Bob#"] {
        assert!(name_pattern(broken).is_err(), "{broken}");
        assert_eq!(listed("Bob", &names(&[broken])), None, "{broken}");
    }
}

fn accepted_by_them() -> TradeSeen {
    TradeSeen {
        partner_accepted: true,
        theirs: vec![offered(9, 1)],
        ..open()
    }
}

#[test]
fn a_listed_partners_accept_is_answered_after_a_second_with_nothing_changed() {
    let mule = |n: &str| n == "Mule";
    let mut a = Acceptor::default();
    let t = accepted_by_them();
    assert_eq!(a.watch(0.0, &t, &mule), None);
    assert_eq!(a.watch(0.5, &t, &mule), None);
    assert_eq!(a.watch(1.1, &t, &mule), Some(Reply::Accept("Mule".into())));
    assert_eq!(a.watch(1.2, &t, &mule), None, "once");

    // Not listed: never.
    let mut a = Acceptor::default();
    for at in [0.0, 1.5, 3.0] {
        assert_eq!(a.watch(at, &t, &|_| false), None);
    }

    // Taken off the list in the meantime: not accepted.
    let mut a = Acceptor::default();
    assert_eq!(a.watch(0.0, &t, &mule), None);
    assert_eq!(a.watch(1.1, &t, &|_| false), None);
}

#[test]
fn a_change_after_their_accept_cancels_ours_until_they_accept_again() {
    let mule = |n: &str| n == "Mule";
    let changes: [fn(&mut TradeSeen); 4] = [
        |t| t.theirs.clear(),
        |t| t.theirs[0].stack = 2,
        |t| t.theirs[0].id = 10,
        |t| t.mine.push(offered(3, 1)),
    ];
    for change in changes {
        let mut a = Acceptor::default();
        let mut t = accepted_by_them();
        assert_eq!(a.watch(0.0, &t, &mule), None);
        change(&mut t);
        assert_eq!(a.watch(0.5, &t, &mule), Some(Reply::Changed("Mule".into())));
        assert_eq!(a.watch(2.0, &t, &mule), None);
        // They take it back and accept afresh.
        t.partner_accepted = false;
        assert_eq!(a.watch(2.1, &t, &mule), None);
        t.partner_accepted = true;
        assert_eq!(a.watch(2.2, &t, &mule), None);
        assert_eq!(a.watch(3.3, &t, &mule), Some(Reply::Accept("Mule".into())));
    }
    // Their accept withdrawn within the second: nothing.
    let mut a = Acceptor::default();
    let mut t = accepted_by_them();
    assert_eq!(a.watch(0.0, &t, &mule), None);
    t.partner_accepted = false;
    assert_eq!(a.watch(1.1, &t, &mule), None);
    // An item not read yet is waited for.
    let mut a = Acceptor::default();
    let mut t = accepted_by_them();
    t.theirs[0].class = 0;
    assert_eq!(a.watch(0.0, &t, &mule), None);
    assert_eq!(a.watch(5.0, &t, &mule), None);
}

/// A settings folder of its own, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-autotrade-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("a folder");
        Self(p)
    }

    fn login(&self) -> Native {
        Native::open(Some(&self.0), "Thistledown", "Mira")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn everything_is_off_until_the_player_turns_it_on() {
    let s = Scratch::new();
    let mut n = s.login();
    assert_eq!(n.trade_settings(), TradeSettings::default());
    let off = n.trade_settings();
    assert!(!off.enabled && !off.auto_accept && !off.test_mode && !off.think);
    assert!(off.accept_from.is_empty() && n.accept_patterns().is_empty());

    n.trade_command("on", true).expect("on");
    n.trade_command("opt set AutoTrade.TestMode true", true)
        .expect("test mode");
    drop(n);
    let mut n = s.login();
    assert!(n.trade_settings().enabled && n.trade_settings().test_mode);
    assert!(!n.trade_settings().auto_accept);
    assert_eq!(
        n.trade_command("opt get autotrade.enabled", true),
        Ok("AutoTrade.Enabled is true.".to_owned())
    );
    n.trade_command("off", true).expect("off");
    assert!(!n.trade_settings().enabled);
}

#[test]
fn the_auto_accept_lists_are_kept_per_character_server_and_everywhere() {
    let s = Scratch::new();
    let mut n = s.login();
    for (verb, name) in [
        ("add", "Own"),
        ("adds", "Server Mule"),
        ("addg", "Every .*"),
    ] {
        let said = n
            .trade_command(&format!("autoaccept {verb} {name}"), true)
            .expect("added");
        assert!(said.contains(name), "{said}");
    }
    assert!(n
        .trade_command("autoaccept add (", true)
        .is_err_and(|e| e.contains("Invalid regex")));
    let mut all = n.accept_patterns();
    all.sort();
    assert_eq!(all, ["Every .*", "Own", "Server Mule"]);

    // Another character of this server has the server's and everyone's.
    let other = Native::open(Some(&s.0), "Thistledown", "Bryn");
    assert_eq!(other.accept_patterns().len(), 2);
    let elsewhere = Native::open(Some(&s.0), "Another", "Bryn");
    assert_eq!(elsewhere.accept_patterns(), ["Every .*"]);

    n.trade_command("autoaccept removeg Every .*", true)
        .expect("removed");
    assert_eq!(n.accept_patterns().len(), 2);
    assert_eq!(
        Native::open(Some(&s.0), "Another", "Bryn")
            .accept_patterns()
            .len(),
        0
    );
}

#[test]
fn a_meta_or_a_route_cannot_widen_who_is_accepted() {
    let s = Scratch::new();
    let mut n = s.login();
    assert!(n.trade_command("autoaccept addg .*", false).is_err());
    assert!(n
        .trade_command("opt set AutoTrade.AutoAccept true", false)
        .is_err());
    assert!(n.accept_patterns().is_empty() && !n.trade_settings().auto_accept);
    // It may turn AutoTrade on and off, and auto accept off.
    n.trade_command("on", false).expect("on");
    n.trade_command("opt set AutoTrade.AutoAccept false", false)
        .expect("off");
}

#[test]
fn a_run_needs_a_trade_and_a_world_that_allows_it() {
    let s = Scratch::new();
    let mut n = s.login();
    assert_eq!(
        n.trade_command("", true),
        Err("AutoTrade: you must open a trade with someone first!".to_owned())
    );
    assert_eq!(
        n.trade_command("stop", true),
        Ok("AutoTrade: not running.".to_owned())
    );
    n.world.policy = WorldPolicy::published(std::collections::BTreeMap::new());
    n.world.origin = PolicyOrigin::unpublished();
    assert!(n
        .trade_command("", true)
        .is_err_and(|e| e.contains("blocks automated player trades")));
}

#[test]
fn the_command_words_reach_autotrade() {
    use crate::botwords::{read, Word};
    let words = |l: &str| l.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    for verb in ["ub", "ra"] {
        assert_eq!(
            read(verb, &words("autotrade autoaccept add Mule One")),
            Ok(Word::AutoTrade("autoaccept add Mule One".into()))
        );
    }
    assert_eq!(
        read("ub", &words("opt set AutoTrade.Enabled true")),
        Ok(Word::AutoTrade("opt set AutoTrade.Enabled true".into()))
    );
    use crate::automation::metawords::{asker, Asker};
    for reads in [
        "status",
        "help",
        "autoaccept list",
        "opt get AutoTrade.Think",
    ] {
        assert_eq!(
            asker(&Word::AutoTrade(reads.into())),
            Asker::Anyone,
            "{reads}"
        );
    }
    for acts in ["", "on", "default.utl", "autoaccept add x"] {
        assert_eq!(
            asker(&Word::AutoTrade(acts.into())),
            Asker::Runner,
            "{acts}"
        );
    }
}

#[test]
fn keep_rules_of_one_name_each_hold_on_to_their_own_number() {
    use pyreal_client_model::{Weenie, World};
    use pyreal_primitives::ObjectId;
    // Two rules with no name: Keep # -5 of each gem.
    let rule = |name: &str| {
        format!(
            "\r\n\r\n0;10;1\r\n-5\r\n{}\r\n{name}\r\n1\r\n",
            name.len() + 5
        )
    };
    let text = format!("UTL\r\n1\r\n2\r\n{}{}", rule("Pearl"), rule("Onyx"));
    let profile = crate::loot::Profile::read(&text).expect("reads");
    let mut world = World::new();
    let ch = crate::loot::Character::default();
    let mut counts = Counts::default();
    for (id, name) in [(1, "Pearl"), (2, "Onyx")] {
        let id = ObjectId(id);
        let mut w = Weenie::new(id);
        w.pwd.name = name.to_owned();
        w.pwd.stack_size = Some(5);
        w.valid = true;
        world.tables.weenies.insert(id, w);
        let Say::Give { key, up_to, .. } = super::judge(&profile, &world, &ch, id) else {
            panic!("a rule takes the {name}");
        };
        assert_eq!(counts.decide(&key, up_to, 5), Move::Stay, "{name}");
    }
}

#[test]
fn a_keep_number_gives_or_holds_exactly_its_number_whatever_the_stacks() {
    // A tiny splitmix64: the same stacks every time.
    let mut seed = 0u64;
    let mut dice = |n: u64| {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        u32::try_from((z ^ (z >> 31)) % n).unwrap_or(0)
    };
    for _ in 0..5000 {
        let n = i32::try_from(dice(300)).unwrap_or(0) - 150;
        let mut c = Counts::default();
        let (mut had, mut given) = (0, 0);
        for _ in 0..dice(8) {
            let stack = 1 + dice(100);
            had += stack;
            given += match c.decide("a", Some(n), stack) {
                Move::Add => stack,
                Move::Stay => 0,
                Move::Split(part) => {
                    assert!(part > 0 && part < stack, "{part} of {stack}");
                    part
                }
            };
        }
        let limit = n.unsigned_abs();
        let right = if n < 0 {
            had.saturating_sub(limit)
        } else {
            had.min(limit)
        };
        assert_eq!(given, right, "Keep # {n} of {had}");
    }
}
