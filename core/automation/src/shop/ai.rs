//! The Shop's answers with Claude: the instructions and the stock the bridge caches, the facts
//! about the player who spoke, its one tool of its own (`find_stock`), and the activity behind the
//! "AI answers for the Shop" switch, which hands the bridge's requests to the run controller and
//! its answers back. Claude can describe the stock and its prices; it can't sell, hold an item or
//! change a price, and a buyer still types `buy`.

use std::time::Duration;

use pyreal_plugin_api::BotFeature;
use serde_json::{Map, Value};

use super::stock::{self, Found};
use super::{Shared, State, Tell};
use crate::activity::{Activity, After, Answer, Priority, Report, Step, View, Want};
use crate::ai::{
    AiDesk, AiSettings, Bridge, Done, Hear, Helper, HelperTool, How, KeyState, Outgoing, Param,
    Speaker, Spend, SpendKeeper,
};
use crate::buff_others::line::key;
use crate::buff_others::request::tellable;
use crate::clock::Budget;
use crate::command::Command;

/// The instructions, the same bytes every request; the stock follows them.
const PROMPT: &str = include_str!("ai_prompt.md");

/// What the Shop tells every player in the first reply after their words go to Claude. The owner
/// can't change it or turn it off.
pub const DISCLOSURE: &str =
    "I am automated and sell items on request. I use AI to answer, and your message is sent to Anthropic.";

/// Items one `find_stock` names at most.
const FOUND_MOST: usize = 8;

const FIND_STOCK: HelperTool = HelperTool {
    name: "find_stock",
    description: "Look up the items in stock that match a name or a few words: each one's \
                  number, price for one, and how many are left.",
    params: &[Param {
        name: "query",
        description: "An item's name, or a few words of it.",
        longest: 80,
    }],
    ends: false,
};

impl State {
    /// `t` given to Claude; why not when it isn't, for the help line to answer.
    pub(super) fn ask_ai(&mut self, t: &Tell, now: Duration) -> Option<String> {
        let mut b = self.ai.take()?;
        let who = Speaker {
            name: t.from.trim_start_matches('+').to_owned(),
            id: t.id,
        };
        let heard = b.hear(&who, &t.text, now);
        self.ai = Some(b);
        match heard {
            Hear::Asked | Hear::Quiet => None,
            Hear::Keywords(why) => Some(why),
        }
    }

    /// The bridge's work for this tick, with this state as its helper.
    pub(super) fn with_bridge<T>(
        &mut self,
        f: impl FnOnce(&mut Bridge, &mut Self) -> T,
    ) -> Option<T> {
        let mut b = self.ai.take()?;
        let out = f(&mut b, self);
        let notes = b.take_notes();
        self.ai = Some(b);
        self.notes.extend(notes);
        Some(out)
    }

    /// One listing in words: "#5 Sturdy Iron Key, 120 pyreals each, 14 left".
    fn listing_words(l: &stock::Listing) -> String {
        format!(
            "#{} {}, {} each, {} left",
            l.number,
            l.name,
            l.price.words(1),
            stock::grouped(u64::from(l.count))
        )
    }

