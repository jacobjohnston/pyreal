//! The Mule page: DreamWeave's account vault, in four views (Vault, Search, Sharing, Activity).
//! Every control sends one of DreamWeave's own `/mule` commands; what DreamWeave answers is read
//! from the chat ([`mule`]), the lists quietly.

use super::{scroll_room, titled, Mark, Page, Styles, BLUE, GOLD, GREEN};
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter};
use crate::ui::panels::dreamweave::mule::{self, arg, pattern, Level, Scope};
use crate::ui::panels::dreamweave::DreamWeave;
use crate::ui::panels::item_counts::thousands as grouped;
use crate::ui::quiet::Ask;

/// The page's views, in their tabs' order.
pub const VIEWS: [&str; 4] = ["Vault", "Search", "Sharing", "Activity"];

/// The page's text boxes.
pub const FILTER_FIELD: u32 = 0x0D57_0003;
pub const SEARCH_FIELD: u32 = 0x0D57_0004;
pub const OWNER_FIELD: u32 = 0x0D57_0005;
pub const SHARE_FIELD: u32 = 0x0D57_0006;

/// How long the access list stays fresh before the Sharing view reads it again, in seconds.
const ACCESS_FRESH: f64 = 120.0;

const RED: u32 = 0xFFE8_8A7A;

