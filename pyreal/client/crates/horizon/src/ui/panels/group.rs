//! Several items picked at once in the packs: Ctrl and a click adds an item to the group or
//! takes it out, Shift and a click picks the run from the last one clicked. With two or more
//! picked, a bar under the grid moves, gives or drops them all, one at a time as an item run.

use pyreal_client_contract::view::{DropTarget, ItemRunKind, ItemStep};
use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;

use super::marks::keep_in;
use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::{GameState, Item, Relation};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The world policy's key for this feature.
pub const FEATURE: &str = "multi_select";

/// Whether the world lets the player pick several items.
#[must_use]
pub fn allowed(state: &GameState) -> bool {
    state.allows_feature(FEATURE)
}

/// The colour of a group's item run gauge.
pub const RUN_FILL: u32 = 0xFFF0_C860;

/// How many kinds of item the question names before it says how many more.
const NAMED_KINDS: usize = 8;

/// The width of a row in the Move to Pack list.
const MENU_W: f32 = 210.0;
const ROW_H: f32 = 26.0;

/// The question before a group is given or dropped: the run it starts on a yes.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupAsked {
    pub title: String,
    pub text: String,
    pub yes: String,
    pub run: UiRequest,
    /// A second yes and its run, between the first and Cancel.
    pub also: Option<(String, UiRequest)>,
}

/// The items in the main pack and the side packs, which are the ones that can be picked.
fn in_packs(state: &GameState) -> impl Iterator<Item = &Item> {
    state
        .pack
        .iter()
        .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
}

/// The pack `item` is in: the player for the main pack, else its side pack.
fn pack_of(state: &GameState, item: ObjectId) -> Option<ObjectId> {
    if state.pack.iter().any(|i| i.id == item) {
        return state.player_id;
    }
    state
        .side_packs
        .iter()
        .find(|(_, items)| items.iter().any(|i| i.id == item))
        .map(|(pack, _)| pack.id)
}

/// The person a group would be given to: the selection in the world, when it is a person or an
/// NPC.
#[must_use]
pub fn give_target(state: &GameState) -> Option<(ObjectId, &str)> {
    state
        .target
        .as_ref()
        .filter(|t| matches!(t.relation, Relation::Npc | Relation::Player))
        .map(|t| (t.id, t.name.as_str()))
}

/// Names and counts in one sentence's list: "Steel Helm x2, Leather Boots and 3 more".
fn listed(items: &[&Item]) -> String {
    let mut kinds: Vec<(&str, u32)> = Vec::new();
    for it in items {
        match kinds.iter_mut().find(|(n, _)| *n == it.name) {
            Some((_, n)) => *n += 1,
            None => kinds.push((it.name.as_str(), 1)),
        }
    }
    let mut parts: Vec<String> = kinds
        .iter()
        .take(NAMED_KINDS)
        .map(|(name, n)| {
            if *n > 1 {
                format!("{name} x{n}")
            } else {
                (*name).to_owned()
            }
        })
        .collect();
    if kinds.len() > NAMED_KINDS {
        parts.push(format!("{} more", kinds.len() - NAMED_KINDS));
    }
    match parts.len() {
        0 => String::new(),
        1 => parts.remove(0),
        n => {
            let last = parts.remove(n - 1);
            format!("{} and {last}", parts.join(", "))
        }
    }
}

