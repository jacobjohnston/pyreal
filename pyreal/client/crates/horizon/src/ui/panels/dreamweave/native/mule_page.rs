//! The Mule page: DreamWeave's account mule, in six views (Items, Search, Sharing, Activity,
//! Form, Fighting). Every control sends one of DreamWeave's own `/mule` commands, or uses a Beast Effigy;
//! what DreamWeave answers is read from the chat ([`mule`]), the lists quietly.

use pyreal_client_contract::UiRequest;

use super::{scroll_room, titled, Mark, Page, Styles, BLUE, GOLD, GREEN};
use crate::art::AcArt;
use crate::draw::Rect;
use crate::ui::game::Relation;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter};
use crate::ui::panels::dreamweave::mule::{
    self, arg, gives_form, pattern, EffigyState, Level, Scope,
};
use crate::ui::panels::dreamweave::DreamWeave;
use crate::ui::panels::item_counts::thousands as grouped;
use crate::ui::panels::marks::carried;
use crate::ui::quiet::Ask;
use crate::ui::Outcome;

/// The page's views, in their tabs' order.
pub const VIEWS: [&str; 6] = [
    "Items", "Search", "Sharing", "Activity", "Effigies", "Fighting",
];

/// The page's text boxes.
pub const FILTER_FIELD: u32 = 0x0D57_0003;
pub const SEARCH_FIELD: u32 = 0x0D57_0004;
pub const OWNER_FIELD: u32 = 0x0D57_0005;
pub const SHARE_FIELD: u32 = 0x0D57_0006;

/// How long the access list stays fresh before the Sharing view reads it again, in seconds.
const ACCESS_FRESH: f64 = 120.0;

pub(super) const RED: u32 = 0xFFE8_8A7A;

/// When the mule's storage last showed what it holds, `ago` seconds back.
#[must_use]
pub fn seen_words(ago: u64) -> String {
    let (n, unit) = match ago {
        0..=59 => return "Last seen just now.".to_owned(),
        60..=3599 => (ago / 60, "minute"),
        3600..=86_399 => (ago / 3600, "hour"),
        _ => (ago / 86_400, "day"),
    };
    let s = if n == 1 { "" } else { "s" };
    format!("Last seen {n} {unit}{s} ago.")
}

impl DreamWeave {
    /// The Mule page or one of its views shown: what it shows is read.
    pub fn mule_shown(&mut self) {
        match self.mule.view {
            0 if self.mule.salvage.is_none() => self.want(Ask::MuleSalvage),
            2 => self.want(Ask::MuleAccess),
            3 => self.want(Ask::MuleLog),
            4 | 5 if !self.mule.status_live => self.want(Ask::MuleStatus),
            _ => {}
        }
    }

    /// Ask for the search the form describes.
    pub fn mule_search(&mut self) {
        let words = pattern(&self.mule.search_text);
        if words.is_empty() {
            return;
        }
        let command = match self.mule.scope {
            Scope::Every => format!("/mule search all {words}"),
            Scope::Mine => format!("/mule search mine {words}"),
            Scope::One => {
                let owner = arg(&self.mule.owner_text);
                if owner.is_empty() {
                    return;
                }
                format!("/mule search {owner} {words}")
            }
        };
        self.mule.search_command = Some(command);
        self.mule.searching();
        self.wanted.retain(|a| *a != Ask::MuleSearch);
        self.want(Ask::MuleSearch);
    }

    /// Share the mule with the form's character.
    pub fn mule_share(&mut self) {
        let name = arg(&self.mule.share_name);
        if name.is_empty() {
            return;
        }
        let withdraw = if self.mule.share_withdraw {
            " withdraw"
        } else {
            ""
        };
        self.mule.say(format!("/mule grant {name}{withdraw}"));
        if self.mule.access.is_none() {
            self.want(Ask::MuleAccess);
        }
    }

