//! What scripts hear that plugins do not: a line the player types before it goes on, a trade as
//! the server tells of it, and the choice of the next attack or heal spell.

use pyreal_automation::script_spells::{Cast, Kind, Request};
use pyreal_client_runtime::frame_hook::{HookFrame, WireMessage};
use pyreal_plugin_api::{Event, Value};
use pyreal_protocol::codecs::Dir;
use pyreal_protocol::trade as t;

use crate::combat_events::{read, typed};
use crate::PluginHost;

/// A line the player typed, waiting while it is told.
pub(crate) const INPUT: &str = "chat.input";
pub(crate) const TRADE: &str = "rynth.trade";
/// A spell to choose.
pub(crate) const COMBAT: &str = "rynth.combat";

/// Whether `name` is an event only scripts hear.
#[must_use]
pub(crate) fn is_own(name: &str) -> bool {
    [INPUT, TRADE, COMBAT].contains(&name)
}

/// What a message says of a trade; `me` and `partner` are its two sides.
fn trade_of(m: &WireMessage, me: u32, partner: u32) -> Option<Value> {
    let (mtype, body, origin) = typed(m)?;
    if m.dir != Dir::S2c {
        return None;
    }
    let told = |what: &str| Value::map().with("what", what);
    Some(match mtype {
        0x01FD => {
            let r: t::TradeRegisterTrade = read(body, origin)?;
            told("opened").with("who", r.initiator.0)
        }
        0x0200 => {
            let r: t::TradeAddToTradeRecv = read(body, origin)?;
            let mine = r.side == t::trade_side::SELF;
            told("added")
                .with("who", if mine { me } else { partner })
                .with("item", r.item.0)
        }
        0x0202 => {
            let r: t::TradeAcceptTradeRecv = read(body, origin)?;
            told("accepted").with("who", r.source.0)
        }
        0x0203 => {
            let r: t::TradeDeclineTradeRecv = read(body, origin)?;
            told("declined").with("who", r.source.0)
        }
        0x0205 => {
            let r: t::TradeResetTradeRecv = read(body, origin)?;
            told("reset").with("who", r.source.0)
        }
        0x0207 => {
            let r: t::TradeTradeFailure = read(body, origin)?;
            told("failed")
                .with("item", r.item.0)
                .with("reason", r.reason)
        }
        0x01FF => {
            let r: t::TradeCloseTrade = read(body, origin)?;
            told("ended").with("reason", r.reason)
        }
        _ => return None,
    })
}

fn ms(d: std::time::Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// A request as its script hears it, at `now`.
fn request_value(r: &Request, now: std::time::Duration, mode: u32) -> Value {
    let percent = |p: Option<u32>| p.map_or(-1, i64::from);
    let cast = |c: &Cast| {
        Value::map()
            .with("seq", c.seq)
            .with("spell", c.spell)
            .with("target", c.target)
            .with("ago_ms", ms(now.saturating_sub(c.at)))
            .with("err", c.error)
    };
    let monsters = r.monsters.iter().map(|(id, away)| {
        Value::map()
            .with("id", *id)
            .with("distance", f64::from(*away))
    });
    Value::map()
        .with("seq", r.seq)
        .with("kind", r.kind.key())
        .with("target", r.target)
        .with("target_health", r.target_health.map_or(-1.0, f64::from))
        .with("health", percent(r.health))
        .with("stamina", percent(r.stamina))
        .with("mana", percent(r.mana))
        .with("heal_line", r.heal_line)
        .with("in_combat", r.in_combat)
        .with("combat_mode", mode)
        .with("left_ms", ms(r.deadline.saturating_sub(now)))
        .with("monsters", Value::List(monsters.collect()))
        .with(
            "last",
            r.last
                .as_ref()
                .map_or_else(|| Value::map().with("seq", 0), cast),
        )
        .with("pending", r.pending.as_ref().map(cast))
}

impl PluginHost {
    /// The running scripts' slots that hear `event`.
    fn hearing(&self, event: &str) -> Vec<usize> {
        let hears = |i: &usize| {
            let script = self.plugins[*i].state.script.as_deref();
            script.is_some_and(|s| s.ended.is_none() && s.hears.contains(event))
        };
        (0..self.plugins.len()).filter(hears).collect()
    }

    /// Whether a script hears of trades, which the server's messages tell.
    pub(crate) fn scripts_hear_trades(&self) -> bool {
        !self.hearing(TRADE).is_empty()
    }

    /// Hand the scripts what is theirs alone: the lines the player typed, the trade's news and the
    /// spells to choose.
    pub(crate) fn tell_scripts(&mut self, frame: &mut HookFrame<'_>) {
        for (i, line) in frame.held.iter().enumerate() {
            let e = Event::new(INPUT, Value::map().with("text", line.text.as_str()));
            for at in self.hearing(INPUT) {
                if let Some(sc) = self.plugins[at].state.script.as_deref_mut() {
                    sc.input = Some(false);
                }
                self.deliver_script(at, &e, frame);
                let script = self.plugins[at].state.script.as_deref_mut();
                if script.and_then(|s| s.input.take()) == Some(true) {
                    frame.eat_line(i);
                }
            }
        }
        if !self.hearing(INPUT).is_empty() {
            frame.hold_typed();
        }
        self.tell_trades(frame);
        self.ask_scripts(frame);
    }

    fn tell_trades(&mut self, frame: &HookFrame<'_>) {
        if !self.scripts_hear_trades() {
            return;
        }
        let me = frame.world.player.map_or(0, |p| p.0);
        let trade = frame.view.trade();
        let partner = trade.partner.map_or(0, |p| p.0);
        let mut news: Vec<Value> = frame
            .messages
            .iter()
            .filter_map(|m| trade_of(m, me, partner))
            .collect();
        // One cut short by leaving the world has no end from the server.
        if let Some(s) = self.scripts.as_deref_mut() {
            if std::mem::replace(&mut s.trading, trade.open) && me == 0 && news.is_empty() {
                s.trading = false;
                news.push(Value::map().with("what", "ended").with("reason", 0));
            }
        }
        for v in news {
            for at in self.hearing(TRADE) {
                self.deliver_script(at, &Event::new(TRADE, v.clone()), frame);
            }
        }
    }

    /// Hold the spells the scripts choose, and ask for the ones to choose now.
    fn ask_scripts(&mut self, frame: &HookFrame<'_>) {
        let Some((spells, now)) = self.shared.automation.as_ref().map(|n| n.script_spells()) else {
            return;
        };
        // Each login has an engine of its own: a script holds the same of the new one.
        for s in &self.plugins {
            if let Some(sc) = s.state.script.as_deref().filter(|s| !s.chooses.is_empty()) {
                let kinds: Vec<Kind> = sc.chooses.iter().copied().collect();
                spells.take(&sc.name, &kinds);
            }
        }
        let mode = frame.view.combat_mode();
        for (owner, r) in spells.asked() {
            if let Some(i) = self.script_index(&owner) {
                let e = Event::new(COMBAT, request_value(&r, now, mode));
                self.deliver_script(i, &e, frame);
            }
        }
    }

    /// Script `name` chooses no spells from now on.
    pub(crate) fn release_spells(&self, name: &str) {
        if let Some(n) = self.shared.automation.as_ref() {
            n.script_spells().0.take(name, &[]);
        }
    }
}