impl Windows {
    /// The picked items still in the packs, in the order they were picked.
    #[must_use]
    pub fn picked_items<'s>(&self, state: &'s GameState) -> Vec<&'s Item> {
        self.picked
            .iter()
            .filter_map(|id| in_packs(state).find(|i| i.id == *id))
            .collect()
    }

    /// Whether `item` is in a group of two or more.
    #[must_use]
    pub fn in_group(&self, item: ObjectId) -> bool {
        self.picked.len() >= 2 && self.picked.contains(&item)
    }

    /// Forget picks of items no longer in the packs, and the whole group where the world turns
    /// the feature off.
    pub fn follow_picks(&mut self, state: &GameState) {
        if !allowed(state) {
            self.picked.clear();
            self.group_menu = false;
            return;
        }
        self.picked
            .retain(|id| in_packs(state).any(|i| i.id == *id));
        if self.picked.len() < 2 {
            self.group_menu = false;
        }
    }

    /// A press on `item` in a pack, with Ctrl or Shift held: it picks rather than selects.
    /// Answers whether it did; a plain press on an item outside the group ends the group.
    pub(super) fn pick_on_press(&mut self, ctx: &Ctx<'_>, state: &GameState, item: &Item) -> bool {
        let in_a_pack = item.worn == 0 && in_packs(state).any(|i| i.id == item.id);
        let picking = (ctx.input.ctrl || ctx.input.shift)
            && ctx.input.pad.mode.is_none()
            && in_a_pack
            && allowed(state);
        if !picking {
            if !self.picked.contains(&item.id) {
                self.picked.clear();
            }
            self.pick_anchor = in_a_pack.then_some(item.id);
            return false;
        }
        // The item selected in the world starts the group, as the first click of a pick does.
        if self.picked.is_empty() {
            if let Some(t) = state
                .target
                .as_ref()
                .filter(|t| t.id != item.id && in_packs(state).any(|i| i.id == t.id))
            {
                self.picked.push(t.id);
                self.pick_anchor = Some(t.id);
            }
        }
        if ctx.input.shift {
            let order = &self.shown_order;
            let to = order.iter().position(|id| *id == item.id);
            let from = self
                .pick_anchor
                .and_then(|a| order.iter().position(|id| *id == a));
            let run: Vec<ObjectId> = match (from, to) {
                (Some(a), Some(b)) => order[a.min(b)..=a.max(b)].to_vec(),
                _ => vec![item.id],
            };
            if !ctx.input.ctrl {
                self.picked.clear();
            }
            for id in run {
                if !self.picked.contains(&id) {
                    self.picked.push(id);
                }
            }
            if from.is_none() {
                self.pick_anchor = Some(item.id);
            }
        } else {
            if let Some(at) = self.picked.iter().position(|id| *id == item.id) {
                self.picked.remove(at);
            } else {
                self.picked.push(item.id);
            }
            self.pick_anchor = Some(item.id);
        }
        true
    }

    /// Toggle `item` in the group, as the pad's item menu does.
    pub(super) fn pick_toggle(&mut self, state: &GameState, item: ObjectId) {
        if !allowed(state) {
            return;
        }
        if self.picked.is_empty() {
            if let Some(t) = state
                .target
                .as_ref()
                .filter(|t| t.id != item && in_packs(state).any(|i| i.id == t.id))
            {
                self.picked.push(t.id);
            }
        }
        if let Some(at) = self.picked.iter().position(|id| *id == item) {
            self.picked.remove(at);
        } else {
            self.picked.push(item);
        }
    }

    /// Turn this frame's requests that act on a picked item as a group: a drag of one onto a
    /// pack moves them all, and a plain click on one narrows the group to it.
    pub fn group_requests(&mut self, state: &GameState, requests: &mut [UiRequest]) {
        if self.picked.len() < 2 {
            return;
        }
        let dragged = requests
            .iter()
            .any(|r| matches!(r, UiRequest::DragDrop { item, .. } if self.picked.contains(item)));
        let examined = requests.iter().any(|r| matches!(r, UiRequest::Examine(_)));
        for r in requests.iter_mut() {
            let UiRequest::DragDrop { item, target } = r else {
                if let UiRequest::Select(id) = r {
                    if !dragged && !examined && self.picked.contains(id) {
                        self.picked.clear();
                    }
                }
                continue;
            };
            if !self.picked.contains(item) {
                continue;
            }
            let container = match target {
                DropTarget::Container(c) | DropTarget::ItemListSlot { container: c, .. } => *c,
                _ => continue,
            };
            if let Some(run) = self.move_run(state, container) {
                *r = run;
                self.picked.clear();
            }
        }
    }

    /// The run that moves the group into `container`, one of the player's packs: leaving out
    /// what is there already, and packs, which go only in the main pack.
    fn move_run(&self, state: &GameState, container: ObjectId) -> Option<UiRequest> {
        let main = state.player_id;
        let is_pack =
            Some(container) == main || state.side_packs.iter().any(|(p, _)| p.id == container);
        if !is_pack {
            return None;
        }
        let steps: Vec<ItemStep> = self
            .picked_items(state)
            .into_iter()
            .filter(|it| pack_of(state, it.id) != Some(container))
            .filter(|it| Some(container) == main || !it.container)
            .map(|it| ItemStep::Move {
                item: it.id,
                container,
            })
            .collect();
        (!steps.is_empty()).then_some(UiRequest::ItemRun {
            kind: ItemRunKind::Move,
            steps,
        })
    }

    /// The question before the group is given to `target` or dropped (no target): what goes,
    /// and what is left out and why.
    fn ask_group(&mut self, state: &GameState, target: Option<(ObjectId, &str)>) {
        let mut going = Vec::new();
        let mut left: Vec<String> = Vec::new();
        for it in self.picked_items(state) {
            let why = if keep_in(state, &self.marks, it.id).is_some() {
                Some("marked Keep")
            } else if self.piece_in(state, it.id).is_some() {
                Some("in an equipment set")
            } else if it.attuned {
                Some("attuned")
            } else {
                None
            };
            match why {
                Some(why) => left.push(format!("{} ({why})", it.name)),
                None => going.push(it),
            }
        }
        let n = going.len();
        let things = if n == 1 { "item" } else { "items" };
        let mut text = match target {
            Some((_, name)) => format!("Give {n} {things} to {name}: {}.", listed(&going)),
            None => format!("Drop {n} {things} on the ground: {}.", listed(&going)),
        };
        if !left.is_empty() {
            text.push_str(&format!(" Left out: {}.", left.join(", ")));
        }
        if target.is_some() && n > 0 {
            text.push_str(" You cannot take back what you give.");
        }
        let (kind, title, verb) = match target {
            Some(_) => (ItemRunKind::Give, "Give Items", "Give"),
            None => (ItemRunKind::Drop, "Drop Items", "Drop"),
        };
        let steps = going
            .iter()
            .map(|it| match target {
                Some((t, _)) => ItemStep::Give {
                    item: it.id,
                    target: t,
                },
                None => ItemStep::Drop { item: it.id },
            })
            .collect();
        self.group_asked = Some(GroupAsked {
            title: title.to_owned(),
            text,
            yes: if n == 0 {
                String::new()
            } else {
                format!("{verb} {n}")
            },
            run: UiRequest::ItemRun { kind, steps },
            also: None,
        });
    }

    /// The question before Learn All New Spells reads the unknown scrolls carried. When the game's
    /// rule leaves some out, it says how many and why, and a second button reads them all.
    pub(super) fn ask_learning(&mut self, state: &GameState) {
        let learn = &state.learnable_scrolls;
        let all = state.unknown_scrolls.len();
        let n = learn.read.len();
        let read = |items: &[ObjectId]| UiRequest::ItemRun {
            kind: ItemRunKind::Learn,
            steps: items
                .iter()
                .map(|item| ItemStep::Read { item: *item })
                .collect(),
        };
        let yes = if n == 0 {
            String::new()
        } else {
            format!("Read {n}")
        };
        let mut asked = GroupAsked {
            title: "Learn All New Spells".to_owned(),
            text: String::new(),
            yes,
            run: read(&learn.read),
            also: None,
        };
        if n == all {
            asked.text = match n {
                0 => "You carry no scrolls with spells you do not know.".to_owned(),
                1 => "You carry 1 scroll with a spell you do not know. Read it now?".to_owned(),
                _ => format!(
                    "You carry {n} scrolls with spells you do not know. Read them one at a time?"
                ),
            };
            self.group_asked = Some(asked);
            return;
        }
        let mut text = if all == 1 {
            "You carry 1 scroll with a spell you do not know.".to_owned()
        } else {
            format!("You carry {all} scrolls with spells you do not know.")
        };
        let untrained = match (all, learn.untrained) {
            (_, 0) => None,
            (1, _) => Some("It is from a school of magic you are not trained in.".to_owned()),
            (_, 1) => Some("1 is from a school of magic you are not trained in.".to_owned()),
            (_, k) => Some(format!(
                "{k} are from schools of magic you are not trained in."
            )),
        };
        let too_low = match (all, learn.too_low) {
            (_, 0) => None,
            (1, _) => Some("It needs more skill in its school of magic than you have.".to_owned()),
            (_, 1) => Some("1 needs more skill in its school of magic than you have.".to_owned()),
            (_, m) => Some(format!(
                "{m} need more skill in their schools of magic than you have."
            )),
        };
        for reason in [untrained, too_low].into_iter().flatten() {
            text.push(' ');
            text.push_str(&reason);
        }
        text.push(' ');
        text.push_str(&match (n, all) {
            (0, 1) => "Read it anyway?".to_owned(),
            (0, _) => format!("Read all {all} anyway?"),
            (1, _) => format!("Read the other one, or all {all}?"),
            _ => format!("Read the other {n}, or all {all}?"),
        });
        asked.text = text;
        let label = if all == 1 {
            "Read 1".to_owned()
        } else {
            format!("Read All {all}")
        };
        asked.also = Some((label, read(&state.unknown_scrolls)));
        self.group_asked = Some(asked);
    }

    /// The question before a group is given or dropped, over everything else.
    pub fn group_question(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, out: &mut Outcome) {
        let Some(asked) = self.group_asked.as_ref() else {
            return;
        };
        // Each yes and its run, then Cancel; OK alone when there is no yes.
        let mut yeses: Vec<(String, UiRequest)> = Vec::new();
        if !asked.yes.is_empty() {
            yeses.push((asked.yes.clone(), asked.run.clone()));
        }
        yeses.extend(asked.also.clone());
        let buttons: Vec<&str> = if yeses.is_empty() {
            vec!["OK"]
        } else {
            yeses
                .iter()
                .map(|(label, _)| label.as_str())
                .chain(["Cancel"])
                .collect()
        };
        let answer =
            crate::ui::pregame::dialog_box(p, ctx, &asked.title, &asked.text, &buttons, true, 0);
        if let Some(b) = answer {
            self.group_asked = None;
            if let Some((_, run)) = yeses.into_iter().nth(b) {
                // Reading scrolls leaves the group as it is.
                if !matches!(
                    run,
                    UiRequest::ItemRun {
                        kind: ItemRunKind::Learn,
                        ..
                    }
                ) {
                    self.picked.clear();
                }
                out.requests.push(run);
            }
        }
    }

    /// The bar in the splitter's place while a group is picked or a run of them goes: how many,
    /// and the buttons that act on them all; or how far the run has got, with Stop.
    pub(super) fn group_bar(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) -> bool {
        let k = p.scale;
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        if let Some(run) = state.item_run.filter(|r| {
            matches!(
                r.kind,
                ItemRunKind::Move
                    | ItemRunKind::Give
                    | ItemRunKind::Drop
                    | ItemRunKind::Tidy
                    | ItemRunKind::Learn
            )
        }) {
            let going = match run.kind {
                ItemRunKind::Give => "Giving",
                ItemRunKind::Drop => "Dropping",
                ItemRunKind::Tidy => "Tidying",
                ItemRunKind::Learn => "Reading",
                _ => "Moving",
            };
            let text = format!("{going} {} of {}", (run.done + 1).min(run.total), run.total);
            let w = p.text(&label, r.x, r.y + 4.0 * k, &text);
            #[allow(clippy::cast_precision_loss)]
            let share = run.done as f32 / run.total.max(1) as f32;
            let gauge_x = r.x + w + 14.0 * k;
            let stop = Rect::new(r.right() - 70.0 * k, r.y - 2.0 * k, 70.0 * k, 28.0 * k);
            if stop.x - gauge_x > 40.0 * k {
                kit::gauge(
                    p,
                    Rect::new(
                        gauge_x,
                        r.y + 7.0 * k,
                        (stop.x - gauge_x - 14.0 * k).min(180.0 * k),
                        10.0 * k,
                    ),
                    share,
                    RUN_FILL,
                );
            }
            if kit::button(p, ctx, stop, "Stop", true) {
                out.requests.push(UiRequest::StopItemRun);
            }
            return true;
        }
        let picked = self.picked_items(state);
        if picked.len() < 2 {
            return false;
        }
        let w = p.text(
            &label,
            r.x,
            r.y + 4.0 * k,
            &format!("{} selected", picked.len()),
        );
        let mut x = r.x + w.max(80.0 * k) + 12.0 * k;
        let give = give_target(state);
        let give_label =
            give.map_or_else(|| "Give".to_owned(), |(_, name)| format!("Give to {name}"));
        let buttons = [
            ("Move to Pack", true),
            (give_label.as_str(), give.is_some()),
            ("Drop", true),
            ("Clear", true),
        ];
        // Keep and Junk after the others, as square buttons.
        let mark_w = 34.0 * k;
        let marks_w = 2.0 * (mark_w + 6.0 * k);
        let mut room = r.right() - x - marks_w;
        let mut widths: Vec<f32> = buttons
            .iter()
            .map(|(l, _)| kit::button_label_width(p, &p.fit(&label, l, 170.0 * k)) + 24.0 * k)
            .collect();
        // In a narrow window the name to give to is cut first; then Keep and Junk are left to the
        // pair beside the search box, which mark the group too.
        let given = widths[1];
        let others = widths.iter().sum::<f32>() - given + 18.0 * k;
        let marks = room - others >= given.min(50.0 * k);
        if !marks {
            room += marks_w;
        }
        widths[1] = given.min((room - others).max(40.0 * k));
        let mut move_at = None;
        for (i, ((name, enabled), bw)) in buttons.iter().zip(&widths).enumerate() {
            let b = Rect::new(x, r.y - 2.0 * k, *bw, 28.0 * k);
            let shown = p.fit(&label, name, b.w - 16.0 * k);
            let clicked = kit::button_lit(p, ctx, b, &shown, *enabled, i == 0 && self.group_menu);
            if i == 0 {
                move_at = Some(b);
            }
            if i == 1 && !enabled && ctx.input.hover(&b) {
                self.tip = Some((
                    "Give".into(),
                    vec!["Select a person in the world to give these to.".into()],
                ));
            }
            self.tip_when_cut(ctx, b, name, *enabled && shown != *name);
            if clicked {
                match i {
                    0 => self.group_menu = !self.group_menu,
                    1 => self.ask_group(state, give),
                    2 => self.ask_group(state, None),
                    _ => self.picked.clear(),
                }
            }
            x += b.w + 6.0 * k;
        }
        let marked = [super::marks::Mark::Keep, super::marks::Mark::Junk];
        for mark in marked.into_iter().filter(|_| marks) {
            self.mark_button(
                p,
                ctx,
                state,
                Rect::new(x, r.y - 2.0 * k, mark_w, 28.0 * k),
                mark,
            );
            x += mark_w + 6.0 * k;
        }
        if self.group_menu {
            if let Some(at) = move_at {
                self.pack_list(p, ctx, state, at, out);
            }
        }
        true
    }

    /// The Move to Pack list under its button: each pack and how full it is.
    fn pack_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        at: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let mut rows: Vec<(ObjectId, String, bool)> = Vec::new();
        if let Some(main) = state.player_id {
            let fill = state.pack_capacity.map_or_else(
                || format!("{}", state.pack.len()),
                |c| format!("{} of {c}", state.pack.len()),
            );
            rows.push((main, format!("Main Pack ({fill})"), true));
        }
        for (pack, items) in &state.side_packs {
            let cap = pack.decoration.as_ref().map_or(0, |d| d.items_capacity);
            if cap <= 0 {
                continue;
            }
            let room = usize::try_from(cap).unwrap_or(0) > items.len();
            rows.push((
                pack.id,
                format!("{} ({} of {cap})", pack.name, items.len()),
                room,
            ));
        }
        let row_h = ROW_H * k;
        #[allow(clippy::cast_precision_loss)]
        let h = row_h * rows.len() as f32 + 6.0 * k;
        let w = (MENU_W * k).max(at.w);
        let y = if at.bottom() + h + 2.0 * k <= p.screen.1 {
            at.bottom() + 2.0 * k
        } else {
            at.y - h - 2.0 * k
        };
        let rect = Rect::new(at.x.min(p.screen.0 - w), y, w, h);
        ctx.input.popup(rect);
        p.fill(rect, 0xFF12_161C);
        kit::plain_ground(p, rect);
        let on = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let off = on.colour(ctx.colours.dim());
        let mut chosen = None;
        for (i, (id, name, enabled)) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                rect.x + 3.0 * k,
                rect.y + 3.0 * k + i as f32 * row_h,
                w - 6.0 * k,
                row_h,
            );
            let over = if *enabled { ctx.over(&r) } else { false };
            if over {
                kit::list_highlight(p, r, true);
            }
            p.text_in(
                if *enabled { &on } else { &off },
                r.offset(8.0 * k, 0.0),
                Align::Left,
                name,
            );
            if *enabled && ctx.input.clicked(&r) {
                chosen = Some(*id);
            }
        }
        if let Some(c) = chosen {
            self.group_menu = false;
            if let Some(run) = self.move_run(state, c) {
                out.requests.push(run);
                self.picked.clear();
            }
        } else if ctx.input.pressed[0] && !ctx.input.hover(&rect) && !ctx.input.hover(&at) {
            self.group_menu = false;
        }
        if ctx.input.hover(&rect) {
            ctx.input.captured = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[&str]) -> Vec<Item> {
        names
            .iter()
            .map(|n| Item {
                name: (*n).into(),
                ..Item::default()
            })
            .collect()
    }

    #[test]
    fn the_question_lists_kinds_with_counts_and_says_how_many_more() {
        let items = named(&["Steel Helm", "Leather Boots", "Steel Helm"]);
        let refs: Vec<&Item> = items.iter().collect();
        assert_eq!(listed(&refs), "Steel Helm x2 and Leather Boots");
        let many = named(&["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"]);
        let refs: Vec<&Item> = many.iter().collect();
        assert_eq!(listed(&refs), "A, B, C, D, E, F, G, H and 2 more");
    }
}
