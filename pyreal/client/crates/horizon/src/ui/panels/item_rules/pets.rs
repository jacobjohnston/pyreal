//! The Items window's Pets section, RynthAi's Mini Remote Pets tab: the type and sort shown, the
//! Summon, Despawn, Scan pack and Add sel. keys, the pet out, each type's own settings, the
//! essences of the type with three lines of their stats, and the healing pet's settings.

use pyreal_rynthai_panel::flat::{self, Look, RowMark, CONTROL_H};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::fixed;
use pyreal_rynthai_panel::ui::Face;

use super::super::automation::PetsAsk;
use super::super::monster_rules::model::DAMAGE;
use super::pen::{Ask, Pen};
use super::{ItemsAsk, PetCareView, PetKind, PetRowView, PetsTabView};
use crate::draw::Rect;

/// The sorts RynthAi's Pets tab offers, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PetSort {
    #[default]
    Priority,
    Bond,
    Potency,
    BreedReady,
    Level,
    Uses,
    Name,
}

impl PetSort {
    pub const ALL: [Self; 7] = [
        Self::Priority,
        Self::Bond,
        Self::Potency,
        Self::BreedReady,
        Self::Level,
        Self::Uses,
        Self::Name,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Priority => "Priority",
            Self::Bond => "Bond",
            Self::Potency => "Potency",
            Self::BreedReady => "Breed ready",
            Self::Level => "Level",
            Self::Uses => "Uses",
            Self::Name => "Name",
        }
    }
}

/// The section's open list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PetPopup {
    Kind,
    Sort,
    Element,
    /// A row's menu, by the essence's id.
    Row(u32),
}

/// A number row of the healing pet's settings: its control's name, label, unit, value and range.
type NumberRow<'a> = (&'a str, &'a str, &'a str, u32, (u32, u32));

/// How often unappraised essences are appraised, and how many at a time, as RynthAi does it.
const APPRAISE_EVERY: f64 = 2.0;
const APPRAISE_AT_ONCE: usize = 2;
/// An essence row's height, three lines of stats.
const LINE: f32 = 15.0;
/// The most monsters a summon waits for, as RynthAi keeps it.
const MOST_MONSTERS: u32 = 20;
/// The most charges Refill at or below takes, as RynthAi keeps it.
const REFILL_AT_MOST: u32 = 999;

/// What `a` changes in `v`, so the section shows it before the client's next word.
pub(super) fn apply(v: &mut PetsTabView, a: &PetsAsk) {
    match a {
        PetsAsk::Summon(b) => v.summon = *b,
        PetsAsk::Monsters(n) => v.monsters = *n,
        PetsAsk::Refill(b) => v.refill = *b,
        PetsAsk::RefillAt(n) => v.refill_at = *n,
        PetsAsk::Element(e) => v.element.clone_from(e),
        PetsAsk::Range(_) | PetsAsk::KiteMetres(_) | PetsAsk::KiteTagFirst(_) => {}
    }
}

/// The rows of `kind` in `sort`'s order, as RynthAi sorts them.
#[must_use]
pub fn sorted(rows: &[PetRowView], kind: PetKind, sort: PetSort) -> Vec<&PetRowView> {
    let mut out: Vec<&PetRowView> = rows.iter().filter(|r| r.kind == kind).collect();
    let name = |a: &PetRowView, b: &PetRowView| a.name.to_lowercase().cmp(&b.name.to_lowercase());
    out.sort_by(|a, b| {
        let first = match sort {
            PetSort::Priority => b.chosen.cmp(&a.chosen).then(
                a.priority
                    .unwrap_or(usize::MAX)
                    .cmp(&b.priority.unwrap_or(usize::MAX)),
            ),
            PetSort::Bond => b.bond.cmp(&a.bond),
            PetSort::Potency => b
                .stored_potency
                .cmp(&a.stored_potency)
                .then(b.active_potency.cmp(&a.active_potency)),
            PetSort::BreedReady => b.breed_ready.cmp(&a.breed_ready).then(b.bond.cmp(&a.bond)),
            PetSort::Level => b.level.cmp(&a.level),
            PetSort::Uses => b.uses.cmp(&a.uses),
            PetSort::Name => std::cmp::Ordering::Equal,
        };
        first.then_with(|| name(a, b))
    });
    out
}

