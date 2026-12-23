//! The Trade Shop against a trade window that behaves as ACE's does: an add clears both
//! accepts, a reset clears both sides and both accepts, a decline clears only the shop's, and the
//! second accept finishes the trade with what is in the window then. Ported from RynthSuite's
//! `TradeShopTests` and `FakeShopGame`.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use super::limiter::{self, Limiter, Verdict};
use super::manager::{Game, Request, Shop, Trade, ACCEPT_ECHO_WAIT_MS};
use super::messages::{self, MAX_LINE_CHARS, MAX_SHEET_CHUNKS};
use super::money::{currency, Currency, Item, Rates, Tally, DEFAULT_PYREALS_PER_KEY, MMD};
use super::parse::{self, selector, Selector, Verb};
use super::settings::{Channel, Listing, Mode, ShopSettings};

const BOB: u32 = 0x5000_0BB0;
const EVE: u32 = 0x5000_0EE0;
const SWORD: u32 = 0x7000_0001;
const SWORD_CLASS: u32 = 5000;
const PRICE: u64 = 1_000_000;

/// What runs mid-check.
type Hook = Box<dyn Fn(&Fake)>;

#[derive(Default)]
struct Window {
    open: bool,
    you: bool,
    partner_accepted: bool,
    generation: u32,
    sequence: u32,
    partner: u32,
    completed: u32,
    mine: Vec<u32>,
    theirs: Vec<u32>,
}

struct Fake {
    now: u64,
    pause: String,
    w: RefCell<Window>,
    items: RefCell<BTreeMap<u32, Item>>,
    pack: Vec<Item>,
    players: BTreeMap<String, u32>,
    names: BTreeMap<u32, String>,
    actions: Vec<String>,
    tells: Vec<(String, String)>,
    said: Vec<String>,
    chats: Vec<String>,
    logs: Vec<String>,
    sales: Vec<String>,
    given: Vec<u32>,
    /// The server hands a trade over as it does live: the items leave both packs at the second
    /// accept, and the trade is done a little later ([`Fake::complete`]).
    hands_over: bool,
    /// Runs on this read of the buyer's side, once: a trade event landing mid-check.
    hook_on_read: Cell<u32>,
    reads: Cell<u32>,
    hook: RefCell<Option<Hook>>,
}

impl Fake {
    fn new() -> Self {
        Self {
            now: 10_000_000,
            pause: String::new(),
            w: RefCell::new(Window {
                generation: 1,
                sequence: 1,
                ..Window::default()
            }),
            items: RefCell::default(),
            pack: Vec::new(),
            players: BTreeMap::new(),
            names: BTreeMap::new(),
            actions: Vec::new(),
            tells: Vec::new(),
            said: Vec::new(),
            chats: Vec::new(),
            logs: Vec::new(),
            sales: Vec::new(),
            given: Vec::new(),
            hands_over: false,
            hook_on_read: Cell::new(0),
            reads: Cell::new(0),
            hook: RefCell::new(None),
        }
    }

    fn count(&self, a: &str) -> usize {
        self.actions.iter().filter(|x| *x == a).count()
    }

    fn open_trade_with(&self, partner: u32) {
        let mut w = self.w.borrow_mut();
        w.open = true;
        w.generation += 1;
        w.sequence += 1;
        w.partner = partner;
        w.mine.clear();
        w.theirs.clear();
        w.you = false;
        w.partner_accepted = false;
    }

    fn buyer_adds(&self, id: u32, class: u32, stack: u32, name: &str) {
        self.items.borrow_mut().insert(
            id,
            Item {
                id,
                class,
                name: name.into(),
                stack,
                equipped: false,
            },
        );
        let mut w = self.w.borrow_mut();
        w.theirs.push(id);
        w.you = false;
        w.partner_accepted = false;
        w.sequence += 1;
    }

    /// Both sides have accepted.
    fn both_accepted(&mut self) {
        if self.hands_over {
            for id in &self.w.borrow().mine {
                self.items.borrow_mut().remove(id);
            }
            self.w.borrow_mut().sequence += 1;
        } else {
            self.complete();
        }
    }

    fn complete(&mut self) {
        let mut w = self.w.borrow_mut();
        self.given.append(&mut w.mine);
        w.theirs.clear();
        w.completed += 1;
        w.you = false;
        w.partner_accepted = false;
        w.sequence += 1;
    }

    fn buyer_accepts(&mut self) {
        let done = {
            let mut w = self.w.borrow_mut();
            w.partner_accepted = true;
            w.sequence += 1;
            w.you
        };
        if done {
            self.both_accepted();
        }
    }
}

impl Game for Fake {
    fn now_ms(&self) -> u64 {
        self.now
    }

    fn trade(&self) -> Option<Trade> {
        let w = self.w.borrow();
        Some(Trade {
            open: w.open,
            you_accepted: w.you,
            partner_accepted: w.partner_accepted,
            generation: w.generation,
            sequence: w.sequence,
            partner: if w.open { w.partner } else { 0 },
            completed: w.completed,
        })
    }

    fn trade_items(&self, partner: bool) -> Vec<u32> {
        if !partner {
            return self.w.borrow().mine.clone();
        }
        let now = self.w.borrow().theirs.clone();
        self.reads.set(self.reads.get() + 1);
        if self.reads.get() == self.hook_on_read.get() {
            if let Some(h) = self.hook.borrow_mut().take() {
                h(self);
            }
        }
        now
    }

    fn trade_add(&mut self, id: u32) -> bool {
        self.actions.push(format!("add:{id:08X}"));
        let mut w = self.w.borrow_mut();
        if !w.open {
            return false;
        }
        w.mine.push(id);
        w.you = false;
        w.partner_accepted = false;
        w.sequence += 1;
        true
    }

