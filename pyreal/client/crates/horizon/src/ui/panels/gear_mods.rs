//! DreamWeave's item mods in the interface: the DreamWeave window's Mods page, which adds up the
//! mods on what is worn with those that do nothing yet first, and the marks on a mod's line in
//! an item's details.
//!
//! The mods are read from each item's assessment ([`pyreal_presentation::item_mods`]). A gear
//! mod that needs a class ability does nothing while the character has no rank in it, as the
//! DreamWeave window last read the ranks; the page has them read as it opens.

use pyreal_client_contract::UiRequest;
use pyreal_presentation::item_mods::{self, Ability, Kind, Line, Total};

use super::dreamweave::catalog::Catalog;
use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::appraisals;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// A roll this near the mod's best, in percent, is drawn in green.
pub const HIGH_ROLL: u32 = 90;

/// The gap between the page's own requests to assess a worn item, in seconds.
const ASSESS_GAP: f64 = 0.25;

/// What the page says over its list.
const INTRO: &str = "The mods on what you wear, added up. Mods that do nothing yet come first.";
const NOTHING: &str = "Nothing you wear has a mod.";
const CAPPED: &str = "Some mods stop adding after three perfect rolls.";
const RANKS_UNREAD: &str = "Your class ability ranks are not read yet.";

/// Whether a gear mod works for the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Works {
    Yes,
    /// The character has no rank in the ability it needs.
    No,
    /// It needs an ability whose rank has not been read.
    Unknown,
}

/// Whether a mod with `ability`'s note works, by the ranks in `catalog`.
#[must_use]
pub fn works(ability: &Ability, catalog: &Catalog) -> Works {
    let Ability::Requires(name) = ability else {
        return Works::Yes;
    };
    let known = catalog
        .abilities
        .iter()
        .find(|a| a.display.eq_ignore_ascii_case(name));
    match known {
        Some(a) if a.rank > 0 => Works::Yes,
        Some(_) => Works::No,
        None => Works::Unknown,
    }
}

/// A mod line of an item's details in coloured pieces: a roll of [`HIGH_ROLL`] or more in green,
/// and in red the note of an ability the character has no rank in. `None` for a line with neither.
#[must_use]
pub fn pieces(l: &Line, catalog: &Catalog) -> Option<Vec<(String, u8)>> {
    let mut marks: Vec<(usize, usize, u8)> = Vec::new();
    if let Some((a, b)) = l.roll_at.filter(|_| l.roll.is_some_and(|r| r >= HIGH_ROLL)) {
        marks.push((a, b, 1));
    }
    if let Some((a, b)) = l
        .ability_at
        .filter(|_| works(&l.ability, catalog) == Works::No)
    {
        marks.push((a, b, 2));
    }
    if marks.is_empty() {
        return None;
    }
    marks.sort_unstable();
    let mut out = Vec::new();
    let mut from = 0;
    for (a, b, colour) in marks {
        out.push((l.text.get(from..a)?.to_owned(), 0));
        out.push((l.text.get(a..b)?.to_owned(), colour));
        from = b;
    }
    out.push((l.text.get(from..)?.to_owned(), 0));
    out.retain(|(t, _)| !t.is_empty());
    Some(out)
}

/// What an item's details say of its weapon mods together: their summed rolls, the aura they
/// earn and where the next one starts. `None` with no weapon mod, and for a shield, which has
/// no aura.
#[must_use]
pub fn aura_line(lines: &[Line], shield: bool) -> Option<String> {
    let rolls = item_mods::weapon_rolls(lines).filter(|_| !shield)?;
    let mut text = vec![format!("Its weapon mod rolls add up to {rolls}%.")];
    text.extend(item_mods::aura(rolls).map(|name| format!("That earns the {name} aura.")));
    let next = item_mods::AURAS
        .iter()
        .rev()
        .find(|(least, _)| rolls < *least);
    text.extend(next.map(|(least, name)| format!("The {name} aura starts at {least}%.")));
    Some(text.join(" "))
}

/// One row of the Mods page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Heading(String),
    Mod {
        name: String,
        /// The rolls added up, and over how many items when more than one: "133% on 2 items".
        rolls: String,
        /// What it does in all.
        effect: String,
        /// The ability it needs, where it needs one, and whether it has it.
        needs: Option<(String, Works)>,
        /// Its rolls are past where some mods stop adding.
        capped: bool,
        /// Each item's own line, for the tooltip.
        items: Vec<String>,
    },
    Note(String),
}