    /// A button whose place is kept under `key` for the tests.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn mule_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        key: &str,
        label: &str,
        enabled: bool,
    ) -> bool {
        self.mule.controls.push((key.to_owned(), r));
        kit::button(p, ctx, r, label, enabled)
    }

    pub(super) fn mule_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        self.mule.controls.clear();
        // The mule, how full it is and whether one is open, beside the summon.
        let title = format!("{}'s Mule", pg.state.name);
        titled(p, &st.head, r.x, r.y, Mark::Piece("icon.chest"), &title);
        let room = match (self.mule.used, self.mule.cap) {
            (Some(u), Some(c)) => format!("{} of {} slots", grouped(u), grouped(c)),
            _ => "Summon your mule to see how full it is.".to_owned(),
        };
        let open = match (self.mule.open.as_deref(), self.mule.seen_at) {
            (Some(o), _) if o.eq_ignore_ascii_case(&pg.state.name) => "  ·  Open now".to_owned(),
            (Some(o), _) => format!("  ·  {o}'s mule is open"),
            (None, Some(at)) => format!("  ·  {}", seen_words(pg.state.wall.saturating_sub(at))),
            (None, None) => String::new(),
        };
        let level = self
            .mule
            .status
            .as_ref()
            .map_or_else(String::new, |s| format!("  ·  Level {}", s.level));
        self.mule.header = format!("{room}{level}{open}");
        p.text(&st.dim, r.x + 24.0 * k, r.y + 22.0 * k, &self.mule.header);
        let b = Rect::new(r.right() - 130.0 * k, r.y, 130.0 * k, 26.0 * k);
        // A mule that died cannot be called until it has recovered.
        let recovering = self.mule.recovering(pg.state.wall);
        if self.mule_button(
            p,
            ctx,
            b,
            "Summon Mule",
            "Summon Mule",
            recovering.is_none(),
        ) {
            self.mule.say("/mule".to_owned());
        }
        if ctx.over(&b) {
            let mut tip = mule::summon_tip(self.mule.area.as_deref());
            if let Some(s) = recovering {
                let left = super::mule_fighting::left(s);
                tip.insert(
                    0,
                    format!("Your mule is recovering. Summon it again in {left}."),
                );
            }
            self.tip = Some(("Summon Mule".to_owned(), tip));
        }
        let d = Rect::new(b.x - 128.0 * k, b.y, 120.0 * k, b.h);
        if self.mule_button(p, ctx, d, "Dismiss Mule", "Dismiss Mule", true) {
            self.mule.say("/mule dismiss".to_owned());
        }
        if ctx.over(&d) {
            let tip = vec!["Sends your fighting mule away.".to_owned()];
            self.tip = Some(("Dismiss Mule".to_owned(), tip));
        }
        if self.mule.waiting(pg.now) && !self.mule.queue.is_empty() {
            let at = Rect::new(d.x - 210.0 * k, b.y, 200.0 * k, b.h);
            let tip = "DreamWeave takes one mule command every five seconds.".to_owned();
            self.busy_at(p, ctx, &st.dim, at, Align::Right, "Sending", tip);
        }
        // The views.
        let tabs = Rect::new(r.x, r.y + 44.0 * k, r.w, 24.0 * k);
        let said_h = 20.0 * k;
        let page = Rect::new(r.x, tabs.bottom(), r.w, r.bottom() - tabs.bottom() - said_h);
        let before = self.mule.view;
        kit::inner_tabs_on(p, ctx, tabs, page, &VIEWS, &mut self.mule.view);
        if self.mule.view != before {
            self.mule_shown();
        }
        let body = Rect::new(r.x, page.y + 10.0 * k, r.w, page.h - 10.0 * k);
        match self.mule.view {
            0 => self.items_view(p, ctx, body, pg, st),
            1 => self.search_view(p, ctx, body, pg, st),
            2 => self.sharing_view(p, ctx, body, pg, st),
            3 => self.activity_view(p, ctx, body, pg, st),
            4 => self.form_view(p, ctx, body, pg, st, out),
            _ => self.fighting_view(p, ctx, body, pg, st, out),
        }
        // DreamWeave's last answer to the page.
        if let Some((text, refused)) = &self.mule.said {
            let mut s = st.dim;
            s.colour = if *refused { RED } else { GREEN };
            let at = Rect::new(r.x, r.bottom() - said_h + 4.0 * k, r.w, 16.0 * k);
            let (shown, cut) = kit::end_ellipsis(p, &s, text, at.w);
            p.text_in(&s, at, Align::Left, &shown);
            // An answer too long for the line is said whole when pointed at.
            if cut && ctx.over_quiet(&at) {
                self.tip = Some(("DreamWeave's Answer".to_owned(), vec![text.clone()]));
            }
        }
    }

    fn items_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        let lw = r.w * 0.48;
        // Room.
        titled(p, &st.card, r.x, r.y, Mark::Piece("icon.chest"), "Room");
        let well = Rect::new(r.x, r.y + 24.0 * k, lw, 150.0 * k);
        kit::well(p, well);
        let x = well.x + 10.0 * k;
        let w = well.w - 20.0 * k;
        let mut y = well.y + 8.0 * k;
        p.text(&st.text, x, y, "Slots Used");
        let used = match (self.mule.used, self.mule.cap) {
            (Some(u), Some(c)) => format!("{} of {}", grouped(u), grouped(c)),
            _ => "Not read yet".to_owned(),
        };
        let mut gs = st.text;
        gs.colour = GREEN;
        p.text_in(&gs, Rect::new(x, y, w, 16.0 * k), Align::Right, &used);
        y += 22.0 * k;
        let bar = Rect::new(x, y, w, 8.0 * k);
        p.fill(bar, 0xFF0C_1014);
        if let (Some(u), Some(c)) = (self.mule.used, self.mule.cap.filter(|c| *c > 0)) {
            #[allow(clippy::cast_precision_loss)]
            let f = (u as f32 / c as f32).min(1.0);
            p.fill(Rect::new(bar.x, bar.y, bar.w * f, bar.h), 0xFF6A_A857);
        }
        y += 16.0 * k;
        let mut about =
            "A whole stack of one item takes one slot, however many it holds.".to_owned();
        if let Some(s) = self.mule.status.as_ref() {
            if let (Some(slots), Some(listings)) = (s.bonus_slots, s.bonus_listings) {
                about.push_str(&format!(
                    " Mule levels add {slots} slots and {listings} market listings to your account."
                ));
            }
        }
        for line in p.wrap(&st.dim, &about, w) {
            p.text(&st.dim, x, y, &line);
            y += 15.0 * k;
        }
        let b = Rect::new(x, well.bottom() - 34.0 * k, 170.0 * k, 26.0 * k);
        if self.mule_button(p, ctx, b, "Buy 100 More Slots", "Buy 100 More Slots", true) {
            self.mule.say("/mule upgrade".to_owned());
        }
        if ctx.over(&b) {
            self.tip = Some((
                "Buy 100 More Slots".to_owned(),
                vec!["DreamWeave shows the price and asks you to confirm before it takes anything from your bank. The price rises with each one.".to_owned()],
            ));
        }
        // Setting.
        let sy = well.bottom() + 14.0 * k;
        titled(
            p,
            &st.card,
            r.x,
            sy,
            Mark::Piece("menu.settings"),
            "Setting",
        );
        let row = Rect::new(r.x + 4.0 * k, sy + 26.0 * k, lw - 4.0 * k, 22.0 * k);
        let on = self.mule.salvage.unwrap_or(true);
        let label = "Combine Partial Salvage Bags";
        if self.mule.salvage.is_none() && self.reading(Ask::MuleSalvage) {
            self.value_busy(p, ctx, &st.dim, row, Align::Left, Ask::MuleSalvage);
        } else if let Some(v) = {
            self.mule.controls.push(("Combine salvage".to_owned(), row));
            kit::check_row(p, ctx, row, on, &st.text, label)
        } {
            self.mule.salvage = Some(v);
            let word = if v { "on" } else { "off" };
            self.mule.say(format!("/mule autosalvage {word}"));
        }
        if ctx.over(&row) {
            self.tip = Some((
                label.to_owned(),
                vec!["Partial salvage bags you store are combined into full bags.".to_owned()],
            ));
        }
        // Mules shared with this character.
        let ty = row.bottom() + 16.0 * k;
        titled(
            p,
            &st.card,
            r.x,
            ty,
            Mark::Piece("icon.players"),
            "Mules Shared With You",
        );
        let list = Rect::new(r.x, ty + 24.0 * k, lw, r.bottom() - ty - 24.0 * k);
        self.shared_list(p, ctx, list, st);
        // The open mule's filter.
        let fx = r.x + lw + 16.0 * k;
        let fw = r.right() - fx;
        titled(
            p,
            &st.card,
            fx,
            r.y,
            Mark::Piece("icon.lens"),
            "Show in the Open Mule",
        );
        let open = self.mule.open.is_some();
        let bw = 70.0 * k;
        let boxr = Rect::new(fx, r.y + 26.0 * k, fw - 2.0 * bw - 12.0 * k, 24.0 * k);
        let entered = kit::text_box(
            p,
            ctx,
            boxr,
            &mut self.mule.filter_text,
            pg.typing,
            FILTER_FIELD,
        );
        let show = Rect::new(boxr.right() + 6.0 * k, boxr.y, bw, 24.0 * k);
        let words = pattern(&self.mule.filter_text);
        if (self.mule_button(p, ctx, show, "Show", "Show", open && !words.is_empty())
            || (entered && open))
            && !words.is_empty()
        {
            self.mule.say(format!("/mule search {words}"));
        }
        let all = Rect::new(show.right() + 6.0 * k, boxr.y, bw, 24.0 * k);
        if self.mule_button(
            p,
            ctx,
            all,
            "Show All",
            "Show All",
            open && self.mule.filter.is_some(),
        ) {
            self.mule.say("/mule search".to_owned());
        }
        let note = match (&self.mule.filter, open) {
            (Some((_, shown, total)), true) => {
                format!("{shown} of {total} slots shown.")
            }
            (None, true) => "Matches item names, spells and sets.".to_owned(),
            (_, false) => "Summon your mule to choose what it shows.".to_owned(),
        };
        p.text(&st.dim, fx, boxr.bottom() + 6.0 * k, &note);
        // What the mule holds.
        let hy = boxr.bottom() + 32.0 * k;
        titled(
            p,
            &st.card,
            fx,
            hy,
            Mark::Piece("icon.chest"),
            "Mule Inventory",
        );
        if let Some(at) = self.mule.seen_at {
            let offset = i64::from(pg.state.utc_offset);
            let now = i64::try_from(pg.state.wall).unwrap_or(0);
            let at = i64::try_from(at).unwrap_or(0);
            let text = format!("Last updated {}.", mule::when_words(at, now, offset));
            let row = Rect::new(fx, hy + 2.0 * k, fw, 16.0 * k);
            p.text_in(&st.dim, row, Align::Right, &text);
            self.mule.updated = text;
        }
        let list = Rect::new(fx, hy + 24.0 * k, fw, r.bottom() - hy - 24.0 * k);
        self.held_list(p, ctx, list, pg, st);
    }

    /// The mules others share with the character, each with its Open button.
    fn shared_list(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, list: Rect, st: &Styles) {
        let k = p.scale;
        kit::well(p, list);
        if self.mule.shared.is_empty() {
            let mut y = list.y + 10.0 * k;
            for line in p.wrap(
                &st.dim,
                "A mule shows here when someone shares theirs with you or a search finds one.",
                list.w - 20.0 * k,
            ) {
                p.text(&st.dim, list.x + 10.0 * k, y, &line);
                y += 15.0 * k;
            }
            return;
        }
        let row_h = 26.0 * k;
        let shared = self.mule.shared.clone();
        for (i, s) in shared.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = list.y + 4.0 * k + row_h * i as f32;
            if y + row_h > list.bottom() {
                break;
            }
            let b = Rect::new(list.right() - 66.0 * k, y + 2.0 * k, 58.0 * k, 22.0 * k);
            let name_w = b.x - list.x - 20.0 * k;
            let name = p.fit(&st.text, &format!("{}'s Mule", s.name), name_w);
            p.text(&st.text, list.x + 10.0 * k, y + 3.0 * k, &name);
            if ctx.over(&Rect::new(list.x, y, b.x - list.x, row_h)) {
                let level = s.level.map_or("Shared with you", Level::words);
                self.tip = Some((format!("{}'s Mule", s.name), vec![level.to_owned()]));
            }
            if self.mule_button(p, ctx, b, &format!("Open {}", s.name), "Open", true) {
                self.mule.say(format!("/mule {}", arg(&s.name)));
            }
        }
    }

    /// What the mule holds, as its storage last showed it: kept from an earlier login until it
    /// is opened again.
    fn held_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        list: Rect,
        pg: &Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        kit::well(p, list);
        let Some(items) = self.mule.items.clone() else {
            let mut y = list.y + 10.0 * k;
            for line in p.wrap(
                &st.dim,
                "What your mule holds shows here once you open its storage.",
                list.w - 20.0 * k,
            ) {
                p.text(&st.dim, list.x + 10.0 * k, y, &line);
                y += 15.0 * k;
            }
            return;
        };
        if items.is_empty() {
            p.text_in(&st.dim, list, Align::Centre, "Your mule holds nothing.");
            return;
        }
        let rows = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        let row_h = 26.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * items.len() as f32;
        let offset = kit::scroll(p, ctx, rows, content, &mut self.mule.items_scroll);
        let bar = scroll_room(p, rows, content);
        let kept = !self.mule.live;
        p.list.push_clip(rows);
        for (i, it) in items.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = rows.y - offset + row_h * i as f32;
            if y + row_h < rows.y || y > rows.bottom() {
                continue;
            }
            let icon_r = Rect::new(rows.x + 4.0 * k, y + 2.0 * k, 22.0 * k, 22.0 * k);
            if let Some(icon) = it.icon.and_then(|d| p.art.ac_icon(d)) {
                p.sprite(&icon, icon_r, 0xFFFF_FFFF);
            }
            if let Some(mark) = self.mule.marks.get(pyreal_primitives::ObjectId(it.id)) {
                crate::ui::panels::items::row_badge(p, icon_r, mark);
            }
            let cw = 64.0 * k;
            let count = Rect::new(rows.right() - bar - cw - 8.0 * k, y + 5.0 * k, cw, 16.0 * k);
            if it.count > 1 {
                p.text_in(&st.dim, count, Align::Right, &grouped(it.count));
            }
            let name_x = icon_r.right() + 8.0 * k;
            let name = p.fit(&st.text, &it.name, count.x - name_x - 6.0 * k);
            p.text(&st.text, name_x, y + 5.0 * k, &name);
            let rr = Rect::new(rows.x, y, rows.w - bar, row_h);
            self.mule.controls.push((format!("Item {}", it.id), rr));
            if ctx.over(&rr) && ctx.over(&rows) {
                if self.mule.detail(it.id).is_some() {
                    // Drawn by the windows as an item's details.
                    self.mule.hovered = Some(it.id);
                } else {
                    let mut tip =
                        vec!["Not assessed yet. Open your mule and it is assessed.".to_owned()];
                    if kept {
                        if let Some(at) = self.mule.seen_at {
                            tip.push(seen_words(pg.state.wall.saturating_sub(at)));
                        }
                    }
                    self.tip = Some((it.label(), tip));
                }
            }
        }
        p.list.pop_clip();
    }

    fn search_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        let bw = 90.0 * k;
        let boxr = Rect::new(r.x, r.y, r.w - bw - 8.0 * k, 24.0 * k);
        let entered = kit::text_box(
            p,
            ctx,
            boxr,
            &mut self.mule.search_text,
            pg.typing,
            SEARCH_FIELD,
        );
        let b = Rect::new(boxr.right() + 8.0 * k, r.y, bw, 24.0 * k);
        let can = !pattern(&self.mule.search_text).is_empty()
            && (self.mule.scope != Scope::One || !arg(&self.mule.owner_text).is_empty());
        if (self.mule_button(p, ctx, b, "Search", "Search", can) || entered) && can {
            self.mule_search();
        }
        let scopes = ["Every Mule", "Your Mule", "One Mule"];
        let at = match self.mule.scope {
            Scope::Every => 0,
            Scope::Mine => 1,
            Scope::One => 2,
        };
        let rr = Rect::new(r.x, r.y + 32.0 * k, 360.0 * k, 22.0 * k);
        for (i, name) in scopes.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let cell = Rect::new(rr.x + rr.w / 3.0 * i as f32, rr.y, 18.0 * k, rr.h);
            self.mule.controls.push(((*name).to_owned(), cell));
        }
        if let Some(i) = kit::radios(p, ctx, rr, &scopes, Some(at)) {
            self.mule.scope = [Scope::Every, Scope::Mine, Scope::One][i];
        }
        if self.mule.scope == Scope::One {
            let ob = Rect::new(
                rr.right() + 8.0 * k,
                rr.y,
                r.right() - rr.right() - 8.0 * k,
                24.0 * k,
            );
            kit::text_box(
                p,
                ctx,
                ob,
                &mut self.mule.owner_text,
                pg.typing,
                OWNER_FIELD,
            );
            if self.mule.owner_text.is_empty() {
                let mut ph = st.dim;
                ph.colour = 0xFF6C_6557;
                p.text_in(
                    &ph,
                    Rect::new(ob.x + 8.0 * k, ob.y, ob.w, ob.h),
                    Align::Left,
                    "Owner's Name",
                );
            }
        }
        let list = Rect::new(
            r.x,
            rr.bottom() + 10.0 * k,
            r.w,
            r.bottom() - rr.bottom() - 30.0 * k,
        );
        kit::well(p, list);
        let Some(search) = self.mule.search.clone() else {
            if self.reading(Ask::MuleSearch) {
                let tip = "Searching the mules".to_owned();
                self.busy_at(p, ctx, &st.dim, list, Align::Centre, "Searching", tip);
            } else {
                let note = if self.mule.scope == Scope::One {
                    "Opens that mule showing only what matches."
                } else {
                    "Finds items by name, spells or set."
                };
                p.text_in(&st.dim, list, Align::Centre, note);
            }
            return;
        };
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        let line_h = 22.0 * k;
        // The rows: each mule's heading, its items, and what more it holds.
        let mut rows: Vec<Row> = Vec::new();
        for v in &search.vaults {
            let label = v.label.clone();
            if v.loading {
                rows.push(Row::Head(format!(
                    "{label}  ·  still loading, try again in a moment"
                )));
                continue;
            }
            let n = if v.total == 1 { "match" } else { "matches" };
            rows.push(Row::Head(format!("{label}  ·  {} {n}", v.total)));
            rows.extend(v.hits.iter().map(|(name, c)| Row::Item(name.clone(), *c)));
            if v.more > 0 {
                rows.push(Row::More(v.more, v.owner().map(str::to_owned)));
            }
        }
        for n in &search.notes {
            rows.push(Row::Note(n.clone()));
        }
        if rows.is_empty() {
            if let Some((_, shown, total)) = &self.mule.filter {
                rows.push(Row::Note(format!(
                    "The mule opened showing {shown} of {total} slots."
                )));
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let content = line_h * rows.len() as f32;
        let offset = kit::scroll(p, ctx, inner, content, &mut self.mule.search_scroll);
        let bar = scroll_room(p, inner, content);
        p.list.push_clip(inner);
        let words = pattern(&self.mule.search_text);
        for (i, row) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = inner.y - offset + line_h * i as f32;
            if y + line_h < inner.y || y > inner.bottom() {
                continue;
            }
            let rr = Rect::new(inner.x + 6.0 * k, y, inner.w - bar - 12.0 * k, line_h);
            let text_at = Rect::new(rr.x, y + 3.0 * k, rr.w, 16.0 * k);
            match row {
                Row::Head(t) => {
                    let mut s = st.text;
                    s.colour = GOLD;
                    p.text_in(&s, text_at, Align::Left, t);
                }
                Row::Item(name, count) => {
                    p.text_in(
                        &st.text,
                        Rect::new(rr.x + 10.0 * k, text_at.y, rr.w, text_at.h),
                        Align::Left,
                        name,
                    );
                    p.text_in(
                        &st.text,
                        text_at,
                        Align::Right,
                        &format!("x{}", grouped(*count)),
                    );
                }
                Row::More(n, owner) => {
                    p.text_in(
                        &st.dim,
                        Rect::new(rr.x + 10.0 * k, text_at.y, rr.w, text_at.h),
                        Align::Left,
                        &format!("{n} more"),
                    );
                    if let Some(o) = owner {
                        let b = Rect::new(rr.right() - 130.0 * k, y + 1.0 * k, 130.0 * k, 20.0 * k);
                        let in_list = ctx.over(&inner);
                        if self.mule_button(
                            p,
                            ctx,
                            b,
                            &format!("Show in Mule {o}"),
                            "Show in Mule",
                            true,
                        ) && in_list
                        {
                            self.mule.say(format!("/mule search {} {words}", arg(o)));
                        }
                    }
                }
                Row::Note(t) => {
                    p.text_in(&st.dim, text_at, Align::Left, t);
                }
            }
        }
        p.list.pop_clip();
        if let Some(sum) = &search.summary {
            let sum = sum
                .replace("match(es)", "matches")
                .replace("mule(s)", "mules");
            p.text(&st.dim, r.x, list.bottom() + 4.0 * k, &sum);
        }
    }

    fn sharing_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        if self
            .mule
            .access_at
            .is_some_and(|t| pg.now - t > ACCESS_FRESH)
            && !self.reading(Ask::MuleAccess)
        {
            self.want(Ask::MuleAccess);
        }
        titled(
            p,
            &st.card,
            r.x,
            r.y,
            Mark::Piece("icon.players"),
            "Who Can Use Your Mule",
        );
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 150.0 * k);
        kit::well(p, list);
        match self.mule.access.clone() {
            None if self.reading(Ask::MuleAccess) => {
                self.value_busy(p, ctx, &st.dim, list, Align::Centre, Ask::MuleAccess);
            }
            None => {
                p.text_in(&st.dim, list, Align::Centre, "Not read yet.");
            }
            Some(a) if a.is_empty() => {
                let none = "You have not shared your mule with anyone.";
                p.text_in(&st.dim, list, Align::Centre, none);
            }
            Some(a) => {
                let row_h = 28.0 * k;
                for (i, s) in a.iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let y = list.y + 4.0 * k + row_h * i as f32;
                    if y + row_h > list.bottom() {
                        break;
                    }
                    p.text(&st.text, list.x + 10.0 * k, y + 6.0 * k, &s.name);
                    let level = s.level.unwrap_or(Level::DepositOnly);
                    let mut ls = st.text;
                    ls.colour = if level == Level::Withdraw {
                        GREEN
                    } else {
                        BLUE
                    };
                    p.text(&ls, list.x + list.w * 0.36, y + 6.0 * k, level.words());
                    let rm = Rect::new(list.right() - 86.0 * k, y + 3.0 * k, 78.0 * k, 22.0 * k);
                    let ch = Rect::new(rm.x - 126.0 * k, rm.y, 120.0 * k, 22.0 * k);
                    let (label, extra) = match level {
                        Level::Withdraw => ("Deposit Only", ""),
                        Level::DepositOnly => ("Allow Withdraw", " withdraw"),
                    };
                    if self.mule_button(p, ctx, ch, &format!("{label} {}", s.name), label, true) {
                        self.mule
                            .say(format!("/mule grant {}{extra}", arg(&s.name)));
                    }
                    if self.mule_button(p, ctx, rm, &format!("Remove {}", s.name), "Remove", true) {
                        self.mule.removing = Some(s.name.clone());
                    }
                }
            }
        }
        // Share with another character.
        let fy = list.bottom() + 14.0 * k;
        titled(
            p,
            &st.card,
            r.x,
            fy,
            Mark::Piece("icon.note"),
            "Share With a Character",
        );
        let bw = 90.0 * k;
        let boxr = Rect::new(r.x, fy + 26.0 * k, r.w - bw - 8.0 * k, 24.0 * k);
        let entered = kit::text_box(
            p,
            ctx,
            boxr,
            &mut self.mule.share_name,
            pg.typing,
            SHARE_FIELD,
        );
        if self.mule.share_name.is_empty() {
            let mut ph = st.dim;
            ph.colour = 0xFF6C_6557;
            p.text_in(
                &ph,
                Rect::new(boxr.x + 8.0 * k, boxr.y, boxr.w, boxr.h),
                Align::Left,
                "Character Name",
            );
        }
        let b = Rect::new(boxr.right() + 8.0 * k, boxr.y, bw, 24.0 * k);
        let can = !arg(&self.mule.share_name).is_empty();
        if (self.mule_button(p, ctx, b, "Share", "Share", can) || entered) && can {
            self.mule_share();
            self.mule.share_name.clear();
        }
        let row = Rect::new(r.x + 4.0 * k, boxr.bottom() + 8.0 * k, r.w, 22.0 * k);
        self.mule
            .controls
            .push(("Let them take items out".to_owned(), row));
        if let Some(v) = kit::check_row(
            p,
            ctx,
            row,
            self.mule.share_withdraw,
            &st.text,
            "Let Them Take Items Out as Well",
        ) {
            self.mule.share_withdraw = v;
        }
        p.text(
            &st.dim,
            r.x,
            row.bottom() + 6.0 * k,
            "They can see everything in your mule. Sharing covers every character on their account.",
        );
    }

    fn activity_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        titled(
            p,
            &st.card,
            r.x,
            r.y,
            Mark::Piece("icon.scroll"),
            "Recent Activity",
        );
        // The window's Refresh reads it again; while it is read, the busy mark stands here.
        let reading = self.reading(Ask::MuleLog);
        if reading {
            let b = Rect::new(r.right() - 110.0 * k, r.y - 2.0 * k, 110.0 * k, 22.0 * k);
            self.value_busy(p, ctx, &st.dim, b, Align::Right, Ask::MuleLog);
        }
        let list = Rect::new(r.x, r.y + 26.0 * k, r.w, r.h - 26.0 * k);
        kit::well(p, list);
        let Some(log) = self.mule.log.clone() else {
            if !reading {
                p.text_in(&st.dim, list, Align::Centre, "Not read yet.");
            }
            return;
        };
        if log.is_empty() {
            p.text_in(
                &st.dim,
                list,
                Align::Centre,
                "There is no recent activity on your mule.",
            );
            return;
        }
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        // Columns: when, who, what, item, count.
        let cols = [0.0, 0.2, 0.4, 0.56];
        let head_h = 20.0 * k;
        for (c, name) in cols.iter().zip(["When", "Who", "What", "Item"]) {
            p.text(
                &st.dim,
                inner.x + 6.0 * k + inner.w * c,
                inner.y + 2.0 * k,
                name,
            );
        }
        p.text_in(
            &st.dim,
            Rect::new(inner.x, inner.y + 2.0 * k, inner.w - 16.0 * k, 16.0 * k),
            Align::Right,
            "Count",
        );
        let rows = Rect::new(inner.x, inner.y + head_h, inner.w, inner.h - head_h);
        let row_h = 22.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * log.len() as f32;
        let offset = kit::scroll(p, ctx, rows, content, &mut self.mule.log_scroll);
        let bar = scroll_room(p, rows, content);
        let now = i64::try_from(pg.state.wall).unwrap_or(0);
        let offset_secs = i64::from(pg.state.utc_offset);
        p.list.push_clip(rows);
        for (i, a) in log.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = rows.y - offset + row_h * i as f32;
            if y + row_h < rows.y || y > rows.bottom() {
                continue;
            }
            let rr = Rect::new(rows.x, y, rows.w - bar, row_h);
            if i % 2 == 1 {
                p.fill(rr, 0x10FF_FFFF);
            }
            let at = |c: f32| rows.x + 6.0 * k + rows.w * c;
            let ty = y + 3.0 * k;
            let cell =
                |c0: f32, c1: f32| Rect::new(at(c0), ty, rows.w * (c1 - c0) - 8.0 * k, 16.0 * k);
            let when = mule::when(a.at, now, offset_secs);
            p.text(&st.dim, at(cols[0]), ty, &when);
            let who = p.fit(&st.text, &a.who, cell(cols[1], cols[2]).w);
            p.text(&st.text, at(cols[1]), ty, &who);
            let mut vs = st.text;
            vs.colour = match a.action.as_str() {
                "Deposit" => GREEN,
                "Withdraw" => BLUE,
                "Revoke" => RED,
                "Combine" | "Fold" => GOLD,
                _ => st.text.colour,
            };
            p.text(&vs, at(cols[2]), ty, a.verb());
            let item = p.fit(&st.text, &a.what, cell(cols[3], 0.86).w);
            p.text(&st.text, at(cols[3]), ty, &item);
            p.text_in(
                &st.dim,
                Rect::new(rr.x, ty, rr.w - 10.0 * k, 16.0 * k),
                Align::Right,
                &a.count,
            );
        }
        p.list.pop_clip();
    }
}

