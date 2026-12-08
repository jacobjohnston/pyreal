//! A scripted trade partner for the scripted world: a player whose trade window opens when the
//! character asks with them in reach, who sees the goods put in, puts in their own items, takes
//! one out, accepts, or closes the window; any change clears both accepts, and with both accepted
//! the trade finishes as a server finishes it (`TradeComplete`, then both sides cleared).

use pyreal_client_model::Request;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_primitives::ObjectId;
use pyreal_protocol::trade::{
    trade_side, TradeAcceptTradeRecv, TradeAddToTradeRecv, TradeCloseTrade, TradeDeclineTradeRecv,
    TradeRegisterTrade, TradeRemoveFromTrade, TradeResetTradeRecv,
};

use crate::plugins::ui_event;

/// `WeenieError` `TradeComplete`.
pub const TRADE_COMPLETE: u32 = 0x0529;
/// `WeenieError` `TradeMaxDistanceExceeded`.
pub const TRADE_TOO_FAR: u32 = 0x044E;

/// The trade window as the scripted server keeps it.
#[derive(Debug, Clone, Default)]
pub struct ScriptedTrade {
    /// The partner while a trade is open.
    pub partner: Option<u32>,
    pub mine: Vec<ObjectId>,
    pub theirs: Vec<ObjectId>,
    pub accepted: bool,
    pub partner_accepted: bool,
    /// How near a partner must stand for a trade to open, in metres.
    pub reach: f64,
    /// Trades finished.
    pub completed: u32,
    /// The character's trade requests seen, in order: `open`, `add`, `accept`, `reset`, `close`.
    pub asked: Vec<String>,
}

/// What a request did to the trade.
#[derive(Debug, Default)]
pub struct Answered {
    pub events: Vec<SessionEvent>,
    /// Both accepted: the items change hands.
    pub finished: Option<(Vec<ObjectId>, Vec<ObjectId>)>,
}

impl ScriptedTrade {
    #[must_use]
    pub fn new(reach: f64) -> Self {
        Self {
            reach,
            ..Self::default()
        }
    }

    fn cleared(&mut self, player: u32) -> Vec<SessionEvent> {
        let mut out = Vec::new();
        if self.accepted {
            out.push(ui_event(&TradeDeclineTradeRecv {
                source: ObjectId(player),
            }));
        }
        if self.partner_accepted {
            if let Some(p) = self.partner {
                out.push(ui_event(&TradeDeclineTradeRecv {
                    source: ObjectId(p),
                }));
            }
        }
        self.accepted = false;
        self.partner_accepted = false;
        out
    }

    /// Both accepted: the trade finishes, its sides cleared and the window left open.
    fn finish(&mut self, player: u32) -> Answered {
        let mine = std::mem::take(&mut self.mine);
        let theirs = std::mem::take(&mut self.theirs);
        self.accepted = false;
        self.partner_accepted = false;
        self.completed += 1;
        Answered {
            events: vec![
                ui_event(&pyreal_protocol::comms::CommunicationWeenieError {
                    error_type: TRADE_COMPLETE,
                }),
                ui_event(&TradeResetTradeRecv {
                    source: ObjectId(player),
                }),
            ],
            finished: Some((mine, theirs)),
        }
    }