/// The first line's colour by the damage the pet deals, as RynthAi colours it.
fn damage_colour(damage: &str, plain: u32) -> u32 {
    match damage {
        "Fire" => 0xFFFF_8C4D,
        "Cold" => 0xFF8C_CCFF,
        "Acid" => 0xFF8C_F273,
        "Lightning" => 0xFFD9_B3FF,
        "Nether" => 0xFFBF_80E6,
        _ => plain,
    }
}

impl Pen<'_, '_, '_, '_> {
    /// Appraises the essences no appraisal has come for, two every two seconds.
    pub(super) fn appraise_pets(&mut self) {
        let Some(v) = &self.data.view.pets else {
            return;
        };
        let now = self.ui.ctx.time;
        let due = self
            .s
            .appraised_at
            .is_none_or(|at| now - at >= APPRAISE_EVERY || now < at);
        if !due {
            return;
        }
        self.s.appraised_at = Some(now);
        let ids: Vec<u32> = v
            .rows
            .iter()
            .filter(|r| !r.appraised)
            .take(APPRAISE_AT_ONCE)
            .map(|r| r.id)
            .collect();
        self.asks.extend(ids.into_iter().map(Ask::Appraise));
    }

    /// A label at the left of a line, dim; where the control after it starts.
    fn lead(&mut self, x: f32, y: f32, w: f32, words: &str) -> f32 {
        let h = self.u(CONTROL_H);
        let dim = self.ui.t.dim;
        self.words(Rect::new(x, y, w, h), Face::Narrow11, dim, words);
        x + w
    }

    /// The Pets section from `y` in `r`; the anchor of its list open this frame.
    pub(super) fn pets(&mut self, r: Rect, y: &mut f32) -> Option<Rect> {
        // The section comes with the client's first word of the essences.
        let v = self.data.view.pets.clone()?;
        self.s.pets_top = Some(*y);
        *y = flat::section(&mut self.ui, r.x, *y, r.w, "Pets");
        let mut anchor = None;
        let h = self.u(CONTROL_H);
        let kind = self.s.pet_kind;
        // Type and sort.
        let x = self.lead(r.x, *y, self.u(40.0), "Type");
        let b = Rect::new(x, *y, self.u(100.0), h);
        if flat::dropdown(&mut self.ui, "pet type", b, kind.name(), Look::Plain) {
            self.toggle_popup(PetPopup::Kind);
        }
        if self.s.pet_popup == Some(PetPopup::Kind) {
            anchor = Some(b);
        }
        let x = self.lead(b.right() + self.u(12.0), *y, self.u(36.0), "Sort");
        let b = Rect::new(x, *y, self.u(110.0), h);
        if flat::dropdown(
            &mut self.ui,
            "pet sort",
            b,
            self.s.pet_sort.name(),
            Look::Plain,
        ) {
            self.toggle_popup(PetPopup::Sort);
        }
        if self.s.pet_popup == Some(PetPopup::Sort) {
            anchor = Some(b);
        }
        *y += h + self.u(4.0);
        self.pet_keys(r, y, &v, kind);
        // The pet out.
        let t = self.ui.t;
        let line = Rect::new(r.x, *y, r.w, self.u(18.0));
        match &v.active {
            Some(name) => {
                self.words(
                    line,
                    Face::Narrow11,
                    t.accent,
                    &format!("Active summon: {name}"),
                );
            }
            None => {
                self.words(line, Face::Narrow11, t.dim, "Active summon: none");
            }
        }
        *y += line.h + self.u(2.0);
        if let Some(a) = self.kind_options(r, y, &v, kind) {
            anchor = Some(a);
        }
        if let Some(a) = self.pet_rows(r, y, &v, kind) {
            anchor = Some(a);
        }
        *y += self.u(8.0);
        self.healing(r, y, &v);
        *y += self.u(12.0);
        anchor
    }

