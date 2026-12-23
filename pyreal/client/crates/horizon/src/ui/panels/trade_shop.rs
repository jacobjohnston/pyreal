//! RynthSuite's Trade Shop window (RynthAi's `TradeShopWindow`): the shop's switch and what it is
//! doing, the sale waiting for Accept Sale, how it sells and Confirm Each Sale, the listings and
//! their prices, the payment it takes, its adverts and the last sales. Every change goes to the
//! run controller as a `/ra tradeshop` word, which keeps the settings.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::TradeShopView;
use super::Windows;
use crate::draw::Rect;
use crate::ui::input::vk;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The typed boxes' keyboard ids; a listing's price box adds its row's number.
const NEW_PRICE: u32 = 0x0C4A_A000;
const NEW_NAME: u32 = 0x0C4A_A001;
const NEW_TOLD: u32 = 0x0C4A_A002;
const NEW_HELD: u32 = 0x0C4A_A003;
const PER_KEY: u32 = 0x0C4A_A004;
const MINUTES: u32 = 0x0C4A_A005;
const PREFIX: u32 = 0x0C4A_A006;
const ROW_PRICE: u32 = 0x0C4A_A100;

/// The advert channels in the view's order, and each one's word.
pub const CHANNELS: [(&str, &str); 6] = [
    ("Trade", "trade"),
    ("General", "general"),
    ("LFG", "lfg"),
    ("Roleplay", "roleplay"),
    ("Society", "society"),
    ("Local", "local"),
];

/// The most listing rows shown before the list scrolls.
const ROWS_SHOWN: usize = 6;

/// The Trade Shop window's own state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TradeShopWindow {
    /// The kept values' boxes typed into: their ids, what they hold, and the value they were
    /// entered on.
    pub(super) typing: Vec<(u32, String, String)>,
    /// The new listing's boxes: price, name, what the buyer is told, who holds it.
    pub new_price: String,
    pub new_name: String,
    pub new_told: String,
    pub new_held: String,
    /// Confirm Each Sale was unticked, waiting for the second press.
    pub confirm_off_asked: bool,
    scroll: f32,
    /// The controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
}

impl TradeShopWindow {
    /// What the box `id` held while typed into, taken out.
    fn take_typing(&mut self, id: u32) -> Option<(String, String)> {
        let at = self.typing.iter().position(|(f, ..)| *f == id)?;
        let (_, text, was) = self.typing.swap_remove(at);
        Some((text, was))
    }
}

