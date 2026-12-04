//! Auto-Loot's and Auto-Sell's settings under their rows on the Play Assistance tab: the loot
//! profile and its rules, the range and the switches; what Auto-Sell sells, when it goes and its
//! restock list. The run controller fills [`LootView`] and [`SellView`] from the character's file;
//! each change goes back as an [`AutomationRequest`]. Where the world does not allow the feature
//! every control is greyed and a click says the server's words.

use pyreal_client_contract::UiRequest;

use super::{AutomationRequest, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// One rule of the loot profile in plain words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleLine {
    pub name: String,
    /// "Keep", "Salvage", "Sell", "Keep up to 5".
    pub action: String,
    pub conditions: Vec<String>,
}

/// Auto-Loot's settings as the character's file holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootView {
    /// The loot profiles in the automation folder, by file name.
    pub profiles: Vec<String>,
    /// The profile chosen; `None` loots by the Keep marks only.
    pub profile: Option<String>,
    pub fellows: bool,
    pub chests: bool,
    pub salvage: bool,
    pub combine_bags: bool,
    pub tidy: bool,
    pub keep_unlearned: bool,
    pub viii_components: bool,
    /// Corpses and chests within this many metres.
    pub range: u32,
    /// The chosen profile's rules, in its order.
    pub rules: Vec<RuleLine>,
}

/// Auto-Sell's settings as the character's file holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SellView {
    pub junk: bool,
    pub profile: bool,
    pub free_slots: u32,
    /// Each ware to buy back, by name, and how many to carry.
    pub restock: Vec<(String, u32)>,
}

/// A change on Auto-Loot's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LootAsk {
    /// The profile by its file name; `None` for the Keep marks only.
    Profile(Option<String>),
    Fellows(bool),
    Chests(bool),
    Salvage(bool),
    CombineBags(bool),
    Tidy(bool),
    KeepUnlearned(bool),
    ViiiComponents(bool),
    Range(u32),
}

/// A change on Auto-Sell's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SellAsk {
    Junk(bool),
    Profile(bool),
    FreeSlots(u32),
    /// Carry this many of the ware; 0 takes it off the list.
    Restock {
        name: String,
        count: u32,
    },
}

/// The profile picker's first choice, no profile.
pub const NO_PROFILE: &str = "None (Keep marks only)";
/// What the picker says with no profiles in the folder.
pub const NO_PROFILES: &str =
    "There are no loot profiles yet. Import a .utl file from the Log tab.";
/// The ranges the row offers, metres.
pub const RANGES: [u32; 9] = [5, 10, 15, 20, 25, 30, 40, 50, 60];
/// The free slots Auto-Sell can go at.
pub const FREE_SLOTS: [u32; 9] = [0, 1, 2, 3, 5, 8, 10, 15, 20];
/// The counts a restock row steps through.
pub const COUNTS: [u32; 17] = [
    1, 2, 3, 4, 5, 10, 15, 20, 25, 50, 75, 100, 150, 200, 250, 500, 1000,
];
/// How many a ware added to the restock list starts at.
pub const NEW_COUNT: u32 = 10;
/// What the restock list says while it is empty.
pub const NO_RESTOCK: &str = "Nothing is bought back. Type a ware's name and click Add.";
/// The name box's own text while it is empty.
pub const WARE_HINT: &str = "A ware's name";
/// The text box of a ware's name to add.
pub const RESTOCK_FIELD: u32 = 0x0C4A_7700;

