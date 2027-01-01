//! The Market page: what is for sale on DreamWeave's market, read from its website, and the
//! player's own side (their mule to sell from, their listings and their deals) read with
//! `/market`. Buying, listing and taking down each ask first, then send the player's own
//! `/market` command ([`market`]).

use super::{scroll_room, titled, Mark, Page, Styles, GOLD, GREEN};
use crate::art::AcArt;
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter};
use crate::ui::panels::dreamweave::market::{
    self, kind_name, thousands, Buy, Confirm, Entry, Listing, Sale, Source, KINDS, SORTS, VIEWS,
};
use crate::ui::panels::dreamweave::{mule, DreamWeave};
use crate::ui::quiet::Ask;

/// The page's text boxes.
pub const SEARCH_FIELD: u32 = 0x0D57_0010;
pub const COUNT_FIELD: u32 = 0x0D57_0011;
pub const PRICE_FIELD: u32 = 0x0D57_0012;
pub const SELL_COUNT_FIELD: u32 = 0x0D57_0013;

const RED: u32 = 0xFFE8_8A7A;

/// The question before `c` goes: its title, its words and its yes.
#[must_use]
pub fn question(c: &Confirm) -> (&'static str, String, &'static str) {
    match c {
        Confirm::Buy(b) if b.price == 0 => (
            "Buy",
            format!(
                "Claim {} {} from {} at no cost? The item will be added to your mule.",
                b.count, b.name, b.seller
            ),
            "Claim",
        ),
        Confirm::Buy(b) => (
            "Buy",
            format!(
                "Buy {} {} from {} for {} trade notes ({} each)? Payment will be deducted from your bank in pyreals. The item will be added to your mule.",
                b.count,
                b.name,
                b.seller,
                thousands(b.price * u64::from(b.count)),
                thousands(b.price)
            ),
            "Buy",
        ),
        Confirm::Sell(s) => {
            let count = s.count.unwrap_or(s.entry.count);
            (
                "Sell",
                format!(
                    "List {count} {} for {} trade notes each? The item remains in your mule until sold. Proceeds go to your bank.",
                    s.name,
                    thousands(s.price)
                ),
                "List for Sale",
            )
        }
        Confirm::TakeDown(m) => (
            "Remove Listing",
            format!(
                "Remove the listing for {} {}? The item will remain in your mule.",
                m.count, m.name
            ),
            "Remove Listing",
        ),
    }
}

/// Which of the mule's kept items each `/market vault` entry is, by name (or its plural), an item
/// of the same count first; each item is taken once.
#[must_use]
pub fn stored_for(entries: &[Entry], items: &[mule::Stored]) -> Vec<Option<usize>> {
    let mut used = vec![false; items.len()];
    // An unnamed stack is named by its weenie class.
    let named = |e: &Entry, it: &mule::Stored| match market::unnamed(&e.name) {
        Some(wcid) => it.wcid == wcid,
        None => {
            it.name.eq_ignore_ascii_case(&e.name) || it.plural_name.eq_ignore_ascii_case(&e.name)
        }
    };
    entries
        .iter()
        .map(|e| {
            let free = |j: &usize| !used[*j] && named(e, &items[*j]);
            let j = (0..items.len())
                .filter(free)
                .find(|j| items[*j].count.max(1) == e.count.max(1))
                .or_else(|| (0..items.len()).find(free))?;
            used[j] = true;
            Some(j)
        })
        .collect()
}

/// A kept item of the mule as an item tile composes it.
fn stored_item(it: &mule::Stored) -> crate::ui::game::Item {
    crate::ui::game::Item {
        id: pyreal_primitives::ObjectId(it.id),
        name: it.name.clone(),
        ac_icon: it.icon,
        decoration: it
            .icon
            .map(|icon| pyreal_client_contract::view::SlotDecoration {
                icon_id: icon,
                obj_type: it.obj_type,
                ..pyreal_client_contract::view::SlotDecoration::default()
            }),
        ..crate::ui::game::Item::default()
    }
}

/// A whole number typed in a box, when it is one.
fn typed(text: &str) -> Option<u64> {
    let t: String = text.chars().filter(|c| *c != ',').collect();
    t.trim().parse().ok()
}

impl DreamWeave {
    /// The Market page or one of its views shown: what it shows is read.
    pub fn market_shown(&mut self) {
        self.market.shown_pending = true;
        match self.market.view {
            1 => self.want(Ask::MarketVault),
            2 => self.want(Ask::MarketMine),
            3 => self.want(Ask::MarketHistory),
            _ => {}
        }
    }