    fn toggle_popup(&mut self, p: PetPopup) {
        self.s.picking = None;
        self.s.popup_rect = None;
        self.s.pet_popup = if self.s.pet_popup == Some(p) {
            None
        } else {
            Some(p)
        };
    }

    /// Summon, Despawn, Scan pack and Add sel.
    fn pet_keys(&mut self, r: Rect, y: &mut f32, v: &PetsTabView, kind: PetKind) {
        let h = self.u(CONTROL_H);
        let w = self.u(84.0);
        let gap = self.u(4.0);
        let top = *y;
        let mut x = r.x;
        let mut at = |_: &mut Self| {
            let b = Rect::new(x, top, w, h);
            x += w + gap;
            b
        };
        let b = at(self);
        if flat::key_tip(
            &mut self.ui,
            "pet summon",
            b,
            "Summon",
            Look::Plain,
            "Summon\nSummons the highlighted pet, or the one checked for this type.",
        ) {
            self.ask(ItemsAsk::PetSummon(self.s.pet_lit, kind));
        }
        let b = at(self);
        let look = if v.active.is_some() {
            Look::Plain
        } else {
            Look::Off("No pet of yours is out.")
        };
        if flat::key_tip(
            &mut self.ui,
            "pet despawn",
            b,
            "Despawn",
            look,
            "Despawn\nDismisses your pet that is out.",
        ) {
            self.ask(ItemsAsk::PetDespawn);
        }
        let b = at(self);
        if flat::key_tip(
            &mut self.ui,
            "pet scan",
            b,
            "Scan pack",
            Look::Plain,
            "Scan pack\nAppraises every pet essence carried, for its bond, potency and breeding.",
        ) {
            let ids: Vec<u32> = v.rows.iter().map(|r| r.id).collect();
            self.s.said = Some(match ids.len() {
                0 => "No pet essence is carried.".to_owned(),
                1 => "Appraising 1 pet.".to_owned(),
                n => format!("Appraising {n} pets."),
            });
            self.asks.extend(ids.into_iter().map(Ask::Appraise));
        }
        let b = at(self);
        let selected = self
            .data
            .selected
            .as_ref()
            .and_then(|(id, _)| v.rows.iter().find(|r| r.id == *id))
            .cloned();
        let look = match &selected {
            None => Look::Off("Select a pet essence in your pack first."),
            Some(_) => Look::Plain,
        };
        let says = format!(
            "Add sel.\nMakes the essence selected in your pack a {} pet.",
            kind.name().to_lowercase()
        );
        if flat::key_tip(&mut self.ui, "pet add selected", b, "Add sel.", look, &says) {
            if let Some(row) = selected {
                self.ask(ItemsAsk::PetKind(row.name.clone(), Some(kind)));
                self.s.said = Some(format!(
                    "{} is now a {} pet.",
                    row.name,
                    kind.name().to_lowercase()
                ));
            }
        }
        *y += h + self.u(4.0);
    }