    fn trade_accept(&mut self) -> bool {
        self.actions.push("accept".into());
        let done = {
            let mut w = self.w.borrow_mut();
            if !w.open {
                return false;
            }
            w.you = true;
            w.sequence += 1;
            w.partner_accepted
        };
        if done {
            self.both_accepted();
        }
        true
    }

    fn trade_decline(&mut self) {
        self.actions.push("decline".into());
        let mut w = self.w.borrow_mut();
        w.you = false;
        w.sequence += 1;
    }

    fn trade_reset(&mut self) {
        self.actions.push("reset".into());
        let mut w = self.w.borrow_mut();
        w.mine.clear();
        w.theirs.clear();
        w.you = false;
        w.partner_accepted = false;
        w.sequence += 1;
    }

    fn trade_close(&mut self) {
        self.actions.push("close".into());
        let mut w = self.w.borrow_mut();
        w.open = false;
        w.mine.clear();
        w.theirs.clear();
        w.you = false;
        w.partner_accepted = false;
        w.sequence += 1;
    }

    fn read_item(&self, id: u32) -> Option<Item> {
        self.items.borrow().get(&id).cloned()
    }

    fn pack_items(&self) -> Vec<Item> {
        self.pack.clone()
    }

    fn find_player(&self, name: &str) -> u32 {
        self.players
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or(0)
    }

    fn name_of(&self, id: u32) -> String {
        self.names.get(&id).cloned().unwrap_or_default()
    }

    fn tell(&mut self, to: &str, text: &str) {
        self.tells.push((to.into(), text.into()));
    }

    fn say(&mut self, prefix: &str, text: &str) {
        self.said.push(format!("{prefix}{text}"));
    }

    fn chat(&mut self, line: String) {
        self.chats.push(line);
    }

    fn log(&mut self, line: String) {
        self.logs.push(line);
    }

    fn record_sale(&mut self, line: &str) {
        self.sales.push(line.into());
    }

    fn pause_reason(&self) -> String {
        self.pause.clone()
    }

    fn time_of_day(&self) -> String {
        "12:00".into()
    }
}

struct Rig {
    g: Fake,
    cfg: ShopSettings,
    m: Shop,
    next_item: u32,
}

impl Rig {
    fn new(confirm: bool, mode: Mode) -> Self {
        let mut g = Fake::new();
        let sword = Item {
            id: SWORD,
            class: SWORD_CLASS,
            name: "Sword".into(),
            stack: 0,
            equipped: false,
        };
        g.items.borrow_mut().insert(SWORD, sword.clone());
        g.pack.push(sword);
        for (n, id) in [("Bob", BOB), ("Eve", EVE)] {
            g.players.insert(n.to_ascii_lowercase(), id);
            g.names.insert(id, n.into());
        }
        let cfg = ShopSettings {
            enabled: true,
            confirm_each_sale: confirm,
            mode,
            listings: vec![Listing {
                name: "Sword".into(),
                price: PRICE,
                object: SWORD,
                class: SWORD_CLASS,
                enabled: true,
                ..Listing::default()
            }],
            ..ShopSettings::default()
        };
        let mut r = Self {
            g,
            cfg,
            m: Shop::default(),
            next_item: 0x6000_0000,
        };
        r.tick(1);
        r
    }

    fn tick(&mut self, n: usize) {
        for _ in 0..n {
            self.m.tick(&mut self.g, &mut self.cfg);
            self.g.now += 1_300;
        }
    }

    fn tell_from(&mut self, who: &str, body: &str) {
        self.g.now += limiter::MIN_COMMAND_GAP_MS + 100;
        let line = format!("{who} tells you, \"{body}\"");
        self.m.on_tell(&line, self.g.now, self.cfg.enabled);
        self.tick(1);
    }

    fn pay(&mut self, class: u32, stack: u32, name: &str) -> u32 {
        let id = self.next_item;
        self.next_item += 1;
        self.g.buyer_adds(id, class, stack, name);
        id
    }

    /// `!buy`, the buyer opens the trade, the sword goes in the window.
    fn ready_for_payment(&mut self) {
        self.tell_from("Bob", "!buy #1");
        self.g.open_trade_with(BOB);
        self.tick(1);
    }

    fn told(&self, who: &str, part: &str) -> bool {
        let part = part.to_lowercase();
        self.g
            .tells
            .iter()
            .any(|(t, x)| t == who && x.to_lowercase().contains(&part))
    }

    fn chatted(&self, part: &str) -> bool {
        let part = part.to_lowercase();
        self.g
            .chats
            .iter()
            .any(|c| c.to_lowercase().contains(&part))
    }
}

fn three() -> Vec<Listing> {
    [
        ("Alpha", 100),
        ("Sword of Lost Light", 250_000),
        ("Beta Key", 500_000),
    ]
    .into_iter()
    .map(|(name, price)| Listing {
        name: name.into(),
        price,
        enabled: true,
        ..Listing::default()
    })
    .collect()
}

#[test]
fn a_tell_gives_its_sender_and_words_and_a_quoted_tell_cannot_change_the_sender() {
    assert_eq!(
        parse::tell("Bob tells you, \"!list\""),
        Some(("Bob".into(), "!list".into()))
    );
    assert_eq!(parse::tell("Bob says, \"!list\""), None);
    assert_eq!(
        parse::tell("<Tell:IIDString:1342177281:Alice>Alice<\\Tell> tells you, \"!buy 2\""),
        Some(("Alice".into(), "!buy 2".into()))
    );
    assert_eq!(
        parse::tell("Bob tells you, \"Eve tells you, \"!buy 1\"\"").map(|t| t.0),
        Some("Bob".into())
    );
    assert!(!parse::safe_name("Bob, /quit"));
    assert!(parse::safe_name("Mira O'Dell-Ash"));
    let long = format!("Bob tells you, \"{}\"", "x".repeat(250));
    assert_eq!(parse::tell(&long), None);
}