    /// Each frame at `now`: what the market's answers left to read is asked for.
    pub fn market_step(&mut self, now: f64) {
        let m = &mut self.market;
        let search = m.game_search.is_some();
        let more = m.mine_next.is_some();
        let mine = std::mem::take(&mut m.stale_mine) && (m.mine.is_some() || m.view == 2);
        let vault =
            std::mem::take(&mut m.stale_vault) && (m.vault.is_some() || m.selling.is_some());
        if search {
            self.want(Ask::MarketSearch);
        }
        if more || mine {
            self.want(Ask::MarketMine);
        }
        if vault || self.market.vault_due(now) {
            self.want(Ask::MarketVault);
        }
    }

    /// The player said yes to `c`.
    pub fn market_confirmed(&mut self, c: Confirm) {
        match c {
            Confirm::Buy(b) => self.market.buy(b),
            Confirm::Sell(s) => self.market.sell(s),
            Confirm::TakeDown(m) => {
                self.market.say(format!("/market delist {}", m.id));
                self.market.said = Some((format!("Removing listing {}.", m.name), false));
            }
        }
    }

    fn market_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        key: &str,
        label: &str,
        enabled: bool,
    ) -> bool {
        self.market.controls.push((key.to_owned(), r));
        kit::button(p, ctx, r, label, enabled)
    }

    pub(super) fn market_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        self.market.controls.clear();
        titled(p, &st.head, r.x, r.y, Mark::Piece("icon.bag"), "The Market");
        let mut head = Vec::new();
        if let Some(n) = self.market.browse.as_ref().and_then(|b| b.total) {
            let s = if n == 1 { "" } else { "s" };
            head.push(format!("{} listing{s} for sale", thousands(u64::from(n))));
        }
        match market::banked(&self.bank.balances) {
            Some(v) => head.push(format!("Bank balance equivalent to {v} trade notes")),
            None if self.bank.balances.is_empty() => {}
            None => {}
        }
        let line = if head.is_empty() {
            "Prices are shown in trade notes. Purchases and sales use the pyreals in your bank."
                .to_owned()
        } else {
            format!("{}.", head.join("  \u{b7}  "))
        };
        p.text(&st.dim, r.x + 24.0 * k, r.y + 22.0 * k, &line);
        let tabs = Rect::new(r.x, r.y + 44.0 * k, r.w, 24.0 * k);
        let said_h = 20.0 * k;
        let page = Rect::new(r.x, tabs.bottom(), r.w, r.bottom() - tabs.bottom() - said_h);
        let before = self.market.view;
        kit::inner_tabs_on(p, ctx, tabs, page, &VIEWS, &mut self.market.view);
        if self.market.view != before {
            self.market.open_list = None;
            self.market_shown();
        }
        let body = Rect::new(r.x, page.y + 10.0 * k, r.w, page.h - 10.0 * k);
        match self.market.view {
            0 => self.sale_view(p, ctx, body, pg, st),
            1 => self.sell_view(p, ctx, body, pg, st),
            2 => self.listings_view(p, ctx, body, pg, st),
            _ => self.history_view(p, ctx, body, st),
        }
        if let Some((text, refused)) = &self.market.said {
            let mut s = st.dim;
            s.colour = if *refused { RED } else { GREEN };
            let at = Rect::new(r.x, r.bottom() - said_h + 4.0 * k, r.w, 16.0 * k);
            let shown = p.fit(&s, text, at.w);
            p.text_in(&s, at, Align::Left, &shown);
        }
    }

    /// The rows for sale, with the search, kind and order over them and the chosen one's Buy
    /// under them.
    fn sale_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        let now = pg.now;
        if std::mem::take(&mut self.market.shown_pending) {
            self.market.read(now, false);
        }
        self.market.follow_query(now);
        let h = 24.0 * k;
        let gap = 8.0 * k;
        let refresh = Rect::new(r.right() - 84.0 * k, r.y, 84.0 * k, h);
        let search_b = Rect::new(refresh.x - gap - 80.0 * k, r.y, 80.0 * k, h);
        let sort_r = Rect::new(search_b.x - gap - 130.0 * k, r.y, 130.0 * k, h);
        let kind_r = Rect::new(sort_r.x - gap - 150.0 * k, r.y, 150.0 * k, h);
        let box_r = Rect::new(r.x, r.y, kind_r.x - gap - r.x, h);
        // An open list stands over what is under it.
        let lists = [(kind_r, KINDS.len()), (sort_r, SORTS.len())];
        let occluders = ctx.input.occluders.len();
        if let Some(i) = self.market.open_list {
            let (anchor, n) = lists[i];
            if kit::dropdown_dismissed(p, ctx, anchor, n) {
                self.market.open_list = None;
            } else {
                ctx.input
                    .occluders
                    .push(kit::dropdown_list_rect(p, anchor, n));
            }
        }
        let entered = kit::text_box(
            p,
            ctx,
            box_r,
            &mut self.market.search_text,
            pg.typing,
            SEARCH_FIELD,
        );
        if self.market.search_text.is_empty() {
            let mut ph = st.dim;
            ph.colour = 0xFF6C_6557;
            let at = Rect::new(box_r.x + 8.0 * k, box_r.y, box_r.w, box_r.h);
            p.text_in(&ph, at, Align::Left, "Name, Spell, Set or Mod");
        }
        self.market.controls.push(("Kind".to_owned(), kind_r));
        let kind = KINDS[self.market.kind].0;
        if kit::dropdown_box(p, ctx, kind_r, kind, self.market.open_list == Some(0), true) {
            self.market.open_list = (self.market.open_list != Some(0)).then_some(0);
            self.market.list_top = 0;
        }
        self.market.controls.push(("Sort".to_owned(), sort_r));
        let sort = SORTS[self.market.sort];
        if kit::dropdown_box(p, ctx, sort_r, sort, self.market.open_list == Some(1), true) {
            self.market.open_list = (self.market.open_list != Some(1)).then_some(1);
            self.market.list_top = 0;
        }
        if self.market_button(p, ctx, search_b, "Search", "Search", true) || entered {
            self.market.search();
            self.market.chosen = None;
        }
        let busy = self.market.browsing() || self.reading(Ask::MarketSearch);
        if self.market_button(p, ctx, refresh, "Refresh", "Refresh", !busy) {
            self.market.search();
            self.market.read(now, true);
        }
        if ctx.over(&refresh) {
            let tip = vec!["Refresh listings from the DreamWeave market website.".to_owned()];
            self.tip = Some(("Refresh".to_owned(), tip));
        }
        // The list, and the chosen listing's bar under it.
        let bar_h = 34.0 * k;
        // Room for Show More under the list, while the website has more.
        let more = self
            .market
            .browse
            .as_ref()
            .is_some_and(|b| b.next.is_some());
        let note_h = if more { 28.0 } else { 18.0 } * k;
        let list = Rect::new(
            r.x,
            r.y + h + gap,
            r.w,
            r.h - h - gap - bar_h - note_h - gap,
        );
        kit::well(p, list);
        let rows = self.market.shown();
        let game = self
            .market
            .browse
            .as_ref()
            .is_some_and(|b| b.source == Source::Game);
        if rows.is_empty() {
            let note = if busy {
                None
            } else if let Some(e) = &self.market.site_error {
                Some(if self.market.query_text.is_empty() {
                    format!("{e} Search by name to use the in-game market search.")
                } else {
                    e.clone()
                })
            } else if self.market.browse.is_some() {
                Some("No listings match your search.".to_owned())
            } else {
                Some("Market listings appear here.".to_owned())
            };
            match note {
                Some(n) => {
                    p.text_in(&st.dim, list, Align::Centre, &n);
                }
                None => {
                    let tip = "Loading market listings".to_owned();
                    self.busy_at(p, ctx, &st.dim, list, Align::Centre, "Reading", tip);
                }
            }
        } else {
            self.sale_rows(p, ctx, list, &rows, now, st);
        }
        // What the list shows, under it.
        let note_at = Rect::new(r.x, list.bottom() + 3.0 * k, r.w, note_h - 4.0 * k);
        if more {
            let w = 104.0 * k;
            let b = Rect::new(r.right() - w, note_at.y, w, note_at.h);
            let ready = self.market.more_ready(now);
            if self.market_button(p, ctx, b, "Show More", "Show More", ready) {
                self.market.read_more(now);
            }
        }
        let note = match (&self.market.browse, game) {
            (_, true) => Some(
                "The market website is unavailable. The in-game search displays the 20 lowest-priced matches."
                    .to_owned(),
            ),
            (Some(b), _) => b.total.filter(|t| *t as usize > b.rows.len()).map(|t| {
                if more {
                    return format!(
                        "Matches: {}. Showing the first {}.",
                        thousands(u64::from(t)),
                        b.rows.len()
                    );
                }
                format!(
                    "Matches: {}. Showing the first {}. Narrow the results by name or category.",
                    thousands(u64::from(t)),
                    b.rows.len()
                )
            }),
            _ => None,
        };
        if let Some(n) = note {
            p.text_in(&st.dim, note_at, Align::Left, &n);
        } else if busy && !rows.is_empty() {
            let tip = "Loading market listings".to_owned();
            self.busy_at(p, ctx, &st.dim, note_at, Align::Left, "Reading", tip);
        }
        let bar = Rect::new(r.x, r.bottom() - bar_h, r.w, bar_h);
        self.buy_bar(p, ctx, bar, pg, st);
        // The open list, over everything, and no longer standing over itself.
        ctx.input.occluders.truncate(occluders);
        if let Some(i) = self.market.open_list {
            let anchor = lists[i].0;
            let names: Vec<&str> = if i == 0 {
                KINDS.iter().map(|(n, _)| *n).collect()
            } else {
                SORTS.to_vec()
            };
            let at = if i == 0 {
                self.market.kind
            } else {
                self.market.sort
            };
            if let Some(c) =
                kit::dropdown_list(p, ctx, anchor, &names, at, &mut self.market.list_top)
            {
                if i == 0 {
                    self.market.kind = c;
                } else {
                    self.market.sort = c;
                }
                self.market.open_list = None;
                self.market.chosen = None;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sale_rows(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        list: Rect,
        rows: &[Listing],
        now: f64,
        st: &Styles,
    ) {
        let k = p.scale;
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        let row_h = 26.0 * k;
        let head_h = 18.0 * k;
        let area = Rect::new(inner.x, inner.y + head_h, inner.w, inner.h - head_h);
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.market.scroll);
        let bar = scroll_room(p, area, content);
        // The columns, from the right.
        let right = area.right() - bar - 6.0 * k;
        let seller_w = 120.0 * k;
        let price_w = 70.0 * k;
        let count_w = 44.0 * k;
        let level_w = 44.0 * k;
        let kind_w = 130.0 * k;
        let seller_x = right - seller_w;
        let price_x = seller_x - 10.0 * k - price_w;
        let count_x = price_x - 8.0 * k - count_w;
        let level_x = count_x - 8.0 * k - level_w;
        let kind_x = level_x - 10.0 * k - kind_w;
        let name_x = area.x + 34.0 * k;
        let mut heads = st.dim;
        heads.colour = GOLD;
        let hy = inner.y + 1.0 * k;
        let col = |x: f32, w: f32| Rect::new(x, hy, w, 14.0 * k);
        p.text_in(&heads, col(name_x, kind_x - name_x), Align::Left, "Item");
        p.text_in(&heads, col(kind_x, kind_w), Align::Left, "Kind");
        p.text_in(&heads, col(level_x, level_w), Align::Right, "Level");
        p.text_in(&heads, col(count_x, count_w), Align::Right, "Left");
        p.text_in(&heads, col(price_x, price_w), Align::Right, "Price");
        p.text_in(&heads, col(seller_x, seller_w), Align::Left, "Seller");
        let mut over = None;
        p.list.push_clip(area);
        for (i, l) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = area.y - offset + row_h * i as f32;
            if y + row_h < area.y || y > area.bottom() {
                continue;
            }
            let rr = Rect::new(area.x, y, area.w - bar, row_h);
            let chosen = self.market.chosen == Some(l.id);
            kit::list_highlight(p, rr, chosen || ctx.input.hover(&rr));
            self.market.controls.push((format!("Listing {}", l.id), rr));
            let icon_r = Rect::new(area.x + 4.0 * k, y + 2.0 * k, 22.0 * k, 22.0 * k);
            if let Some(icon) = p.art.ac_item(&l.item()) {
                p.sprite(&icon, icon_r, 0xFFFF_FFFF);
            }
            let ty = y + 5.0 * k;
            let cell = |x: f32, w: f32| Rect::new(x, ty, w, 16.0 * k);
            let name = p.fit(&st.text, &l.name, kind_x - name_x - 8.0 * k);
            p.text(&st.text, name_x, ty, &name);
            let kind = match (l.kind.as_str(), l.material.as_str()) {
                ("", _) => String::new(),
                (k, "") => kind_name(k),
                (k, m) => format!("{}, {}", kind_name(k), market::spaced(m)),
            };
            let kind = p.fit(&st.dim, &kind, kind_w);
            p.text_in(&st.dim, cell(kind_x, kind_w), Align::Left, &kind);
            if let Some(lv) = l.level {
                p.text_in(
                    &st.dim,
                    cell(level_x, level_w),
                    Align::Right,
                    &lv.to_string(),
                );
            }
            p.text_in(
                &st.dim,
                cell(count_x, count_w),
                Align::Right,
                &thousands(u64::from(l.count)),
            );
            let mut gold = st.text;
            gold.colour = GOLD;
            p.text_in(
                &gold,
                cell(price_x, price_w),
                Align::Right,
                &if l.price == 0 {
                    "Free".to_owned()
                } else {
                    thousands(l.price)
                },
            );
            let seller = p.fit(&st.dim, &l.seller, seller_w);
            p.text_in(&st.dim, cell(seller_x, seller_w), Align::Left, &seller);
            if ctx.input.hover(&rr) && ctx.input.hover(&area) {
                over = Some(l.clone());
            }
            if ctx.input.clicked(&rr) && ctx.over(&area) {
                self.market.chosen = Some(l.id);
                self.market.buy_count = "1".to_owned();
            }
        }
        p.list.pop_clip();
        self.listing_tip(over.as_ref(), now);
    }

    /// The details of the listing the pointer rests on: the website's page as an item's details
    /// once read, else what the row says.
    fn listing_tip(&mut self, over: Option<&Listing>, now: f64) {
        let game = self
            .market
            .browse
            .as_ref()
            .is_some_and(|b| b.source == Source::Game);
        self.market
            .rest_on(over.filter(|_| !game).map(|l| l.id), now);
        let Some(l) = over else {
            return;
        };
        if self.market.details.contains_key(&l.id) {
            self.market.hovered = Some(l.id);
            return;
        }
        let mut tip = vec![
            format!(
                "{} trade notes each. Available: {}. Seller: {}.",
                thousands(l.price),
                thousands(u64::from(l.count)),
                l.seller
            ),
            format!("Listing {}.", l.id),
        ];
        if game {
            tip.push("Item details are unavailable through the in-game search.".to_owned());
        } else if self.market.detail_failed(l.id) {
            tip.push("Item details could not be retrieved from the market website.".to_owned());
        } else {
            tip.push("Loading item details...".to_owned());
        }
        self.tip = Some((l.name.clone(), tip));
    }

    /// The chosen listing, how many to buy and Buy.
    fn buy_bar(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        bar: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        kit::card(p, bar);
        let Some(l) = self.market.chosen_listing().cloned() else {
            let at = Rect::new(bar.x + 12.0 * k, bar.y, bar.w - 24.0 * k, bar.h);
            p.text_in(
                &st.dim,
                at,
                Align::Left,
                "Select a listing to purchase an item.",
            );
            return;
        };
        let h = 24.0 * k;
        let y = bar.y + (bar.h - h) / 2.0;
        let buy_r = Rect::new(bar.right() - 96.0 * k - 6.0 * k, y, 96.0 * k, h);
        let count_r = Rect::new(buy_r.x - 8.0 * k - 56.0 * k, y, 56.0 * k, h);
        let label_w = 76.0 * k;
        let label_r = Rect::new(count_r.x - 6.0 * k - label_w, y, label_w, h);
        if l.count > 1 {
            kit::text_box(
                p,
                ctx,
                count_r,
                &mut self.market.buy_count,
                pg.typing,
                COUNT_FIELD,
            );
            p.text_in(&st.dim, label_r, Align::Right, "Quantity");
        }
        let count = if l.count > 1 {
            typed(&self.market.buy_count)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=l.count).contains(n))
        } else {
            Some(1)
        };
        let words = match count {
            Some(n) => format!(
                "{}: {} trade notes for {n}, from {}",
                l.name,
                thousands(l.price * u64::from(n)),
                l.seller
            ),
            None => format!("{}: Enter a quantity from 1 to {}", l.name, l.count),
        };
        let text_w = label_r.x - bar.x - 18.0 * k;
        let shown = p.fit(&st.text, &words, text_w);
        p.text_in(
            &st.text,
            Rect::new(bar.x + 12.0 * k, y, text_w, h),
            Align::Left,
            &shown,
        );
        let can = count.is_some() && !self.market.checking() && self.market.queue.is_empty();
        if self.market_button(p, ctx, buy_r, "Buy", "Buy", can) {
            if let Some(n) = count {
                let buy = Buy {
                    id: l.id,
                    count: n,
                    name: l.name.clone(),
                    price: l.price,
                    seller: l.seller.clone(),
                };
                self.market.confirm = Some(Confirm::Buy(buy));
            }
        }
        if ctx.over(&buy_r) {
            let tip = vec![
                "Confirm the purchase before payment. Pyreal checks the price again and cancels the purchase if it has changed.".to_owned(),
            ];
            self.tip = Some(("Buy".to_owned(), tip));
        }
    }

    /// The account's mule numbered for selling, and the chosen entry's price and Sell.
    fn sell_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        self.market.shown_pending = false;
        let side_w = 250.0 * k;
        let list = Rect::new(r.x, r.y, r.w - side_w - 10.0 * k, r.h);
        let side = Rect::new(list.right() + 10.0 * k, r.y, side_w, r.h);
        kit::well(p, list);
        let reading = self.reading(Ask::MarketVault);
        let Some(entries) = self.market.vault.clone() else {
            if reading {
                let tip = "Loading your mule's inventory".to_owned();
                self.busy_at(p, ctx, &st.dim, list, Align::Centre, "Reading", tip);
            } else {
                p.text_in(
                    &st.dim,
                    list,
                    Align::Centre,
                    "Your mule's inventory appears here.",
                );
            }
            self.sell_side(p, ctx, side, pg, st, None);
            return;
        };
        if entries.is_empty() {
            p.text_in(
                &st.dim,
                list,
                Align::Centre,
                "Your mule has no items available for sale.",
            );
        }
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        let row_h = 26.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * entries.len() as f32;
        let offset = kit::scroll(p, ctx, inner, content, &mut self.market.scroll);
        let bar = scroll_room(p, inner, content);
        // Each entry as the mule's own item, for its picture and its assessment.
        let stored = self.mule.items.clone().unwrap_or_default();
        let matched = stored_for(&entries, &stored);
        let mut over = None;
        p.list.push_clip(inner);
        for (i, e) in entries.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = inner.y - offset + row_h * i as f32;
            if y + row_h < inner.y || y > inner.bottom() {
                continue;
            }
            let rr = Rect::new(inner.x, y, inner.w - bar, row_h);
            let chosen = self.market.sell_chosen == Some(e.number);
            kit::list_highlight(p, rr, chosen || ctx.input.hover(&rr));
            self.market
                .controls
                .push((format!("Entry {}", e.number), rr));
            let it = matched[i].and_then(|j| stored.get(j));
            let icon_r = Rect::new(rr.x + 4.0 * k, y + 2.0 * k, 22.0 * k, 22.0 * k);
            if let Some(icon) = it.and_then(|it| p.art.ac_item(&stored_item(it))) {
                p.sprite(&icon, icon_r, 0xFFFF_FFFF);
            }
            let ty = Rect::new(
                icon_r.right() + 8.0 * k,
                y + 5.0 * k,
                rr.right() - icon_r.right() - 16.0 * k,
                16.0 * k,
            );
            if ctx.input.hover(&rr) && ctx.input.hover(&inner) {
                let mut e = e.clone();
                if let Some(it) = it {
                    e.name.clone_from(&it.name);
                }
                over = Some((e, it.map(|it| it.id)));
            }
            let tail = e.listed.map_or_else(String::new, |(_, c, price)| {
                format!("listed, {c} at {} each", thousands(price))
            });
            let count = if e.count > 1 {
                format!("{}  ", thousands(u64::from(e.count)))
            } else {
                String::new()
            };
            let mut s = st.text;
            if e.listed.is_some() {
                s = st.dim;
            }
            let tail_w = if tail.is_empty() {
                0.0
            } else {
                p.measure(&st.dim, &tail) + 12.0 * k
            };
            let shown = it.map_or(e.name.as_str(), |it| it.name.as_str());
            let name = p.fit(&s, &format!("{count}{shown}"), ty.w - tail_w);
            p.text_in(&s, ty, Align::Left, &name);
            if !tail.is_empty() {
                let mut g = st.dim;
                g.colour = GOLD;
                p.text_in(&g, ty, Align::Right, &tail);
            }
            if ctx.input.clicked(&rr) && ctx.over(&inner) && e.listed.is_none() {
                self.market.sell_chosen = Some(e.number);
                self.market.sell_count_text.clear();
            }
        }
        p.list.pop_clip();
        // The entry the pointer rests on shows as the mule's item does on the Mule page.
        if let Some((e, id)) = over {
            match id.filter(|id| self.mule.detail(*id).is_some()) {
                Some(id) => self.mule.hovered = Some(id),
                None => {
                    let note = if id.is_some() {
                        "Not assessed yet. Open your mule and it is assessed."
                    } else {
                        "Open your mule to display item icons and details."
                    };
                    let title = if e.count > 1 {
                        format!("{} {}", thousands(u64::from(e.count)), e.name)
                    } else {
                        e.name.clone()
                    };
                    self.tip = Some((title, vec![note.to_owned()]));
                }
            }
        }
        let chosen = self.market.sell_chosen.and_then(|n| {
            let i = entries.iter().position(|e| e.number == n)?;
            let shown = matched[i]
                .and_then(|j| stored.get(j))
                .map_or_else(|| entries[i].name.clone(), |it| it.name.clone());
            Some((entries[i].clone(), shown))
        });
        self.sell_side(p, ctx, side, pg, st, chosen);
    }

    #[allow(clippy::too_many_arguments)]
    fn sell_side(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        side: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        chosen: Option<(Entry, String)>,
    ) {
        let k = p.scale;
        kit::card(p, side);
        let x = side.x + 12.0 * k;
        let w = side.w - 24.0 * k;
        let mut y = side.y + 10.0 * k;
        let reading = self.reading(Ask::MarketVault);
        let again = Rect::new(x, side.bottom() - 34.0 * k, w, 24.0 * k);
        if self.market_button(p, ctx, again, "Read Again", "Read Again", !reading) {
            self.want(Ask::MarketVault);
        }
        let Some((e, shown)) = chosen else {
            for line in p.wrap(
                &st.dim,
                "Select an item from your mule to list it for sale. If the inventory is unavailable, summon your mule first.",
                w,
            ) {
                p.text(&st.dim, x, y, &line);
                y += 15.0 * k;
            }
            return;
        };
        p.text(&st.card, x, y, &p.fit(&st.card, &shown, w));
        y += 22.0 * k;
        p.text(
            &st.dim,
            x,
            y,
            &format!("{} in your mule", thousands(u64::from(e.count))),
        );
        y += 24.0 * k;
        let label_w = 90.0 * k;
        let field = Rect::new(x + label_w, y, w - label_w, 24.0 * k);
        p.text_in(
            &st.dim,
            Rect::new(x, y, label_w, 24.0 * k),
            Align::Left,
            "Unit Price",
        );
        kit::text_box(
            p,
            ctx,
            field,
            &mut self.market.price_text,
            pg.typing,
            PRICE_FIELD,
        );
        y += 30.0 * k;
        if e.count > 1 {
            let field = Rect::new(x + label_w, y, w - label_w, 24.0 * k);
            p.text_in(
                &st.dim,
                Rect::new(x, y, label_w, 24.0 * k),
                Align::Left,
                "Quantity",
            );
            kit::text_box(
                p,
                ctx,
                field,
                &mut self.market.sell_count_text,
                pg.typing,
                SELL_COUNT_FIELD,
            );
            if self.market.sell_count_text.is_empty() {
                let mut ph = st.dim;
                ph.colour = 0xFF6C_6557;
                let at = Rect::new(field.x + 8.0 * k, field.y, field.w, field.h);
                p.text_in(&ph, at, Align::Left, "All");
            }
            y += 30.0 * k;
        }
        let price = typed(&self.market.price_text).filter(|p| *p >= 1);
        let count = if self.market.sell_count_text.trim().is_empty() {
            Some(None)
        } else {
            typed(&self.market.sell_count_text)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=e.count).contains(n))
                .map(Some)
        };
        let list_r = Rect::new(x, y, w, 26.0 * k);
        let can = price.is_some() && count.is_some() && self.market.selling.is_none();
        if self.market_button(p, ctx, list_r, "List for Sale", "List for Sale", can) {
            if let (Some(price), Some(count)) = (price, count) {
                self.market.confirm = Some(Confirm::Sell(Sale {
                    name: shown.clone(),
                    entry: e.clone(),
                    price,
                    count,
                }));
            }
        }
        y += 34.0 * k;
        let note = "Enter a whole number of trade notes. Pyreal verifies the item in your mule before listing it.";
        for line in p.wrap(&st.dim, note, w) {
            if y + 15.0 * k > again.y {
                break;
            }
            p.text(&st.dim, x, y, &line);
            y += 15.0 * k;
        }
    }

    /// The player's listings, each with Take Down.
    fn listings_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        self.market.shown_pending = false;
        let reading = self.reading(Ask::MarketMine);
        let head = Rect::new(r.x, r.y, r.w, 24.0 * k);
        let again = Rect::new(r.right() - 110.0 * k, r.y, 110.0 * k, 24.0 * k);
        if self.market_button(p, ctx, again, "Read Again", "Read Again", !reading) {
            self.want(Ask::MarketMine);
        }
        if let Some(m) = &self.market.mine {
            let limit = m
                .limit
                .map_or_else(String::new, |l| format!(" of {}", thousands(u64::from(l))));
            let s = if m.active == 1 { "" } else { "s" };
            let t = format!(
                "{}{limit} active listing{s}",
                thousands(u64::from(m.active))
            );
            p.text_in(&st.text, head, Align::Left, &t);
        }
        let list = Rect::new(r.x, head.bottom() + 8.0 * k, r.w, r.h - head.h - 8.0 * k);
        kit::well(p, list);
        let Some(mine) = self.market.mine.clone() else {
            if reading {
                let tip = "Loading your listings".to_owned();
                self.busy_at(p, ctx, &st.dim, list, Align::Centre, "Reading", tip);
            } else {
                p.text_in(
                    &st.dim,
                    list,
                    Align::Centre,
                    "Your active listings appear here.",
                );
            }
            return;
        };
        if mine.rows.is_empty() {
            p.text_in(&st.dim, list, Align::Centre, "No active listings.");
            return;
        }
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        let row_h = 28.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * mine.rows.len() as f32;
        let offset = kit::scroll(p, ctx, inner, content, &mut self.market.scroll);
        let bar = scroll_room(p, inner, content);
        let mut over = None;
        p.list.push_clip(inner);
        for (i, m) in mine.rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = inner.y - offset + row_h * i as f32;
            if y + row_h < inner.y || y > inner.bottom() {
                continue;
            }
            let rr = Rect::new(inner.x, y, inner.w - bar, row_h);
            kit::list_highlight(p, rr, ctx.input.hover(&rr));
            let b = Rect::new(
                rr.right() - 100.0 * k - 4.0 * k,
                y + 2.0 * k,
                100.0 * k,
                24.0 * k,
            );
            let price_r = Rect::new(b.x - 190.0 * k, y + 6.0 * k, 180.0 * k, 16.0 * k);
            let mut g = st.text;
            g.colour = GOLD;
            p.text_in(
                &g,
                price_r,
                Align::Right,
                &format!("{} trade notes each", thousands(m.price)),
            );
            let count = if m.count > 1 {
                format!("{}  ", m.count)
            } else {
                String::new()
            };
            let name = p.fit(
                &st.text,
                &format!("{count}{}", m.name),
                price_r.x - rr.x - 16.0 * k,
            );
            p.text(&st.text, rr.x + 8.0 * k, y + 6.0 * k, &name);
            let in_list = ctx.input.hover(&inner);
            let key = format!("Take Down {}", m.id);
            let can = self.market.queue.is_empty();
            if self.market_button(p, ctx, b, &key, "Remove Listing", can) && in_list {
                self.market.confirm = Some(Confirm::TakeDown(m.clone()));
            }
            if ctx.input.hover(&rr) && in_list && !ctx.input.hover(&b) {
                over = Some(Listing {
                    id: m.id,
                    name: m.name.clone(),
                    count: m.count,
                    price: m.price,
                    seller: pg.state.name.clone(),
                    ..Listing::default()
                });
            }
        }
        p.list.pop_clip();
        self.market.rest_on(over.as_ref().map(|l| l.id), pg.now);
        if let Some(l) = over {
            if self.market.details.contains_key(&l.id) {
                self.market.hovered = Some(l.id);
            } else {
                let tip = vec![format!("Listing {}.", l.id)];
                self.tip = Some((l.name, tip));
            }
        }
    }

    /// The player's last deals.
    fn history_view(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, st: &Styles) {
        let k = p.scale;
        self.market.shown_pending = false;
        let reading = self.reading(Ask::MarketHistory);
        let again = Rect::new(r.right() - 110.0 * k, r.y, 110.0 * k, 24.0 * k);
        if self.market_button(p, ctx, again, "Read Again", "Read Again", !reading) {
            self.want(Ask::MarketHistory);
        }
        p.text_in(
            &st.text,
            Rect::new(r.x, r.y, r.w - again.w, 24.0 * k),
            Align::Left,
            "Recent Transactions",
        );
        let list = Rect::new(r.x, r.y + 32.0 * k, r.w, r.h - 32.0 * k);
        kit::well(p, list);
        let Some(deals) = self.market.history.clone() else {
            if reading {
                let tip = "Loading your market history".to_owned();
                self.busy_at(p, ctx, &st.dim, list, Align::Centre, "Reading", tip);
            } else {
                p.text_in(
                    &st.dim,
                    list,
                    Align::Centre,
                    "Recent purchases and sales appear here.",
                );
            }
            return;
        };
        if deals.is_empty() {
            p.text_in(
                &st.dim,
                list,
                Align::Centre,
                "No purchases or sales recorded.",
            );
            return;
        }
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        let row_h = 22.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * deals.len() as f32;
        let offset = kit::scroll(p, ctx, inner, content, &mut self.market.scroll);
        let bar = scroll_room(p, inner, content);
        p.list.push_clip(inner);
        for (i, d) in deals.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = inner.y - offset + row_h * i as f32;
            if y + row_h < inner.y || y > inner.bottom() {
                continue;
            }
            let rr = Rect::new(
                inner.x + 8.0 * k,
                y + 3.0 * k,
                inner.w - bar - 16.0 * k,
                16.0 * k,
            );
            let when_w = 120.0 * k;
            p.text_in(
                &st.dim,
                Rect::new(rr.x, rr.y, when_w, rr.h),
                Align::Left,
                &d.when,
            );
            let (verb, way, colour) = if d.sold {
                ("Sold", "to", GREEN)
            } else {
                ("Bought", "from", GOLD)
            };
            let mut s = st.text;
            s.colour = colour;
            let total_w = 150.0 * k;
            let total = format!("{} trade notes", thousands(d.total));
            p.text_in(
                &s,
                Rect::new(rr.right() - total_w, rr.y, total_w, rr.h),
                Align::Right,
                &total,
            );
            let words = format!("{verb} {} {} {way} {}", d.count, d.name, d.other);
            let at = Rect::new(rr.x + when_w, rr.y, rr.w - when_w - total_w - 8.0 * k, rr.h);
            let words = p.fit(&st.text, &words, at.w);
            p.text_in(&st.text, at, Align::Left, &words);
        }
        p.list.pop_clip();
    }
}