impl DreamWeave {
    /// The Mule page or one of its views shown: what it shows is read.
    pub fn mule_shown(&mut self) {
        match self.mule.view {
            0 if self.mule.salvage.is_none() => self.want(Ask::MuleSalvage),
            2 => self.want(Ask::MuleAccess),
            3 => self.want(Ask::MuleLog),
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

    /// Share the vault with the form's character.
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
    fn mule_button(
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
    ) {
        let k = p.scale;
        self.mule.controls.clear();
        // The vault, how full it is and whether one is open, beside the summon.
        let title = format!("{}'s Vault", pg.state.name);
        titled(p, &st.head, r.x, r.y, Mark::Piece("icon.chest"), &title);
        let room = match (self.mule.used, self.mule.cap) {
            (Some(u), Some(c)) => format!("{} of {} entries", grouped(u), grouped(c)),
            _ => "Summon the vault to see how full it is.".to_owned(),
        };
        let open = match self.mule.open.as_deref() {
            Some(o) if o.eq_ignore_ascii_case(&pg.state.name) => "  ·  Open now".to_owned(),
            Some(o) => format!("  ·  {o}'s vault is open"),
            None => String::new(),
        };
        p.text(
            &st.dim,
            r.x + 24.0 * k,
            r.y + 22.0 * k,
            &format!("{room}{open}"),
        );
        let b = Rect::new(r.right() - 130.0 * k, r.y, 130.0 * k, 26.0 * k);
        let here = super::mule_allowed(pg.state.cell, self.realm.as_ref());
        if self.mule_button(p, ctx, b, "Summon Vault", "Summon Vault", here) {
            self.mule.say("/mule".to_owned());
        }
        if ctx.over(&b) {
            let area = self.mule.area.as_deref().unwrap_or(mule::SUMMON_AREA);
            let tip = if here {
                "Calls your vault's vendor to you.".to_owned()
            } else {
                format!("Your vault's vendor can be summoned only in {area}.")
            };
            self.tip = Some(("Summon Vault".to_owned(), vec![tip]));
        }
        if self.mule.waiting(pg.now) && !self.mule.queue.is_empty() {
            let at = Rect::new(b.x - 210.0 * k, b.y, 200.0 * k, b.h);
            let tip = "DreamWeave takes one vault command every five seconds.".to_owned();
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
            0 => self.vault_view(p, ctx, body, pg, st),
            1 => self.search_view(p, ctx, body, pg, st),
            2 => self.sharing_view(p, ctx, body, pg, st),
            _ => self.activity_view(p, ctx, body, pg, st),
        }
        // DreamWeave's last answer to the page.
        if let Some((text, refused)) = &self.mule.said {
            let mut s = st.dim;
            s.colour = if *refused { RED } else { GREEN };
            let at = Rect::new(r.x, r.bottom() - said_h + 4.0 * k, r.w, 16.0 * k);
            let shown = p.fit(&s, text, at.w);
            p.text_in(&s, at, Align::Left, &shown);
        }
    }

    fn vault_view(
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
        p.text(&st.text, x, y, "Entries used");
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
        for line in p.wrap(
            &st.dim,
            "A whole stack of one item counts as one entry, however many it holds.",
            w,
        ) {
            p.text(&st.dim, x, y, &line);
            y += 15.0 * k;
        }
        let b = Rect::new(x, well.bottom() - 34.0 * k, 170.0 * k, 26.0 * k);
        if self.mule_button(
            p,
            ctx,
            b,
            "Buy 100 More Entries",
            "Buy 100 More Entries",
            true,
        ) {
            self.mule.say("/mule upgrade".to_owned());
        }
        if ctx.over(&b) {
            self.tip = Some((
                "Buy 100 More Entries".to_owned(),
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
        let label = "Combine partial salvage bags";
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
        // The open vault's filter.
        let fx = r.x + lw + 16.0 * k;
        let fw = r.right() - fx;
        titled(
            p,
            &st.card,
            fx,
            r.y,
            Mark::Piece("icon.lens"),
            "Show in the Open Vault",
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
                format!("{shown} of {total} entries shown.")
            }
            (None, true) => "Matches item names, spells and sets.".to_owned(),
            (_, false) => "Summon the vault to choose what it shows.".to_owned(),
        };
        p.text(&st.dim, fx, boxr.bottom() + 6.0 * k, &note);
        // Vaults shared with this character.
        let ty = boxr.bottom() + 36.0 * k;
        titled(
            p,
            &st.card,
            fx,
            ty,
            Mark::Piece("icon.players"),
            "Vaults Shared With You",
        );
        let list = Rect::new(fx, ty + 24.0 * k, fw, r.bottom() - ty - 24.0 * k);
        kit::well(p, list);
        if self.mule.shared.is_empty() {
            let mut y = list.y + 10.0 * k;
            for line in p.wrap(
                &st.dim,
                "A vault shows here when someone shares theirs with you or a search finds one.",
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
            let name = p.fit(&st.text, &format!("{}'s vault", s.name), name_w);
            p.text(&st.text, list.x + 10.0 * k, y + 3.0 * k, &name);
            if ctx.over(&Rect::new(list.x, y, b.x - list.x, row_h)) {
                let level = s.level.map_or("Shared with you", Level::words);
                self.tip = Some((format!("{}'s vault", s.name), vec![level.to_owned()]));
            }
            if self.mule_button(p, ctx, b, &format!("Open {}", s.name), "Open", true) {
                self.mule.say(format!("/mule {}", arg(&s.name)));
            }
        }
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
        let scopes = ["Every vault", "Your vault", "One vault"];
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
                    "Owner's name",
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
                let tip = "Searching the vaults".to_owned();
                self.busy_at(p, ctx, &st.dim, list, Align::Centre, "Searching", tip);
            } else {
                let note = if self.mule.scope == Scope::One {
                    "Opens that vault showing only what matches."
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
        // The rows: each vault's heading, its items, and what more it holds.
        let mut rows: Vec<Row> = Vec::new();
        for v in &search.vaults {
            let label = v.owner().map_or_else(
                || v.label.replace("mule", "vault"),
                |o| format!("{o}'s vault"),
            );
            let label = if v.label == "Your mule" {
                "Your vault".to_owned()
            } else {
                label
            };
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
                    "The vault opened showing {shown} of {total} entries."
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
                            &format!("Show in Vault {o}"),
                            "Show in Vault",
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
                .replace("mule(s)", "vaults");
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
            "Who Can Use Your Vault",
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
                let none = "You have not shared your vault with anyone.";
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
                "Character name",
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
            "Let them take items out as well",
        ) {
            self.mule.share_withdraw = v;
        }
        p.text(
            &st.dim,
            r.x,
            row.bottom() + 6.0 * k,
            "They can see everything in your vault. Sharing covers that one character only.",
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
        let b = Rect::new(r.right() - 110.0 * k, r.y - 2.0 * k, 110.0 * k, 22.0 * k);
        let reading = self.reading(Ask::MuleLog);
        if self.mule_button(
            p,
            ctx,
            b,
            "Read Again",
            if reading { "" } else { "Read Again" },
            !reading,
        ) {
            self.want(Ask::MuleLog);
        }
        if reading {
            self.value_busy(p, ctx, &st.dim, b, Align::Centre, Ask::MuleLog);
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
                "There is no recent activity on your vault.",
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

/// A row of the search's answer.
enum Row {
    Head(String),
    Item(String, u32),
    More(u32, Option<String>),
    Note(String),
}