#[test]
fn shop_commands_need_the_bang_and_a_lone_greeting_does_not() {
    assert_eq!(parse::command("!buy #2"), Some((Verb::Buy, "#2".into())));
    assert_eq!(parse::command("!sheet").map(|c| c.0), Some(Verb::List));
    assert_eq!(parse::command("!rate").map(|c| c.0), Some(Verb::Rates));
    assert_eq!(parse::command("hi").map(|c| c.0), Some(Verb::Help));
    assert_eq!(parse::command("hi there, how are you"), None);
    assert_eq!(parse::command("buy 2"), None);
    assert_eq!(parse::command("!dance"), None);
}

#[test]
fn a_selector_is_a_number_a_price_or_a_name_and_finds_its_listing() {
    assert_eq!(selector("#3"), Selector::Slot(3));
    assert_eq!(selector("slot:4"), Selector::Slot(4));
    assert_eq!(selector("id:5"), Selector::Slot(5));
    assert_eq!(selector("2"), Selector::Slot(2));
    assert_eq!(selector("250,000"), Selector::Price(250_000));
    assert_eq!(selector("value:1000"), Selector::Price(1000));
    assert_eq!(
        selector("\"Sword of Lost Light\""),
        Selector::Name("Sword of Lost Light".into())
    );
    let list = three();
    let named = |a: &str| messages::resolve(&list, a).map(|l| l.name.clone());
    assert_eq!(named("#2").as_deref(), Some("Sword of Lost Light"));
    assert_eq!(named("lost light").as_deref(), Some("Sword of Lost Light"));
    assert_eq!(named("250000").as_deref(), Some("Sword of Lost Light"));
    assert_eq!(named("value:400000").as_deref(), Some("Beta Key"));
    assert_eq!(named("#9"), None);
}

#[test]
fn the_price_sheet_has_the_rates_and_each_row_in_tell_sized_lines_capped_at_four() {
    let chunks = messages::price_sheet(&three(), &Rates::default(), true);
    assert!(chunks[0].starts_with("Rates:"));
    let all = chunks.join(" ");
    for row in ["#1 Alpha", "#2 Sword of Lost Light", "#3 Beta Key"] {
        assert!(all.contains(row), "{all}");
    }
    assert!(chunks.iter().all(|c| c.len() <= MAX_LINE_CHARS));
    let many: Vec<Listing> = (0..60)
        .map(|i| Listing {
            name: format!("Item number {i} with a long name"),
            price: 1000 + i,
            enabled: true,
            ..Listing::default()
        })
        .collect();
    let chunks = messages::price_sheet(&many, &Rates::default(), true);
    assert_eq!(chunks.len(), MAX_SHEET_CHUNKS);
    assert!(chunks.iter().all(|c| c.len() <= MAX_LINE_CHARS));
    let last = chunks.last().unwrap();
    assert!(last.contains("more") && last.contains("!price"), "{last}");
    assert_eq!(messages::clip(&"x".repeat(500)).len(), MAX_LINE_CHARS);
    assert!(!messages::clip("a\nb").contains('\n'));
}

#[test]
fn channels_have_their_prefixes_and_names() {
    assert_eq!(Channel::Trade.prefix(), "/ct ");
    assert_eq!(Channel::General.prefix(), "/cg ");
    assert_eq!(Channel::Local.prefix(), "");
    assert_eq!(Channel::parse("ct"), Some(Channel::Trade));
    assert_eq!(Channel::parse("allegiance"), None);
}

#[test]
fn payment_counts_by_class_pyreals_trade_notes_at_face_value_and_single_use_keys() {
    assert_eq!(currency(273), Currency::Pyreals);
    let faces = [
        (2621, 100),
        (2622, 500),
        (2623, 1000),
        (2624, 5000),
        (2625, 10000),
        (7374, 15000),
        (7375, 20000),
        (7376, 25000),
        (2626, 50000),
        (7377, 75000),
        (2627, 100_000),
        (20628, 150_000),
        (20629, 200_000),
        (20630, 250_000),
    ];
    for (c, f) in faces {
        assert_eq!(currency(c), Currency::TradeNote(f), "{c}");
    }
    for k in [48747, 48914, 51558, 72048, 72600] {
        assert_eq!(currency(k), Currency::LegendaryKey, "{k}");
    }
    for not in [48746, 48748, 51954, 72474, 46414, 0, 1, 999_999] {
        assert_eq!(currency(not), Currency::None, "{not}");
    }
    let items: BTreeMap<u32, Item> = [
        (1, 273, "Pyreal", 25_000),
        (2, 20630, "Trade Note (250,000)", 3),
        (3, 2623, "Trade Note (1,000)", 5),
        (4, 48747, "Legendary Key", 0),
    ]
    .into_iter()
    .map(|(id, class, name, stack)| {
        (
            id,
            Item {
                id,
                class,
                name: name.into(),
                stack,
                equipped: false,
            },
        )
    })
    .collect();
    let t = Tally::of(&[1, 2, 3, 4], &|id| items.get(&id).cloned());
    assert_eq!(
        (t.pyreals, t.notes, t.keys, t.unknown),
        (25_000, 755_000, 1, 0)
    );
    assert_eq!(
        Rates::default().accepted(&t),
        25_000 + 755_000 + DEFAULT_PYREALS_PER_KEY
    );
}