/// `text` broken into lines no wider than `w` in `style`.
fn wrapped(
    ui: &Ui<'_, '_, '_>,
    style: &pyreal_ui_kit::paint::TextStyle,
    w: f32,
    text: &str,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let tried = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && ui.measure(style, &tried) > w {
            lines.push(std::mem::take(&mut line));
            line = word.to_owned();
        } else {
            line = tried;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn pyreals(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

const fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn word(parts: &[&str]) -> Vec<String> {
    std::iter::once("tradeshop")
        .chain(parts.iter().copied())
        .map(str::to_owned)
        .collect()
}

impl Windows {
    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn trade_shop_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        panel: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.rynthai.state.prefs.size;
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        let words = self.trade_shop_body(&mut ui, panel);
        ui.flush_text();
        let (controls, _, tip) = ui.finish();
        self.trade_shop.controls = controls;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
        for w in words {
            let rest: Vec<&str> = w.iter().map(String::as_str).collect();
            self.automation_word(&rest);
        }
    }

    /// A box over `r` that shows `shown`, and while typed into what was typed: the text typed,
    /// on the frame it changes.
    fn shop_box(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        id: u32,
        shown: &str,
        entry: flat::Entry<'_>,
    ) -> Option<String> {
        let held = self.trade_shop.take_typing(id);
        let mut text = held.map_or_else(|| shown.to_owned(), |(text, _)| text);
        let before = text.clone();
        flat::entry(ui, name, r, &mut text, &mut self.typing_field, id, entry);
        if self.typing_field == id {
            self.trade_shop
                .typing
                .push((id, text.clone(), shown.to_owned()));
            return (text != before).then_some(text);
        }
        None
    }

    /// A box of figures over `r`: the text typed once the box is left or Enter pressed, so a price
    /// half typed is never asked of a buyer. Escape puts the old one back.
    fn shop_figures(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        id: u32,
        shown: &str,
        max: usize,
    ) -> Option<String> {
        // Another value under the box, as when a listing above it goes, drops what was typed.
        let held = self
            .trade_shop
            .take_typing(id)
            .filter(|(_, was)| was == shown);
        let typed = held.is_some();
        let mut text = held.map_or_else(|| shown.to_owned(), |(text, _)| text);
        let escaped = ui.ctx.input.keys.contains(&vk::ESCAPE);
        let entry = flat::Entry {
            max,
            ..flat::Entry::figures()
        };
        let entered = flat::entry(ui, name, r, &mut text, &mut self.typing_field, id, entry);
        if self.typing_field == id && !entered {
            self.trade_shop.typing.push((id, text, shown.to_owned()));
            return None;
        }
        if entered {
            self.typing_field = 0;
        }
        (typed && text != shown && !escaped).then_some(text)
    }

    /// One of the new listing's boxes, which keeps what is typed in it until Add.
    fn shop_new_box(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        id: u32,
        entry: flat::Entry<'_>,
    ) {
        let w = &mut self.trade_shop;
        let text = match id {
            NEW_PRICE => &mut w.new_price,
            NEW_NAME => &mut w.new_name,
            NEW_TOLD => &mut w.new_told,
            _ => &mut w.new_held,
        };
        flat::entry(ui, name, r, text, &mut self.typing_field, id, entry);
    }

    #[allow(clippy::too_many_lines)]
    fn trade_shop_body(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect) -> Vec<Vec<String>> {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let line_h = ui.px(flat::ROW_H);
        let (x, w) = (panel.x, panel.w);
        let mut words: Vec<Vec<String>> = Vec::new();
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let plain = ui.style(Face::Narrow11, t.text, 0.0);
        let warn = ui.style(Face::Narrow11, t.hi, 0.0);
        let Some(v): Option<TradeShopView> = self.automation.view.trade_shop.clone() else {
            ui.text(
                dim,
                x,
                panel.y,
                line_h,
                "Log in with a character to use Trade Shop.",
            );
            return words;
        };
        let mut y = panel.y;

        // The switch and what it is doing.
        let on_w = ui.px(110.0);
        let on_r = Rect::new(x, y, on_w, ctl);
        let refused = v.refused.as_deref().filter(|_| !v.on);
        let look = refused.map_or(Look::Plain, Look::Off);
        if let Some(on) = flat::check(ui, "shop on", on_r, "Enable Shop", v.on, look) {
            words.push(word(&[on_off(on)]));
        }
        if refused.is_none() && ui.ctx.over_quiet(&on_r) {
            ui.tip(
                "Enable Shop",
                &[
                    "Trade Shop responds to !list, !price and !buy by tell. It starts disabled at login and displays its settings in chat when enabled. It pauses while automation is running, AutoTrade is enabled or the character is outside peace mode.",
                ],
            );
        }
        ui.text(dim, on_r.right() + gap, y, ctl, &v.status);
        y += ctl + ui.px(2.0);
        if let Some(why) = &v.refused {
            ui.text(warn, x, y, line_h, why);
            y += line_h;
        }
        y += gap;

        // The sale waiting for the player.
        if let Some(sale) = &v.sale {
            y = flat::section(ui, x, y, w, "Sale Ready");
            ui.text(plain, x, y, line_h, &format!("Buyer: {}", sale.buyer));
            y += line_h;
            let item = format!(
                "Item: {}, for {} pyreals ({})",
                sale.item,
                pyreals(sale.price),
                sale.price_words
            );
            for l in wrapped(ui, &plain, w, &item) {
                ui.text(plain, x, y, line_h, &l);
                y += line_h;
            }
            for l in wrapped(ui, &plain, w, &format!("Paid: {}", sale.paid)) {
                ui.text(plain, x, y, line_h, &l);
                y += line_h;
            }
            if sale.text_listing {
                ui.text(
                    dim,
                    x,
                    y,
                    line_h,
                    "Deliver the item manually after the trade completes. This is a text listing.",
                );
                y += line_h;
            }
            let yes = Rect::new(x, y, ui.px(110.0), ctl);
            if flat::key_tip(
                ui,
                "accept sale",
                yes,
                "Accept Sale",
                Look::Lit,
                "Accept Sale\nVerify both sides of the trade again before accepting.",
            ) {
                words.push(word(&["accept"]));
            }
            let no = Rect::new(yes.right() + gap, y, ui.px(90.0), ctl);
            if flat::key_tip(
                ui,
                "decline sale",
                no,
                "Decline",
                Look::Danger,
                "Decline\nCancel the sale and close the trade window.",
            ) {
                words.push(word(&["decline"]));
            }
            y += ctl + gap;
        }

        // How it sells.
        y = flat::section(ui, x, y, w, "Selling");
        let seg = Rect::new(x, y, ui.px(300.0), ctl);
        let chosen = usize::from(v.text_listings);
        if let Some(i) = flat::segments(
            ui,
            "mode",
            seg,
            &["Items in My Packs", "Text Listings"],
            Some(chosen),
            None,
        ) {
            if i != chosen {
                words.push(word(&[if i == 0 { "mode1" } else { "mode2" }]));
            }
        }
        if ui.ctx.over_quiet(&seg) {
            ui.tip(
                "Selling",
                &[
                    "Items in My Packs: After !buy, the buyer opens a trade. The shop adds the item and verifies payment.",
                    "Text Listings: List an item held elsewhere. The shop verifies payment. You must approve the sale and deliver the item manually.",
                ],
            );
        }
        let cr = Rect::new(seg.right() + gap * 2.0, y, ui.px(160.0), ctl);
        if let Some(on) = flat::check(
            ui,
            "confirm each sale",
            cr,
            "Confirm Each Sale",
            v.confirm_each_sale,
            Look::Plain,
        ) {
            if on {
                self.trade_shop.confirm_off_asked = false;
                words.push(word(&["confirm", "on"]));
            } else {
                self.trade_shop.confirm_off_asked = true;
            }
        }
        if ui.ctx.over_quiet(&cr) {
            ui.tip(
                "Confirm Each Sale",
                &[
                    "When enabled, select Accept Sale or Decline for each sale. When disabled, the shop automatically accepts verified sales from your packs. Text listings always require approval. Both sides are verified again before acceptance.",
                ],
            );
        }
        y += ctl + ui.px(2.0);
        if v.confirm_each_sale && self.trade_shop.confirm_off_asked {
            let ask =
                "Disable Confirm Each Sale? The shop will automatically accept sales from your \
                       packs after verifying payment.";
            for l in wrapped(ui, &plain, w, ask) {
                ui.text(plain, x, y, line_h, &l);
                y += line_h;
            }
            let off = Rect::new(x, y, ui.px(110.0), ctl);
            if flat::key(
                ui,
                "confirm off yes",
                off,
                "Disable Confirmation",
                Look::Danger,
            ) {
                words.push(word(&["confirm", "off"]));
                self.trade_shop.confirm_off_asked = false;
            }
            let keep = Rect::new(off.right() + gap, y, ui.px(110.0), ctl);
            if flat::key(ui, "confirm off no", keep, "Keep Confirmation", Look::Plain) {
                self.trade_shop.confirm_off_asked = false;
            }
            y += ctl + gap;
        } else if !v.confirm_each_sale {
            self.trade_shop.confirm_off_asked = false;
            let note = if v.text_listings {
                "Confirm Each Sale is disabled. Text listings still require manual approval."
            } else {
                "Confirm Each Sale is disabled. The shop automatically accepts verified sales from your packs."
            };
            ui.text(warn, x, y, line_h, note);
            y += line_h + gap;
        }

        // The listings.
        y = flat::section(ui, x, y, w, "For Sale");
        let head = Rect::new(x, y, w, line_h);
        let on_x = x + ui.px(4.0);
        let item_x = on_x + ctl + gap;
        let gone_x = x + w - ctl - ui.px(flat::SCROLL_W + 4.0);
        let price_w = ui.px(96.0);
        let pays_x = x + w * 0.55;
        let price_x = pays_x - gap - price_w;
        flat::table_head(
            ui,
            head,
            &[
                ("Item", item_x),
                ("Price", price_x + ui.px(2.0)),
                ("Buyer Payment", pays_x),
            ],
        );
        y = head.bottom() + ui.px(2.0);
        let row_h = ui.px(26.0);
        if v.rows.is_empty() {
            let note = if v.text_listings {
                "No listings. Enter an item name and price, then select Add Listing."
            } else {
                "No listings. Select an inventory item, enter its price and select Add Selected Item."
            };
            for l in wrapped(ui, &dim, w, note) {
                ui.text(dim, x, y, line_h, &l);
                y += line_h;
            }
        } else {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rows.
            let area_h = row_h * v.rows.len().min(ROWS_SHOWN) as f32;
            let area = Rect::new(x, y, w, area_h);
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
            let content = row_h * v.rows.len() as f32;
            let mut scroll = self.trade_shop.scroll;
            let offset = flat::scroll(ui, "listings", area, content, &mut scroll);
            self.trade_shop.scroll = scroll;
            ui.flush_text();
            ui.p.list.push_clip(area);
            for (n, r) in v.rows.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
                let ry = area.y - offset + n as f32 * row_h;
                let band = Rect::new(x, ry, w - ui.px(flat::SCROLL_W + 4.0), row_h);
                if band.bottom() < area.y || band.y > area.bottom() {
                    ui.ctx.input.nav.note_hidden(band);
                    continue;
                }
                flat::table_row(ui, band, n, flat::RowMark::default());
                let cy = ry + (row_h - ctl) / 2.0;
                let number = (n + 1).to_string();
                if let Some(on) = flat::check(
                    ui,
                    &format!("sell {n}"),
                    Rect::new(on_x, cy, ctl, ctl),
                    "",
                    r.enabled,
                    Look::Plain,
                ) {
                    words.push(word(&["sell", &number, on_off(on)]));
                }
                let label = format!("#{number} {}", r.label);
                let clip = Rect::new(item_x, ry, (price_x - gap - item_x).max(0.0), row_h);
                ui.text_clipped(plain, item_x, ry, row_h, &label, clip);
                let pr = Rect::new(price_x, cy, price_w, ctl);
                let id = ROW_PRICE + u32::try_from(n).unwrap_or(0);
                if let Some(text) =
                    self.shop_figures(ui, &format!("price {n}"), pr, id, &r.price.to_string(), 12)
                {
                    let typed = text.trim().replace(',', "");
                    if typed.parse::<u64>().is_ok_and(|p| p > 0) {
                        words.push(word(&["price", &number, &typed]));
                    }
                }
                let pays = if r.held_by.is_empty() {
                    r.pays.clone()
                } else {
                    format!("{}, held by {}", r.pays, r.held_by)
                };
                let clip = Rect::new(pays_x, ry, (gone_x - gap - pays_x).max(0.0), row_h);
                ui.text_clipped(dim, pays_x, ry, row_h, &pays, clip);
                if ui.ctx.over_quiet(&clip) {
                    ui.tip_text(&pays);
                }
                if flat::icon_key(
                    ui,
                    &format!("remove {n}"),
                    Rect::new(gone_x, cy, ctl, ctl),
                    Glyph::X,
                    Look::Danger,
                    None,
                    "Remove\nRemove this listing from the shop.",
                ) {
                    words.push(word(&["remove", &number]));
                    self.trade_shop.typing.clear();
                    self.typing_field = 0;
                }
            }
            ui.flush_text();
            ui.p.list.pop_clip();
            y = area.bottom() + ui.px(2.0);
        }
        // A new listing.
        let price_r = Rect::new(x, y, ui.px(110.0), ctl);
        self.shop_new_box(
            ui,
            "new price",
            price_r,
            NEW_PRICE,
            flat::Entry {
                max: 12,
                hint: "price",
                ..flat::Entry::figures()
            },
        );
        let new_price = self.trade_shop.new_price.trim().replace(',', "");
        let priced = new_price.parse::<u64>().is_ok_and(|p| p > 0);
        if v.text_listings {
            let name_r = Rect::new(price_r.right() + gap, y, ui.px(200.0), ctl);
            self.shop_new_box(
                ui,
                "new name",
                name_r,
                NEW_NAME,
                flat::Entry {
                    max: 96,
                    hint: "name",
                    ..flat::Entry::words()
                },
            );
            let named = !self.trade_shop.new_name.trim().is_empty();
            let add_r = Rect::new(name_r.right() + gap, y, ui.px(110.0), ctl);
            let look = if priced && named {
                Look::Plain
            } else {
                Look::Off("Enter an item name and price first.")
            };
            let added = flat::key_tip(
                ui,
                "add listing",
                add_r,
                "Add Listing",
                look,
                "Add Listing\nCreate a text listing with the item name, price, character holding the item and message for the buyer after payment.",
            );
            y += ctl + ui.px(2.0);
            let told_r = Rect::new(x, y, ui.px(300.0), ctl);
            self.shop_new_box(
                ui,
                "new told",
                told_r,
                NEW_TOLD,
                flat::Entry {
                    max: 160,
                    hint: "Message after payment",
                    ..flat::Entry::words()
                },
            );
            let held_r = Rect::new(told_r.right() + gap, y, ui.px(150.0), ctl);
            self.shop_new_box(
                ui,
                "new held",
                held_r,
                NEW_HELD,
                flat::Entry {
                    max: 48,
                    hint: "Held by",
                    ..flat::Entry::words()
                },
            );
            if added {
                let n = (v.rows.len() + 1).to_string();
                let name = self.trade_shop.new_name.trim().to_owned();
                let mut add = vec!["add", new_price.as_str()];
                add.extend(name.split_whitespace());
                words.push(word(&add));
                let told = self.trade_shop.new_told.trim().to_owned();
                if !told.is_empty() {
                    let mut d = vec!["describe", n.as_str()];
                    d.extend(told.split_whitespace());
                    words.push(word(&d));
                }
                let held = self.trade_shop.new_held.trim().to_owned();
                if !held.is_empty() {
                    let mut h = vec!["heldby", n.as_str()];
                    h.extend(held.split_whitespace());
                    words.push(word(&h));
                }
                self.trade_shop.new_name.clear();
                self.trade_shop.new_told.clear();
                self.trade_shop.new_held.clear();
            }
        } else {
            let add_r = Rect::new(price_r.right() + gap, y, ui.px(140.0), ctl);
            let look = if priced {
                Look::Plain
            } else {
                Look::Off("Enter a price first.")
            };
            if flat::key_tip(
                ui,
                "add selected",
                add_r,
                "Add Selected Item",
                look,
                "Add Selected Item\nList the selected inventory item at the specified price.",
            ) {
                words.push(word(&["add", &new_price]));
            }
        }
        y += ctl + gap;

        // The payment it takes.
        y = flat::section(ui, x, y, w, "Accepted Payment Methods");
        let mut cx = x;
        for (name, label, on, what) in [
            ("take pyreals", "Pyreals", v.take_pyreals, "pyreals"),
            ("take notes", "Trade Notes", v.take_notes, "notes"),
            (
                "take keys",
                "Single-Use Legendary Keys",
                v.take_keys,
                "keys",
            ),
        ] {
            let cw = ui.px(if what == "keys" { 190.0 } else { 100.0 });
            if let Some(on) =
                flat::check(ui, name, Rect::new(cx, y, cw, ctl), label, on, Look::Plain)
            {
                words.push(word(&["take", what, on_off(on)]));
            }
            cx += cw + gap;
        }
        if v.take_keys {
            let kw = flat::label(ui, cx, y, ctl, "Pyreals per Key", t.dim);
            let kr = Rect::new(cx + kw + gap, y, ui.px(90.0), ctl);
            if let Some(text) = self.shop_figures(
                ui,
                "pyreals per key",
                kr,
                PER_KEY,
                &v.pyreals_per_key.to_string(),
                12,
            ) {
                let typed = text.trim().replace(',', "");
                if typed.parse::<u64>().is_ok_and(|p| p > 0) {
                    words.push(word(&["keys", &typed]));
                }
            }
        }
        y += ctl + ui.px(2.0);
        let rates = format!("{} Other items have no payment value.", v.rates_line);
        for l in wrapped(ui, &dim, w, &rates) {
            ui.text(dim, x, y, line_h, &l);
            y += line_h;
        }
        y += gap;

        // Adverts.
        y = flat::section(ui, x, y, w, "Advertising");
        let ad_r = Rect::new(x, y, ui.px(100.0), ctl);
        let look = v.adverts_refused.as_deref().map_or(Look::Plain, Look::Off);
        if let Some(on) = flat::check(ui, "advertise", ad_r, "Advertise", v.advertise, look) {
            words.push(word(&["advertise", on_off(on)]));
        }
        if v.adverts_refused.is_none() && ui.ctx.over_quiet(&ad_r) {
            ui.tip(
                "Advertise",
                &[
                    "While the shop is enabled, post items and prices to the selected channel at intervals of at least 5 minutes. Disabled by default.",
                ],
            );
        }
        let names: Vec<&str> = CHANNELS.iter().map(|(n, _)| *n).collect();
        let ch_r = Rect::new(ad_r.right() + gap, y, w - ad_r.w - gap, ctl);
        if let Some(i) = flat::segments(ui, "channel", ch_r, &names, Some(v.channel), None) {
            if i != v.channel {
                words.push(word(&["advertise", "channel", CHANNELS[i].1]));
            }
        }
        y += ctl + ui.px(2.0);
        let mw = flat::label(ui, x, y, ctl, "Minutes Between Ads", t.dim);
        let mr = Rect::new(x + mw + gap, y, ui.px(56.0), ctl);
        if let Some(text) = self.shop_figures(
            ui,
            "advert minutes",
            mr,
            MINUTES,
            &v.advertise_minutes.to_string(),
            3,
        ) {
            if text.trim().parse::<u32>().is_ok() {
                words.push(word(&["advertise", "every", text.trim()]));
            }
        }
        let sx = mr.right() + gap * 2.0;
        let sw = flat::label(ui, sx, y, ctl, "Starts With", t.dim);
        let now_w = ui.px(120.0);
        let pr = Rect::new(
            sx + sw + gap,
            y,
            (x + w - now_w - gap - sx - sw - gap).max(ui.px(80.0)),
            ctl,
        );
        if let Some(text) = self.shop_box(
            ui,
            "advert prefix",
            pr,
            PREFIX,
            &v.prefix,
            flat::Entry {
                max: 48,
                hint: "[Trade Shop] Selling:",
                ..flat::Entry::words()
            },
        ) {
            let mut p = vec!["advertise", "prefix"];
            p.extend(text.split_whitespace());
            words.push(word(&p));
        }
        let now_r = Rect::new(x + w - now_w, y, now_w, ctl);
        let look = if !v.on {
            Look::Off("Enable the shop first.")
        } else if let Some(why) = v.adverts_refused.as_deref() {
            Look::Off(why)
        } else {
            Look::Plain
        };
        if flat::key_tip(
            ui,
            "advertise now",
            now_r,
            "Advertise Now",
            look,
            "Advertise Now\nPost an advertisement immediately. Limit one per minute.",
        ) {
            words.push(word(&["advertise", "now"]));
        }
        y += ctl + gap;

        // The last sales, newest first, as many as fit.
        if !v.sales.is_empty() {
            y = flat::section(ui, x, y, w, "Recent Sales");
            for s in v.sales.iter().rev() {
                if y + line_h > panel.bottom() {
                    break;
                }
                ui.text(dim, x, y, line_h, s);
                y += line_h;
            }
        }
        words
    }
}
