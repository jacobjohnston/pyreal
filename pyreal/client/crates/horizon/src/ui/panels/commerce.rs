//! Buying and selling at a vendor, and the secure trade between two players, in the interface's
//! shop and trade windows, doing what the game's own vendor and trade panels do.
//!
//! The vendor: the stock under the vendor's own type filters, a quantity for the selected row,
//! Buy (at once) or Add to List, the basket with Buy All and its clears; on the Sell tab, the
//! items dropped there and Sell Item, Sell All and the clears. A right-click on a row of the
//! stock examines its item; on a row of the basket or of the items to sell it takes it back off.
//! A click on a row selects its item in the game, or gives it to the examine or use cursor.
//! Closing the window closes the vendor. The
//! trade: what each side offers, an item dropped on your side offered, and Accept, Decline, Clear
//! and Close.

use crate::art::AcArt as _;
use pyreal_client_contract::view::{ShopCurrency, ShopRow, ShopView, TradeButtonState, TradeRow};
use pyreal_client_contract::UiRequest;
use pyreal_presentation::vendor as retail;
use pyreal_primitives::ObjectId;

use super::dreamweave::account_storage;
use super::marks::Mark;
use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx, Drop};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// What the Sell tab says of a part of a stack that there is no slot to split off into.
const PACKS_FULL: &str = "Your packs are full. Free one slot to sell part of this stack.";

/// The vendor's search box's text-box id.
const SEARCH_FIELD: u32 = 0x0C4A_7B00;

/// Whether a stock row's `name` holds every word of `words` (lowercase), in any order.
fn name_matches(name: &str, words: &str) -> bool {
    let name = name.to_lowercase();
    words.split_whitespace().all(|w| name.contains(w))
}