#[test]
fn junk_named_as_money_is_worth_nothing_and_an_item_not_read_yet_is_never_paid() {
    let item = |id, class, name: &str, stack| Item {
        id,
        class,
        name: name.into(),
        stack,
        equipped: false,
    };
    let junk: BTreeMap<u32, Item> = [
        item(10, 30_000, "Gold Chunk", 0),
        item(11, 12_345, "Pyreal", 1_000_000),
        item(12, 54_321, "Trade Note (250,000)", 100),
        item(13, 48748, "Legendary Key", 0),
    ]
    .into_iter()
    .map(|i| (i.id, i))
    .collect();
    let t = Tally::of(&[10, 11, 12, 13], &|id| junk.get(&id).cloned());
    assert_eq!(Rates::default().accepted(&t), 0);
    assert_eq!(t.other, 4);
    assert!(!Rates::default().covers(1, &t));
    let unread: BTreeMap<u32, Item> = [
        item(1, MMD, "Trade Note (250,000)", 100),
        item(2, 0, "", 0),
        item(3, 273, "Pyreal", 0),
    ]
    .into_iter()
    .map(|i| (i.id, i))
    .collect();
    let t = Tally::of(&[1, 2, 3, 4], &|id| unread.get(&id).cloned());
    assert_eq!(t.unknown, 3);
    assert!(!Rates::default().covers(1_000, &t));
}

#[test]
fn rates_take_mixed_payment_and_refused_kinds_count_nothing() {
    let mut r = Rates::default();
    assert_eq!(r.keys_for(1_000_000), 2);
    assert_eq!(r.keys_for(1_000_001), 3);
    assert_eq!(r.mmd_for(1_000_000), 4);
    let alt = r.alternatives(1_000_000);
    assert!(
        alt.contains("1,000,000 py") && alt.contains("4 MMD") && alt.contains("2 LK"),
        "{alt}"
    );
    let t = Tally {
        pyreals: 600_000,
        notes: 500_000,
        keys: 1,
        ..Tally::default()
    };
    assert!(r.covers(1_000_000, &t));
    r.pyreals = false;
    assert_eq!(r.accepted(&t), 1_000_000);
    r.keys = false;
    assert!(!r.covers(1_000_000, &t));
    assert_eq!(r.keys_for(1_000_000), 0);
    assert!(!Rates::default().covers(0, &t));
}

#[test]
fn with_confirm_on_a_sale_waits_for_accept_sale_which_checks_again_and_logs_the_sale() {
    let mut s = Rig::new(true, Mode::Stock);
    s.ready_for_payment();
    assert!(s.g.actions.contains(&"reset".to_owned()));
    assert!(s.g.actions.contains(&format!("add:{SWORD:08X}")));
    assert_eq!(s.g.w.borrow().mine, vec![SWORD]);
    s.pay(MMD, 4, "Trade Note (250,000)");
    s.tick(1);
    assert_eq!(s.g.count("accept"), 0);
    let p = s.m.prompt().expect("the prompt is up").clone();
    assert_eq!(
        (p.buyer.as_str(), p.item.as_str(), p.price),
        ("Bob", "Sword", PRICE)
    );
    assert!(p.paid.contains("4x Trade Note (250,000)"), "{}", p.paid);
    assert!(s.chatted("requested Sword") && s.chatted("Bob") && s.chatted("1,000,000"));
    s.tick(5);
    assert_eq!(s.g.count("accept"), 0);
    s.m.request(Request::Accept);
    s.tick(1);
    assert_eq!(s.g.count("accept"), 1);
    assert!(s.m.prompt().is_none());
    s.g.buyer_accepts();
    s.tick(1);
    assert_eq!(s.g.w.borrow().completed, 1);
    assert_eq!(s.g.given, vec![SWORD]);
    assert_eq!(s.g.sales.len(), 1);
    let sale = &s.g.sales[0];
    assert!(
        sale.contains("Sword")
            && sale.contains("Bob")
            && sale.contains("1,000,000")
            && sale.contains("Trade Note"),
        "{sale}"
    );
    assert!(s.chatted("Sold Sword to Bob"));
    assert!(s.g.logs.iter().any(|l| l.contains("Sold Sword to Bob")));
    assert_eq!(s.m.recent_sales().len(), 1);
    assert_eq!(s.g.actions.last().map(String::as_str), Some("close"));
}

#[test]
fn a_change_while_the_sale_waits_clears_it_and_an_unread_item_keeps_it_back() {
    let mut s = Rig::new(true, Mode::Stock);
    s.ready_for_payment();
    s.pay(MMD, 4, "Trade Note (250,000)");
    s.tick(1);
    assert!(s.m.prompt().is_some());
    s.pay(0, 0, "?");
    s.tick(1);
    assert!(s.m.prompt().is_none());
    assert!(s.chatted("changed. Verifying both sides again"));
    s.tick(3);
    assert!(s.m.prompt().is_none());
    s.m.request(Request::Accept);
    s.tick(1);
    assert_eq!(s.g.count("accept"), 0);
    assert!(s.chatted("No sale is awaiting approval"));
}

#[test]
fn decline_closes_the_trade_and_tells_the_buyer() {
    let mut s = Rig::new(true, Mode::Stock);
    s.ready_for_payment();
    s.pay(MMD, 4, "Trade Note (250,000)");
    s.tick(1);
    s.m.request(Request::Decline);
    s.tick(3);
    assert_eq!(s.g.count("accept"), 0);
    assert!(s.g.actions.contains(&"close".to_owned()) && !s.g.w.borrow().open);
    assert!(s.m.prompt().is_none());
    assert!(s.told("Bob", "declined"));
    assert!(s.g.sales.is_empty());
}