    /// The options of the type shown; the element list's anchor while open.
    fn kind_options(
        &mut self,
        r: Rect,
        y: &mut f32,
        v: &PetsTabView,
        kind: PetKind,
    ) -> Option<Rect> {
        let h = self.u(CONTROL_H);
        let mut anchor = None;
        match kind {
            PetKind::Combat => {
                let b = Rect::new(r.x, *y, self.u(250.0), h);
                if self.ui.ctx.over_quiet(&b) {
                    self.ui.tip_text("Summon when monsters are near\nAuto-Combat summons a combat pet from the essences checked here when enough monsters are near.");
                }
                if let Some(on) = flat::check(
                    &mut self.ui,
                    "pet summon near",
                    b,
                    "Summon when monsters are near",
                    v.summon,
                    Look::Plain,
                ) {
                    self.asks.push(Ask::Summons(PetsAsk::Summon(on)));
                }
                let x = self.lead(b.right() + self.u(8.0), *y, self.u(96.0), "Monsters near");
                let nb = Rect::new(x, *y, self.u(100.0), h);
                if let Some(n) =
                    self.number("pet monsters near", "Monsters near", nb, v.monsters, (1, MOST_MONSTERS))
                {
                    self.asks.push(Ask::Summons(PetsAsk::Monsters(n)));
                }
                *y += h + self.u(2.0);
                let b = Rect::new(r.x, *y, self.u(330.0), h);
                if let Some(on) = flat::check(
                    &mut self.ui,
                    "pet refill",
                    b,
                    "Refill empty essences with Encapsulated Spirit",
                    v.refill,
                    Look::Plain,
                ) {
                    self.asks.push(Ask::Summons(PetsAsk::Refill(on)));
                }
                let x = self.lead(b.right() + self.u(8.0), *y, self.u(120.0), "Refill at or Below");
                let nb = Rect::new(x, *y, self.u(100.0), h);
                if self.ui.ctx.over_quiet(&nb) {
                    self.ui.tip_text("Refill at or Below\nBetween fights, refill pet essences with this many charges or fewer. Set to 0 to refill only empty essences.");
                }
                if let Some(n) = self.number(
                    "pet refill at",
                    "Refill at or Below",
                    nb,
                    v.refill_at,
                    (0, REFILL_AT_MOST),
                ) {
                    self.asks.push(Ask::Summons(PetsAsk::RefillAt(n)));
                }
                *y += h + self.u(2.0);
                let x = self.lead(r.x, *y, self.u(90.0), "Pet element");
                let b = Rect::new(x, *y, self.u(150.0), h);
                let shown = v.element.as_deref().map_or("By its weakness", |k| {
                    DAMAGE
                        .iter()
                        .find(|(key, _)| *key == k)
                        .map_or(k, |(_, n)| n)
                });
                if self.ui.ctx.over_quiet(&b) && self.s.pet_popup != Some(PetPopup::Element) {
                    self.ui.tip_text("Pet element\nThe element of the combat pet summoned where a monster's rule names none. By its weakness summons the pet the monster is weakest to.");
                }
                if flat::dropdown(&mut self.ui, "pet element", b, shown, Look::Plain) {
                    self.toggle_popup(PetPopup::Element);
                }
                if self.s.pet_popup == Some(PetPopup::Element) {
                    anchor = Some(b);
                }
                *y += h + self.u(2.0);
                self.plain(
                    r.x,
                    y,
                    r.w,
                    "Tick pets to add them to the summon list. With the sort at Priority the arrows set the order.",
                );
            }
            PetKind::Healing => self.plain(
                r.x,
                y,
                r.w,
                "Tick one healing pet. With none checked the first Healing Buddy or Dule box is used. Its settings are below.",
            ),
            PetKind::Cosmetic => {
                let c = v.care.clone();
                let b = Rect::new(r.x, *y, self.u(190.0), h);
                if self.ui.ctx.over_quiet(&b) {
                    self.ui.tip_text("Keep cosmetic pet out\nIn peace mode only. It is dismissed when the combat summoner needs the pet slot.");
                }
                if let Some(on) = flat::check(
                    &mut self.ui,
                    "pet cosmetic out",
                    b,
                    "Keep cosmetic pet out",
                    c.cosmetic_out,
                    Look::Plain,
                ) {
                    self.ask(ItemsAsk::PetCare(PetCareView {
                        cosmetic_out: on,
                        ..c.clone()
                    }));
                }
                let x = self.lead(b.right() + self.u(8.0), *y, self.u(80.0), "Respawn");
                let nb = Rect::new(x, *y, self.u(100.0), h);
                if let Some(n) =
                    self.number("pet cosmetic again", "Respawn", nb, c.cosmetic_again, (5, 600))
                {
                    self.ask(ItemsAsk::PetCare(PetCareView {
                        cosmetic_again: n,
                        ..c.clone()
                    }));
                }
                let x = nb.right() + self.u(8.0);
                let dim = self.ui.t.dim;
                self.words(Rect::new(x, *y, r.right() - x, h), Face::Narrow10, dim, "seconds");
                *y += h + self.u(2.0);
                let status = format!("Tick one cosmetic pet. {}", v.cosmetic_status);
                self.plain(r.x, y, r.w, status.trim_end());
            }
        }
        *y += self.u(4.0);
        anchor
    }