/// The Effigies view's words on how a mule takes a monster's body, each a point of its list.
pub const FORM_HOW: [&str; 4] = [
    "Vardo the Effigist in the Marketplace sells Beast Effigies.",
    "Use a blank effigy on a monster to attune it to that kind of monster.",
    "Land the killing blow on that kind until the effigy is full. Your pets' kills count too.",
    "Use a full effigy and your mule takes that monster's body on all the characters of your account. The effigy stays with you, so you can use it again later.",
];

/// The Effigies view's hint where the mule's body would stand.
const NO_BODY: &str = "Summon your mule to see it here.";
const BODY_ELSEWHERE: &str = "Your mule is shown in the game window.";

/// How long until an effigy can be used again, `left` in seconds.
#[must_use]
pub fn switch_again(left: f64) -> String {
    let n = left.ceil().max(1.0);
    let s = if n > 1.0 { "s" } else { "" };
    format!("You can switch your mule again in {n:.0} second{s}.")
}

impl DreamWeave {
    fn form_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let lw = r.w * 0.52;
        titled(
            p,
            &st.card,
            r.x,
            r.y,
            Mark::Piece("menu.character"),
            "Beast Effigies",
        );
        let list = Rect::new(r.x, r.y + 24.0 * k, lw, r.h - 24.0 * k);
        kit::well(p, list);
        let effigies = mule::effigies(carried(pg.state));
        // A monster selected is what a blank effigy can be attuned to.
        let monster = pg
            .state
            .target
            .as_ref()
            .filter(|t| matches!(t.relation, Relation::Hostile | Relation::Engaged));
        // The effigy in use, as DreamWeave last named its form, else as the last one used here
        // did; a mule that has used none has none.
        let worn: Option<String> = self
            .mule
            .worn_form()
            .filter(|f| !f.eq_ignore_ascii_case(mule::PLAIN_FORM))
            .map(str::to_owned);
        // The form it is taking, the one DreamWeave kept for its next summon, and how long until
        // DreamWeave summons again.
        let taking = self.mule.swap.as_ref().map(|s| s.form.clone());
        let saved = self.mule.saved_form.clone();
        let wait = self.mule.summon_wait(pg.now);
        let mut gs = st.dim;
        gs.colour = GREEN;
        let row_h = 46.0 * k;
        // The effigies carried: the one in use is the row lit.
        let lit = |p: &mut Painter<'_>, y: f32| {
            let row = Rect::new(list.x + 4.0 * k, y, list.w - 8.0 * k, row_h - 4.0 * k);
            p.fill(row, 0x40C8_A862);
        };
        let x = list.x + 10.0 * k;
        let y0 = list.y + 4.0 * k;
        if effigies.is_empty() {
            let none =
                "You carry no Beast Effigy. Vardo the Effigist in the Marketplace sells them.";
            let mut y = list.y + 10.0 * k;
            for line in p.wrap(&st.dim, none, list.w - 20.0 * k) {
                p.text(&st.dim, x, y, &line);
                y += 15.0 * k;
            }
        }
        for (i, e) in effigies.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = y0 + row_h * i as f32;
            if y + row_h > list.bottom() {
                break;
            }
            let gives = |form: &Option<String>| {
                e.state == EffigyState::Full
                    && e.monster
                        .as_deref()
                        .zip(form.as_deref())
                        .is_some_and(|(m, f)| gives_form(m, f))
            };
            let is_taking = gives(&taking);
            let is_saved = !is_taking && gives(&saved);
            let is_worn = !is_taking && !is_saved && gives(&worn);
            if is_worn {
                lit(p, y);
            }
            let b = Rect::new(list.right() - 86.0 * k, y + 10.0 * k, 78.0 * k, 24.0 * k);
            let w = b.x - x - 10.0 * k;
            let name = e.monster.as_deref().unwrap_or("Blank Effigy");
            let (shown, cut) = kit::end_ellipsis(p, &st.text, name, w * 0.6);
            p.text(&st.text, x, y + 4.0 * k, &shown);
            if cut && ctx.over_quiet(&Rect::new(x, y, w, row_h)) {
                self.tip = Some((name.to_owned(), Vec::new()));
            }
            let mut ss = st.dim;
            ss.colour = match e.state {
                EffigyState::Full if !is_saved && !is_taking => GREEN,
                EffigyState::Full | EffigyState::Filling => GOLD,
                EffigyState::Blank => st.dim.colour,
            };
            p.text_in(
                &ss,
                Rect::new(x, y + 4.0 * k, w, 16.0 * k),
                Align::Right,
                &if is_taking {
                    "Switching".to_owned()
                } else if is_saved {
                    "Next summon".to_owned()
                } else {
                    e.status()
                },
            );
            let bar = Rect::new(x, y + 26.0 * k, w, 6.0 * k);
            p.fill(bar, 0xFF0C_1014);
            p.fill(
                Rect::new(bar.x, bar.y, bar.w * e.share(), bar.h),
                0xFF6A_A857,
            );
            let key = format!("{} {}", e.monster.as_deref().unwrap_or("Blank"), e.id.0);
            match e.state {
                EffigyState::Full if is_worn => {
                    p.text_in(&gs, b, Align::Centre, "Active");
                }
                EffigyState::Full if is_taking => {
                    let tip = "Checking which body your mule took.".to_owned();
                    self.busy_at(p, ctx, &st.dim, b, Align::Centre, "", tip);
                }
                EffigyState::Full => {
                    let can = wait.is_none();
                    if self.mule_button(p, ctx, b, &format!("Use {key}"), "Use", can) {
                        out.requests.push(UiRequest::Use(e.id));
                        self.mule.swap_to(name, false, pg.now);
                    }
                    if ctx.over(&b) {
                        let does = if is_saved {
                            "This body is saved. Your mule takes it the next time you summon it."
                        } else {
                            "Your mule takes this body on all the characters of your account, and comes to you."
                        };
                        let mut tip = vec![does.to_owned()];
                        if let Some(left) = wait {
                            tip.push(switch_again(left));
                        }
                        self.tip = Some((format!("Use the {name}"), tip));
                    }
                }
                EffigyState::Blank => {
                    let can = monster.is_some();
                    if self.mule_button(p, ctx, b, &format!("Attune {key}"), "Attune", can) {
                        if let Some(t) = monster {
                            out.requests.push(UiRequest::UseOn {
                                item: e.id,
                                target: t.id,
                                equipped: false,
                            });
                        }
                    }
                    if ctx.over(&b) {
                        let tip = monster.map_or_else(
                            || {
                                "Select a monster first. The effigy takes that kind of monster."
                                    .to_owned()
                            },
                            |t| format!("Attunes this effigy to {}.", t.name),
                        );
                        self.tip = Some(("Attune".to_owned(), vec![tip]));
                    }
                }
                EffigyState::Filling => {}
            }
        }
        // The mule's body, and under it how forms work.
        let fx = r.x + lw + 16.0 * k;
        let fw = r.right() - fx;
        // Each point of how effigies work under its own mark, its lines set in from it.
        let inset = 12.0 * k;
        let how: Vec<Vec<String>> = FORM_HOW
            .iter()
            .map(|para| p.wrap(&st.dim, para, fw - inset))
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let how_h = 26.0 * k
            + how
                .iter()
                .map(|lines| 15.0 * k * lines.len() as f32 + 6.0 * k)
                .sum::<f32>();
        let figure = Rect::new(fx, r.y, fw, (r.h - how_h - 12.0 * k).max(80.0 * k));
        kit::figure_ground(p, figure);
        let near = pg.state.mule_near;
        let words = worn.as_deref().unwrap_or("");
        // The body stands over a foot that names its form and says it turns, clear of both.
        let frame = kit::figure_inside(p, figure);
        let foot_h = 22.0 * k;
        let inside = Rect::new(frame.x, frame.y, frame.w, (frame.h - foot_h).max(0.0));
        let foot = Rect::new(
            frame.x + 8.0 * k,
            inside.bottom() + 2.0 * k,
            frame.w - 16.0 * k,
            16.0 * k,
        );
        p.fill(
            Rect::new(frame.x, inside.bottom(), frame.w, foot_h),
            0x6000_0000,
        );
        if self.mule_popped {
            self.mule_figure = None;
        } else {
            let key = self.mule.look_key(&pg.state.address, &pg.state.name);
            self.mule_figure = Some((inside, p.list.mark(), near, key));
        }
        let shown = !self.mule_popped && self.mule_figure_shown;
        if shown {
            // Another form's body faces front.
            let who = words
                .bytes()
                .fold(1_u64, |h, b| h.wrapping_mul(31) ^ u64::from(b));
            self.mule_turn.step(ctx, k, inside, who, true);
        } else {
            let says = if self.mule_popped {
                BODY_ELSEWHERE
            } else {
                NO_BODY
            };
            let lines = p.wrap(&st.dim, says, inside.w - 16.0 * k);
            #[allow(clippy::cast_precision_loss)]
            let mut y = inside.y + (inside.h - 15.0 * k * lines.len() as f32) / 2.0;
            for line in &lines {
                let at = Rect::new(inside.x, y, inside.w, 15.0 * k);
                p.text_in(&st.dim, at, Align::Centre, line);
                y += 15.0 * k;
            }
        }
        // Its form's name at the left of the foot, and that it turns at the right.
        let hint = if shown { crate::ui::turn::HINT } else { "" };
        let hint_w = p.measure(&st.dim, hint);
        let (name, cut) = kit::end_ellipsis(p, &st.text, words, foot.w - hint_w - 10.0 * k);
        p.text_in(&st.text, foot, Align::Left, &name);
        if cut && ctx.over_quiet(&foot) {
            self.tip = Some((words.to_owned(), Vec::new()));
        }
        p.text_in(&st.dim, foot, Align::Right, hint);
        let mut y = figure.bottom() + 12.0 * k;
        titled(
            p,
            &st.card,
            fx,
            y,
            Mark::Piece("icon.note"),
            "How Effigies Work",
        );
        y += 26.0 * k;
        for lines in &how {
            p.text(&st.dim, fx, y, "\u{2022}");
            for line in lines {
                p.text(&st.dim, fx + inset, y, line);
                y += 15.0 * k;
            }
            y += 6.0 * k;
        }
    }
}

/// A row of the search's answer.
enum Row {
    Head(String),
    Item(String, u32),
    More(u32, Option<String>),
    Note(String),
}

#[cfg(test)]
mod tests {
    use crate::ui::panels::dreamweave::mule::gives_form;

    #[test]
    fn an_effigy_gives_the_form_named_for_its_monster() {
        assert!(gives_form("Bokrok Lugian", "bokrok lugian"));
        assert!(gives_form("Bokrok Lugian", "the Bokrok Lugian"));
        assert!(!gives_form("Bokrok Lugian", "Lugian"));
        assert!(!gives_form("", ""));
        assert!(!gives_form("Tusker", "Mule Vendor"));
    }
}