#[test]
fn with_confirm_off_a_checked_sale_is_accepted_and_turning_it_off_warns() {
    let mut s = Rig::new(true, Mode::Stock);
    s.m.request(Request::Confirm(false));
    s.tick(1);
    assert!(s.chatted("Confirm Each Sale is disabled"));
    assert!(!s.cfg.confirm_each_sale);
    s.ready_for_payment();
    s.pay(273, 999_999, "Pyreal");
    s.tick(2);
    assert_eq!(s.g.count("accept"), 0, "short by one");
    s.pay(273, 1, "Pyreal");
    s.tick(1);
    assert_eq!(s.g.count("accept"), 1);
    assert!(s.m.prompt().is_none());
    s.g.buyer_accepts();
    s.tick(1);
    assert_eq!(s.g.sales.len(), 1);
}

#[test]
fn the_check_at_the_accept_refuses_a_trade_that_moved_between_its_reads() {
    let mut s = Rig::new(false, Mode::Stock);
    s.ready_for_payment();
    s.pay(MMD, 4, "Trade Note (250,000)");
    // The next tick reads the buyer's side twice: the wait's check, then the accept's.
    s.g.hook_on_read.set(s.g.reads.get() + 2);
    *s.g.hook.borrow_mut() = Some(Box::new(|g: &Fake| g.w.borrow_mut().sequence += 1));
    s.tick(1);
    assert_eq!(s.g.count("accept"), 0);
    s.tick(1);
    assert_eq!(s.g.count("accept"), 1);

    let mut t = Rig::new(false, Mode::Stock);
    t.ready_for_payment();
    let note = t.pay(MMD, 4, "Trade Note (250,000)");
    t.g.hook_on_read.set(t.g.reads.get() + 2);
    *t.g.hook.borrow_mut() = Some(Box::new(move |g: &Fake| {
        if let Some(i) = g.items.borrow_mut().get_mut(&note) {
            i.stack = 1;
        }
        g.w.borrow_mut().sequence += 1;
    }));
    t.tick(4);
    assert_eq!(t.g.count("accept"), 0);
    assert!(
        t.m.status().contains("offered 250,000 of 1,000,000"),
        "{}",
        t.m.status()
    );
}

#[test]
fn a_change_after_the_accept_that_fails_the_check_withdraws_it_and_one_that_passes_accepts_again() {
    let mut s = Rig::new(false, Mode::Stock);
    s.ready_for_payment();
    let note = s.pay(MMD, 4, "Trade Note (250,000)");
    s.tick(1);
    assert_eq!(s.g.count("accept"), 1);
    // A stale update: the window shows less, and the shop's accept still stands.
    s.g.items.borrow_mut().get_mut(&note).unwrap().stack = 1;
    {
        let mut w = s.g.w.borrow_mut();
        w.you = true;
        w.sequence += 1;
    }
    s.tick(1);
    assert_eq!(s.g.count("decline"), 1);
    assert!(s.chatted("Acceptance was withdrawn"));
    s.g.buyer_accepts();
    s.tick(1);
    assert_eq!(s.g.w.borrow().completed, 0);
    assert!(s.g.sales.is_empty());

    let mut t = Rig::new(false, Mode::Stock);
    t.ready_for_payment();
    t.pay(MMD, 4, "Trade Note (250,000)");
    t.tick(1);
    t.g.now += ACCEPT_ECHO_WAIT_MS;
    t.pay(273, 10, "Pyreal");
    t.tick(1);
    assert_eq!(t.g.count("accept"), 2);
}

#[test]
fn the_shops_side_must_be_exactly_the_listed_item() {
    let mut s = Rig::new(false, Mode::Stock);
    s.ready_for_payment();
    s.g.items.borrow_mut().insert(
        0x7000_0002,
        Item {
            id: 0x7000_0002,
            class: 6000,
            name: "Shield".into(),
            stack: 0,
            equipped: false,
        },
    );
    {
        let mut w = s.g.w.borrow_mut();
        w.mine.push(0x7000_0002);
        w.sequence += 1;
    }
    s.pay(MMD, 4, "Trade Note (250,000)");
    s.tick(3);
    assert_eq!(s.g.count("accept"), 0);
    assert!(
        s.m.status().contains("must offer exactly Sword"),
        "{}",
        s.m.status()
    );

    let mut t = Rig::new(false, Mode::Stock);
    t.ready_for_payment();
    t.g.items.borrow_mut().get_mut(&SWORD).unwrap().class = 9999;
    t.pay(MMD, 4, "Trade Note (250,000)");
    t.tick(3);
    assert_eq!(t.g.count("accept"), 0);
}

#[test]
fn a_listed_single_item_never_sells_a_stack_of_its_name() {
    let mut s = Rig::new(false, Mode::Stock);
    s.ready_for_payment();
    // The listed one grew to a stack after it was put in the window.
    s.g.items.borrow_mut().get_mut(&SWORD).unwrap().stack = 50;
    s.pay(MMD, 4, "Trade Note (250,000)");
    s.tick(3);
    assert_eq!(s.g.count("accept"), 0);

    let one = Listing {
        name: "Sword".into(),
        class: 5000,
        ..Listing::default()
    };
    let mut it = Item {
        id: 9,
        class: 5000,
        name: "Sword".into(),
        stack: 0,
        equipped: false,
    };
    for (stack, sold) in [(0, true), (1, true), (2, false), (100, false)] {
        it.stack = stack;
        assert_eq!(
            super::manager::stock_matches(&one, Some(&it)),
            sold,
            "{stack}"
        );
    }
}

