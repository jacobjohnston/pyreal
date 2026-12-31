//! The bank page the servers' windows share: the balances, one form that moves money, and what the
//! bank said this session. A server gives its own currencies, wording, limits and waits as
//! [`Rules`]; its module keeps a [`Bank`], passes it the server's lines and draws it.
//!
//! Nothing here goes to the server without a press of the player's, and a send is put to them
//! first, unless the server puts it to them itself.

use std::collections::VecDeque;

use super::asks::{Asks, Want};
use super::finder::name;
use super::shell::{ago, ago_room, inside, View, GOLD, RED};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::quiet::ServerAsk;

const AMOUNT_FIELD: u32 = 0x0D58_0001;
const TO_FIELD: u32 = 0x0D58_0002;
/// How many of the bank's lines the session's list keeps.
const KEPT: usize = 50;
/// A row's height in the lists, in layout units.
const ROW: f32 = 21.0;

/// Which way money moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Act {
    #[default]
    Deposit,
    Withdraw,
    /// To another character.
    Send,
}

/// How the bank takes a currency one way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// Not at all: the form does not offer it.
    No,
    /// All that is carried, with no amount.
    All,
    /// An amount.
    Amount,
    /// An amount, or all that is carried when none is typed.
    AmountOrAll,
}

/// A currency of a server's bank.
#[derive(Debug)]
pub struct Currency {
    pub name: &'static str,
    /// How its line in the balances begins, before the colon; empty for one with no balance of its
    /// own, such as trade notes.
    pub line: &'static str,
    pub deposit: Takes,
    pub withdraw: Takes,
    pub send: Takes,
    /// The sizes it comes in when withdrawn: each one's name, and the command's word for it.
    pub sizes: &'static [(&'static str, &'static str)],
    /// The most one withdrawal takes, where the server has a limit.
    pub most: Option<i64>,
}

impl Currency {
    /// One that goes in and out by amount and stays the character's.
    pub const PLAIN: Self = Self {
        name: "",
        line: "",
        deposit: Takes::AmountOrAll,
        withdraw: Takes::Amount,
        send: Takes::No,
        sizes: &[],
        most: None,
    };

    const fn takes(&self, act: Act) -> Takes {
        match act {
            Act::Deposit => self.deposit,
            Act::Withdraw => self.withdraw,
            Act::Send => self.send,
        }
    }
}

/// A move the form has ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub act: Act,
    /// The currency, by its place in [`Rules::currencies`].
    pub currency: usize,
    /// The command's word for the size chosen, where the currency comes in sizes.
    pub size: Option<&'static str>,
    /// `None` for all that is carried.
    pub amount: Option<i64>,
    /// Who it goes to; empty but for a send.
    pub to: String,
}

/// What a line of the server's says of a move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Said {
    /// Money moved, by the player or by another: the balances are read again.
    Moved,
    /// The move was refused, in the line's own words.
    Refused,
    /// The next move has to wait this many seconds.
    Wait(f64),
}

/// A server's bank.
#[derive(Debug)]
pub struct Rules {
    pub currencies: &'static [Currency],
    /// How the lines begin that go under the balances as they are, such as a daily limit.
    pub also: &'static [&'static str],
    /// The server's word for a send: "Transfer" or "Send".
    pub send: &'static str,
    /// The command that puts everything in, and what it takes.
    pub everything: Option<(&'static str, &'static str)>,
    /// How long the server makes the player wait between two moves, in seconds.
    pub wait: f64,
    /// The least a send must leave in the bank.
    pub leaves: i64,
    /// Whether the server itself asks the player before a send goes.
    pub server_asks: bool,
    /// What the player should know of the form, under it.
    pub note: &'static str,
    /// The command that makes a move.
    pub command: fn(&Move) -> String,
    /// What a line of the server's says of a move, if anything.
    pub said: fn(&str) -> Option<Said>,
    /// The ask that reads the balances, made again after a move; `None` where the server pushes
    /// them.
    pub reads: Option<&'static ServerAsk>,
}

