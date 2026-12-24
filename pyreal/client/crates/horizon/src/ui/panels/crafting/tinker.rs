//! The Crafting window's Tinkering page: RynthAi's tinkering calculator. A bench, an item from
//! the pack, how many of each salvage to apply, each application's chance with the bag it would
//! use, and Apply, which asks once more and then applies the plan at Min Chance. Every change is
//! a `/ra tinker` word.

use pyreal_rynthai_panel::flat::{self, Look, RowMark};
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::super::automation::{TinkerView, TINKER_BENCHES};
use super::super::Windows;
use super::{wrapped, TINKER_FLOOR_FIELD};
use crate::draw::Rect;

/// `text` cut to fit `w` in `style`, with an ellipsis where it was cut.
fn fitted(
    ui: &Ui<'_, '_, '_>,
    style: &pyreal_ui_kit::paint::TextStyle,
    w: f32,
    text: &str,
) -> String {
    if ui.measure(style, text) <= w {
        return text.to_owned();
    }
    let mut cut = text.to_owned();
    while !cut.is_empty() && ui.measure(style, &format!("{cut}\u{2026}")) > w {
        cut.pop();
    }
    format!("{}\u{2026}", cut.trim_end())
}

impl Windows {
    #[allow(clippy::too_many_lines)]
    pub(super) fn tinker_body(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect) {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let line_h = ui.px(flat::ROW_H);
        let (x, w) = (panel.x, panel.w);
        let Some(v): Option<TinkerView> = self
            .automation
            .view
            .crafting
            .as_ref()
            .map(|c| c.tinker.clone())
        else {
            return;
        };
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let plain = ui.style(Face::Narrow11, t.text, 0.0);
        let mut words: Vec<Vec<String>> = Vec::new();
        let mut y = panel.y;

        let bench_r = Rect::new(x, y, w, ctl);
        let bench = v.bench.min(TINKER_BENCHES.len() - 1);
        if let Some(b) = flat::segments(ui, "bench", bench_r, &TINKER_BENCHES, Some(bench), None) {
            words.push(vec![
                "tinker".into(),
                "bench".into(),
                TINKER_BENCHES[b].to_ascii_lowercase(),
            ]);
        }
        y += ctl + gap;

        // The item.
        let label_w = flat::label(ui, x, y, ctl, "Item", t.dim);
        let assess_w = ui.px(84.0);
        let item_r = Rect::new(x + label_w + gap, y, ui.px(240.0), ctl);
        if v.items.is_empty() {
            let none = format!(
                "No unequipped {} items with a workmanship value were found in your packs.",
                TINKER_BENCHES[bench].to_ascii_lowercase()
            );
            ui.text(dim, item_r.x, y, ctl, &none);
        } else {
            // The chosen one gone from the packs, another is to be chosen.
            let gone = usize::from(v.item.is_none());
            let names: Vec<&str> = std::iter::repeat_n("Choose an item", gone)
                .chain(v.items.iter().map(|i| i.name.as_str()))
                .collect();
            let at = v.item.unwrap_or(0);
            let stepped = flat::stepper(ui, "item", item_r, &names, at, Look::Plain);
            if let Some(i) = stepped.and_then(|i| i.checked_sub(gone)) {
                words.push(vec![
                    "tinker".into(),
                    "item".into(),
                    v.items[i].id.to_string(),
                ]);
            }
            if let Some(i) = v.item.and_then(|at| v.items.get(at)) {
                let about_x = item_r.right() + gap;
                let about_w = (x + w - assess_w - gap - about_x).max(0.0);
                let about = wrapped(ui, &dim, about_w, &i.about);
                ui.text(
                    dim,
                    about_x,
                    y,
                    ctl,
                    about.first().map_or("", String::as_str),
                );
            }
        }
        let unassessed = v.items.iter().filter(|i| i.unassessed).count();
        let ar = Rect::new(x + w - assess_w, y, assess_w, ctl);
        let look = if v.assessing > 0 {
            Look::Off("Assessment in progress.")
        } else if unassessed == 0 {
            Look::Off("All items here have been assessed.")
        } else {
            Look::Plain
        };
        if flat::key_tip(
            ui,
            "assess",
            ar,
            "Assess",
            look,
            "Assess\nRequest tink counts for up to 25 unassessed items on this bench, one every \
             half second. Command: /ra tinker assess",
        ) {
            words.push(vec!["tinker".into(), "assess".into()]);
        }
        y += ctl + ui.px(2.0);
        let skills = if v.assessing > 0 {
            format!("{}. Assessing {} more.", v.skills, v.assessing)
        } else {
            format!("{}.", v.skills)
        };
        ui.text(dim, x, y, line_h, &skills);
        y += line_h + ui.px(2.0);

        // Applying it.
        let label_w = flat::label(ui, x, y, ctl, "Min Chance", t.dim);
        let fr = Rect::new(x + label_w + gap, y, ui.px(64.0), ctl);
        if let Some(n) = self.craft_number(
            ui,
            "tinker floor",
            fr,
            TINKER_FLOOR_FIELD,
            v.floor,
            "%",
            "Skip steps below this success chance. If the server reports a lower chance than the \
             minimum, Pyreal declines the attempt. Use /ra tinker floor followed by a percentage.",
        ) {
            if n <= 100 {
                words.push(vec!["tinker".into(), "floor".into(), n.to_string()]);
            }
        }
        let apply_r = Rect::new(fr.right() + gap * 2.0, y, ui.px(84.0), ctl);
        let look = if v.apply_off.is_empty() {
            Look::Danger
        } else {
            Look::Off(&v.apply_off)
        };
        if flat::key_tip(
            ui,
            "tinker apply",
            apply_r,
            "Apply",
            look,
            "Apply\nConfirm the plan, then apply one bag of salvage at a time. Command: /ra tinker \
             apply",
        ) {
            self.tinker_confirm = true;
        }
        let stop_r = Rect::new(apply_r.right() + gap, y, ui.px(64.0), ctl);
        let look = if v.running {
            Look::Danger
        } else {
            Look::Off("Nothing is running.")
        };
        if flat::key_tip(
            ui,
            "tinker stop",
            stop_r,
            "Stop",
            look,
            "Stop\nStop tinkering. Command: /ra tinker stop",
        ) {
            words.push(vec!["tinker".into(), "stop".into()]);
        }
        let status_x = stop_r.right() + gap;
        let shown = fitted(ui, &dim, (x + w - status_x).max(0.0), &v.status);
        ui.text(dim, status_x, y, ctl, &shown);
        y += ctl + gap;

        // The salvage, and the plan beside it.
        let left_w = (w * 0.6).round();
        let right_x = x + left_w + gap * 2.0;
        let right_w = x + w - right_x;
        let name_x = x + ui.px(4.0);
        let count_w = ui.px(64.0);
        let bags_w = ui.px(34.0);
        let bags_x = x + left_w - bags_w;
        let count_x = bags_x - gap - count_w;
        let effect_x = name_x + ui.px(108.0);
        let head = Rect::new(x, y, left_w, line_h);
        flat::table_head(
            ui,
            head,
            &[
                ("Salvage", name_x),
                ("Effect", effect_x),
                ("Apply", count_x),
                ("Bags", bags_x),
            ],
        );
        let step_x = right_x + ui.px(4.0);
        let tinks_x = step_x + ui.px(90.0);
        let bag_x = tinks_x + ui.px(48.0);
        let chance_x = right_x + right_w - ui.px(58.0);
        flat::table_head(
            ui,
            Rect::new(right_x, y, right_w, line_h),
            &[
                ("Plan", step_x),
                ("Tinks", tinks_x),
                ("Bag", bag_x),
                ("Chance", chance_x),
            ],
        );
        let top = head.bottom() + ui.px(2.0);
        let mut ly = top;
        let item_chosen = !v.items.is_empty();
        for (n, row) in v.rows.iter().enumerate() {
            let band = Rect::new(x, ly, left_w, line_h);
            flat::table_row(ui, band, n, RowMark::default());
            let name_style = if row.count > 0 { plain } else { dim };
            ui.text(name_style, name_x, ly, line_h, &row.name);
            let ew = count_x - effect_x - gap;
            let shown = fitted(ui, &dim, ew, &row.effect);
            ui.text(dim, effect_x, ly, line_h, &shown);
            if shown != row.effect && ui.ctx.over_quiet(&Rect::new(effect_x, ly, ew, line_h)) {
                ui.tip_text(&row.effect);
            }
            let cr = Rect::new(count_x, ly + ui.px(1.0), count_w, line_h - ui.px(2.0));
            let look = if item_chosen {
                Look::Plain
            } else {
                Look::Off("No item selected for planning.")
            };
            let id = row.material.to_string();
            if row.tink {
                let (mid, step) = flat::plus_minus(
                    ui,
                    [
                        &format!("fewer {}", row.name),
                        &format!("more {}", row.name),
                    ],
                    cr,
                    [look, look],
                );
                let c = ui.style(Face::NarrowBold11, t.text, 0.0);
                let shown = row.count.to_string();
                let tw = ui.measure(&c, &shown);
                ui.text(c, mid.x + (mid.w - tw) / 2.0, ly, line_h, &shown);
                let next = row.count.saturating_add_signed(step).min(10);
                if step != 0 && next != row.count {
                    words.push(vec!["tinker".into(), "count".into(), id, next.to_string()]);
                }
            } else if let Some(on) = flat::check(
                ui,
                &format!("apply {}", row.name),
                cr,
                if row.imbue { "Imbue" } else { "Once" },
                row.count > 0,
                look,
            ) {
                words.push(vec![
                    "tinker".into(),
                    "count".into(),
                    id,
                    u32::from(on).to_string(),
                ]);
            }
            let bags = if row.bags > 0 {
                row.bags.to_string()
            } else {
                "-".to_owned()
            };
            ui.text(dim, bags_x + ui.px(6.0), ly, line_h, &bags);
            ly += line_h;
        }
        let mut ry = top;
        if v.steps.is_empty() {
            let say = if item_chosen {
                "Select the number of bags to apply for each salvage type."
            } else {
                "Choose an item first."
            };
            ui.text(dim, step_x, ry, line_h, say);
            ry += line_h;
        }
        for (n, s) in v.steps.iter().enumerate() {
            let band = Rect::new(right_x, ry, right_w, line_h);
            flat::table_row(ui, band, n, RowMark::default());
            ui.text(plain, step_x, ry, line_h, &s.name);
            ui.text(dim, tinks_x, ry, line_h, &s.tinks.to_string());
            ui.text(dim, bag_x, ry, line_h, &s.bag);
            let style = if s.blocked || s.under {
                ui.style(Face::Narrow11, t.hi, 0.0)
            } else {
                plain
            };
            if s.blocked {
                let r = Rect::new(chance_x, ry, right_x + right_w - chance_x, line_h);
                ui.text(style, chance_x, ry, line_h, "None");
                if ui.ctx.over_quiet(&r) {
                    ui.tip_text(&s.chance);
                }
            } else {
                ui.text(style, chance_x, ry, line_h, &s.chance);
            }
            ry += line_h;
        }
        ry += ui.px(4.0);
        if !v.all.is_empty() {
            for l in wrapped(ui, &plain, right_w, &v.all) {
                ui.text(plain, step_x, ry, line_h, &l);
                ry += line_h;
            }
        }
        if v.steps.iter().any(|s| s.blocked) {
            for l in wrapped(ui, &dim, right_w, "Hover over None for details.") {
                ui.text(dim, step_x, ry, line_h, &l);
                ry += line_h;
            }
        }
        if v.steps.iter().any(|s| s.under) {
            let note = format!("Steps below {}% will be skipped.", v.floor);
            for l in wrapped(ui, &dim, right_w, &note) {
                ui.text(dim, step_x, ry, line_h, &l);
                ry += line_h;
            }
        }
        // Apply asks once more, as Make Kits does.
        let item_name = v.item.and_then(|i| v.items.get(i)).map(|i| i.name.as_str());
        match item_name {
            Some(name) if self.tinker_confirm && v.apply_off.is_empty() => {
                ry += ui.px(4.0);
                let ask = format!(
                    "Apply the plan to the {name}? Each attempt consumes a salvage bag. A failed \
                     attempt also destroys the {name}. Steps below the {}% minimum are skipped. \
                     Tinkering stops if you move, leave peace mode, take damage or start the \
                     macro.",
                    v.floor
                );
                for l in wrapped(ui, &plain, right_w, &ask) {
                    ui.text(plain, step_x, ry, line_h, &l);
                    ry += line_h;
                }
                let yes = Rect::new(step_x, ry, ui.px(100.0), ctl);
                if flat::key(ui, "tinker yes", yes, "Apply Plan", Look::Danger) {
                    words.push(vec!["tinker".into(), "apply".into()]);
                    self.tinker_confirm = false;
                }
                let no = Rect::new(yes.right() + gap, ry, ui.px(80.0), ctl);
                if flat::key(ui, "tinker no", no, "Cancel", Look::Plain) {
                    self.tinker_confirm = false;
                }
                ry += ctl + gap;
            }
            _ => self.tinker_confirm = false,
        }
        if !v.last.is_empty() && !v.running {
            ry += ui.px(4.0);
            for l in wrapped(ui, &dim, right_w, &format!("The last run: {}", v.last)) {
                ui.text(dim, step_x, ry, line_h, &l);
                ry += line_h;
            }
        }
        let foot = "Estimates use retail rules, your buffed skill and the best full salvage bag \
                    for each step. Servers with custom rules report their own chance when you \
                    combine items. Command: /ra tinker";
        let lines = wrapped(ui, &dim, w, foot);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let foot_h = line_h * lines.len() as f32;
        let mut fy = (ly.max(ry) + gap).max(panel.bottom() - foot_h);
        for l in lines {
            ui.text(dim, x, fy, line_h, &l);
            fy += line_h;
        }
        for w in words {
            let rest: Vec<&str> = w.iter().map(String::as_str).collect();
            self.automation_word(&rest);
        }
    }
}