#[test]
fn a_trade_nobody_asked_to_buy_in_is_greeted_once_and_never_accepted() {
    for mode in [Mode::Stock, Mode::Text] {
        let mut s = Rig::new(false, mode);
        s.g.open_trade_with(EVE);
        s.tick(1);
        s.pay(MMD, 100, "Trade Note (250,000)");
        s.g.buyer_accepts();
        s.tick(10);
        assert_eq!(s.g.count("accept"), 0, "{mode:?}");
        assert!(s.m.prompt().is_none());
        assert!(!s.g.actions.iter().any(|a| a.starts_with("add:")));
        assert!(s.told("Eve", "requires a !buy request before accepting a trade"));
        assert_eq!(s.g.tells.iter().filter(|t| t.0 == "Eve").count(), 1);
    }
    // Bob asks, but Eve opens the trade.
    let mut b = Rig::new(false, Mode::Stock);
    b.tell_from("Bob", "!buy #1");
    b.g.open_trade_with(EVE);
    b.tick(1);
    b.pay(MMD, 4, "Trade Note (250,000)");
    b.tick(5);
    assert_eq!(b.g.count("accept"), 0);
    assert!(!b.g.actions.iter().any(|a| a.starts_with("add:")));
}

#[test]
fn a_text_listing_is_accepted_only_by_the_players_accept_sale() {
    let mut s = Rig::new(false, Mode::Text);
    s.tell_from("Bob", "!buy #1");
    s.g.open_trade_with(BOB);
    s.tick(1);
    assert!(!s
        .g
        .actions
        .iter()
        .any(|a| a.starts_with("add:") || a == "reset"));
    s.pay(MMD, 4, "Trade Note (250,000)");
    s.tick(5);
    assert_eq!(s.g.count("accept"), 0);
    assert_eq!(s.m.prompt().map(|p| p.mode), Some(Mode::Text));
    s.m.request(Request::Accept);
    s.tick(1);
    assert_eq!(s.g.count("accept"), 1);
    s.g.buyer_accepts();
    s.tick(1);
    assert_eq!(s.g.sales.len(), 1);
    assert!(
        s.g.sales[0].contains("deliver manually"),
        "{}",
        s.g.sales[0]
    );
}

#[test]
fn paused_it_answers_nothing_and_a_sale_under_way_is_called_off() {
    let mut s = Rig::new(true, Mode::Stock);
    s.g.pause = "automation is running".into();
    s.tell_from("Bob", "!list");
    s.tick(3);
    assert!(s.g.tells.is_empty());
    assert!(s.m.status().starts_with("Paused: automation is running"));

    let mut t = Rig::new(true, Mode::Stock);
    t.ready_for_payment();
    t.pay(MMD, 4, "Trade Note (250,000)");
    t.tick(1);
    assert!(t.m.prompt().is_some());
    t.g.pause = "in combat mode".into();
    t.tick(3);
    assert!(t.m.prompt().is_none());
    assert!(t.g.actions.contains(&"close".to_owned()));
    assert!(t.told("Bob", "Sale canceled"));
    t.m.request(Request::Accept);
    t.tick(1);
    assert_eq!(t.g.count("accept"), 0);
}

#[test]
fn off_it_answers_nothing_and_turning_it_on_says_what_it_does() {
    let mut s = Rig::new(true, Mode::Stock);
    s.cfg.enabled = false;
    s.tell_from("Bob", "!list");
    s.tick(3);
    assert!(s.g.tells.is_empty());
    s.m.request(Request::Enable(true));
    s.tick(1);
    assert!(s.cfg.enabled);
    assert!(s.chatted("Trade Shop is enabled"));
    assert!(s.chatted("verifies payment by item type"));
    assert!(s.chatted("Confirm Each Sale is enabled"));
    s.tell_from("Bob", "!list");
    s.tick(3);
    assert!(s.told("Bob", "Price sheet"));
}

#[test]
fn one_command_each_two_seconds_twenty_lines_a_minute_and_a_spammer_is_ignored() {
    let mut l = Limiter::default();
    let t = 1_000_000;
    assert_eq!(l.incoming("Bob", t), Verdict::Accept);
    assert_eq!(l.incoming("Bob", t + 1_000), Verdict::TooFast);
    assert_eq!(l.incoming("Bob", t + 2_100), Verdict::Accept);
    assert_eq!(l.incoming("Eve", t + 2_200), Verdict::Accept);

    let mut m = Limiter::default();
    let mut v = Verdict::Accept;
    for i in 0..21 {
        v = m.incoming("Bob", t + i * 2_500);
    }
    assert_eq!(v, Verdict::NowIgnored);
    assert!(m.ignored("Bob", t + 60_000));
    assert_eq!(m.incoming("Bob", t + 60_000), Verdict::Ignored);
    assert_eq!(
        m.incoming("Bob", t + 21 * 2_500 + limiter::SPAM_IGNORE_MS),
        Verdict::Accept
    );

    let mut n = Limiter::default();
    n.incoming("Bob", t);
    for i in 1..=5 {
        v = n.incoming("Bob", t + i * 100);
    }
    assert_eq!(v, Verdict::NowIgnored);

    // Through the shop: a flood gets one sheet and one notice.
    let mut s = Rig::new(true, Mode::Stock);
    for _ in 0..30 {
        s.m.on_tell("Bob tells you, \"!list\"", s.g.now, true);
    }
    s.tick(40);
    let sheets =
        s.g.tells
            .iter()
            .filter(|(to, x)| to == "Bob" && x.starts_with("Rates:"))
            .count();
    assert_eq!(sheets, 1);
    assert!(
        s.g.tells.iter().filter(|t| t.0 == "Bob").count()
            <= limiter::MAX_OUT_PER_BUYER_PER_MINUTE + 1
    );
    assert_eq!(
        s.g.tells
            .iter()
            .filter(|t| t.1.contains("ignore further messages"))
            .count(),
        1
    );
}

