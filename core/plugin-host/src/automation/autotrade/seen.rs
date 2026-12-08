//! The trade window as AutoTrade reads it each tick.

use pyreal_client_runtime::frame_hook::{HookFrame, Outcome};

/// The server's word that a trade finished, `WeenieError` `TradeComplete`.
const TRADE_COMPLETE: u32 = 0x0529;

/// One item on either side of the trade window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub id: u32,
    /// Its class; 0 while the client has not read it.
    pub class: u32,
    pub name: String,
    pub stack: u32,
}

/// The trade window as the client sees it this tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeSeen {
    pub open: bool,
    pub partner: Option<u32>,
    pub partner_name: String,
    /// The character's own side.
    pub mine: Vec<Offered>,
    /// The partner's side.
    pub theirs: Vec<Offered>,
    pub accepted: bool,
    pub partner_accepted: bool,
    /// Trades the server has finished since the client started.
    pub completed: u32,
}

impl TradeSeen {
    /// Both sides as they stand, to tell whether anything was taken out, added or swapped.
    #[must_use]
    pub fn sides(&self) -> Sides {
        let side = |v: &[Offered]| {
            let mut s: Vec<(u32, u32, u32)> = v.iter().map(|o| (o.id, o.class, o.stack)).collect();
            s.sort_unstable();
            s
        };
        Sides {
            mine: side(&self.mine),
            theirs: side(&self.theirs),
        }
    }
}

/// Both sides of a trade, by item, class and stack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sides {
    pub mine: Vec<(u32, u32, u32)>,
    pub theirs: Vec<(u32, u32, u32)>,
}

/// The trade window as the engine reads it: each side's items with their class and stack read
/// from the object model (class 0 for one not read yet), and `completed`, the trades finished.
#[must_use]
pub fn trade_seen(frame: &HookFrame<'_>, completed: u32) -> TradeSeen {
    let t = frame.view.trade();
    let side = |rows: &[pyreal_client_contract::view::TradeRow]| -> Vec<Offered> {
        rows.iter()
            .map(|r| match frame.world.weenie(r.item) {
                Some(w) => Offered {
                    id: r.item.0,
                    class: w.pwd.wcid,
                    name: w.pwd.name.clone(),
                    stack: u32::from(w.pwd.stack_size.unwrap_or(1)).max(1),
                },
                None => Offered {
                    id: r.item.0,
                    class: 0,
                    name: r.name.clone(),
                    stack: 0,
                },
            })
            .collect()
    };
    TradeSeen {
        open: t.open,
        partner: t.partner.map(|p| p.0).filter(|p| *p != 0),
        partner_name: t.partner_name.clone(),
        mine: side(&t.self_rows),
        theirs: side(&t.partner_rows),
        accepted: t.accepted,
        partner_accepted: t.partner_accepted,
        completed,
    }
}

/// How many trades this frame's outcomes say finished.
#[must_use]
pub fn trades_completed(frame: &HookFrame<'_>) -> u32 {
    let n = frame
        .outcomes
        .iter()
        .filter(|o| matches!(o, Outcome::WeenieError { code } if *code == TRADE_COMPLETE))
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}