/// An amount as a player types one: digits, with commas and spaces, or a number ending in `k`,
/// `m` or `b`. `None` for anything that is not a whole number above zero.
#[must_use]
pub fn amount(text: &str) -> Option<i64> {
    let t: String = text
        .chars()
        .filter(|c| *c != ',' && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let (digits, zeros) = match t.chars().last()? {
        'k' => (&t[..t.len() - 1], 3),
        'm' => (&t[..t.len() - 1], 6),
        'b' => (&t[..t.len() - 1], 9),
        _ => (t.as_str(), 0_usize),
    };
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    let part = part.trim_end_matches('0');
    let plain = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !plain(whole) || !plain(part) || part.len() > zeros {
        return None;
    }
    let n: i64 = format!("{whole}{part:0<zeros$}").parse().ok()?;
    (n > 0).then_some(n)
}

fn commas(n: i64) -> String {
    crate::ui::hud::grouped(n.unsigned_abs())
}

/// The form's open list: which, where its box stands, and its first row shown.
#[derive(Debug, Clone, Copy)]
struct Open {
    size: bool,
    anchor: Rect,
    top: usize,
}

/// A server's bank as this session knows it, and its form.
#[derive(Debug)]
pub struct Bank {
    rules: &'static Rules,
    /// Each currency's balance, by its place in the rules; `None` until it is known.
    pub balances: Vec<Option<i64>>,
    /// The other lines that came with the balances: what each is and what it says.
    pub also: Vec<(String, String)>,
    /// What the bank said this session and when, the latest first.
    pub said: VecDeque<(f64, String)>,
    pub act: Act,
    pub currency: usize,
    pub size: usize,
    pub amount: String,
    pub to: String,
    /// The send put to the player, waiting for their yes.
    pub asking: Option<Move>,
    /// Why the last move was refused.
    pub refused: Option<String>,
    /// When the next move may go.
    ready_at: f64,
    open: Option<Open>,
    scroll: f32,
    /// The buttons, boxes and session's lines drawn this frame, by their words, for tests.
    pub controls: Vec<(String, Rect)>,
}

impl Bank {
    #[must_use]
    pub fn new(rules: &'static Rules) -> Self {
        Self {
            rules,
            balances: vec![None; rules.currencies.len()],
            also: Vec::new(),
            said: VecDeque::new(),
            act: Act::Deposit,
            currency: 0,
            size: 0,
            amount: String::new(),
            to: String::new(),
            asking: None,
            refused: None,
            ready_at: 0.0,
            open: None,
            scroll: 0.0,
            controls: Vec::new(),
        }
    }

    /// Whether any balance is known.
    #[must_use]
    pub fn known(&self) -> bool {
        self.balances.iter().any(Option::is_some)
    }

    /// Reads the balances' own messages, one line each or all in one; `false` when none holds a
    /// balance. A balance the server says nothing after is nothing.
    pub fn read(&mut self, lines: &[String]) -> bool {
        let mut also = Vec::new();
        let mut any = false;
        for line in lines.iter().flat_map(|l| l.lines()) {
            let line = line.trim().trim_start_matches("[BANK]").trim_start();
            let Some((what, value)) = line.rsplit_once(": ").or_else(|| {
                let end = line.strip_suffix(':')?;
                Some((end, ""))
            }) else {
                continue;
            };
            let currencies = self.rules.currencies.iter();
            let at = currencies
                .zip(0..)
                .find(|(c, _)| !c.line.is_empty() && what.starts_with(c.line));
            if let Some((_, i)) = at {
                let digits = value.split_whitespace().next().unwrap_or("0");
                let n = digits.replace(',', "").parse().unwrap_or(0);
                self.balances[i] = Some(n);
                any = true;
            } else if self.rules.also.iter().any(|a| what.starts_with(a)) {
                also.push((what.to_owned(), value.to_owned()));
            }
        }
        if any {
            self.also = also;
        }
        any
    }

    /// Hears a line of the server's own at `now`: a move it made or refused.
    pub fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        let line = line.trim();
        let Some(said) = (self.rules.said)(line) else {
            return;
        };
        let words = line.trim_start_matches("[BANK]").trim_start().to_owned();
        match said {
            Said::Moved => {
                self.refused = None;
                self.said.push_front((now, words));
                self.said.truncate(KEPT);
                if let Some(ask) = self.rules.reads {
                    asks.after_change(Want::new(ask), now);
                }
            }
            Said::Refused => self.refused = Some(words),
            Said::Wait(seconds) => {
                self.refused = Some(words);
                self.ready_at = now + seconds;
            }
        }
    }

    /// The player typed a command that moves money at `now`: the wait starts as for the form's.
    pub fn moved_by_hand(&mut self, now: f64) {
        self.ready_at = self.ready_at.max(now + self.rules.wait);
    }

    /// The seconds until the next move may go.
    #[must_use]
    pub fn wait(&self, now: f64) -> f64 {
        (self.ready_at - now).max(0.0)
    }

    /// The ways money moves here, each with its word.
    fn acts(&self) -> Vec<(Act, &'static str)> {
        [
            (Act::Deposit, "Deposit"),
            (Act::Withdraw, "Withdraw"),
            (Act::Send, self.rules.send),
        ]
        .into_iter()
        .filter(|(a, _)| self.offered(*a).next().is_some())
        .collect()
    }

    /// The currencies `act` takes, by their places.
    fn offered(&self, act: Act) -> impl Iterator<Item = usize> {
        let currencies = self.rules.currencies;
        (0..currencies.len()).filter(move |i| currencies[*i].takes(act) != Takes::No)
    }

    /// The form's currency where the chosen way takes it, else the first it takes.
    fn settle(&mut self) {
        if !self.offered(self.act).any(|i| i == self.currency) {
            self.currency = self.offered(self.act).next().unwrap_or(0);
            self.size = 0;
        }
    }

    /// The move the form holds, or what is wrong with it: empty while it is only unfinished.
    pub fn ready(&self) -> Result<Move, String> {
        let unfinished = || Err(String::new());
        let c = &self.rules.currencies[self.currency];
        let takes = c.takes(self.act);
        let typed = !self.amount.trim().is_empty();
        let amount = match takes {
            Takes::No => return unfinished(),
            Takes::All => None,
            Takes::AmountOrAll if !typed => None,
            Takes::Amount if !typed => return unfinished(),
            Takes::Amount | Takes::AmountOrAll => match amount(&self.amount) {
                None => return Err("Enter a whole number above zero.".to_owned()),
                some => some,
            },
        };
        if let (Some(n), true) = (amount, self.act != Act::Deposit) {
            if let Some(has) = self.balances[self.currency] {
                if n > has {
                    return Err(format!("You have {} in the bank.", commas(has)));
                }
                let most = has - self.rules.leaves;
                if self.act == Act::Send && n > most {
                    return Err(format!("You can send up to {}.", commas(most.max(0))));
                }
            }
            if let Some(most) = c.most.filter(|m| self.act == Act::Withdraw && n > *m) {
                return Err(format!("You can take out {} at a time.", commas(most)));
            }
        }
        let to = if self.act == Act::Send {
            name(&self.to)
        } else {
            String::new()
        };
        if self.act == Act::Send && to.is_empty() {
            return unfinished();
        }
        let sizes = if self.act == Act::Withdraw {
            c.sizes
        } else {
            &[]
        };
        Ok(Move {
            act: self.act,
            currency: self.currency,
            size: sizes.get(self.size).or(sizes.first()).map(|s| s.1),
            amount,
            to,
        })
    }

    /// What `m` moves, in words: "500,000 pyreals".
    fn words(&self, m: &Move) -> String {
        let c = &self.rules.currencies[m.currency];
        let n = m.amount.map_or_else(|| "all".to_owned(), commas);
        format!("{n} {}", c.name)
    }

    /// The form's button pressed at `now`: the command to send, or `None` where the player is asked
    /// about a send first.
    fn press(&mut self, m: Move, now: f64) -> Option<String> {
        let sends = m.act == Act::Send && !self.rules.server_asks;
        if sends && self.asking.as_ref() != Some(&m) {
            self.asking = Some(m);
            return None;
        }
        self.asking = None;
        self.refused = None;
        self.amount.clear();
        self.ready_at = now + self.rules.wait;
        Some((self.rules.command)(&m))
    }

    /// Puts everything the player carries into the bank, where a move may go.
    pub fn deposit_everything(&mut self, v: &mut View<'_, '_, '_>) {
        let now = v.now();
        if let (Some((command, _)), true) = (self.rules.everything, self.wait(now) <= 0.0) {
            self.refused = None;
            self.ready_at = now + self.rules.wait;
            v.say(command.to_owned());
        }
    }

    /// Draws the page in `r`; the room left under the balances, for what a server adds there.
    pub fn draw(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> Rect {
        let k = v.k();
        self.controls.clear();
        // An open list takes the presses over it before what is under it is drawn.
        let occluders = v.ctx.input.occluders.len();
        if let Some(open) = self.open {
            let count = self.listed(open.size).0.len();
            if kit::dropdown_dismissed(v.p, v.ctx, open.anchor, count) {
                self.open = None;
            } else {
                let list = kit::dropdown_list_rect(v.p, open.anchor, count);
                v.ctx.input.occluders.push(list);
            }
        }
        let r = v.title("icon.coins", "Balances", r);
        let left = Rect::new(r.x, r.y, r.w * 0.47, r.h);
        let bottom = self.balances(v, left);
        let x = left.right() + 16.0 * k;
        self.form(v, Rect::new(x, r.y, r.right() - x, r.h));
        v.ctx.input.occluders.truncate(occluders);
        if let Some(mut open) = self.open {
            let (names, at) = self.listed(open.size);
            let chosen = kit::dropdown_list(v.p, v.ctx, open.anchor, &names, at, &mut open.top);
            self.open = Some(open);
            if let Some(i) = chosen {
                if open.size {
                    self.size = i;
                } else {
                    self.currency = self.offered(self.act).nth(i).unwrap_or(0);
                    self.size = 0;
                }
                self.open = None;
            }
        }
        Rect::new(left.x, bottom, left.w, left.bottom() - bottom)
    }

    /// The names in the form's list of currencies, or of sizes, and which is chosen.
    fn listed(&self, sizes: bool) -> (Vec<&'static str>, usize) {
        let currencies = self.rules.currencies;
        if sizes {
            let all = currencies[self.currency].sizes.iter();
            return (all.map(|s| s.0).collect(), self.size);
        }
        let at = self.offered(self.act).position(|i| i == self.currency);
        let names = self.offered(self.act).map(|i| currencies[i].name);
        (names.collect(), at.unwrap_or(0))
    }

    /// The balances from `r`'s top, and Deposit Everything under them; where they end.
    fn balances(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        let row_h = ROW * k;
        let key = self.rules.reads.map(|a| (a, 0));
        let absent = if key.is_some_and(|key| v.asks.reading(key)) {
            "Reading"
        } else {
            "Not read yet"
        };
        let mut rows: Vec<(String, String, bool)> = Vec::new();
        for (c, has) in self.rules.currencies.iter().zip(&self.balances) {
            if !c.line.is_empty() {
                let value = has.map_or_else(|| absent.to_owned(), commas);
                rows.push((c.name.to_owned(), value, has.is_some()));
            }
        }
        let also = self.also.iter();
        rows.extend(also.map(|(what, says)| (what.clone(), says.clone(), true)));
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of currencies.
        let h = row_h * (rows.len() + 1) as f32 + 12.0 * k;
        let card = Rect::new(r.x, r.y, r.w, h);
        kit::well(v.p, card);
        let st = v.st;
        let line = |y: f32| Rect::new(card.x + 10.0 * k, y, card.w - 20.0 * k, row_h);
        let mut y = card.y + 6.0 * k;
        v.p.text_in(&st.small, line(y), Align::Left, "Currency");
        v.p.text_in(&st.small, line(y), Align::Right, "Banked");
        for (i, (what, says, known)) in rows.iter().enumerate() {
            y += row_h;
            let at = line(y);
            if i % 2 == 0 {
                v.p.fill(
                    Rect::new(card.x + 4.0 * k, y, card.w - 8.0 * k, row_h),
                    0x10FF_FFFF,
                );
            }
            let name_w = v.p.measure(&st.text, what).min(at.w * 0.5) + 8.0 * k;
            let says_w = v.p.measure(&st.text, says).min(at.w - name_w);
            let name = Rect::new(at.x, y, at.w - says_w - 8.0 * k, row_h);
            v.cut(&st.text, name, Align::Left, what);
            let value = Rect::new(at.right() - says_w, y, says_w, row_h);
            let style = if *known { st.text } else { st.dim };
            v.cut(&style, value, Align::Right, says);
        }
        let mut y = card.bottom() + 8.0 * k;
        if let Some((_, takes)) = self.rules.everything {
            let b = Rect::new(r.x, y, 150.0 * k, 26.0 * k);
            let wait = self.wait(v.now());
            let label = if wait > 0.0 {
                format!("Deposit in {:.0}s", wait.ceil())
            } else {
                "Deposit Everything".to_owned()
            };
            self.controls.push((label.clone(), b));
            if kit::button(v.p, v.ctx, b, &label, wait <= 0.0) {
                self.deposit_everything(v);
            }
            y = b.bottom() + 6.0 * k;
            y = v.para(r.x, y, r.w, takes) + 8.0 * k;
        }
        y
    }

    /// The form that moves money, its note, and what the bank said this session.
    fn form(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        self.settle();
        v.titled(r.x, r.y, "icon.note", "Move Money");
        let top = r.y + 24.0 * k;
        if !self.known() {
            let card = Rect::new(r.x, top, r.w, 60.0 * k);
            kit::card(v.p, card);
            let c = inside(card, k);
            let text = "You can move money once your balances have been read.";
            v.para(c.x, c.y, c.w, text);
            return;
        }
        let act = self.act;
        let c = &self.rules.currencies[self.currency];
        let takes = c.takes(act);
        let sized = act == Act::Withdraw && !c.sizes.is_empty();
        let ready = self.ready();
        // A send put to the player and then changed is no longer the one they were asked about.
        if self.asking.is_some() && self.asking.as_ref() != ready.as_ref().ok() {
            self.asking = None;
        }
        // What the card says under its fields: the question, the refusal or what is wrong.
        let (says, tone) = if let Some(m) = &self.asking {
            let what = format!(
                "{} {} to {}? Check the name before you send.",
                self.rules.send,
                self.words(m),
                m.to
            );
            (what, GOLD)
        } else if let Some(why) = &self.refused {
            (format!("The server refused: {why}"), RED)
        } else {
            (ready.as_ref().err().cloned().unwrap_or_default(), GOLD)
        };
        let field_h = 24.0 * k;
        let step = 30.0 * k;
        let pad = 14.0 * k;
        let lines = v.p.wrap(&st.text, &says, r.w - 2.0 * pad - 12.0 * k);
        let lines = if says.is_empty() { Vec::new() } else { lines };
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let says_h = if lines.is_empty() {
            0.0
        } else {
            17.0 * k * lines.len() as f32 + 16.0 * k
        };
        let amount = takes != Takes::All;
        let fields = 1 + usize::from(sized) + usize::from(amount) + usize::from(act == Act::Send);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: at most four fields.
        let h = 2.0 * pad + 32.0 * k + step * fields as f32 + says_h + 28.0 * k;
        let card = Rect::new(r.x, top, r.w, h);
        kit::card(v.p, card);
        let (x, w) = (card.x + pad, card.w - 2.0 * pad);
        let mut y = card.y + pad;
        let acts = self.acts();
        let names: Vec<&str> = acts.iter().map(|a| a.1).collect();
        let at = acts.iter().position(|a| a.0 == act);
        if let Some(i) = kit::radios(v.p, v.ctx, Rect::new(x, y, w, 22.0 * k), &names, at) {
            self.act = acts[i].0;
            (self.asking, self.refused) = (None, None);
        }
        y += 32.0 * k;
        let label_w = 78.0 * k;
        let label = |v: &mut View<'_, '_, '_>, y: f32, text: &str| {
            let at = Rect::new(x, y, label_w - 6.0 * k, field_h);
            v.cut(&st.dim, at, Align::Left, text);
            Rect::new(x + label_w, y, w - label_w, field_h)
        };
        for size in [false, true] {
            if size && !sized {
                continue;
            }
            let anchor = label(v, y, if size { "Size" } else { "Currency" });
            let (names, at) = self.listed(size);
            let word = if size { "Size" } else { "Currency" };
            self.controls.push((word.to_owned(), anchor));
            let open = self.open.is_some_and(|o| o.size == size);
            let shown = names.get(at).copied().unwrap_or_default();
            if kit::dropdown_box(v.p, v.ctx, anchor, shown, open, !names.is_empty()) {
                self.open = (!open).then_some(Open {
                    size,
                    anchor,
                    top: 0,
                });
            } else if let Some(o) = self.open.as_mut().filter(|o| o.size == size) {
                o.anchor = anchor;
            }
            y += step;
        }
        if amount {
            let field = label(v, y, if sized { "How Many" } else { "Amount" });
            let (text, typing) = (&mut self.amount, &mut *v.typing);
            kit::text_box_aligned(v.p, v.ctx, field, text, typing, AMOUNT_FIELD, Align::Right);
            if takes == Takes::AmountOrAll && self.amount.is_empty() && *v.typing != AMOUNT_FIELD {
                let hint = Rect::new(field.x + 8.0 * k, y, field.w - 16.0 * k, field_h);
                v.p.text_in(&st.small, hint, Align::Right, "All you carry");
            }
            y += step;
        }
        if act == Act::Send {
            let field = label(v, y, "To");
            let (text, typing) = (&mut self.to, &mut *v.typing);
            kit::text_box(v.p, v.ctx, field, text, typing, TO_FIELD);
            y += step;
        }
        if !lines.is_empty() {
            let at = Rect::new(x, y, w, says_h - 8.0 * k);
            v.p.fill(at, 0x18FF_FFFF);
            v.p.fill(Rect::new(at.x, at.y, 2.0 * k, at.h), tone);
            let mut ly = at.y + 4.0 * k;
            for l in &lines {
                v.p.text(&st.text, at.x + 10.0 * k, ly, l);
                ly += 17.0 * k;
            }
            y += says_h;
        }
        self.buttons(v, x, y + 2.0 * k, ready.ok());
        let y = v.para(r.x, card.bottom() + 8.0 * k, r.w, self.rules.note) + 10.0 * k;
        self.session(v, Rect::new(r.x, y, r.w, r.bottom() - y));
    }

    /// The form's button, and Cancel beside it while a send is put to the player.
    fn buttons(&mut self, v: &mut View<'_, '_, '_>, x: f32, y: f32, ready: Option<Move>) {
        let k = v.k();
        let now = v.now();
        let wait = self.wait(now);
        let act = self.act;
        let verb = self.acts().iter().find(|a| a.0 == act).map_or("", |a| a.1);
        let label = match &self.asking {
            _ if wait > 0.0 => format!("{verb} in {:.0}s", wait.ceil()),
            Some(m) => format!("{verb} {}", m.amount.map_or_else(String::new, commas)),
            None => verb.to_owned(),
        };
        let w = (kit::button_label_width(v.p, &label) + 28.0 * k).max(110.0 * k);
        let b = Rect::new(x, y, w, 26.0 * k);
        self.controls.push((label.clone(), b));
        if kit::button(v.p, v.ctx, b, &label, ready.is_some() && wait <= 0.0) {
            if let Some(text) = ready.and_then(|m| self.press(m, now)) {
                v.say(text);
            }
            return;
        }
        let cancel = Rect::new(b.right() + 8.0 * k, y, 84.0 * k, 26.0 * k);
        if self.asking.is_some() {
            self.controls.push(("Cancel".to_owned(), cancel));
            if kit::button(v.p, v.ctx, cancel, "Cancel", true) {
                self.asking = None;
            }
        }
    }

    /// What the bank said this session, the latest first.
    fn session(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        let row_h = ROW * k;
        if r.h < 24.0 * k + 2.0 * row_h {
            return;
        }
        v.titled(r.x, r.y, "icon.scroll", "This Session");
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 24.0 * k);
        kit::well(v.p, list);
        let inner = Rect::new(
            list.x + 6.0 * k,
            list.y + 5.0 * k,
            list.w - 12.0 * k,
            list.h - 10.0 * k,
        );
        if self.said.is_empty() {
            let text = "Nothing has moved yet.";
            v.p.text_in(&st.dim, inner, Align::Centre, text);
            return;
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: at most fifty lines.
        let content = row_h * self.said.len() as f32;
        let offset = kit::scroll(v.p, v.ctx, inner, content, &mut self.scroll);
        let bar = super::shell::bar_room(v.p, inner, content);
        let now = v.now();
        let when_w = ago_room(v.p, &st.small);
        v.p.list.push_clip(inner);
        let mut y = inner.y - offset;
        for (at, says) in &self.said {
            if y + row_h > inner.y && y < inner.bottom() {
                let when = Rect::new(inner.x + 4.0 * k, y, when_w, row_h);
                v.p.text_in(&st.small, when, Align::Left, &ago(now - at));
                let x = when.right() + 10.0 * k;
                let words = Rect::new(x, y, inner.right() - bar - x, row_h);
                v.cut(&st.text, words, Align::Left, says);
                self.controls.push((says.clone(), words));
            }
            y += row_h;
        }
        v.p.list.pop_clip();
    }
}