    /// The essences of the type shown, each with its tick, its three lines and its arrows; the
    /// row menu's anchor while open.
    fn pet_rows(&mut self, r: Rect, y: &mut f32, v: &PetsTabView, kind: PetKind) -> Option<Rect> {
        let rows: Vec<PetRowView> = sorted(&v.rows, kind, self.s.pet_sort)
            .into_iter()
            .cloned()
            .collect();
        if rows.is_empty() {
            let says = match kind {
                PetKind::Cosmetic => "No cosmetic pets yet. Select an essence in your pack and press Add sel., or right-click a pet of another type.".to_owned(),
                k => format!("No {} pet essences carried.", k.name().to_lowercase()),
            };
            self.plain(r.x, y, r.w, &says);
            return None;
        }
        let arrows = kind == PetKind::Combat && self.s.pet_sort == PetSort::Priority;
        let t = self.ui.t;
        let line = self.u(LINE);
        let (kw, kh) = (self.u(22.0), self.u(20.0));
        let mut anchor = None;
        for (i, row) in rows.iter().enumerate() {
            let rr = Rect::new(r.x, *y, r.w, 3.0 * line + self.u(6.0));
            let lit = self.s.pet_lit == Some(row.id);
            flat::table_row(
                &mut self.ui,
                rr,
                i,
                RowMark {
                    selected: lit,
                    ..RowMark::default()
                },
            );
            let tick = Rect::new(
                rr.x + self.u(4.0),
                rr.y + self.u(2.0),
                self.u(22.0),
                self.u(20.0),
            );
            if let Some(on) = flat::check(
                &mut self.ui,
                &format!("pet tick {}", row.id),
                tick,
                "",
                row.chosen,
                Look::Plain,
            ) {
                self.ask(ItemsAsk::PetPick(row.name.clone(), kind, on));
            }
            let ends = if arrows { 2.0 * kw + self.u(8.0) } else { 0.0 };
            let lx = tick.right() + self.u(6.0);
            let lines = Rect::new(lx, rr.y, rr.right() - lx - ends, rr.h);
            self.ui.note(&format!("pet row {}", row.id), lines);
            // A click highlights the row for Summon; a right-click opens its menu.
            if self.ui.ctx.input.right_clicked(&lines) {
                self.s.picking = None;
                self.s.popup_rect = None;
                self.s.pet_popup = Some(PetPopup::Row(row.id));
            } else if self.ui.ctx.input.clicked(&lines) {
                self.s.pet_lit = if lit { None } else { Some(row.id) };
            }
            if self.s.pet_popup == Some(PetPopup::Row(row.id)) {
                anchor = Some(Rect::new(
                    self.ui.ctx.input.mouse.0.min(lines.right()),
                    lines.y,
                    1.0,
                    line,
                ));
            }
            let first = damage_colour(&row.damage, t.text);
            let third = if row.empty { fixed::HP_TEXT } else { t.dim };
            let ly = rr.y + self.u(3.0);
            let indent = self.u(10.0);
            self.words(
                Rect::new(lx, ly, lines.w, line),
                Face::Narrow11,
                first,
                &row.lines[0],
            );
            self.words(
                Rect::new(lx + indent, ly + line, lines.w - indent, line),
                Face::Narrow10,
                fixed::GOLD,
                &row.lines[1],
            );
            self.words(
                Rect::new(lx + indent, ly + 2.0 * line, lines.w - indent, line),
                Face::Narrow10,
                third,
                &row.lines[2],
            );
            if arrows && row.chosen {
                let ky = rr.y + (rr.h - kh) / 2.0;
                let dn = Rect::new(rr.right() - kw - self.u(4.0), ky, kw, kh);
                let up = Rect::new(dn.x - kw - self.u(2.0), ky, kw, kh);
                if self.row_key(
                    &format!("pet up {}", row.id),
                    up,
                    Glyph::CaretUp,
                    Look::Plain,
                    "Move Up\nSummoned before the pet above.",
                ) {
                    self.ask(ItemsAsk::PetMove(row.name.clone(), true));
                }
                if self.row_key(
                    &format!("pet down {}", row.id),
                    dn,
                    Glyph::CaretDown,
                    Look::Plain,
                    "Move Down\nSummoned after the pet below.",
                ) {
                    self.ask(ItemsAsk::PetMove(row.name.clone(), false));
                }
            }
            *y += rr.h;
        }
        anchor
    }