/// What the Mods page lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sheet {
    pub rows: Vec<Row>,
    /// The worn items whose details are not known yet.
    pub unassessed: usize,
    /// A mod needs an ability whose rank is not known.
    pub unread: bool,
}

/// The line under a mod about the ability it `needs`: only for one the character has no rank
/// in. The server's text says nothing more of an ability that is trained.
#[must_use]
pub fn needs_line(needs: Option<&(String, Works)>) -> Option<String> {
    let (ability, works) = needs?;
    (*works == Works::No).then(|| format!("Needs {ability} trained."))
}

/// The row of one added-up mod of the `worn` items.
fn mod_row(t: &Total, worn: &[(&Item, Option<&[Line]>)], catalog: &Catalog) -> Row {
    let rolls = match (t.rolls, t.items.len()) {
        (0, _) => String::new(),
        (r, 1) => format!("{r}%"),
        (r, n) => format!("{r}% on {n} items"),
    };
    let needs = match &t.ability {
        Ability::Requires(a) => Some((a.clone(), works(&t.ability, catalog))),
        _ => None,
    };
    let items = t
        .items
        .iter()
        .filter_map(|(i, l)| {
            let name = &worn.get(*i)?.0.name;
            let roll = l.roll.map(|r| format!(" [{r}%]")).unwrap_or_default();
            Some(format!("{name}{roll}: {}", l.effect))
        })
        .collect();
    Row::Mod {
        name: t.name.clone(),
        rolls,
        effect: t.shown_effect(),
        needs,
        capped: t.kind == Kind::GearMod && t.rolls > item_mods::STACK_CAP,
        items,
    }
}

/// The page's rows for the `worn` items, each with its mod lines where it is assessed: the gear
/// mods that do nothing first, then the other gear mods, each weapon's mods with its aura, and
/// the traits and bonuses.
#[must_use]
pub fn sheet(worn: &[(&Item, Option<&[Line]>)], catalog: &Catalog) -> Sheet {
    let lines: Vec<&[Line]> = worn.iter().map(|(_, l)| l.unwrap_or(&[])).collect();
    let all = item_mods::totals(&lines);
    let gear = |want: fn(Works) -> bool| -> Vec<Row> {
        all.iter()
            .filter(|t| t.kind == Kind::GearMod && want(works(&t.ability, catalog)))
            .map(|t| mod_row(t, worn, catalog))
            .collect()
    };
    let mut rows = Vec::new();
    let mut section = |title: &str, part: Vec<Row>| {
        if !part.is_empty() {
            rows.push(Row::Heading(title.to_owned()));
            rows.extend(part);
        }
    };
    section("Not Working", gear(|w| w == Works::No));
    let mut working = gear(|w| w == Works::Unknown);
    working.extend(gear(|w| w == Works::Yes));
    section("Equipment Mods", working);
    for (i, (item, known)) in worn.iter().enumerate() {
        let own = known.unwrap_or(&[]);
        let mut part: Vec<Row> = item_mods::totals(&[own])
            .iter()
            .filter(|t| t.kind == Kind::WeaponMod)
            .map(|t| mod_row(t, &worn[i..=i], catalog))
            .collect();
        let shield = item.worn & pyreal_rules::slots::loc::SHIELD != 0;
        part.extend(aura_line(own, shield).map(Row::Note));
        section(&format!("Weapon Mods on {}", item.name), part);
    }
    let other = all
        .iter()
        .filter(|t| matches!(t.kind, Kind::Trait | Kind::Bonus))
        .map(|t| mod_row(t, worn, catalog));
    section("Traits and Bonuses", other.collect());
    let unassessed = worn.iter().filter(|(_, l)| l.is_none()).count();
    if rows.is_empty() && unassessed == 0 {
        rows.push(Row::Note(NOTHING.to_owned()));
    }
    let unread = all
        .iter()
        .any(|t| t.kind == Kind::GearMod && works(&t.ability, catalog) == Works::Unknown);
    Sheet {
        rows,
        unassessed,
        unread,
    }
}

/// The Mods page's own state.
#[derive(Debug, Default)]
pub struct GearMods {
    scroll: f32,
    /// When the page last asked for a worn item's assessment.
    asked_at: f64,
}