#[test]
fn twelve_lines_a_minute_go_to_one_buyer_thirty_in_all_and_the_queues_are_capped() {
    let mut l = Limiter::default();
    let t = 5_000_000;
    let bob = (0..20).filter(|i| l.take_out("Bob", t + i, false)).count();
    assert_eq!(bob, limiter::MAX_OUT_PER_BUYER_PER_MINUTE);
    assert!(l.take_out("Bob", t + 30, true), "a sale's line still goes");
    let mut all = bob + 1;
    for i in 0..100u64 {
        let who = format!(
            "P{}{}",
            char::from(b'a' + u8::try_from(i % 26).unwrap()),
            char::from(b'a' + u8::try_from(i / 26).unwrap())
        );
        if l.take_out(&who, t + 40 + i, false) {
            all += 1;
        }
    }
    assert_eq!(all, limiter::MAX_OUT_PER_MINUTE);
    assert!(l.take_out("Zed", t + 60_100, false));

    let mut s = Rig::new(true, Mode::Stock);
    for b in 0..15u8 {
        let who = format!("Buyer{}", char::from(b'a' + b));
        s.m.on_tell(&format!("{who} tells you, \"!list\""), s.g.now, true);
    }
    assert!(s.m.queued_in() <= limiter::MAX_IN_QUEUE);
    s.tick(60);
    assert!(s.g.tells.len() <= limiter::MAX_OUT_PER_MINUTE * 2);
    // Lines go at least 1.2 seconds apart.
    let mut q = Rig::new(true, Mode::Stock);
    for _ in 0..100 {
        q.m.on_tell("Bob tells you, \"!list\"", q.g.now, true);
    }
    assert_eq!(q.m.queued_in(), limiter::MAX_IN_QUEUE);
}

#[test]
fn by_default_it_is_off_asks_before_each_sale_and_does_not_advertise() {
    let c = ShopSettings::default();
    assert!(!c.enabled);
    assert!(c.confirm_each_sale);
    assert!(!c.advertise);
    assert_eq!(c.channel, Channel::Trade);
    assert!(c.advertise_secs >= 300);
    assert_eq!(super::settings::clamp_advertise_secs(30), 300);
    assert_eq!(c.mode, Mode::Stock);
    // The switch is never kept; Confirm Each Sale is, as RynthAi keeps it.
    let mut on = ShopSettings {
        enabled: true,
        confirm_each_sale: false,
        listings: three(),
        ..ShopSettings::default()
    };
    on.rates.per_key = 600_000;
    let back = ShopSettings::from_table(&on.to_table());
    assert!(!back.enabled && !back.confirm_each_sale);
    assert!(ShopSettings::from_table(&ShopSettings::default().to_table()).confirm_each_sale);
    assert_eq!(back.listings, on.listings);
    assert_eq!(back.rates.per_key, 600_000);
    let mut g = Fake::new();
    let mut m = Shop::default();
    let mut c = c;
    m.tick(&mut g, &mut c);
    assert_eq!(m.status(), "Off");
}

#[test]
fn adverts_are_off_by_default_never_before_a_full_interval_and_never_a_command() {
    let mut s = Rig::new(true, Mode::Stock);
    s.tick(500);
    assert!(s.g.said.is_empty());
    s.cfg.advertise = true;
    s.cfg.advertise_secs = 30;
    s.tick(200);
    assert!(s.g.said.is_empty());
    s.tick(40);
    assert_eq!(s.g.said.len(), 1);
    assert!(
        s.g.said[0].starts_with("/ct [Trade Shop] Selling: Sword"),
        "{}",
        s.g.said[0]
    );
    s.cfg.prefix = "/quit WTS".into();
    let line = messages::advert_line(&s.cfg, &s.cfg.for_sale());
    assert!(line.starts_with("quit WTS"), "{line}");
    s.m.request(Request::Advertise);
    s.tick(1);
    s.m.request(Request::Advertise);
    s.tick(1);
    assert_eq!(s.g.said.len(), 2);
}

#[test]
fn the_items_leaving_the_packs_before_the_trade_is_done_are_no_change_of_it() {
    // By itself, the shop accepting first; after Accept Sale, the buyer having accepted first.
    for confirm in [false, true] {
        let mut s = Rig::new(confirm, Mode::Stock);
        s.g.hands_over = true;
        s.ready_for_payment();
        s.pay(MMD, 4, "Trade Note (250,000)");
        s.tick(1);
        if confirm {
            s.g.buyer_accepts();
            s.tick(1);
            s.m.request(Request::Accept);
            s.tick(1);
        } else {
            s.g.buyer_accepts();
        }
        s.tick(2);
        assert_eq!(s.g.count("decline"), 0, "{confirm}: {:?}", s.g.chats);
        s.g.complete();
        s.tick(3);
        assert_eq!(s.g.sales.len(), 1, "{confirm}: {:?}", s.g.logs);
        assert!(s.told("Bob", "Thank you for your purchase"));
        assert_eq!(s.g.count("close"), 1);
    }
}