    /// What `find_stock` finds for `query`.
    fn find_words(&self, query: &str) -> String {
        let q = crate::ai::clean::heard(query);
        let found: Vec<&stock::Listing> = match stock::find(&self.listings, &q) {
            Found::One(l) => vec![l],
            Found::Several(_) | Found::None => {
                // Any listing holding one of the words asked, longer words first.
                let words: Vec<String> = q
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|w| w.len() > 2)
                    .map(str::to_lowercase)
                    .collect();
                self.listings
                    .iter()
                    .filter(|l| {
                        let name = l.name.to_lowercase();
                        words.iter().any(|w| name.contains(w.trim_end_matches('s')))
                    })
                    .collect()
            }
        };
        if found.is_empty() {
            return "Nothing in stock matches. The player can tell the shop list to see everything."
                .to_owned();
        }
        let more = found.len().saturating_sub(FOUND_MOST);
        let mut out: Vec<String> = found
            .iter()
            .take(FOUND_MOST)
            .map(|l| Self::listing_words(l))
            .collect();
        if more > 0 {
            out.push(format!("and {more} more"));
        }
        format!("{}.", out.join("; "))
    }

    fn trade_words(&self, who: &Speaker) -> String {
        match &self.sale {
            Some(s) if key(&s.deal.buyer) == key(&who.name) => format!(
                "trading with {} now for {} at {}",
                who.name,
                s.deal.goods_words(),
                s.deal.price_words()
            ),
            Some(_) => "trading with another buyer now".to_owned(),
            None => "not trading with anyone".to_owned(),
        }
    }

    fn line_words(&self, who: &Speaker) -> String {
        match self
            .waiting
            .iter()
            .position(|w| key(&w.buyer) == key(&who.name))
        {
            Some(i) => format!(
                "{} is {} among the buyers waiting",
                who.name,
                crate::buff_others::request::ordinal(i + 1)
            ),
            None => format!("{} is not waiting", who.name),
        }
    }
}

impl Helper for State {
    fn system(&self) -> String {
        let mut text = PROMPT.to_owned();
        text.push_str("\n# The stock\n\n");
        if self.listings.is_empty() {
            text.push_str("Nothing is for sale right now.\n");
        }
        for l in &self.listings {
            text.push_str(&format!("- {}.\n", Self::listing_words(l)));
        }
        text.push_str(
            "\nA stack sells by the unit. A price in trade notes is paid in trade notes only, a \
             price in pyreals in pyreals only.\n",
        );
        text
    }

    fn tools(&self) -> Vec<HelperTool> {
        vec![FIND_STOCK]
    }

    fn facts(&self, who: &Speaker) -> Vec<(String, String)> {
        let mut f = Vec::new();
        if let Some((name, _)) = &self.me {
            f.push(("shop".to_owned(), format!("{name}{}", self.post_words())));
        }
        let person = self.person(&who.name, who.id);
        let distance = person
            .as_ref()
            .and_then(|p| p.place)
            .zip(self.here)
            .map(|(a, b)| crate::follow::distance(&a, &b));
        f.push((
            "player".to_owned(),
            match (person.is_some(), distance) {
                (true, Some(d)) => {
                    // Rounded to 5 metres, so a step or two is the same fact.
                    let m = ((d / 5.0).round() * 5.0).max(5.0);
                    format!("{}, about {m:.0} metres away", who.name)
                }
                (true, None) => format!("{}, in sight", who.name),
                (false, _) => format!("{}, not in sight", who.name),
            },
        ));
        f.push(("trade".to_owned(), self.trade_words(who)));
        f.push(("line".to_owned(), self.line_words(who)));
        f
    }

    fn carry_out(&mut self, _who: &Speaker, name: &str, input: &Map<String, Value>) -> Done {
        match name {
            "find_stock" => {
                let q = input.get("query").and_then(Value::as_str).unwrap_or("");
                Done::ok(self.find_words(q), false)
            }
            other => Done::no(format!("There is no tool named {other}.")),
        }
    }

    fn fixed_reply(&self) -> String {
        super::PUZZLED.to_owned()
    }

    fn most_lines(&self) -> usize {
        super::ANSWER_LINES
    }

    fn say(&mut self, who: &Speaker, line: String, after: Duration) {
        if !tellable(&who.name) {
            return;
        }
        if after.is_zero() {
            self.tell(&who.name, line, false);
        } else {
            self.later.push((self.now + after, who.name.clone(), line));
        }
    }

    fn answered(&mut self, _who: &Speaker, _how: How, log: String, _detail: String) {
        self.notes.push(log);
    }

    fn disclosure(&self) -> &'static str {
        DISCLOSURE
    }
}

/// The "AI answers for the Shop" switch: it never acts in the world itself. While the switch is on
/// and allowed, the lines the Shop's words can't place go to Claude; its requests go out through
/// the run controller, which gates each by `shop_ai`.
#[derive(Debug)]
pub struct AiAnswers {
    s: Shared,
    live: bool,
}