    /// RynthAi's Healing pet settings.
    fn healing(&mut self, r: Rect, y: &mut f32, v: &PetsTabView) {
        let t = self.ui.t;
        let lh = self.u(18.0);
        flat::label(&mut self.ui, r.x, *y, lh, "Healing pet settings", t.dim);
        *y += lh + self.u(4.0);
        let c = v.care.clone();
        let h = self.u(CONTROL_H);
        let b = Rect::new(r.x, *y, self.u(320.0), h);
        if let Some(on) = flat::check(
            &mut self.ui,
            "pet heal on",
            b,
            "Summon the healing pet when health is low",
            c.heal,
            Look::Plain,
        ) {
            self.ask(ItemsAsk::PetCare(PetCareView {
                heal: on,
                ..c.clone()
            }));
        }
        *y += h + self.u(2.0);
        let pet = if c.heal_pet.trim().is_empty() {
            "The healing pet is the first Healing Buddy or Dule box carried. Tick one under the Healing type.".to_owned()
        } else {
            format!(
                "The healing pet is {}. Tick another under the Healing type.",
                c.heal_pet
            )
        };
        self.plain(r.x, y, r.w, &pet);
        *y += self.u(2.0);
        let lw = self.u(150.0);
        let rows: [NumberRow<'_>; 4] = [
            (
                "pet heal below",
                "Health percent",
                "percent of your health calls it",
                c.heal_below,
                (10, 99),
            ),
            (
                "pet heal least",
                "Not below",
                "health points, or it would come too late",
                c.heal_least,
                (0, 9999),
            ),
            (
                "pet heal again",
                "Respawn delay",
                "seconds before the next one",
                c.heal_again,
                (1, 3600),
            ),
            (
                "pet heal wait",
                "Heal timeout",
                "seconds it is given to heal",
                c.heal_wait,
                (5, 3600),
            ),
        ];
        for (i, (name, label, unit, value, range)) in rows.into_iter().enumerate() {
            let x = self.lead(r.x, *y, lw, label);
            let nb = Rect::new(x, *y, self.u(110.0), h);
            if let Some(n) = self.number(name, label, nb, value, range) {
                let mut next = c.clone();
                match i {
                    0 => next.heal_below = n,
                    1 => next.heal_least = n,
                    2 => next.heal_again = n,
                    _ => next.heal_wait = n,
                }
                self.ask(ItemsAsk::PetCare(next));
            }
            let x = nb.right() + self.u(8.0);
            let dim = self.ui.t.dim;
            self.words(
                Rect::new(x, *y, r.right() - x, h),
                Face::Narrow10,
                dim,
                unit,
            );
            *y += h + self.u(2.0);
        }
        let b = Rect::new(r.x, *y, self.u(220.0), h);
        if let Some(on) = flat::check(
            &mut self.ui,
            "pet heal dismiss",
            b,
            "Dismiss after the heal",
            c.heal_dismiss,
            Look::Plain,
        ) {
            self.ask(ItemsAsk::PetCare(PetCareView {
                heal_dismiss: on,
                ..c.clone()
            }));
        }
        *y += h + self.u(2.0);
        if !v.heal_status.is_empty() {
            self.plain(r.x, y, r.w, &v.heal_status);
        }
    }