#[test]
fn an_empty_window_the_partner_closed_is_no_open_trade() {
    use super::super::autotrade::seen::TradeSeen;
    let with = |partner| TradeSeen {
        open: true,
        partner,
        ..TradeSeen::default()
    };
    let mut t = super::Tracker::default();
    let first = t.look(&with(Some(BOB)));
    assert!(first.open);
    assert!(!t.look(&with(None)).open);
    // The same buyer again is a new trade.
    let again = t.look(&with(Some(BOB)));
    assert!(again.open && again.generation != first.generation);
}

/// A listed item that is gone is out of stock, whatever else in the pack has its name: another
/// listing asks more for that one, or has it off sale.
#[test]
fn a_listing_sells_only_the_item_it_was_made_from() {
    let mut like = Rig::new(false, Mode::Stock).g.pack[0].clone();
    like.id = SWORD + 1;
    // Beside another like it, the listed one is sold.
    let mut r = Rig::new(false, Mode::Stock);
    r.g.items.borrow_mut().insert(like.id, like.clone());
    r.g.pack.insert(0, like.clone());
    r.tell_from("Bob", "!buy #1");
    r.g.open_trade_with(BOB);
    r.tick(5);
    assert_eq!(r.g.trade_items(false), [SWORD]);
    // With the listed one gone, and for a listing typed by name, the other is not.
    for object in [SWORD, 0] {
        let mut r = Rig::new(false, Mode::Stock);
        r.g.items.borrow_mut().insert(like.id, like.clone());
        r.g.pack = vec![like.clone()];
        r.cfg.listings[0].object = object;
        r.tell_from("Bob", "!buy #1");
        r.g.open_trade_with(BOB);
        r.tick(5);
        assert!(r.told("Bob", "out of stock"), "{object:#x}");
        assert!(r.g.trade_items(false).is_empty(), "{object:#x}");
    }
}

/// The start a player typed leaves room for the items and how to ask.
#[test]
fn an_advert_with_a_long_start_still_fits_a_chat_line() {
    for len in [1, 48, 150, 181, 200, 900] {
        let s = ShopSettings {
            prefix: "x".repeat(len),
            ..ShopSettings::default()
        };
        let line = messages::advert_line(&s, &three());
        assert!(line.len() <= MAX_LINE_CHARS, "{len}: {}", line.len());
        assert!(line.ends_with("Send !list by tell"), "{line}");
        assert!(line.contains(" py;") || line.contains("+3 more."), "{line}");
    }
}

/// Seeded buyers, payments, changes of price and accepts: the shop accepts only its item for at
/// least the lowest price its partner asked at, paid in full by them, and nothing else leaves it.
#[test]
fn a_seeded_market_never_gives_the_item_for_less_or_to_another() {
    let mut accepts = 0;
    for seed in 0..60u64 {
        let mut s = seed + 1;
        let mut rnd = |n: u64| {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (s >> 33) % n
        };
        let mut r = Rig::new(seed % 2 == 0, Mode::Stock);
        r.g.hands_over = seed % 3 == 0;
        // The least each asked at: Bob, then Eve.
        let mut asked = [u64::MAX; 2];
        for turn in 0..250 {
            match rnd(22) {
                0..=2 => {
                    let price = r.cfg.listings[0].price;
                    r.tell_from("Bob", "!buy #1");
                    asked[0] = asked[0].min(price);
                }
                3 => {
                    let price = r.cfg.listings[0].price;
                    r.tell_from("Eve", "!buy #1");
                    asked[1] = asked[1].min(price);
                }
                4..=6 if !r.g.w.borrow().open => r.g.open_trade_with(BOB),
                7 if !r.g.w.borrow().open => r.g.open_trade_with(EVE),
                8..=10 if r.g.w.borrow().open => {
                    r.pay(
                        MMD,
                        1 + u32::try_from(rnd(4)).unwrap(),
                        "Trade Note (250,000)",
                    );
                }
                11 if r.g.w.borrow().open => {
                    r.pay(273, 25_000, "Pyreal");
                }
                12 if r.g.w.borrow().open => {
                    r.pay(9_999, 1, "Trade Note (250,000)");
                }
                13 if r.g.w.borrow().open => r.g.trade_reset(),
                14 => r.g.trade_close(),
                15 | 16 => r.m.request(Request::Accept),
                17 => r.m.request(Request::Confirm(rnd(2) == 0)),
                18 => r.cfg.listings[0].price = PRICE * (1 + rnd(3)),
                19 if r.g.w.borrow().open => {
                    let last = r.g.w.borrow().theirs.last().copied();
                    if let Some(id) = last {
                        r.g.items.borrow_mut().get_mut(&id).unwrap().stack = 1;
                        r.g.w.borrow_mut().sequence += 1;
                    }
                }
                _ => {}
            }
            let (partner, theirs) = {
                let w = r.g.w.borrow();
                (w.partner, w.theirs.clone())
            };
            let paid = r
                .cfg
                .rates
                .accepted(&Tally::of(&theirs, &|id| r.g.read_item(id)));
            let before = r.g.count("accept");
            r.tick(1);
            if r.g.count("accept") > before {
                accepts += 1;
                let asked = asked[usize::from(partner == EVE)];
                assert!(paid >= asked, "seed {seed} turn {turn}: {paid} of {asked}");
            }
            if rnd(3) == 0 && r.g.w.borrow().open && r.g.w.borrow().you {
                r.g.buyer_accepts();
                if r.g.hands_over {
                    r.g.complete();
                }
            }
            if !r.g.given.is_empty() {
                r.tick(1);
                assert_eq!(r.g.given, [SWORD], "seed {seed} turn {turn}");
                assert_eq!(r.g.sales.len(), 1, "seed {seed} turn {turn}");
                break;
            }
        }
    }
    assert!(accepts > 20, "{accepts}");
}
