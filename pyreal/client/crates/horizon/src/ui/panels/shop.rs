//! The buyer's Player Shop window, which lists another Pyreal's stock with icons from this
//! client's own game data and a Buy button, or a RynthSuite Trade Shop's price sheet. The host
//! fills [`PlayerShopView`]; the controls go back as [`PlayerShopRequest`]s.

use super::automation::AT;
use super::{WindowId, Windows};
use crate::art::{AcArt as _, Family};
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};

/// What a price is paid in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Coin {
    #[default]
    Pyreals,
    TradeNotes,
}

impl Coin {
    /// The engine's word for it.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Pyreals => "pyreals",
            Self::TradeNotes => "notes",
        }
    }
}

/// A number with commas.
#[must_use]
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// "120 pyreals", "1 pyreal", "2,000 in trade notes".
#[must_use]
pub fn price_words(amount: u64, coin: Coin) -> String {
    match (coin, amount) {
        (Coin::Pyreals, 1) => "1 pyreal".to_owned(),
        (Coin::Pyreals, n) => format!("{} pyreals", grouped(n)),
        (Coin::TradeNotes, n) => format!("{} in trade notes", grouped(n)),
    }
}

/// One item in the buyer's window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerShopRow {
    pub number: u32,
    pub name: String,
    pub count: u32,
    pub price: u64,
    pub coin: Coin,
    /// The icon's id, drawn from this client's own game data.
    pub icon: u32,
}

/// Where the buyer's window stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerShopStage {
    #[default]
    Asking,
    Loading,
    Ready,
    NoAnswer,
}

/// What the buyer's window shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerShopView {
    pub shop: String,
    pub stage: PlayerShopStage,
    pub rows: Vec<PlayerShopRow>,
    pub pages: u32,
    pub pages_in: u32,
    /// A RynthSuite Trade Shop, read by its price sheet: each listing sells whole and the buyer
    /// opens the trade.
    pub trade_shop: bool,
    /// Listings past the sheet's last line.
    pub more: u32,
}

/// What the buyer's window asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerShopRequest {
    /// Tell the shop `buy <count> <item>` for item `number`.
    Buy {
        number: u32,
        count: u32,
    },
    /// Ask for the stock again.
    Refresh,
    Close,
}

/// The window's lines.
pub const SHOP_NOTE: &str = "Prices are what the shop says. The trade window shows what you get.";
pub const TRADE_SHOP_NOTE: &str = "After Buy, open a trade with the shop to pay for it.";

/// The line under the window's title for `v`.
#[must_use]
pub fn stage_line(v: &PlayerShopView) -> String {
    if v.trade_shop {
        return match v.stage {
            PlayerShopStage::Asking => format!("Asking {} for their price sheet.", v.shop),
            PlayerShopStage::Loading => format!("Reading {}'s price sheet.", v.shop),
            PlayerShopStage::Ready if v.rows.is_empty() => {
                format!("{} has nothing for sale.", v.shop)
            }
            PlayerShopStage::Ready if v.more > 0 => format!(
                "{} sells {} items. Their price sheet shows the first {}.",
                v.shop,
                grouped(u64::from(v.more) + v.rows.len() as u64),
                v.rows.len()
            ),
            PlayerShopStage::Ready => match v.rows.len() {
                1 => format!("{} sells 1 item.", v.shop),
                n => format!("{} sells {n} items.", v.shop),
            },
            PlayerShopStage::NoAnswer => no_answer(v),
        };
    }
    match v.stage {
        PlayerShopStage::Asking => format!("Asking {} for their stock.", v.shop),
        PlayerShopStage::Loading => format!(
            "Loading {}'s stock, page {} of {}.",
            v.shop,
            (v.pages_in + 1).min(v.pages.max(1)),
            v.pages.max(1)
        ),
        PlayerShopStage::Ready if v.rows.is_empty() => format!("{} has nothing for sale.", v.shop),
        PlayerShopStage::Ready => match v.rows.len() {
            1 => format!("{} sells 1 item.", v.shop),
            n => format!("{} sells {n} items.", v.shop),
        },
        PlayerShopStage::NoAnswer => no_answer(v),
    }
}