    /// The section's open list hung from `anchor` in `body`.
    pub(super) fn pet_popup(&mut self, body: Rect, anchor: Rect) {
        let Some(open) = self.s.pet_popup else {
            return;
        };
        let Some(v) = self.data.view.pets.clone() else {
            self.s.pet_popup = None;
            return;
        };
        match open {
            PetPopup::Kind => {
                let rows: Vec<(&str, &str)> = PetKind::ALL.iter().map(|k| (k.name(), "")).collect();
                let at = PetKind::ALL.iter().position(|k| *k == self.s.pet_kind);
                let (r, clicked) = flat::menu(&mut self.ui, "pet type", anchor, body, &rows, at);
                self.s.popup_rect = Some(r);
                if let Some(i) = clicked {
                    self.s.pet_kind = PetKind::ALL[i];
                    self.s.pet_lit = None;
                    self.s.pet_popup = None;
                }
            }
            PetPopup::Sort => {
                let rows: Vec<(&str, &str)> = PetSort::ALL.iter().map(|k| (k.name(), "")).collect();
                let at = PetSort::ALL.iter().position(|k| *k == self.s.pet_sort);
                let (r, clicked) = flat::menu(&mut self.ui, "pet sort", anchor, body, &rows, at);
                self.s.popup_rect = Some(r);
                if let Some(i) = clicked {
                    self.s.pet_sort = PetSort::ALL[i];
                    self.s.pet_popup = None;
                }
            }
            PetPopup::Element => {
                let rows: Vec<(&str, &str)> = DAMAGE
                    .iter()
                    .map(|(k, n)| {
                        if k.is_empty() {
                            ("By its weakness", "")
                        } else {
                            (*n, "")
                        }
                    })
                    .collect();
                let key = v.element.clone().unwrap_or_default();
                let at = DAMAGE.iter().position(|(k, _)| *k == key);
                let (r, clicked) = flat::menu(&mut self.ui, "pet element", anchor, body, &rows, at);
                self.s.popup_rect = Some(r);
                if let Some(i) = clicked {
                    let k = DAMAGE[i].0;
                    let e = (!k.is_empty()).then(|| k.to_owned());
                    self.asks.push(Ask::Summons(PetsAsk::Element(e)));
                    self.s.pet_popup = None;
                }
            }
            PetPopup::Row(id) => {
                let Some(row) = v.rows.iter().find(|r| r.id == id).cloned() else {
                    self.s.pet_popup = None;
                    return;
                };
                let mut acts: Vec<(String, Option<Option<PetKind>>)> =
                    vec![("Summon".to_owned(), None)];
                for k in PetKind::ALL.into_iter().filter(|k| *k != row.kind) {
                    acts.push((format!("Move to {}", k.name()), Some(Some(k))));
                }
                if row.assigned {
                    acts.push(("Clear type override".to_owned(), Some(None)));
                }
                let rows: Vec<(&str, &str)> = acts.iter().map(|(l, _)| (l.as_str(), "")).collect();
                let (r, clicked) = flat::menu(&mut self.ui, "pet row", anchor, body, &rows, None);
                self.s.popup_rect = Some(r);
                if let Some(i) = clicked {
                    match acts[i].1 {
                        None => self.ask(ItemsAsk::PetSummon(Some(row.id), row.kind)),
                        Some(to) => self.ask(ItemsAsk::PetKind(row.name.clone(), to)),
                    }
                    self.s.pet_popup = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u32, name: &str, chosen: bool, priority: Option<usize>, bond: i32) -> PetRowView {
        PetRowView {
            id,
            name: name.into(),
            chosen,
            priority,
            bond,
            ..PetRowView::default()
        }
    }

    #[test]
    fn the_rows_sort_as_rynthais_pets_tab_sorts_them() {
        let rows = [
            row(1, "Bee", false, None, 5),
            row(2, "Ant", true, Some(1), 1),
            row(3, "Cat", true, Some(0), 5),
            PetRowView {
                kind: PetKind::Healing,
                ..row(4, "Doe", true, None, 9)
            },
        ];
        let names = |s| {
            sorted(&rows, PetKind::Combat, s)
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(PetSort::Priority), ["Cat", "Ant", "Bee"]);
        assert_eq!(names(PetSort::Bond), ["Bee", "Cat", "Ant"]);
        assert_eq!(names(PetSort::Name), ["Ant", "Bee", "Cat"]);
    }
}