/// Auto-Loot's switches: each one's control name, its sentence and its tooltip.
pub const LOOT_SWITCHES: [(&str, &str, &str); 7] = [
    (
        "loot fellows",
        "Loot your fellows' kills too.",
        "Opens the corpses of creatures your fellowship killed as well as your own.",
    ),
    (
        "loot chests",
        "Open and loot chests too.",
        "Opens the chests near you and loots them by the same marks and profile.",
    ),
    (
        "loot salvage",
        "Salvage what the profile says to salvage.",
        "Salvages those items with the salvaging tool in your pack.",
    ),
    (
        "loot combine bags",
        "Combine salvage bags of one material.",
        "Puts part-full bags of one material together, by the profile's workmanship ranges.",
    ),
    (
        "loot tidy",
        "Tidy the pack after looting.",
        "Sorts the main pack as its Tidy button does, at most once a minute.",
    ),
    (
        "loot unlearned scrolls",
        "Keep scrolls of spells you can't learn yet.",
        "Takes one scroll of each spell you don't know and can't learn yet, because its school isn't trained or your skill is too low. It keeps the scroll unread for later.",
    ),
    (
        "loot level viii components",
        "Loot quills, inks and glyphs for level VIII spells.",
        "Takes the quills, inks and glyphs that the level VIII spells you don't know need, in the schools you have trained, up to what their scrolls need. It leaves Mana Scarabs, which vendors sell. Level VIII spells are only in End of Retail.",
    ),
];

/// Auto-Sell's switches: each one's control name, its sentence and its tooltip.
pub const SELL_SWITCHES: [(&str, &str, &str); 2] = [
    (
        "sell junk",
        "Sell the items you marked Junk.",
        "Items you marked Keep are never sold.",
    ),
    (
        "sell profile",
        "Sell what the loot profile says to sell.",
        "Items your loot profile's rules mark to sell.",
    ),
];

/// A range as its stepper says it.
#[must_use]
pub fn range_words(m: u32) -> String {
    format!("Within {m} metres")
}

/// A free-slot trigger as its stepper says it.
#[must_use]
pub fn free_slot_words(n: u32) -> String {
    match n {
        0 => "When the pack is full".to_owned(),
        1 => "When 1 slot is free".to_owned(),
        n => format!("When {n} slots are free"),
    }
}

/// The place in `steps` nearest at or above `v`.
fn nearest(steps: &[u32], v: u32) -> usize {
    steps
        .iter()
        .position(|s| *s >= v)
        .unwrap_or(steps.len() - 1)
}

/// The count one step from `n` along [`COUNTS`], down for `-1`.
#[must_use]
pub fn step_count(n: u32, step: i32) -> u32 {
    if step < 0 {
        COUNTS.iter().rev().find(|c| **c < n).copied().unwrap_or(1)
    } else {
        COUNTS.iter().find(|c| **c > n).copied().unwrap_or(n)
    }
}

/// A rule as one line: its name and what it does.
#[must_use]
pub fn rule_head(r: &RuleLine) -> String {
    format!("{}: {}.", r.name, r.action)
}

/// A rule's conditions as one line.
#[must_use]
pub fn rule_conditions(r: &RuleLine) -> String {
    if r.conditions.is_empty() {
        "Any item.".to_owned()
    } else {
        let mut c = r.conditions.join("; ");
        if let Some(f) = c.get(..1) {
            c = f.to_uppercase() + &c[1..];
        }
        format!("{c}.")
    }
}

/// Where the world refuses the feature: the sentence said on a click, and the tooltip's lines.
pub type Refused = Option<(String, Vec<String>)>;

/// What a page needs of its place in the window.
pub(crate) struct PageAt {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    /// The visible part of the list.
    pub area: Rect,
}

impl PageAt {
    fn seen(&self, r: &Rect) -> bool {
        r.y >= self.area.y - 1.0 && r.bottom() <= self.area.bottom() + 1.0
    }
}

impl Windows {
    /// A greyed control's click and hover: the server's words in the chat and the tooltip.
    fn refused_control(
        &mut self,
        ctx: &mut Ctx<'_>,
        r: Rect,
        title: &str,
        refused: &(String, Vec<String>),
        out: &mut Outcome,
    ) {
        if ctx.over(&r) && ctx.input.clicked(&r) {
            out.requests.push(UiRequest::DisplayChatText {
                feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                channel: pyreal_client_model::chat::text_type::DEFAULT,
                text: refused.0.clone(),
            });
        }
        if ctx.input.hover(&r) {
            self.automation_tip(title, refused.1.clone());
        }
    }