fn no_answer(v: &PlayerShopView) -> String {
    format!(
        "{} sent no price list. You can still tell them to ask what they sell.",
        v.shop
    )
}

impl Windows {
    /// The buyer's Player Shop window.
    #[allow(clippy::too_many_lines)]
    pub(super) fn player_shop_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        body: Rect,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let mut drawn = PlayerShopDrawn::default();
        let left = body.x + 10.0 * k;
        let width = body.w - 20.0 * k;
        let Some(v) = self.player_shop.clone() else {
            return;
        };
        let line = stage_line(&v);
        let st = if v.stage == PlayerShopStage::NoAnswer {
            text.colour(AT)
        } else {
            text
        };
        p.text(&st, left, body.y + 4.0 * k, &line);
        drawn.texts.push(line);
        let foot = body.bottom() - 64.0 * k;
        let area = Rect::new(left, body.y + 28.0 * k, width, foot - body.y - 32.0 * k);
        let row_h = 30.0 * k;
        p.list.push_clip(area);
        let offset = self.player_shop_scroll;
        let mut y = area.y - offset;
        let chosen = self
            .player_shop_chosen
            .filter(|n| v.rows.iter().any(|r| r.number == *n));
        let mut pick = chosen;
        for r in &v.rows {
            let rr = Rect::new(area.x, y, area.w - 14.0 * k, row_h - 2.0 * k);
            let shown = rr.y >= area.y - 1.0 && rr.bottom() <= area.bottom() + 1.0;
            if chosen == Some(r.number) {
                p.fill(rr, 0x3080_6020);
            }
            let icon_r = Rect::new(rr.x + 2.0 * k, rr.y + 1.0 * k, 26.0 * k, 26.0 * k);
            // The icon by the id the listing named, from this client's own game data.
            if r.icon != 0 {
                drawn.icons.push(r.icon);
                if let Some(icon) = p.art.ac_icon(r.icon) {
                    p.sprite(&icon, icon_r, 0xFFFF_FFFF);
                }
            }
            // A Trade Shop names no icons, so its names start at the row's edge.
            let name_x = if v.trade_shop {
                rr.x + 8.0 * k
            } else {
                icon_r.right() + 8.0 * k
            };
            let pw = price_words(r.price, r.coin);
            let w = p.measure(&dim, &pw);
            // A Trade Shop's listing sells whole, so it has no count left.
            let left_n = if v.trade_shop {
                String::new()
            } else {
                format!("{} left", grouped(u64::from(r.count)))
            };
            let room = rr.right() - w - 16.0 * k - name_x;
            let counted = p.measure(&dim, &left_n) + 6.0 * k;
            let name = p.fit(&text, &r.name, room - counted);
            p.text(&text, name_x, rr.y + 7.0 * k, &name);
            if name != r.name && ctx.input.hover(&rr) && ctx.input.hover(&area) {
                self.tip = Some((r.name.clone(), Vec::new()));
            }
            drawn.texts.push(name.clone());
            if !v.trade_shop {
                let nw = p.measure(&text, &name);
                p.text(&dim, name_x + 6.0 * k + nw, rr.y + 8.0 * k, &left_n);
                drawn.texts.push(left_n);
            }
            p.text(&dim, rr.right() - w - 4.0 * k, rr.y + 8.0 * k, &pw);
            drawn.texts.push(pw);
            drawn.controls.push((format!("row {}", r.name), rr));
            if shown && ctx.input.hover(&rr) && ctx.input.pressed[0] {
                pick = Some(r.number);
            }
            y += row_h;
        }
        p.list.pop_clip();
        let content = row_h * f32::from(u16::try_from(v.rows.len()).unwrap_or(u16::MAX));
        let mut scroll = self.player_shop_scroll;
        kit::scroll(p, ctx, area, content, &mut scroll);
        self.player_shop_scroll = scroll;
        if pick != chosen {
            self.player_shop_chosen = pick;
            self.player_shop_count = 1;
        }
        // The foot: how many, Buy, Refresh, and the note.
        let fy = foot + 6.0 * k;
        let row = pick.and_then(|n| v.rows.iter().find(|r| r.number == n));
        let most = if v.trade_shop {
            1
        } else {
            row.map_or(1, |r| r.count.clamp(1, 100))
        };
        let at = self.player_shop_count.clamp(1, most);
        let cr = Rect::new(left, fy, 90.0 * k, 24.0 * k);
        if row.is_some() && !v.trade_shop {
            drawn.controls.push(("count".into(), cr));
            let range = kit::number::Range::new(1.0, most.into(), 1.0);
            if let Some(n) = kit::number_field(p, ctx, cr, at.into(), range, "", true) {
                // LINT-OK: within 1 and the most there is.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let n = n as u32;
                self.player_shop_count = n;
            }
        }
        let buy = row.map(|r| {
            let n = self.player_shop_count.clamp(1, most);
            if v.trade_shop {
                return format!("Buy for {}", price_words(r.price, r.coin));
            }
            format!(
                "Buy {} for {}",
                n,
                price_words(r.price.saturating_mul(u64::from(n)), r.coin)
            )
        });
        let label = buy.clone().unwrap_or_else(|| "Buy".to_owned());
        let bw = kit::button_label_width(p, &label) + 24.0 * k;
        let br = if v.trade_shop {
            Rect::new(left, fy, bw, 24.0 * k)
        } else {
            Rect::new(cr.right() + 8.0 * k, fy, bw, 24.0 * k)
        };
        drawn.controls.push(("buy".into(), br));
        drawn.texts.push(label.clone());
        if kit::button(p, ctx, br, &label, row.is_some()) {
            if let Some(r) = row {
                self.player_shop_requests.push(PlayerShopRequest::Buy {
                    number: r.number,
                    count: self.player_shop_count.clamp(1, most),
                });
            }
        }
        let rw = kit::button_label_width(p, "Refresh") + 20.0 * k;
        let rr = Rect::new(body.right() - 10.0 * k - rw, fy, rw, 24.0 * k);
        drawn.controls.push(("refresh".into(), rr));
        drawn.texts.push("Refresh".into());
        if kit::button(p, ctx, rr, "Refresh", v.stage != PlayerShopStage::Asking) {
            self.player_shop_requests.push(PlayerShopRequest::Refresh);
        }
        let note = if v.trade_shop {
            TRADE_SHOP_NOTE
        } else {
            SHOP_NOTE
        };
        p.text(&dim, left, fy + 32.0 * k, note);
        drawn.texts.push(note.into());
        self.player_shop_drawn = drawn;
        if ctx.input.hover(&body) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }

    /// Show the buyer's window with `view`, opening it when it first comes; `None` closes it.
    pub fn set_player_shop(&mut self, view: Option<PlayerShopView>, now: f64) {
        match (&self.player_shop, &view) {
            (None, Some(_)) => {
                self.player_shop_chosen = None;
                self.player_shop_scroll = 0.0;
                self.open(WindowId::PlayerShop, now);
            }
            (Some(_), None) => self.close(WindowId::PlayerShop),
            _ => {}
        }
        self.player_shop = view;
    }

    /// The buyer's window's requests since the last call; closing the window is one.
    pub fn take_player_shop_requests(&mut self) -> Vec<PlayerShopRequest> {
        let mut out = std::mem::take(&mut self.player_shop_requests);
        if self.player_shop.is_some() && !self.is_open(WindowId::PlayerShop) {
            self.player_shop = None;
            out.push(PlayerShopRequest::Close);
        }
        out
    }
}

/// What the buyer's window drew last frame, for tests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerShopDrawn {
    pub texts: Vec<String>,
    pub controls: Vec<(String, Rect)>,
    /// The icons each row looked up in the game data, by id.
    pub icons: Vec<u32>,
}