impl AiAnswers {
    pub(super) const fn new(s: Shared) -> Self {
        Self { s, live: false }
    }
}

impl<C: From<Command>> Activity<C> for AiAnswers {
    fn id(&self) -> &str {
        "shop-ai"
    }

    fn name(&self) -> &str {
        "AI answers for the Shop"
    }

    fn priority(&self) -> Priority {
        Priority::Idle
    }

    fn feature(&self) -> Option<BotFeature> {
        Some(BotFeature::ShopAi)
    }

    fn set_live(&mut self, live: bool) {
        let was = self.live;
        self.live = live;
        let mut s = self.s.borrow_mut();
        s.ai_live = live;
        if was && !live {
            s.with_bridge(|b, h| b.abandon(h));
        }
    }

    fn observe(&mut self, view: &View<'_>) {
        let mut s = self.s.borrow_mut();
        let now = view.now;
        for d in view
            .world
            .claude
            .iter()
            .filter(|d| d.feature == BotFeature::ShopAi)
        {
            s.with_bridge(|b, h| b.delivered(d, h, now));
        }
    }

    fn requests(&mut self, now: Duration) -> Vec<Outgoing> {
        let mut s = self.s.borrow_mut();
        s.with_bridge(|b, h| b.requests(h, now)).unwrap_or_default()
    }

    fn request_refused(&mut self, id: u64, why: &str) {
        let mut s = self.s.borrow_mut();
        s.with_bridge(|b, h| b.refused(id, why, h));
    }

    fn want(&mut self, _: &View<'_>) -> Option<Want> {
        None
    }

    fn next(&mut self, _: &View<'_>, _: &mut Budget<'_>) -> Step<C> {
        Step::Working
    }

    fn answered(&mut self, _: &Answer, _: &View<'_>) -> After {
        After::More
    }

    fn report(&self) -> Report {
        let s = self.s.borrow();
        let d = s.ai.as_ref().map(Bridge::desk).unwrap_or_default();
        Report {
            settings: Some(crate::buff_others::ai::row_line(&d)),
            notes: d.keywords_why.into_iter().collect(),
            ..Report::default()
        }
    }
}

/// What the client keeps of the Shop's AI: it tells it of the owner's key, sets its limits, and
/// reads and keeps what it spent.
#[derive(Debug, Clone)]
pub struct ShopAiHandle {
    pub(super) s: Shared,
}

impl ShopAiHandle {
    pub fn set_key(&self, k: KeyState) {
        if let Some(b) = self.s.borrow_mut().ai.as_mut() {
            b.set_key(k);
        }
    }

    #[must_use]
    pub fn settings(&self) -> AiSettings {
        self.s
            .borrow()
            .ai
            .as_ref()
            .map(|b| b.settings().clone())
            .unwrap_or_default()
    }

    pub fn set_settings(&self, a: AiSettings) {
        if let Some(b) = self.s.borrow_mut().ai.as_mut() {
            b.set_settings(a);
        }
    }

    #[must_use]
    pub fn desk(&self) -> AiDesk {
        self.s
            .borrow()
            .ai
            .as_ref()
            .map(Bridge::desk)
            .unwrap_or_default()
    }

    /// The conversation with `name` as it will be sent, for tests.
    #[must_use]
    pub fn conversation(&self, name: &str) -> Vec<Value> {
        self.s
            .borrow()
            .ai
            .as_ref()
            .and_then(|b| b.conversation(name).map(<[Value]>::to_vec))
            .unwrap_or_default()
    }

    /// The instructions and stock the bridge caches.
    #[must_use]
    pub fn system(&self) -> String {
        self.s.borrow().system()
    }
}

impl SpendKeeper for ShopAiHandle {
    fn spend(&self) -> Spend {
        self.s
            .borrow()
            .ai
            .as_ref()
            .map(Bridge::spend)
            .unwrap_or_default()
    }

    fn restore_spend(&self, sp: Spend) {
        if let Some(b) = self.s.borrow_mut().ai.as_mut() {
            b.restore(sp);
        }
    }
}