    /// A switch with its sentence beside it at `(x, y)`, `w` wide; its height and the new
    /// state when clicked.
    #[allow(clippy::too_many_arguments)]
    fn page_switch(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        at: &PageAt,
        (x, y, w): (f32, f32, f32),
        (name, label, tip): (&str, &str, &str),
        on: bool,
        refused: &Refused,
        out: &mut Outcome,
    ) -> (f32, Option<bool>) {
        let k = p.scale;
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let text = if refused.is_some() {
            small
        } else {
            small.colour(ctx.colours.text())
        };
        let cb = Rect::new(x, y, 20.0 * k, 18.0 * k);
        self.automation.controls.push((name.into(), cb));
        self.said(label);
        let mut ty = y + 1.0 * k;
        for l in p.wrap(&text, label, w - 28.0 * k) {
            p.text(&text, x + 28.0 * k, ty, &l);
            ty += 16.0 * k;
        }
        let mut changed = None;
        if !at.seen(&cb) {
            ctx.input.nav.note_hidden(cb);
        } else if let Some(r) = refused {
            kit::checkbox_greyed(p, cb, on);
            self.refused_control(ctx, cb, label, r, out);
        } else {
            changed = kit::checkbox(p, ctx, cb, on);
            if ctx.input.hover(&cb) {
                self.automation_tip(label, vec![tip.to_owned()]);
            }
        }
        (ty.max(y + 20.0 * k) - y + 4.0 * k, changed)
    }

    /// A stepper over `r` named `name`, greyed where refused: the place chosen.
    #[allow(clippy::too_many_arguments)]
    fn page_stepper(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        at: &PageAt,
        r: Rect,
        (name, tip): (&str, &str),
        names: &[String],
        i: usize,
        refused: &Refused,
        out: &mut Outcome,
    ) -> Option<usize> {
        self.automation.controls.push((name.into(), r));
        self.said(&names[i]);
        if !at.seen(&r) {
            ctx.input.nav.note_hidden(r);
            return None;
        }
        if let Some(why) = refused {
            let _ = kit::step_field(p, ctx, r, &names[i], (false, false), false);
            self.refused_control(ctx, r, name, why, out);
            return None;
        }
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        // A list of one comes back to where it was: nothing changes.
        let picked = kit::stepper(p, ctx, r, &refs, i).filter(|n| *n != i);
        if ctx.input.hover(&r) {
            self.automation_tip(&names[i], vec![tip.to_owned()]);
        }
        picked
    }