/// Whether `line` is AutoVendor's note of a vendor opening or closing, which the chat leaves out:
/// `Vendor open: <name>`, `Vendor closed: <name>` or `<name>[0x<id>]: BuyRate: ...`.
#[must_use]
pub fn vendor_notice(line: &crate::ui::game::ChatLine) -> bool {
    if u32::from(line.chat_type) != pyreal_client_model::chat::text_type::SYSTEM {
        return false;
    }
    let text = line.text.as_str();
    if text.starts_with("Vendor open: ") || text.starts_with("Vendor closed: ") {
        return true;
    }
    text.split_once("]: BuyRate: ")
        .and_then(|(head, _)| head.rsplit_once("[0x"))
        .is_some_and(|(name, id)| {
            !name.is_empty() && id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// The vendor's terms line, cut with an ellipsis to fit `room` pixels.
fn terms_in(
    p: &Painter<'_>,
    style: &TextStyle,
    shop: &ShopView,
    selling: bool,
    room: f32,
) -> String {
    p.fit(style, &retail::terms_line(shop, selling), room.max(0.0))
}

/// One row of a list: its object, icon, name and the words at its right.
struct Row {
    item: ObjectId,
    icon: Option<u32>,
    name: String,
    /// How many after the name, never cut short, and in a dimmer colour what it is part of.
    count: String,
    of: String,
    right: String,
    /// The mark on an item of the account's mule.
    mark: Option<Mark>,
}

/// `currency` is the vendor's for a row it sells, `None` for a row it buys in pyreals.
fn shop_row(r: &ShopRow, currency: Option<&ShopCurrency>) -> Row {
    Row {
        item: r.item,
        icon: r.icon.map(|d| d.0),
        name: if r.amount > 1 && r.max_stack_size > 1 {
            format!("{} x{}", r.name, r.amount)
        } else {
            r.name.clone()
        },
        count: String::new(),
        of: String::new(),
        right: retail::amount(r.price, currency),
        mark: None,
    }
}

/// An item to sell, with how many of its stack to sell and, when that is not all, how many it
/// holds. `splitting` is the stack the sale is having split.
fn sell_row(r: &ShopRow, splitting: Option<ObjectId>) -> Row {
    let mut row = shop_row(r, None);
    row.name.clone_from(&r.name);
    if let Some(part) = r.sell_part {
        row.count = format!(" x{part}");
        row.of = format!(" of {}", r.stack_size);
    } else if r.stack_size > 1 {
        row.count = format!(" x{}", r.stack_size);
    }
    if splitting == Some(r.item) {
        row.right = "Splitting".into();
    }
    row
}

/// The number to sell's id while it has the keyboard, each stack's its own.
fn sell_number_id(item: ObjectId) -> u32 {
    item.0 ^ 0x5E11_0000
}

/// What the buy side counts in and how much of it the player has: the vendor's alternate currency,
/// else pyreals. The sell side is always pyreals.
fn buy_money(shop: &ShopView) -> (i32, Option<&ShopCurrency>) {
    shop.currency
        .as_ref()
        .map_or((shop.total_value, None), |c| (c.held, Some(c)))
}

fn trade_row(r: &TradeRow) -> Row {
    Row {
        item: r.item,
        icon: r.icon.map(|d| d.0),
        name: r.name.clone(),
        count: if r.count > 1 {
            format!(" x{}", r.count)
        } else {
            String::new()
        },
        of: String::new(),
        right: String::new(),
        mark: None,
    }
}

/// What was done to a list's rows this frame: the row clicked, the row double-clicked and the
/// row right-clicked, if any.
#[derive(Debug, Clone, Default)]
struct Pressed {
    clicked: Option<usize>,
    doubled: Option<usize>,
    right: Option<usize>,
    /// The row the pointer is on.
    hovered: Option<usize>,
    /// That row's whole name, where it is cut short.
    cut: Option<String>,
}

/// A click on a row's `item`: the examine or use cursor's target, or else the game's selection,
/// as a pack's tile does. Whether the cursor took it.
fn click_row(state: &GameState, item: ObjectId, out: &mut Outcome) -> bool {
    if state.targeting {
        out.requests.push(UiRequest::ExecuteTargetItem(item));
        return true;
    }
    out.requests.push(UiRequest::Select(item));
    false
}

/// A scrolling list of rows, the chosen one lit at the selection glow's breath, and what was done
/// to them.
fn list(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    area: Rect,
    rows: &[Row],
    looks: &[Item],
    selected: Option<(ObjectId, f32)>,
    scroll: &mut f32,
) -> Pressed {
    let k = p.scale;
    let row_h = 34.0 * k;
    p.fill(area, 0x6010_0C08);
    #[allow(clippy::cast_precision_loss)]
    let content = row_h * rows.len() as f32;
    let offset = kit::scroll(p, ctx, area, content, scroll);
    // While the list scrolls, the rows stop short of its bar.
    let bar = if content > area.h {
        kit::scrollbar_width(p).map_or(6.0 * k, |w| (w + 4.0) * k)
    } else {
        6.0 * k
    };
    let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
    let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim()).edge(ctx.colours.edge());
    let price = TextStyle::new(Family::Body, 12.0, 0xFFE8_D8A0).edge(ctx.colours.edge());
    let mut pressed = Pressed::default();
    p.list.push_clip(area);
    for (i, row) in rows.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let r = Rect::new(
            area.x,
            area.y + i as f32 * row_h - offset,
            area.w - bar,
            row_h,
        );
        if r.bottom() < area.y || r.y > area.bottom() {
            continue;
        }
        let visible = Rect::new(
            r.x,
            r.y.max(area.y),
            r.w,
            r.bottom().min(area.bottom()) - r.y.max(area.y),
        );
        let on = selected.is_some_and(|(id, _)| id == row.item);
        // Each row is a stop for the pad.
        let over = ctx.over(&visible);
        if on || over {
            crate::ui::pregame::list_highlight(p, r, on);
        }
        let icon_r = Rect::new(r.x + 4.0 * k, r.y + 3.0 * k, 28.0 * k, 28.0 * k);
        // The object's tile as the item lists compose it, or its bare icon.
        let icon = looks
            .iter()
            .find(|l| l.id == row.item)
            .and_then(|l| p.art.ac_item(l))
            .or_else(|| row.icon.and_then(|d| p.art.ac_icon(d)));
        if let Some(icon) = icon {
            p.sprite(&icon, icon_r, WHITE);
        }
        // The chosen row's picture glows as a selected tile does.
        if let Some((_, pulse)) = selected.filter(|_| on) {
            kit::select_glow(p, icon_r, pulse, 1.0);
        }
        if let Some(mark) = row.mark {
            super::items::row_badge(p, icon_r, mark);
        }
        // The name stops short of the price, which a vendor's own currency makes long.
        let name_x = icon_r.right() + 8.0 * k;
        let price_w = if row.right.is_empty() {
            0.0
        } else {
            p.measure(&price, &row.right) + 16.0 * k
        };
        let name_w = (r.right() - 8.0 * k - price_w - name_x).max(0.0);
        let count_w = p.measure(&name, &row.count);
        let of_w = p.measure(&dim, &row.of);
        let shown = p.fit(&name, &row.name, (name_w - count_w - of_w).max(0.0));
        let mut x = name_x;
        for (style, part) in [(&name, &shown), (&name, &row.count), (&dim, &row.of)] {
            if part.is_empty() {
                continue;
            }
            let room = Rect::new(x, r.y, (name_x + name_w - x).max(0.0), r.h);
            p.text_in(style, room, Align::Left, part);
            x += p.measure(style, part);
        }
        if !row.right.is_empty() {
            p.text_in(&price, r.offset(-8.0 * k, 0.0), Align::Right, &row.right);
        }
        if ctx.input.hover(&visible) {
            pressed.hovered = Some(i);
            pressed.cut = (shown != row.name).then(|| row.name.clone());
        }
        if ctx.input.double_clicked(&visible) {
            pressed.doubled = Some(i);
        } else if ctx.input.clicked(&visible) {
            pressed.clicked = Some(i);
        } else if ctx.input.right_clicked(&visible) {
            pressed.right = Some(i);
        }
    }
    p.list.pop_clip();
    if ctx.over_quiet(&area) {
        ctx.hot = true;
    }
    pressed
}

impl Windows {
    /// The vendor and trade windows follow the game: each opens with the game's shop or trade,
    /// closes with it, and closing the window closes it in the game.
    pub(super) fn follow_commerce(
        &mut self,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let shop = state.shop.as_ref().is_some_and(|s| s.open);
        if shop && !self.vendor_shown {
            self.open(WindowId::Vendor, ctx.time);
            self.vendor_shown = true;
            self.vendor_search.clear();
            self.vendor_tab = usize::from(state.shop.as_ref().is_some_and(|s| s.sell_mode));
        } else if !shop && self.vendor_shown {
            self.close(WindowId::Vendor);
            self.vendor_shown = false;
        } else if shop && !self.is_open(WindowId::Vendor) {
            out.requests.push(UiRequest::VendorClose);
            self.vendor_shown = false;
        }
        if state.shop_buying && shop {
            self.open(WindowId::Vendor, ctx.time);
            self.vendor_tab = 0;
        }
        self.follow_sell_list(state);
        // A world without trade never opens its window, and so has nothing to close in the game.
        let trade = state.trade.as_ref().is_some_and(|t| t.open);
        if trade && !self.trade_shown {
            if self.offers(WindowId::Trade) {
                self.open(WindowId::Trade, ctx.time);
                self.trade_shown = true;
            }
        } else if !trade && self.trade_shown {
            self.close(WindowId::Trade);
            self.trade_shown = false;
        } else if trade && !self.is_open(WindowId::Trade) {
            out.requests.push(UiRequest::TradeClose);
            self.trade_shown = false;
        }
    }

    /// An item newly on the Sell list is its picked row, ready for its number. While a sale
    /// splits stacks a new one only takes the place of a picked row that is gone.
    fn follow_sell_list(&mut self, state: &GameState) {
        let shop = state.shop.as_ref().filter(|s| s.open);
        let rows = shop.map_or(&[][..], |s| &s.sell_list);
        let holds = |rows: &[ShopRow], id| rows.iter().any(|r| Some(r.item) == id);
        let fresh = rows
            .iter()
            .rfind(|r| !self.sell_listed.iter().any(|(id, _)| *id == r.item))
            .map(|r| r.item);
        let keep = self.basket_selected.is_some()
            && shop.is_some_and(|s| {
                (s.sale_splitting && holds(rows, self.basket_selected))
                    || (self.vendor_tab == 0 && holds(&s.buy_list, self.basket_selected))
            });
        if fresh.is_some() && !keep {
            self.basket_selected = fresh;
        }
        self.sell_listed.clear();
        self.sell_listed
            .extend(rows.iter().map(|r| (r.item, r.stack_size > 1)));
        self.sell_number = None;
    }

    /// The picked stack's number to sell, at the right of `line`: its label, the number and All.
    fn sell_amount(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: &ShopRow,
        line: Rect,
        usable: bool,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let max = u32::try_from(r.stack_size).unwrap_or(1).max(1);
        let amount = r.sell_part.unwrap_or(max);
        let all = Rect::new(line.right() - 52.0 * k, line.y, 52.0 * k, line.h);
        let pick = Rect::new(all.x - 124.0 * k, line.y, 116.0 * k, line.h);
        let focus = kit::number_box_rect(pick);
        self.sell_number = Some(focus);
        let id = sell_number_id(r.item);
        if std::mem::take(&mut self.sell_number_wanted) && usable {
            if ctx.input.pad.mode.is_some() {
                ctx.input.nav.want_focus(focus);
            } else {
                let shown = amount.to_string();
                let now = ctx.time;
                kit::number::focus(ctx.input, kit::number_key(id), &shown, now);
            }
        }
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let name = if r.plural_name.is_empty() {
            &r.name
        } else {
            &r.plural_name
        };
        // Clear of the pad's pointer, which rests left of the number.
        let gap = if ctx.input.pad.mode.is_some() {
            26.0
        } else {
            8.0
        } * k;
        let label = Rect::new(line.x, line.y, (pick.x - gap - line.x).max(0.0), line.h);
        let shown = p.fit(&text, &format!("{name} to sell"), label.w);
        p.text_in(&text, label, Align::Right, &shown);
        let range = kit::number::Range::new(1.0, max.into(), 1.0);
        let mut next = kit::number_field_keyed(p, ctx, pick, id, amount.into(), range, "", usable)
            .map(|n| {
                // LINT-OK: within 1 and the stack's size.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let n = n as u32;
                n
            });
        if ctx.input.pad.focus == Some(focus) {
            let by = std::mem::take(&mut ctx.input.pad.nudge);
            if by != 0 && usable {
                let to = (i64::from(amount) + i64::from(by)).clamp(1, i64::from(max));
                next = u32::try_from(to).ok();
            }
        }
        if kit::button(p, ctx, all, "All", usable && amount < max) {
            next = Some(max);
        }
        if let Some(amount) = next.filter(|n| *n != amount) {
            out.requests.push(UiRequest::VendorSetSellAmount {
                item: r.item,
                amount,
            });
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn vendor(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let Some(shop) = state.shop.as_ref() else {
            return;
        };
        let k = p.scale;
        let (held, currency) = buy_money(shop);
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        // The open category list takes the presses over it before the stock under it, and a
        // press anywhere else closes it.
        let occluders = ctx.input.occluders.len();
        let categories = shop.type_filters.len() + 1;
        if let Some((anchor, _)) = self.vendor_filter_menu {
            if self.vendor_tab != 0 || kit::dropdown_dismissed(p, ctx, anchor, categories) {
                self.vendor_filter_menu = None;
            } else {
                ctx.input
                    .occluders
                    .push(kit::dropdown_list_rect(p, anchor, categories));
            }
        }
        kit::tabs_on(
            p,
            ctx,
            Rect::new(body.x, body.y, body.w, 26.0 * k),
            kit::window_page(p, body),
            &["Buy", "Sell"],
            &mut self.vendor_tab,
        );
        let purse = if self.vendor_tab == 0 {
            retail::purse_line(held, currency)
        } else {
            retail::purse_line(shop.total_value, None)
        };
        let purse_row = Rect::new(body.x, body.y, body.w - 6.0 * k, 26.0 * k);
        p.text_in(&dim, purse_row, Align::Right, &purse);
        // A purse of pyreals counts the bank on DreamWeave.
        let in_pyreals = self.vendor_tab != 0 || currency.is_none();
        let purse_w = p.measure(&dim, &purse);
        let over = Rect::new(purse_row.right() - purse_w, body.y, purse_w, 26.0 * k);
        if let Some(note) = state
            .pyreals_note()
            .filter(|_| in_pyreals && ctx.input.hover(&over))
        {
            self.tip = Some(("Pyreals".to_owned(), vec![note.to_owned()]));
        }
        // The vendor's terms between the tabs and the purse, cut short where they would reach it;
        // all of them are in its tooltip. Show Vendor Terms off leaves them out.
        if self.vendor_terms {
            let terms_x = body.x + 170.0 * k;
            let room = body.right() - 6.0 * k - p.measure(&dim, &purse) - 16.0 * k - terms_x;
            let terms = terms_in(p, &dim, shop, self.vendor_tab == 1, room);
            let terms_r = Rect::new(terms_x, body.y, p.measure(&dim, &terms), 26.0 * k);
            p.text_in(&dim, terms_r, Align::Left, &terms);
            if ctx.input.hover(&terms_r) {
                self.tip = Some(("Vendor's Terms".into(), retail::terms_tip(shop)));
            }
        }
        let top = body.y + 34.0 * k;
        let foot = body.bottom() - 34.0 * k;
        let half = (body.w - 12.0 * k) / 2.0;
        let left = Rect::new(body.x, top, half, foot - top - 70.0 * k);
        let right = Rect::new(
            body.x + half + 12.0 * k,
            top + 20.0 * k,
            half,
            foot - top - 90.0 * k,
        );
        if self.vendor_tab == 0 {
            // The vendor's own type filters, as a row of tabs over the stock.
            let names: Vec<&str> = std::iter::once("All")
                .chain(shop.type_filters.iter().map(|(n, _)| *n))
                .collect();
            if self.vendor_filter >= names.len() {
                self.vendor_filter = 0;
            }
            let filter_row = Rect::new(left.x, left.y, left.w, 24.0 * k);
            let filter = self.vendor_filter.min(names.len().saturating_sub(1));
            // The search beside the categories, or across the row where there are none.
            let mut search_r = filter_row;
            if names.len() > 2 {
                // The vendor's categories in a dropdown box: some vendors have a great many.
                let box_r = Rect::new(
                    filter_row.x,
                    filter_row.y,
                    filter_row.w * 0.45,
                    filter_row.h,
                );
                search_r = Rect::new(
                    box_r.right() + 6.0 * k,
                    filter_row.y,
                    filter_row.right() - box_r.right() - 6.0 * k,
                    filter_row.h,
                );
                let open = self.vendor_filter_menu.is_some();
                if kit::dropdown_box(p, ctx, box_r, names[filter], open, true) {
                    self.vendor_filter_menu = if open { None } else { Some((box_r, 0)) };
                }
            }
            let searched = self.vendor_search.clone();
            kit::filter_box(
                p,
                ctx,
                search_r,
                &mut self.vendor_search,
                &mut self.typing_field,
                SEARCH_FIELD,
                "Search",
            );
            if self.vendor_search != searched {
                self.vendor_scroll = 0.0;
            }
            let words = self.vendor_search.to_lowercase();
            let mask = (self.vendor_filter > 0)
                .then(|| {
                    shop.type_filters
                        .get(self.vendor_filter - 1)
                        .map(|(_, m)| *m)
                })
                .flatten();
            // The stock, less what the basket already holds of a finite row, and without
            // containers that hold anything.
            let mut sizes = Vec::new();
            let (selected_item, quantity) = (self.vendor_selected, self.vendor_quantity);
            let stock: Vec<&ShopRow> = shop
                .stock
                .iter()
                .filter(|r| mask.is_none_or(|m| r.obj_type & m != 0))
                .filter(|r| name_matches(&r.name, &words))
                .filter(|r| {
                    let in_basket: i32 = shop
                        .buy_list
                        .iter()
                        .filter(|b| b.item == r.item)
                        .map(|b| b.amount)
                        .sum();
                    let remaining = if r.amount < 0 {
                        -1
                    } else {
                        r.amount - in_basket
                    };
                    if r.amount >= 0 && in_basket > 0 && remaining <= 0 {
                        return false;
                    }
                    if r.max_stack_size > 1 {
                        let top = i32::try_from(r.max_stack_size).unwrap_or(i32::MAX);
                        let top = if remaining < 0 {
                            top
                        } else {
                            remaining.min(top)
                        };
                        // The chosen row is sized to the quantity chosen, so what the basket
                        // adds, counts and costs is that many.
                        let size = if Some(r.item) == selected_item {
                            i32::try_from(quantity.max(1)).unwrap_or(1).min(top.max(1))
                        } else {
                            top
                        };
                        if r.stack_size != size {
                            sizes.push((r.item, size));
                        }
                    }
                    r.contained_items == 0 && r.contained_containers == 0
                })
                .collect();
            // The rows' stack sizes, as the game's list sets them, sent where the object's own
            // size differs: the shop re-advertises its stock at its own sizes after every sale.
            for (item, size) in sizes {
                out.requests
                    .push(UiRequest::VendorSetObjectStackSize { item, size });
            }
            // Marks show on the account's own mule alone.
            let dw = &self.dreamweave;
            let own_mule = self.on_dreamweave && account_storage(dw, state).is_some();
            let mule_row = |r: &ShopRow| Row {
                mark: dw.mule.marks.get(r.item).filter(|_| own_mule),
                ..shop_row(r, currency)
            };
            let rows: Vec<Row> = stock.iter().map(|r| mule_row(r)).collect();
            let basket: Vec<Row> = shop.buy_list.iter().map(mule_row).collect();
            let list_area = Rect::new(left.x, left.y + 30.0 * k, left.w, left.h - 30.0 * k);
            let Pressed {
                clicked,
                doubled,
                right: examined,
                hovered,
                ..
            } = list(
                p,
                ctx,
                list_area,
                &rows,
                &state.looks,
                self.vendor_selected.map(|id| (id, self.select_pulse)),
                &mut self.vendor_scroll,
            );
            if rows.is_empty() && !words.trim().is_empty() {
                p.text(
                    &dim,
                    list_area.x + 10.0 * k,
                    list_area.y + 8.0 * k,
                    "No items match the search.",
                );
            }
            // The stock's details as the pointer rests on a row.
            if let Some(look) =
                hovered.and_then(|i| state.looks.iter().find(|l| l.id == rows[i].item))
            {
                self.hover_item(ctx, look);
            }
            // Alt-click puts the row's item on the chat line in place of choosing it.
            let pasted = clicked
                .or(doubled)
                .is_some_and(|i| self.row_pastes(ctx, state, (rows[i].item, &stock[i].name), out));
            let (clicked, doubled) = if pasted {
                (None, None)
            } else {
                (clicked, doubled)
            };
            // A right-click examines the row's item.
            if let Some(i) = examined {
                out.requests.push(UiRequest::Select(rows[i].item));
                out.requests.push(UiRequest::Examine(rows[i].item));
            }
            if let Some(i) = clicked.filter(|&i| !click_row(state, rows[i].item, out)) {
                self.vendor_selected = Some(rows[i].item);
                self.vendor_quantity = 1;
                // With the pad, confirming on a row of the stock puts one on the shopping list.
                if ctx.input.pad.mode.is_some() {
                    out.requests.push(UiRequest::VendorAddToBuyList {
                        item: rows[i].item,
                        split: 1,
                    });
                }
            }
            if let Some(i) = doubled {
                out.requests.push(UiRequest::VendorBuySingle {
                    item: rows[i].item,
                    split: 1,
                });
            }
            // The selected row, its quantity and its cost.
            let selected = stock
                .iter()
                .find(|r| Some(r.item) == self.vendor_selected)
                .copied();
            let info_y = left.bottom() + 8.0 * k;
            if let Some(r) = selected {
                let max = if r.max_stack_size > 1 {
                    let top = r.max_stack_size;
                    if r.amount < 0 {
                        top
                    } else {
                        top.min(u32::try_from(r.amount).unwrap_or(1)).max(1)
                    }
                } else {
                    1
                };
                self.vendor_quantity = self.vendor_quantity.clamp(1, max);
                let q = self.vendor_quantity;
                // Clear of the number beside them.
                let room = if max > 1 { left.w - 128.0 * k } else { left.w };
                let name_r = Rect::new(left.x, info_y, room, p.line_height(&text));
                self.cut_text(p, ctx, &text, name_r, &row_name(r, q));
                let cost = retail::item_cost_line(row_cost(shop, r, q), held, q, currency);
                let cost_r = Rect::new(left.x, info_y + 18.0 * k, room, p.line_height(&dim));
                self.cut_text(p, ctx, &dim, cost_r, &cost);
                if max > 1 {
                    let pick = Rect::new(left.right() - 120.0 * k, info_y, 116.0 * k, 22.0 * k);
                    let range = kit::number::Range::new(1.0, max.into(), 1.0);
                    if let Some(n) = kit::number_field(p, ctx, pick, q.into(), range, "", true) {
                        // LINT-OK: within 1 and the most there is.
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let n = n as u32;
                        self.vendor_quantity = n;
                    }
                }
            }
            let item = selected.map(|r| r.item);
            let split = i32::try_from(self.vendor_quantity).unwrap_or(1);
            let by = foot;
            let bw = 104.0 * k;
            if kit::button(
                p,
                ctx,
                Rect::new(left.x, by, bw, 28.0 * k),
                "Buy",
                item.is_some(),
            ) {
                if let Some(item) = item {
                    out.requests
                        .push(UiRequest::VendorBuySingle { item, split });
                }
            }
            if kit::button(
                p,
                ctx,
                Rect::new(left.x + bw + 8.0 * k, by, bw + 20.0 * k, 28.0 * k),
                "Add to List",
                item.is_some(),
            ) {
                if let Some(item) = item {
                    out.requests
                        .push(UiRequest::VendorAddToBuyList { item, split });
                }
            }
            // Keep and Junk for the mule's items, as over the pack.
            if own_mule {
                let keep = Rect::new(left.x + 2.0 * bw + 36.0 * k, by, 34.0 * k, 28.0 * k);
                let junk = keep.offset(38.0 * k, 0.0);
                self.mule_mark_button(p, ctx, state, keep, Mark::Keep);
                self.mule_mark_button(p, ctx, state, junk, Mark::Junk);
            }
            // The basket.
            let heading_w = p.text(&dim, right.x, right.y - 20.0 * k, "Shopping list");
            let mut heading_right = right.right();
            // The two buttons beside the heading share what it leaves in a narrow window.
            let share = (right.w - heading_w - 16.0 * k) / 2.0;
            if shop.sells_scrolls {
                let add_w = share.min(140.0 * k);
                let add = Rect::new(heading_right - add_w, right.y - 24.0 * k, add_w, 22.0 * k);
                heading_right = add.x - 6.0 * k;
                if kit::button(p, ctx, add, ADD_NEW_SPELLS, true) {
                    out.requests.extend(add_new_spells(shop));
                }
                if ctx.input.hover(&add) {
                    self.tip = Some((ADD_NEW_SPELLS.into(), vec![ADD_NEW_SPELLS_TIP.into()]));
                }
            }
            if shop.sells_components {
                let fill_w = share.min(130.0 * k);
                let fill = Rect::new(heading_right - fill_w, right.y - 24.0 * k, fill_w, 22.0 * k);
                if kit::button(p, ctx, fill, FILL_COMPONENTS, true) {
                    out.requests.push(UiRequest::VendorFillComponents {
                        category: None,
                        max_price: 0,
                    });
                }
                if ctx.input.hover(&fill) {
                    self.tip = Some((FILL_COMPONENTS.into(), vec![FILL_COMPONENTS_TIP.into()]));
                }
            }
            let pressed = list(
                p,
                ctx,
                right,
                &basket,
                &state.looks,
                self.basket_selected.map(|id| (id, self.select_pulse)),
                &mut self.basket_scroll,
            );
            let pasted = pressed.clicked.or(pressed.doubled).is_some_and(|i| {
                self.row_pastes(ctx, state, (basket[i].item, &shop.buy_list[i].name), out)
            });
            if let Some(i) = pressed
                .clicked
                .filter(|&i| !pasted && !click_row(state, basket[i].item, out))
            {
                self.basket_selected = Some(basket[i].item);
            }
            // A right-click takes a row back off the list.
            if let Some(i) = pressed.right {
                out.requests.push(UiRequest::VendorClearList {
                    sell: false,
                    item: Some(basket[i].item),
                });
            }
            if let Some(name) = pressed.cut {
                self.tip = Some((name, Vec::new()));
            }
            let sum =
                retail::transaction_line("Buying", shop.buy_items, shop.buy_transaction, currency);
            let sum_r = Rect::new(
                right.x,
                right.bottom() + 8.0 * k,
                right.w,
                p.line_height(&text),
            );
            self.cut_text(p, ctx, &text, sum_r, &sum);
            let rx = right.x;
            if kit::button(
                p,
                ctx,
                Rect::new(rx, by, bw, 28.0 * k),
                "Buy All",
                !basket.is_empty(),
            ) {
                out.requests.push(UiRequest::VendorBuyAll);
            }
            let chosen = self
                .basket_selected
                .filter(|id| shop.buy_list.iter().any(|r| r.item == *id));
            if kit::button(
                p,
                ctx,
                Rect::new(rx + bw + 8.0 * k, by, bw, 28.0 * k),
                "Remove",
                chosen.is_some(),
            ) {
                out.requests.push(UiRequest::VendorClearList {
                    sell: false,
                    item: chosen,
                });
            }
            if kit::button(
                p,
                ctx,
                Rect::new(rx + 2.0 * (bw + 8.0 * k), by, bw - 20.0 * k, 28.0 * k),
                "Clear",
                !basket.is_empty(),
            ) {
                out.requests.push(UiRequest::VendorClearList {
                    sell: false,
                    item: None,
                });
            }
        } else {
            // Selling: drop items from the inventory here.
            let mut area = Rect::new(body.x, top + 20.0 * k, body.w, foot - top - 60.0 * k);
            p.text(
                &dim,
                area.x,
                top,
                "Drag items here from your inventory to sell them. Click a stack to choose how many.",
            );
            let selling = shop.sale_splitting;
            // The picked stack's number, before the list: a click on another row enters what was
            // typed for this one.
            let picked = shop
                .sell_list
                .iter()
                .find(|r| Some(r.item) == self.basket_selected && r.stack_size > 1);
            let sum =
                retail::transaction_line("Selling", shop.sell_items, shop.sell_transaction, None);
            if let Some(r) = picked {
                let sum_w = p.measure(&text, &sum) + 16.0 * k;
                let line = Rect::new(area.x + sum_w, foot - 34.0 * k, area.w - sum_w, 22.0 * k);
                self.sell_amount(p, ctx, r, line, !selling, out);
                let on_number =
                    self.sell_number.is_some() && ctx.input.pad.focus == self.sell_number;
                let note = if r.no_room_to_split && !selling {
                    Some((PACKS_FULL.to_owned(), 0xFFF0_A070))
                } else if on_number && ctx.input.pad.mode.is_some() {
                    let back = crate::ui::hud::pad::button_name(ctx.pad_family, "B");
                    let keys = format!("D-pad: 1   Shoulders: 10   {back}: Done");
                    Some((keys, ctx.colours.dim()))
                } else {
                    None
                };
                // A line of its own over the foot of the list.
                if let Some((note, colour)) = note {
                    area.h -= 20.0 * k;
                    let style = TextStyle::new(Family::Body, 12.0, colour).edge(ctx.colours.edge());
                    p.text(&style, area.x, area.bottom() + 4.0 * k, &note);
                }
            } else {
                self.sell_number_wanted = false;
            }
            let sum_line = Rect::new(area.x, foot - 34.0 * k, area.w, 22.0 * k);
            ctx.drops.push((area, Some(Drop::Sell)));
            let rows: Vec<Row> = shop
                .sell_list
                .iter()
                .map(|r| sell_row(r, shop.splitting))
                .collect();
            let pressed = list(
                p,
                ctx,
                area,
                &rows,
                &state.looks,
                self.basket_selected.map(|id| (id, self.select_pulse)),
                &mut self.basket_scroll,
            );
            let pasted = pressed.clicked.or(pressed.doubled).is_some_and(|i| {
                self.row_pastes(ctx, state, (rows[i].item, &shop.sell_list[i].name), out)
            });
            if let Some(i) = pressed
                .clicked
                .filter(|&i| !pasted && !click_row(state, rows[i].item, out))
            {
                self.basket_selected = Some(rows[i].item);
                // With the pad, confirming on a stack goes to its number.
                self.sell_number_wanted =
                    ctx.input.pad.mode.is_some() && shop.sell_list[i].stack_size > 1;
            }
            // A right-click takes a row back off the list.
            if let Some(i) = pressed.right.filter(|_| !selling) {
                out.requests.push(UiRequest::VendorClearList {
                    sell: true,
                    item: Some(rows[i].item),
                });
            }
            p.text_in(&text, sum_line, Align::Left, &sum);
            if let Some(name) = pressed.cut {
                self.tip = Some((name, Vec::new()));
            }
            let chosen = self
                .basket_selected
                .filter(|id| !selling && shop.sell_list.iter().any(|r| r.item == *id));
            let any = !selling && !rows.is_empty();
            let bw = 110.0 * k;
            let by = foot;
            if kit::button(
                p,
                ctx,
                Rect::new(body.x, by, bw, 28.0 * k),
                "Sell Item",
                chosen.is_some(),
            ) {
                if let Some(item) = chosen {
                    out.requests.push(UiRequest::VendorSellSingle { item });
                }
            }
            if kit::button(
                p,
                ctx,
                Rect::new(body.x + bw + 8.0 * k, by, bw, 28.0 * k),
                "Sell All",
                any,
            ) {
                out.requests.push(UiRequest::VendorSellAll);
            }
            if kit::button(
                p,
                ctx,
                Rect::new(body.x + 2.0 * (bw + 8.0 * k), by, bw, 28.0 * k),
                "Remove",
                chosen.is_some(),
            ) {
                out.requests.push(UiRequest::VendorClearList {
                    sell: true,
                    item: chosen,
                });
            }
            if kit::button(
                p,
                ctx,
                Rect::new(body.x + 3.0 * (bw + 8.0 * k), by, bw, 28.0 * k),
                "Clear",
                any,
            ) {
                out.requests.push(UiRequest::VendorClearList {
                    sell: true,
                    item: None,
                });
            }
            // Every item marked Junk onto the list, less those kept back.
            let junk = self.junk_plan(state);
            self.ask_junk_appraisals(state, ctx.time, out);
            let add = Rect::new(body.right() - bw, by, bw, 28.0 * k);
            let some = !selling && !junk.listed.is_empty();
            if kit::button(p, ctx, add, "Add Junk", some) {
                out.requests.extend(junk.listed);
            }
            if ctx.input.hover(&add) {
                self.tip = Some(("Add Junk".into(), super::marks::junk_tip(&junk.kept)));
            }
        }
        ctx.input.occluders.truncate(occluders);
        // The open category list, over the stock.
        if let Some((anchor, top)) = self.vendor_filter_menu.as_mut() {
            let names: Vec<&str> = std::iter::once("All")
                .chain(shop.type_filters.iter().map(|(n, _)| *n))
                .collect();
            let at = self.vendor_filter.min(names.len().saturating_sub(1));
            if let Some(i) = kit::dropdown_list(p, ctx, *anchor, &names, at, top) {
                self.vendor_filter = i;
                self.vendor_filter_menu = None;
                self.vendor_scroll = 0.0;
            }
        }
    }

    pub(super) fn trade(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let Some(t) = state.trade.as_ref() else {
            return;
        };
        let k = p.scale;
        let head = TextStyle::new(Family::Body, 14.0, 0xFFFF_FFFF).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let half = (body.w - 12.0 * k) / 2.0;
        let top = body.y + 26.0 * k;
        let foot = body.bottom() - 34.0 * k;
        let mine = Rect::new(body.x, top, half, foot - top - 34.0 * k);
        let theirs = Rect::new(body.x + half + 12.0 * k, top, half, foot - top - 34.0 * k);
        p.text(&head, mine.x, body.y + 2.0 * k, "Your offer");
        p.text(
            &head,
            theirs.x,
            body.y + 2.0 * k,
            if t.partner_name.is_empty() {
                "Their offer"
            } else {
                &t.partner_name
            },
        );
        ctx.drops.push((
            mine,
            Some(Drop::Trade(u32::try_from(t.self_rows.len()).unwrap_or(0))),
        ));
        let my_rows: Vec<Row> = t.self_rows.iter().map(trade_row).collect();
        let their_rows: Vec<Row> = t.partner_rows.iter().map(trade_row).collect();
        let mine_pressed = list(
            p,
            ctx,
            mine,
            &my_rows,
            &state.looks,
            None,
            &mut self.trade_scroll.0,
        );
        let theirs_pressed = list(
            p,
            ctx,
            theirs,
            &their_rows,
            &state.looks,
            None,
            &mut self.trade_scroll.1,
        );
        // Alt-click puts an offered item on the chat line.
        for (pressed, offered) in [
            (&mine_pressed, &t.self_rows),
            (&theirs_pressed, &t.partner_rows),
        ] {
            if let Some(row) = pressed.clicked.or(pressed.doubled).map(|i| &offered[i]) {
                self.row_pastes(ctx, state, (row.item, &row.name), out);
            }
        }
        // An offered item's details as the pointer rests on its row.
        let hovered = mine_pressed
            .hovered
            .map(|i| my_rows[i].item)
            .or(theirs_pressed.hovered.map(|i| their_rows[i].item));
        if let Some(look) = hovered.and_then(|id| state.looks.iter().find(|l| l.id == id)) {
            self.hover_item(ctx, look);
        }
        // The lights and buttons follow the offer as shown: a change since an accept puts both
        // out.
        let controls = t.controls(t.self_rows.len(), t.partner_rows.len(), false);
        let mine_accepted = controls.button == TradeButtonState::Accepted;
        let ok = 0xFF7C_E07C;
        for (r, accepted) in [(mine, mine_accepted), (theirs, controls.partner_accepted)] {
            let s = if accepted { dim.colour(ok) } else { dim };
            p.text(
                &s,
                r.x,
                r.bottom() + 8.0 * k,
                if accepted {
                    "Accepted"
                } else {
                    "Not yet accepted"
                },
            );
        }
        let bw = 110.0 * k;
        if kit::button(
            p,
            ctx,
            Rect::new(body.x, foot, bw, 28.0 * k),
            "Accept",
            controls.button == TradeButtonState::Enabled,
        ) {
            out.requests.push(UiRequest::TradeAccept {
                displayed_self: controls.displayed_self,
                displayed_partner: controls.displayed_partner,
            });
        }
        if kit::button(
            p,
            ctx,
            Rect::new(body.x + bw + 8.0 * k, foot, bw, 28.0 * k),
            "Decline",
            mine_accepted,
        ) {
            out.requests.push(UiRequest::TradeDecline);
        }
        if kit::button(
            p,
            ctx,
            Rect::new(body.x + 2.0 * (bw + 8.0 * k), foot, bw, 28.0 * k),
            "Clear",
            !t.self_rows.is_empty(),
        ) {
            out.requests.push(UiRequest::TradeReset);
        }
        if kit::button(
            p,
            ctx,
            Rect::new(body.right() - bw, foot, bw, 28.0 * k),
            "Close",
            true,
        ) {
            out.requests.push(UiRequest::TradeClose);
        }
    }
}

/// What `count` of stock row `r` is called: "50 Arrows".
/// The button that puts the vendor's new spells on the shopping list.
pub const ADD_NEW_SPELLS: &str = "Add New Spells";
const ADD_NEW_SPELLS_TIP: &str = "Puts every scroll here with a spell you can learn now and do \
     not know yet on your shopping list. Schools you have not trained, levels your skill is too \
     low for and spells you carry a scroll of are left off.";

/// The button that puts the components wanted on the shopping list, and its tooltip.
pub const FILL_COMPONENTS: &str = "Fill Components";
const FILL_COMPONENTS_TIP: &str = "Add missing spell components and Mana Stones to your shopping \
     list up to the Wanted counts on the Spellbook's Components tab. Same as /fillcomps.";

/// What Add New Spells asks for: each new scroll on the shopping list, and a line saying how
/// many, or that there are none.
#[must_use]
pub fn add_new_spells(shop: &pyreal_client_contract::view::ShopView) -> Vec<UiRequest> {
    let n = shop.new_spells.len();
    let text = match n {
        0 => "There are no new spells here that you can learn.".to_owned(),
        1 => "Added 1 scroll to your shopping list.".to_owned(),
        n => format!("Added {n} scrolls to your shopping list."),
    };
    shop.new_spells
        .iter()
        .map(|item| UiRequest::VendorAddToBuyList {
            item: *item,
            split: 1,
        })
        .chain(std::iter::once(UiRequest::DisplayChatText {
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
            channel: pyreal_client_model::chat::text_type::DEFAULT,
            text,
        }))
        .collect()
}

fn row_name(r: &ShopRow, count: u32) -> String {
    let plural = Some(r.plural_name.as_str()).filter(|p| !p.is_empty());
    retail::item_name_line(&r.name, plural, count)
}

/// What `count` of stock row `r` costs: the vendor's price for the whole count, as the basket and
/// the charge price it.
fn row_cost(shop: &ShopView, r: &ShopRow, count: u32) -> i32 {
    pyreal_rules::vendor::sell_price_rounded(
        shop.price_per_unit,
        shop.notes_cash_anywhere,
        r.unit_value,
        r.obj_type,
        f32::from_bits(shop.sell_rate_bits),
        i32::try_from(count).unwrap_or(i32::MAX),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_to_sell_says_how_many_its_stack_holds() {
        let of = |stack_size, sell_part, splitting| {
            let r = ShopRow {
                item: ObjectId(1),
                name: "Prismatic Taper".into(),
                amount: 1,
                stack_size,
                sell_part,
                price: 90,
                ..ShopRow::default()
            };
            let row = sell_row(&r, splitting);
            (format!("{}{}{}", row.name, row.count, row.of), row.right)
        };
        assert_eq!(of(100, None, None).0, "Prismatic Taper x100");
        assert_eq!(of(100, Some(10), None).0, "Prismatic Taper x10 of 100");
        assert_eq!(of(100, Some(10), None).1, "90p");
        assert_eq!(of(100, Some(10), Some(ObjectId(1))).1, "Splitting");
        assert_eq!(of(100, Some(10), Some(ObjectId(2))).1, "90p");
        assert_eq!(of(1, None, None).0, "Prismatic Taper");
        assert_eq!(of(0, None, None).0, "Prismatic Taper");
    }

    #[test]
    fn a_row_in_a_trade_says_how_many_its_stack_holds() {
        let of = |count| {
            let row = trade_row(&TradeRow {
                name: "Black Opal".into(),
                count,
                ..TradeRow::default()
            });
            format!("{}{}", row.name, row.count)
        };
        assert_eq!(of(4), "Black Opal x4");
        assert_eq!(of(1), "Black Opal");
        assert_eq!(of(0), "Black Opal");
    }

    #[test]
    fn a_long_terms_line_is_cut_short_to_its_room() {
        let art = crate::art::Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()));
        let mut list = crate::draw::DrawList::default();
        let p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let style = TextStyle::new(Family::Body, 12.0, 0xFFFF_FFFF);
        let shop = ShopView {
            buy_rate_bits: 0.9f32.to_bits(),
            buy_max_value: Some(25_000),
            buys: vec![
                "Armor",
                "Clothing",
                "Containers",
                "Gems",
                "Jewelry",
                "Weapons",
            ],
            ..ShopView::default()
        };
        let whole = retail::terms_line(&shop, true);
        assert_eq!(terms_in(&p, &style, &shop, true, 2_000.0), whole);
        let cut = terms_in(&p, &style, &shop, true, 200.0);
        assert!(cut.ends_with("...") && cut.len() < whole.len(), "{cut}");
        assert!(p.measure(&style, &cut) <= 200.0);
        assert_eq!(terms_in(&p, &style, &shop, true, -5.0), "...");
    }

    #[test]
    fn autovendor_s_open_and_close_notes_are_left_out_of_the_chat() {
        let system = |text: &str| crate::ui::game::ChatLine {
            chat_type: 5,
            text: text.into(),
            window: 0,
        };
        for text in [
            "Tunlok Weapons Master[0x701F5F97]: BuyRate: 100% SellRate: 140% MaxValue: 1,000,000 Buy: Disabled Sell: Disabled",
            "Vendor open: Ostravan the Pack Seller",
            "Vendor closed: Ostravan the Pack Seller",
        ] {
            assert!(vendor_notice(&system(text)), "{text}");
        }
        for text in [
            "AutoVendor finished: Ostravan the Pack Seller",
            "[0x701F5F97]: BuyRate: 100%",
            "Tunlok[0x701F]: BuyRate: 100%",
        ] {
            assert!(!vendor_notice(&system(text)), "{text}");
        }
        let said = crate::ui::game::ChatLine {
            chat_type: 2,
            ..system("Vendor closed: Ostravan the Pack Seller")
        };
        assert!(!vendor_notice(&said));
    }

    /// A count of a stock row costs what the basket and the charge make it: the vendor's price
    /// of the whole count, not the one-unit price times the count.
    #[test]
    fn a_stock_row_s_cost_is_the_vendor_s_price_for_the_count() {
        let shop = ShopView {
            sell_rate_bits: 1.15f32.to_bits(),
            notes_cash_anywhere: true,
            ..ShopView::default()
        };
        let row = ShopRow {
            unit_value: 3,
            obj_type: 0x80,
            price: 4,
            ..ShopRow::default()
        };
        assert_eq!(row_cost(&shop, &row, 1), 4);
        assert_eq!(row_cost(&shop, &row, 100), 345);
        // A vendor that rounds each one up charges 4 for every one of them.
        let shop = ShopView {
            price_per_unit: true,
            ..shop
        };
        assert_eq!(row_cost(&shop, &row, 100), 400);
    }

    #[test]
    fn the_vendor_search_finds_every_word_in_any_order() {
        assert!(name_matches("Pyreal Mote", ""));
        assert!(name_matches("Pyreal Mote", "mote"));
        assert!(name_matches("Pyreal Mote", "mote pyr"));
        assert!(!name_matches("Pyreal Mote", "mote gold"));
    }

    #[test]
    fn a_count_of_a_stock_row_is_named_in_the_plural() {
        let row = ShopRow {
            name: "Arrow".into(),
            plural_name: "Arrows".into(),
            ..ShopRow::default()
        };
        assert_eq!(row_name(&row, 1), "Arrow");
        assert_eq!(row_name(&row, 50), "50 Arrows");
    }
}