    /// The server's answer to one of the character's requests; `distance` says how far an object
    /// stands from the character, in metres.
    pub fn answer(
        &mut self,
        r: &Request,
        player: u32,
        distance: impl Fn(u32) -> Option<f64>,
    ) -> Answered {
        let mut a = Answered::default();
        match r {
            Request::OpenTradeNegotiations(m) => {
                self.asked.push("open".into());
                let near = distance(m.partner.0).is_some_and(|d| d <= self.reach);
                if !near {
                    a.events.push(ui_event(
                        &pyreal_protocol::comms::CommunicationWeenieError {
                            error_type: TRADE_TOO_FAR,
                        },
                    ));
                    return a;
                }
                self.partner = Some(m.partner.0);
                self.mine.clear();
                self.theirs.clear();
                self.accepted = false;
                self.partner_accepted = false;
                a.events.push(ui_event(&TradeRegisterTrade {
                    initiator: ObjectId(player),
                    partner: m.partner,
                    stamp: 1.0,
                }));
            }
            Request::TradeAddToTrade(m) if self.partner.is_some() => {
                self.asked.push("add".into());
                a.events = self.cleared(player);
                if !self.mine.contains(&m.item) {
                    self.mine.push(m.item);
                    a.events.push(ui_event(&TradeAddToTradeRecv {
                        item: m.item,
                        side: trade_side::SELF,
                        container_properties: u32::try_from(self.mine.len() - 1).unwrap_or(0),
                    }));
                }
            }
            Request::TradeAcceptTrade(_) if self.partner.is_some() => {
                self.asked.push("accept".into());
                self.accepted = true;
                a.events.push(ui_event(&TradeAcceptTradeRecv {
                    source: ObjectId(player),
                }));
                if self.partner_accepted {
                    let done = self.finish(player);
                    a.events.extend(done.events);
                    a.finished = done.finished;
                }
            }
            Request::TradeDeclineTrade(_) if self.partner.is_some() => {
                self.accepted = false;
                a.events.push(ui_event(&TradeDeclineTradeRecv {
                    source: ObjectId(player),
                }));
            }
            Request::TradeResetTrade(_) if self.partner.is_some() => {
                self.asked.push("reset".into());
                self.mine.clear();
                self.theirs.clear();
                self.accepted = false;
                self.partner_accepted = false;
                a.events.push(ui_event(&TradeResetTradeRecv {
                    source: ObjectId(player),
                }));
            }
            Request::TradeCloseTradeNegotiations(_) => {
                self.asked.push("close".into());
                self.partner = None;
                self.mine.clear();
                self.theirs.clear();
                self.accepted = false;
                self.partner_accepted = false;
                a.events.push(ui_event(&TradeCloseTrade { reason: 0 }));
            }
            _ => {}
        }
        a
    }

    /// `partner` opens a trade with the character: the message names them as both.
    pub fn partner_opens(&mut self, partner: u32) -> Vec<SessionEvent> {
        self.partner = Some(partner);
        self.mine.clear();
        self.theirs.clear();
        self.accepted = false;
        self.partner_accepted = false;
        vec![ui_event(&TradeRegisterTrade {
            initiator: ObjectId(partner),
            partner: ObjectId(partner),
            stamp: 1.0,
        })]
    }

    /// The partner puts `items` in.
    pub fn partner_adds(&mut self, items: &[ObjectId], player: u32) -> Vec<SessionEvent> {
        let mut out = self.cleared(player);
        for it in items {
            if !self.theirs.contains(it) {
                self.theirs.push(*it);
                out.push(ui_event(&TradeAddToTradeRecv {
                    item: *it,
                    side: trade_side::PARTNER,
                    container_properties: u32::try_from(self.theirs.len() - 1).unwrap_or(0),
                }));
            }
        }
        out
    }

    /// The partner takes `item` back out.
    pub fn partner_removes(&mut self, item: ObjectId, player: u32) -> Vec<SessionEvent> {
        let mut out = self.cleared(player);
        if self.theirs.contains(&item) {
            self.theirs.retain(|i| *i != item);
            out.push(ui_event(&TradeRemoveFromTrade {
                item,
                side: trade_side::PARTNER,
            }));
        }
        out
    }

    /// The partner accepts: with the character's accept in, the trade finishes.
    pub fn partner_accepts(&mut self, player: u32) -> Answered {
        let Some(p) = self.partner else {
            return Answered::default();
        };
        self.partner_accepted = true;
        let mut a = Answered {
            events: vec![ui_event(&TradeAcceptTradeRecv {
                source: ObjectId(p),
            })],
            finished: None,
        };
        if self.accepted {
            let done = self.finish(player);
            a.events.extend(done.events);
            a.finished = done.finished;
        }
        a
    }

    /// The partner closes the window.
    pub fn partner_closes(&mut self) -> Vec<SessionEvent> {
        self.partner = None;
        self.mine.clear();
        self.theirs.clear();
        self.accepted = false;
        self.partner_accepted = false;
        vec![ui_event(&TradeCloseTrade { reason: 0 })]
    }
}