    /// Auto-Loot's settings from `at.top`; their height.
    #[allow(clippy::too_many_lines)]
    pub(super) fn loot_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        at: &PageAt,
        refused: &Refused,
        out: &mut Outcome,
    ) -> f32 {
        let Some(v) = self.automation.view.loot.clone() else {
            return 0.0;
        };
        let k = p.scale;
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let (x, w) = (at.left, at.width);
        let label_w = 70.0 * k;
        let pick_w = (230.0 * k).min(w - label_w);
        let mut y = at.top + 2.0 * k;
        let mut asks = Vec::new();
        // The profile.
        p.text(&small, x, y + 4.0 * k, "Profile");
        self.said("Profile");
        let mut names = vec![NO_PROFILE.to_owned()];
        names.extend(v.profiles.iter().cloned());
        let i = v
            .profile
            .as_ref()
            .and_then(|n| v.profiles.iter().position(|x| x.eq_ignore_ascii_case(n)))
            .map_or(0, |i| i + 1);
        // A profile named in the file but gone from the folder still reads as chosen.
        let (names, i) = match (&v.profile, i) {
            (Some(n), 0) => {
                let mut with = names.clone();
                with.push(n.clone());
                let at = with.len() - 1;
                (with, at)
            }
            _ => (names, i),
        };
        let r = Rect::new(x + label_w, y, pick_w, 22.0 * k);
        let tip = "The loot profile Auto-Loot and Auto-Sell use, from the loot folder in your \
                   automation folder. None loots only the items you marked Keep.";
        if let Some(n) = self.page_stepper(
            p,
            ctx,
            at,
            r,
            ("loot profile", tip),
            &names,
            i,
            refused,
            out,
        ) {
            let pick = (n > 0).then(|| names[n].clone());
            asks.push(LootAsk::Profile(pick.clone()));
            if let Some(l) = self.automation.view.loot.as_mut() {
                l.profile = pick;
                l.rules.clear();
            }
        }
        // The profile's rules, shown on asking.
        if !v.rules.is_empty() {
            let label = "Show Rules";
            let bw = kit::button_label_width(p, label) + 24.0 * k;
            let br = Rect::new(r.right() + 10.0 * k, y, bw, 22.0 * k);
            self.automation.controls.push(("loot rules".into(), br));
            self.said(label);
            if at.seen(&br) {
                if kit::button_lit(p, ctx, br, label, true, self.automation.loot_rules_shown) {
                    self.automation.loot_rules_shown = !self.automation.loot_rules_shown;
                }
                if ctx.input.hover(&br) {
                    self.automation_tip(
                        label,
                        vec![
                            "Lists the profile's rules in plain words. They are read only here."
                                .to_owned(),
                        ],
                    );
                }
            } else {
                ctx.input.nav.note_hidden(br);
            }
        }
        y += 28.0 * k;
        if v.profiles.is_empty() {
            p.text(&small, x + label_w, y, NO_PROFILES);
            self.said(NO_PROFILES);
            y += 20.0 * k;
        }
        // The range.
        p.text(&small, x, y + 4.0 * k, "Range");
        self.said("Range");
        let ranges: Vec<String> = RANGES.iter().map(|m| range_words(*m)).collect();
        let r = Rect::new(x + label_w, y, pick_w, 22.0 * k);
        let tip = "How far Auto-Loot goes for a corpse or a chest.";
        if let Some(n) = self.page_stepper(
            p,
            ctx,
            at,
            r,
            ("loot range", tip),
            &ranges,
            nearest(&RANGES, v.range),
            refused,
            out,
        ) {
            asks.push(LootAsk::Range(RANGES[n]));
            if let Some(l) = self.automation.view.loot.as_mut() {
                l.range = RANGES[n];
            }
        }
        y += 30.0 * k;
        // The switches, in two columns.
        let col = (w - 16.0 * k) / 2.0;
        let flags = [
            v.fellows,
            v.chests,
            v.salvage,
            v.combine_bags,
            v.tidy,
            v.keep_unlearned,
            v.viii_components,
        ];
        let (mut ly, mut ry) = (y, y);
        for (n, (sw, on)) in LOOT_SWITCHES.iter().zip(flags).enumerate() {
            let left = n % 2 == 0;
            let (cx, cy) = if left {
                (x, ly)
            } else {
                (x + col + 16.0 * k, ry)
            };
            let (h, changed) = self.page_switch(p, ctx, at, (cx, cy, col), *sw, on, refused, out);
            if left {
                ly += h;
            } else {
                ry += h;
            }
            if let Some(now) = changed {
                asks.push(match n {
                    0 => LootAsk::Fellows(now),
                    1 => LootAsk::Chests(now),
                    2 => LootAsk::Salvage(now),
                    3 => LootAsk::CombineBags(now),
                    4 => LootAsk::Tidy(now),
                    5 => LootAsk::KeepUnlearned(now),
                    _ => LootAsk::ViiiComponents(now),
                });
                if let Some(l) = self.automation.view.loot.as_mut() {
                    *[
                        &mut l.fellows,
                        &mut l.chests,
                        &mut l.salvage,
                        &mut l.combine_bags,
                        &mut l.tidy,
                        &mut l.keep_unlearned,
                        &mut l.viii_components,
                    ][n] = now;
                }
            }
        }
        y = ly.max(ry) + 2.0 * k;
        // The rules, read only.
        if self.automation.loot_rules_shown && !v.rules.is_empty() {
            let head = format!(
                "The rules of {}, first to last. The first rule an item meets decides it.",
                v.profile.as_deref().unwrap_or("the profile")
            );
            for l in p.wrap(&small, &head, w) {
                p.text(&small, x, y, &l);
                y += 16.0 * k;
            }
            self.said(&head);
            y += 2.0 * k;
            for rule in &v.rules {
                let h = rule_head(rule);
                p.text(&body, x, y, &h);
                self.said(&h);
                y += 17.0 * k;
                let c = rule_conditions(rule);
                for l in p.wrap(&small, &c, w - 14.0 * k) {
                    p.text(&small, x + 14.0 * k, y, &l);
                    y += 15.0 * k;
                }
                self.said(&c);
                y += 3.0 * k;
            }
        }
        for a in asks {
            self.automation.request(AutomationRequest::Loot(a));
        }
        y + 8.0 * k - at.top
    }

    /// Auto-Sell's settings from `at.top`; their height.
    #[allow(clippy::too_many_lines)]
    pub(super) fn sell_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        at: &PageAt,
        refused: &Refused,
        out: &mut Outcome,
    ) -> f32 {
        let Some(v) = self.automation.view.sell.clone() else {
            return 0.0;
        };
        let k = p.scale;
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let (x, w) = (at.left, at.width);
        let label_w = 70.0 * k;
        let pick_w = (230.0 * k).min(w - label_w);
        let mut y = at.top + 2.0 * k;
        let mut asks = Vec::new();
        // What it sells.
        let col = (w - 16.0 * k) / 2.0;
        let mut h_max: f32 = 0.0;
        for (n, (sw, on)) in SELL_SWITCHES.iter().zip([v.junk, v.profile]).enumerate() {
            let cx = x + (col + 16.0 * k) * n as f32;
            let (h, changed) = self.page_switch(p, ctx, at, (cx, y, col), *sw, on, refused, out);
            h_max = h_max.max(h);
            if let Some(now) = changed {
                asks.push(if n == 0 {
                    SellAsk::Junk(now)
                } else {
                    SellAsk::Profile(now)
                });
                if let Some(s) = self.automation.view.sell.as_mut() {
                    if n == 0 {
                        s.junk = now;
                    } else {
                        s.profile = now;
                    }
                }
            }
        }
        y += h_max + 4.0 * k;
        // When it goes.
        p.text(&small, x, y + 4.0 * k, "Goes");
        self.said("Goes");
        let slots: Vec<String> = FREE_SLOTS.iter().map(|n| free_slot_words(*n)).collect();
        let r = Rect::new(x + label_w, y, pick_w, 22.0 * k);
        let tip = "Auto-Sell walks to a vendor in sight when your packs have this many free \
                   slots or fewer.";
        if let Some(n) = self.page_stepper(
            p,
            ctx,
            at,
            r,
            ("sell free slots", tip),
            &slots,
            nearest(&FREE_SLOTS, v.free_slots),
            refused,
            out,
        ) {
            asks.push(SellAsk::FreeSlots(FREE_SLOTS[n]));
            if let Some(s) = self.automation.view.sell.as_mut() {
                s.free_slots = FREE_SLOTS[n];
            }
        }
        y += 30.0 * k;
        // The restock list.
        p.text(&small, x, y + 2.0 * k, "Restock");
        self.said("Restock");
        let list_x = x + label_w;
        let list_w = w - label_w;
        if v.restock.is_empty() {
            for l in p.wrap(&small, NO_RESTOCK, list_w) {
                p.text(&small, list_x, y + 2.0 * k, &l);
                y += 16.0 * k;
            }
            self.said(NO_RESTOCK);
            y += 6.0 * k;
        }
        let ware = if refused.is_some() {
            body.colour(ctx.colours.dim())
        } else {
            body
        };
        let count_w = 110.0 * k;
        let remove = "Remove";
        let remove_w = kit::button_label_width(p, remove) + 20.0 * k;
        for (name, count) in &v.restock {
            let rr = Rect::new(list_x + list_w - remove_w, y, remove_w, 22.0 * k);
            let cr = Rect::new(rr.x - 8.0 * k - count_w, y, count_w, 22.0 * k);
            let shown = p.fit(&ware, name, cr.x - 8.0 * k - list_x);
            p.text_in(
                &ware,
                Rect::new(list_x, y, cr.x - list_x, 22.0 * k),
                Align::Left,
                &shown,
            );
            self.said(name);
            let count_text = count.to_string();
            let count_name = format!("restock count {name}");
            self.automation.controls.push((count_name.clone(), cr));
            self.said(&count_text);
            let remove_name = format!("restock remove {name}");
            self.automation.controls.push((remove_name, rr));
            self.said(remove);
            if !at.seen(&cr) {
                ctx.input.nav.note_hidden(cr);
                ctx.input.nav.note_hidden(rr);
            } else if let Some(why) = refused {
                let _ = kit::step_field(p, ctx, cr, &count_text, (false, false), true);
                let _ = kit::button(p, ctx, rr, remove, false);
                self.refused_control(ctx, cr, name, why, out);
                self.refused_control(ctx, rr, remove, why, out);
            } else {
                if let Some(step) =
                    kit::step_field(p, ctx, cr, &count_text, (*count > 1, true), true)
                {
                    asks.push(SellAsk::Restock {
                        name: name.clone(),
                        count: step_count(*count, step),
                    });
                }
                if kit::button(p, ctx, rr, remove, true) {
                    asks.push(SellAsk::Restock {
                        name: name.clone(),
                        count: 0,
                    });
                }
                if ctx.input.hover(&cr) {
                    self.automation_tip(
                        name,
                        vec![format!(
                            "Auto-Sell buys {name} at the vendor until you carry {count}."
                        )],
                    );
                }
            }
            y += 26.0 * k;
        }
        // A ware to add.
        let add = "Add";
        let add_w = kit::button_label_width(p, add) + 24.0 * k;
        let ar = Rect::new(list_x + list_w - add_w, y, add_w, 22.0 * k);
        let tr = Rect::new(list_x, y, ar.x - 8.0 * k - list_x, 22.0 * k);
        self.automation.controls.push(("restock name".into(), tr));
        self.automation.controls.push(("restock add".into(), ar));
        self.said(add);
        let typed = self.automation.restock_name.trim().to_owned();
        if !at.seen(&tr) {
            ctx.input.nav.note_hidden(tr);
            ctx.input.nav.note_hidden(ar);
        } else if let Some(why) = refused {
            kit::field_ground(p, tr, false);
            p.text_in(&small, tr.offset(8.0 * k, 0.0), Align::Left, WARE_HINT);
            let _ = kit::button(p, ctx, ar, add, false);
            self.refused_control(ctx, tr, WARE_HINT, why, out);
            self.refused_control(ctx, ar, add, why, out);
        } else {
            let mut name = std::mem::take(&mut self.automation.restock_name);
            let entered =
                kit::text_box(p, ctx, tr, &mut name, &mut self.typing_field, RESTOCK_FIELD);
            if name.is_empty() && self.typing_field != RESTOCK_FIELD {
                p.text_in(&small, tr.offset(8.0 * k, 0.0), Align::Left, WARE_HINT);
            }
            self.automation.restock_name = name;
            let clicked = kit::button(p, ctx, ar, add, !typed.is_empty());
            if (clicked || entered) && !typed.is_empty() {
                let count = v
                    .restock
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(&typed))
                    .map_or(NEW_COUNT, |(_, c)| *c);
                asks.push(SellAsk::Restock { name: typed, count });
                self.automation.restock_name.clear();
            }
            if ctx.input.hover(&ar) {
                self.automation_tip(
                    add,
                    vec![format!(
                        "Adds the ware to the restock list, {NEW_COUNT} to carry. Its name is the \
                         vendor's name for it."
                    )],
                );
            }
        }
        y += 30.0 * k;
        // The view follows at once, so a second click steps from the new count.
        for a in &asks {
            if let (SellAsk::Restock { name, count }, Some(s)) =
                (a, self.automation.view.sell.as_mut())
            {
                match s
                    .restock
                    .iter()
                    .position(|(n, _)| n.eq_ignore_ascii_case(name))
                {
                    Some(i) if *count == 0 => {
                        s.restock.remove(i);
                    }
                    Some(i) => s.restock[i].1 = *count,
                    None if *count > 0 => s.restock.push((name.clone(), *count)),
                    None => {}
                }
            }
        }
        for a in asks {
            self.automation.request(AutomationRequest::Sell(a));
        }
        y + 4.0 * k - at.top
    }
}