/// One drawn row of the page.
enum Drawn {
    Heading(String),
    /// A sentence, in the lines it takes.
    Note(Vec<String>),
    Mod {
        name: String,
        rolls: String,
        /// What it does and what it lacks, a line and its colour each.
        lines: Vec<(String, u32)>,
        /// It does nothing yet.
        off: bool,
        /// Its tooltip, among the page's.
        tip: usize,
    },
}

impl Windows {
    /// The coloured pieces of the mod lines among `runs`, an item's details ([`pieces`]); none
    /// off DreamWeave.
    pub(super) fn mod_pieces<'a>(
        &self,
        state: &GameState,
        runs: impl Iterator<Item = &'a str>,
    ) -> Vec<Vec<(String, u8)>> {
        if !self.dreamweave_shown(state) {
            return Vec::new();
        }
        let catalog = &self.dreamweave.catalog;
        runs.flat_map(item_mods::read)
            .filter_map(|l| pieces(&l, catalog))
            .collect()
    }

    /// What `item`'s details say after their `runs` of its weapon mods together
    /// ([`aura_line`]); nothing off DreamWeave.
    pub(super) fn mod_note<'a>(
        &self,
        state: &GameState,
        item: Option<&Item>,
        runs: impl Iterator<Item = &'a str>,
    ) -> Option<String> {
        if !self.dreamweave_shown(state) {
            return None;
        }
        let lines: Vec<Line> = runs.flat_map(item_mods::read).collect();
        let shield = item
            .is_some_and(|i| (i.worn | i.equip_locations) & pyreal_rules::slots::loc::SHIELD != 0);
        aura_line(&lines, shield)
    }

    /// The worn items the page reads are watched, and those not assessed are asked about, one
    /// every [`ASSESS_GAP`].
    fn follow_mods(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        out.watch_appraisals
            .extend(state.equipped.iter().map(|i| i.id));
        if now - self.gear_mods.asked_at < ASSESS_GAP {
            return;
        }
        let book = &mut self.appraisals;
        let next = state
            .equipped
            .iter()
            .find(|i| book.want(i, appraisals::known(state, i.id), now));
        if let Some(i) = next {
            self.gear_mods.asked_at = now;
            out.requests.push(UiRequest::Appraise(i.id));
        }
    }

    /// The DreamWeave window's Mods page over `area`: what the worn items' mods add up to
    /// ([`sheet`]), a mod's name, what it does and its rolls across a row.
    #[allow(clippy::too_many_lines)]
    pub(super) fn mods_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        self.follow_mods(state, ctx.time, out);
        let worn: Vec<(&Item, Option<&[Line]>)> = state
            .equipped
            .iter()
            .map(|i| {
                let known = appraisals::known(state, i.id).filter(|a| a.success);
                (i, known.map(|a| a.mods.as_slice()))
            })
            .collect();
        let catalog = &self.dreamweave.catalog;
        let sheet = sheet(&worn, catalog);
        let unread = sheet.unread && !catalog.fresh;
        let k = p.scale;
        let edge = ctx.colours.edge();
        let heading = TextStyle::new(Family::Heading, 15.0, ctx.colours.heading()).edge(edge);
        let body = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(edge);
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(edge);
        // The page's sentence, then the list in a well.
        let mut y = area.y;
        for l in p.wrap(&small, INTRO, area.w) {
            p.text(&small, area.x, y, &l);
            y += p.line_height(&small);
        }
        y += 6.0 * k;
        let well = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        kit::well(p, well);
        let list = Rect::new(
            well.x + 4.0 * k,
            well.y + 4.0 * k,
            well.w - 8.0 * k,
            (well.h - 8.0 * k).max(0.0),
        );
        let width = list.w - kit::scrollbar_width(p).map_or(12.0, |w| w + 6.0) * k;
        // A row's name, what it does, and its rolls at the right.
        let pad = 8.0 * k;
        let name_w = (width * 0.3).min(250.0 * k);
        let rolls_w = 130.0 * k;
        let effect_w = (width - name_w - rolls_w - 2.0 * pad).max(40.0 * k);
        let (red, dim, plain) = (0xFFF0_6A5A, ctx.colours.dim(), ctx.colours.text());
        // What is still to be read comes first, where a long list cannot hide it.
        let mut waits: Vec<String> = Vec::new();
        match sheet.unassessed {
            0 => {}
            1 => waits.push("1 worn item is not assessed yet.".to_owned()),
            n => waits.push(format!("{n} worn items are not assessed yet.")),
        }
        if unread {
            waits.push(RANKS_UNREAD.to_owned());
        }
        let mut rows: Vec<Drawn> = waits.into_iter().map(|w| Drawn::Note(vec![w])).collect();
        let mut tips: Vec<(String, Vec<String>)> = Vec::new();
        for row in &sheet.rows {
            match row {
                Row::Heading(title) => rows.push(Drawn::Heading(title.clone())),
                Row::Note(text) => rows.push(Drawn::Note(p.wrap(&small, text, width - 2.0 * pad))),
                Row::Mod {
                    name,
                    rolls,
                    effect,
                    needs,
                    capped,
                    items,
                } => {
                    let mut lines: Vec<(String, u32)> = p
                        .wrap(&small, effect, effect_w)
                        .into_iter()
                        .map(|l| (l, dim))
                        .collect();
                    let lacks = needs_line(needs.as_ref());
                    let off = lacks.is_some();
                    lines.extend(lacks.map(|l| (l, red)));
                    if *capped {
                        lines.extend(
                            p.wrap(&small, CAPPED, effect_w)
                                .into_iter()
                                .map(|l| (l, dim)),
                        );
                    }
                    rows.push(Drawn::Mod {
                        name: name.clone(),
                        rolls: rolls.clone(),
                        lines,
                        off,
                        tip: tips.len(),
                    });
                    tips.push((name.clone(), items.clone()));
                }
            }
        }
        let line_h = 17.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let height = |d: &Drawn| match d {
            Drawn::Heading(_) => 28.0 * k,
            Drawn::Note(lines) => line_h * lines.len().max(1) as f32 + 4.0 * k,
            Drawn::Mod { lines, .. } => line_h * lines.len().max(1) as f32 + 6.0 * k,
        };
        let content: f32 = rows.iter().map(height).sum::<f32>() + 6.0 * k;
        let offset = kit::scroll(p, ctx, list, content, &mut self.gear_mods.scroll);
        p.list.push_clip(list);
        let mut y = list.y - offset;
        for d in &rows {
            let h = height(d);
            let r = Rect::new(list.x, y, width, h);
            y += h;
            if r.bottom() < list.y || r.y > list.bottom() {
                continue;
            }
            match d {
                Drawn::Heading(title) => {
                    let band = Rect::new(r.x + pad, r.y + 8.0 * k, r.w - 2.0 * pad, h - 8.0 * k);
                    p.text_in(&heading, band, Align::Left, &p.fit(&heading, title, band.w));
                }
                Drawn::Note(lines) => {
                    for (j, l) in lines.iter().enumerate() {
                        #[allow(clippy::cast_precision_loss)]
                        let top = r.y + 2.0 * k + line_h * j as f32;
                        let at = Rect::new(r.x + pad, top, r.w - 2.0 * pad, line_h);
                        p.text_in(&small, at, Align::Left, l);
                    }
                }
                Drawn::Mod {
                    name,
                    rolls,
                    lines,
                    off,
                    tip,
                } => {
                    if ctx.over_quiet(&r) && ctx.over_quiet(&list) {
                        p.fill(r, 0x20FF_FFFF);
                        self.tip = tips.get(*tip).cloned();
                    }
                    let top = r.y + 3.0 * k;
                    let colour = if *off { dim } else { plain };
                    // A name too long for its column is cut; the tooltip has it whole.
                    let named = Rect::new(r.x + pad, top, name_w - pad, line_h);
                    let shown = p.fit(&body, name, named.w);
                    p.text_in(&body.colour(colour), named, Align::Left, &shown);
                    for (j, (l, colour)) in lines.iter().enumerate() {
                        #[allow(clippy::cast_precision_loss)]
                        let at = Rect::new(
                            r.x + pad + name_w,
                            top + line_h * j as f32,
                            effect_w,
                            line_h,
                        );
                        p.text_in(&small.colour(*colour), at, Align::Left, l);
                    }
                    let at = Rect::new(r.right() - rolls_w - pad, top, rolls_w, line_h);
                    p.text_in(&small, at, Align::Right, rolls);
                }
            }
        }
        p.list.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::super::dreamweave::catalog::Ability as Ranked;
    use super::*;

    fn catalog(ranks: &[(&str, u32)]) -> Catalog {
        let mut c = Catalog::default();
        c.abilities = ranks
            .iter()
            .map(|(name, rank)| Ranked {
                display: (*name).to_owned(),
                rank: *rank,
                ..Ranked::default()
            })
            .collect();
        c
    }

    fn worn(name: &str, place: u32) -> Item {
        Item {
            name: name.into(),
            worn: place,
            ..Item::default()
        }
    }

    const HELM: &str = "Property Details:\n\
- Deadeye [92%]: +2.5% missile damage (Works without the ability)\n\
- Splitshot [40%]: +3.5% extra-arrow damage multiplier (Requires Multishot trained)\n\
- Mod Capacity: 2";

    #[test]
    fn a_mod_s_line_marks_a_high_roll_and_an_ability_with_no_rank() {
        let lines = item_mods::read(HELM);
        let untrained = catalog(&[("Multishot", 0)]);
        // A high roll in green, the rest plain.
        assert_eq!(
            pieces(&lines[0], &untrained),
            Some(vec![
                ("- Deadeye ".into(), 0),
                ("[92%]".into(), 1),
                (
                    ": +2.5% missile damage (Works without the ability)".into(),
                    0
                ),
            ])
        );
        // A low roll is left alone, and the note of an untrained ability is red.
        assert_eq!(
            pieces(&lines[1], &untrained),
            Some(vec![
                (
                    "- Splitshot [40%]: +3.5% extra-arrow damage multiplier ".into(),
                    0
                ),
                ("(Requires Multishot trained)".into(), 2),
            ])
        );
        // Trained, or not read yet, it is not marked; nor is a line that is no mod.
        assert_eq!(pieces(&lines[1], &catalog(&[("multishot", 2)])), None);
        assert_eq!(pieces(&lines[1], &Catalog::default()), None);
        assert_eq!(pieces(&lines[2], &untrained), None);
        // The pieces make up the line, so the details find where to draw them.
        let whole: String = pieces(&lines[0], &untrained)
            .unwrap()
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        assert_eq!(whole, lines[0].text);
    }

    #[test]
    fn a_weapon_s_details_name_its_aura_and_the_next() {
        let rolls = |a: u32, b: u32, c: u32, d: u32| {
            item_mods::read(&format!(
                "Weapon Mods:\n- Ambush [{a}%]: +18% damage against a full-health target\n\
- Bloodthirst [{b}%]: +5 damage rating\n- Devastation [{c}%]: +4 critical damage rating\n\
- Precision [{d}%]: +21.9% critical chance"
            ))
        };
        assert_eq!(
            aura_line(&rolls(60, 70, 80, 74), false).as_deref(),
            Some("Its weapon mod rolls add up to 284%. The Exceptional aura starts at 300%.")
        );
        assert_eq!(
            aura_line(&rolls(80, 80, 80, 74), false).as_deref(),
            Some(
                "Its weapon mod rolls add up to 314%. That earns the Exceptional aura. The Elite aura starts at 350%."
            )
        );
        assert_eq!(
            aura_line(&rolls(100, 95, 90, 95), false).as_deref(),
            Some("Its weapon mod rolls add up to 380%. That earns the God aura.")
        );
        // A shield has no aura, and armor has no weapon mods.
        assert_eq!(aura_line(&rolls(100, 95, 90, 95), true), None);
        assert_eq!(aura_line(&item_mods::read(HELM), false), None);
    }

    #[test]
    fn the_mods_page_lists_what_does_nothing_first() {
        let helm = item_mods::read(HELM);
        let coat = item_mods::read(
            "Property Details:\n\
- Deadeye [50%]: +1.4% missile damage (Works without the ability)\n\
- Lingering Fury [75%]: +1.5s Frenzy stack window (Requires Frenzy trained)",
        );
        let bow = item_mods::read(
            "Property Details:\n- Harbinger's Guard [70%]: +84 shield armor\n\n\
Weapon Mods:\n- Heft [80%]: +17.6 damage\n- Precision [88%]: +21.9% critical chance",
        );
        let (a, b, c, d) = (
            worn("Steel Helm", 0x1),
            worn("Leather Coat", 0x2),
            worn("Yew Bow", 0x0040_0000),
            worn("Gold Ring", 0x0004_0000),
        );
        let items: Vec<(&Item, Option<&[Line]>)> = vec![
            (&a, Some(&helm)),
            (&b, Some(&coat)),
            (&c, Some(&bow)),
            (&d, None),
        ];
        // Multishot has no rank; Frenzy's rank is not read.
        let sheet = sheet(&items, &catalog(&[("Multishot", 0)]));
        let shown: Vec<String> = sheet
            .rows
            .iter()
            .map(|r| match r {
                Row::Heading(t) => format!("# {t}"),
                Row::Note(t) => format!("( {t}"),
                Row::Mod {
                    name,
                    rolls,
                    effect,
                    needs,
                    ..
                } => format!("{name} | {rolls} | {effect} | {needs:?}"),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "# Not Working",
                "Splitshot | 40% | +3.5% extra-arrow damage multiplier | Some((\"Multishot\", No))",
                "# Equipment Mods",
                "Lingering Fury | 75% | +1.5s Frenzy stack window | Some((\"Frenzy\", Unknown))",
                "Deadeye | 142% on 2 items | +3.9% missile damage | None",
                "# Weapon Mods on Yew Bow",
                "Heft | 80% | +17.6 damage | None",
                "Precision | 88% | +21.9% critical chance | None",
                "( Its weapon mod rolls add up to 168%. The Exceptional aura starts at 300%.",
                "# Traits and Bonuses",
                "Harbinger's Guard | 70% | +84 shield armor | None",
            ]
        );
        assert_eq!(sheet.unassessed, 1);
        assert!(sheet.unread, "Frenzy's rank is not known");
        // The tooltip names each item that carries the mod.
        let Some(Row::Mod { items, .. }) = sheet.rows.get(4) else {
            panic!("Deadeye's row");
        };
        assert_eq!(
            items,
            &[
                "Steel Helm [92%]: +2.5% missile damage",
                "Leather Coat [50%]: +1.4% missile damage"
            ]
        );
    }

    #[test]
    fn a_mod_names_its_ability_only_while_the_character_has_no_rank_in_it() {
        let coat = item_mods::read(
            "Property Details:\n\
- Lingering Fury [75%]: +1.5s Frenzy stack window (Requires Frenzy trained)",
        );
        let item = worn("Leather Coat", 0x2);
        let line = |ranks: &[(&str, u32)]| {
            let sheet = sheet(&[(&item, Some(&coat))], &catalog(ranks));
            let Some(Row::Mod { needs, .. }) = sheet.rows.get(1) else {
                panic!("Lingering Fury's row");
            };
            (
                sheet.rows[0].clone(),
                needs_line(needs.as_ref()),
                sheet.unread,
            )
        };
        let heading = |t: &str| Row::Heading(t.to_owned());
        // No rank: it does nothing, and says what it needs.
        assert_eq!(
            line(&[("Frenzy", 0)]),
            (
                heading("Not Working"),
                Some("Needs Frenzy trained.".to_owned()),
                false
            )
        );
        // A rank: it works, and nothing is said of the ability.
        assert_eq!(
            line(&[("Frenzy", 2)]),
            (heading("Equipment Mods"), None, false)
        );
        // The rank not read: nothing is said under the mod, and the sheet says ranks are unread.
        assert_eq!(line(&[]), (heading("Equipment Mods"), None, true));
        assert_eq!(needs_line(None), None);
    }

    #[test]
    fn worn_things_with_no_mod_say_so_once_they_are_assessed() {
        let ring = worn("Gold Ring", 0x0004_0000);
        let none: Vec<Line> = Vec::new();
        let assessed = sheet(&[(&ring, Some(&none))], &Catalog::default());
        assert_eq!(assessed.rows, [Row::Note(NOTHING.to_owned())]);
        let waiting = sheet(&[(&ring, None)], &Catalog::default());
        assert!(waiting.rows.is_empty());
        assert_eq!(waiting.unassessed, 1);
    }

    #[test]
    fn gear_mod_rolls_past_three_perfect_ones_say_they_may_stop_adding() {
        let piece = item_mods::read(
            "Property Details:\n- Bulwark [90%]: +1.8% damage reduction (Works without the ability)",
        );
        let items: Vec<Item> = (0..4)
            .map(|i| worn(&format!("Piece {i}"), 1 << i))
            .collect();
        let worn: Vec<(&Item, Option<&[Line]>)> =
            items.iter().map(|i| (i, Some(piece.as_slice()))).collect();
        let sheet = sheet(&worn, &Catalog::default());
        let Some(Row::Mod { rolls, capped, .. }) = sheet.rows.get(1) else {
            panic!("Bulwark's row");
        };
        assert_eq!((rolls.as_str(), *capped), ("360% on 4 items", true));
    }
}
