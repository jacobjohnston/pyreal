//! RynthSuite's Crafting window (RynthAi's Mini Remote Crafting tab, its Kits part and
//! Auto-confirm crafting): Auto-confirm crafting and its percent; Make Kits, with Min Chance,
//! Kits to Make, a row a kit with what the pack makes, its chances and Make Kits, Stop and how the
//! last run went; and Make Kits When Low with its two numbers. A second page holds the tinkering
//! calculator. Every change goes to the run controller as a `/ra autoconfirm`, `/ra kits` or
//! `/ra tinker` word, which keeps the settings.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::CraftingView;
use super::Windows;
use crate::draw::Rect;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

mod tinker;

/// The window's pages.
const PAGES: [&str; 2] = ["Kits", "Tinkering"];

/// The number boxes' keyboard ids.
const PERCENT_FIELD: u32 = 0x0C4A_9000;
const FLOOR_FIELD: u32 = 0x0C4A_9001;
const COUNT_FIELD: u32 = 0x0C4A_9002;
const BELOW_FIELD: u32 = 0x0C4A_9003;
const UP_TO_FIELD: u32 = 0x0C4A_9004;
const TINKER_FLOOR_FIELD: u32 = 0x0C4A_9005;

/// A number box being typed into: its field and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftTyping {
    pub field: u32,
    pub text: String,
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

impl Windows {
    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn crafting_window(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, panel: Rect) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.rynthai.state.prefs.size;
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        self.crafting_body(&mut ui, panel);
        ui.flush_text();
        let (controls, _, tip) = ui.finish();
        self.crafting_controls = controls;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }

    /// A number box: shows `value`, and while typed into what was typed. Returns the number typed,
    /// once it is one.
    #[allow(clippy::too_many_arguments)]
    fn craft_number(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        field: u32,
        value: u32,
        unit: &str,
        tip: &str,
    ) -> Option<u32> {
        let mut text = match &self.crafting_typing {
            Some(t) if t.field == field => t.text.clone(),
            _ => value.to_string(),
        };
        let before = text.clone();
        flat::entry(
            ui,
            name,
            r,
            &mut text,
            &mut self.typing_field,
            field,
            flat::Entry {
                max: 4,
                unit,
                ..flat::Entry::figures()
            },
        );
        if ui.ctx.over_quiet(&r) {
            ui.tip_text(tip);
        }
        if self.typing_field == field {
            self.crafting_typing = Some(CraftTyping {
                field,
                text: text.clone(),
            });
            if text != before {
                return text.trim().parse().ok();
            }
        } else if self
            .crafting_typing
            .as_ref()
            .is_some_and(|t| t.field == field)
        {
            self.crafting_typing = None;
        }
        None
    }

    /// The page tabs, then the chosen page.
    fn crafting_body(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect) {
        let ctl = ui.px(flat::CONTROL_H);
        let tabs_r = Rect::new(panel.x, panel.y, panel.w.min(ui.px(240.0)), ctl);
        let page = self.crafting_tab.min(PAGES.len() - 1);
        if let Some(chosen) = flat::tabs(ui, "page", tabs_r, &PAGES, Some(page), None) {
            self.crafting_tab = chosen;
            self.crafting_typing = None;
            self.crafting_confirm = false;
            self.tinker_confirm = false;
        }
        let top = tabs_r.bottom() + ui.px(8.0);
        let rest = Rect::new(panel.x, top, panel.w, panel.bottom() - top);
        if page == 1 {
            self.tinker_body(ui, rest);
        } else {
            self.kits_body(ui, rest);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn kits_body(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect) {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let line_h = ui.px(flat::ROW_H);
        let (x, w) = (panel.x, panel.w);
        let Some(v): Option<CraftingView> = self.automation.view.crafting.clone() else {
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            ui.text(
                style,
                x,
                panel.y,
                line_h,
                "Crafting starts once you are in the world.",
            );
            return;
        };
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let plain = ui.style(Face::Narrow11, t.text, 0.0);
        let mut words: Vec<Vec<String>> = Vec::new();
        let mut y = panel.y;

        // Auto-confirm crafting.
        y = flat::section(ui, x, y, w, "Auto-Confirm Crafting");
        let check_w = ui.px(170.0);
        if let Some(on) = flat::check(
            ui,
            "auto confirm",
            Rect::new(x, y, check_w, ctl),
            "Auto-Confirm Crafting",
            v.auto_confirm,
            Look::Plain,
        ) {
            words.push(vec![
                "autoconfirm".into(),
                if on { "on" } else { "off" }.into(),
            ]);
        }
        if ui.ctx.over_quiet(&Rect::new(x, y, check_w, ctl)) {
            ui.tip(
                "Auto-Confirm Crafting",
                &[
                    "When you combine items yourself, such as salvage on an item or a recipe,",
                    "it says Yes to the server's chance question when the chance is at least",
                    "the percent here. A lower chance shows the game's dialog as usual, and it",
                    "never says No. Also /ra autoconfirm.",
                ],
            );
        }
        let pr = Rect::new(x + check_w + gap, y, ui.px(64.0), ctl);
        if let Some(n) = self.craft_number(
            ui,
            "auto confirm percent",
            pr,
            PERCENT_FIELD,
            v.percent,
            "%",
            "The lowest chance it says Yes to, from 50 to 100. Below it the game's dialog shows.",
        ) {
            if (50..=100).contains(&n) {
                words.push(vec!["autoconfirm".into(), n.to_string()]);
            }
        }
        let note = if v.auto_confirm && v.confirmed > 0 {
            format!("{} confirmed this session.", v.confirmed)
        } else if v.auto_confirm {
            v.confirm_status.clone()
        } else {
            String::new()
        };
        ui.text(dim, pr.right() + gap, y, ctl, &note);
        y += ctl + gap;

        // Make kits.
        y = flat::section(ui, x, y, w, "Make Kits");
        let about = "It makes kits from their ingredients one combine at a time and waits for each \
                     result. Every combine uses your Healing skill and can fail, and a failure \
                     destroys one of each item. It runs only while the run is stopped, and stops if \
                     you move, leave peace mode or take damage.";
        for l in wrapped(ui, &dim, w, about) {
            ui.text(dim, x, y, line_h, &l);
            y += line_h;
        }
        y += ui.px(2.0);
        let label_w = flat::label(ui, x, y, ctl, "Min Chance", t.dim);
        let fr = Rect::new(x + label_w + gap, y, ui.px(64.0), ctl);
        if let Some(n) = self.craft_number(
            ui,
            "kit floor",
            fr,
            FLOOR_FIELD,
            v.floor,
            "%",
            "No combine under this chance is tried, and 0 tries any chance. It is worked out from\n\
             your buffed Healing skill before every combine, and a lower chance the server gives\n\
             is answered No. Also /ra kits floor with a number.",
        ) {
            if n <= 100 {
                words.push(vec!["kits".into(), "floor".into(), n.to_string()]);
            }
        }
        let cx = fr.right() + gap * 2.0;
        let label_w = flat::label(ui, cx, y, ctl, "Kits to Make", t.dim);
        let cr = Rect::new(cx + label_w + gap, y, ui.px(64.0), ctl);
        if let Some(n) = self.craft_number(
            ui,
            "kit count",
            cr,
            COUNT_FIELD,
            v.count,
            "",
            "How many kits one run makes, and 0 makes as many as the pack makes.",
        ) {
            if n <= 1000 {
                words.push(vec!["kits".into(), "count".into(), n.to_string()]);
            }
        }
        y += ctl + gap;
        // The table: a row a kit.
        let head = Rect::new(x, y, w, line_h);
        let name_x = x + ui.px(4.0);
        let can_x = name_x + ui.px(150.0);
        let parts_x = can_x + ui.px(64.0);
        let key_w = ui.px(84.0);
        let key_x = x + w - key_w;
        let chance_x = parts_x + (key_x - parts_x) * 0.55;
        flat::table_head(
            ui,
            head,
            &[
                ("Kit", name_x),
                ("Can Make", can_x),
                ("In Your Pack", parts_x),
                ("Chance", chance_x),
            ],
        );
        y = head.bottom() + ui.px(2.0);
        if v.kits.is_empty() {
            ui.text(dim, name_x, y, line_h, "Reading your pack.");
            y += line_h;
        }
        let parts_w = chance_x - parts_x - gap;
        let chance_w = key_x - chance_x - gap;
        for (n, row) in v.kits.iter().enumerate() {
            let parts = wrapped(ui, &dim, parts_w, &row.parts);
            // A chance keeps to its column, clear of Make Kits.
            let under = ui.style(Face::Narrow11, t.hi, 0.0);
            let chances: Vec<(bool, String)> = row
                .chances
                .iter()
                .flat_map(|(text, low)| {
                    let lines = if *low {
                        wrapped(ui, &under, chance_w, &format!("{text}, under the floor"))
                    } else {
                        wrapped(ui, &dim, chance_w, text)
                    };
                    lines.into_iter().map(|l| (*low, l))
                })
                .collect();
            let lines = parts.len().max(chances.len()).max(1);
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
            let row_h = line_h * lines as f32 + ui.px(4.0);
            let band = Rect::new(x, y, w, row_h);
            flat::table_row(ui, band, n, flat::RowMark::default());
            let ty = y + ui.px(2.0);
            ui.text(plain, name_x, ty, line_h, &row.name);
            ui.text(plain, can_x, ty, line_h, &row.can_make.to_string());
            for (i, l) in parts.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
                let ly = ty + line_h * i as f32;
                ui.text(dim, parts_x, ly, line_h, l);
            }
            for (i, (low, l)) in chances.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
                let ly = ty + line_h * i as f32;
                ui.text(if *low { under } else { dim }, chance_x, ly, line_h, l);
            }
            let why = if v.run_on {
                "Stop the run first, because kits are made only while it is stopped."
            } else if v.running {
                "A kit run is going."
            } else if !row.blocked.is_empty() {
                row.blocked.as_str()
            } else {
                ""
            };
            let kr = Rect::new(key_x, ty, key_w - ui.px(4.0), ctl);
            let look = if why.is_empty() {
                Look::Plain
            } else {
                Look::Off(why)
            };
            if flat::key_tip(
                ui,
                &format!("make {n}"),
                kr,
                "Make Kits",
                look,
                "Make Kits\nMakes this kit from your pack. It asks once more before it starts.",
            ) {
                self.crafting_confirm = true;
            }
            y += row_h;
        }
        y += gap;
        // Make Kits asks once more, as RynthAi's dialog does.
        if self.crafting_confirm && !v.running && !v.run_on {
            if let Some(row) = v.kits.first() {
                let n = if v.count > 0 {
                    v.count.min(row.can_make)
                } else {
                    row.can_make
                };
                let chances: Vec<&str> = row.chances.iter().map(|(c, _)| c.as_str()).collect();
                let ask = format!(
                    "Make up to {n} {}(s)? The chances are {}, with a {}% floor. A failed combine \
                     destroys one of each item it used. It stops if you move, leave peace mode, \
                     take damage or start the run.",
                    row.name,
                    chances.join(" and "),
                    v.floor
                );
                for l in wrapped(ui, &plain, w, &ask) {
                    ui.text(plain, x, y, line_h, &l);
                    y += line_h;
                }
                let yes = Rect::new(x, y, ui.px(120.0), ctl);
                if flat::key(ui, "make yes", yes, "Make Them", Look::Danger) {
                    words.push(vec!["kits".into(), "make".into()]);
                    self.crafting_confirm = false;
                }
                let no = Rect::new(yes.right() + gap, y, ui.px(80.0), ctl);
                if flat::key(ui, "make no", no, "Cancel", Look::Plain) {
                    self.crafting_confirm = false;
                }
                y += ctl + gap;
            }
        } else {
            self.crafting_confirm = false;
        }
        let stop = Rect::new(x, y, ui.px(80.0), ctl);
        let look = if v.running {
            Look::Danger
        } else {
            Look::Off("Nothing is running.")
        };
        if flat::key_tip(
            ui,
            "kits stop",
            stop,
            "Stop",
            look,
            "Stop\nStops the kit run now.",
        ) {
            words.push(vec!["kits".into(), "stop".into()]);
        }
        ui.text(dim, stop.right() + gap, y, ctl, &v.status);
        y += ctl + ui.px(2.0);
        if !v.last.is_empty() {
            for l in wrapped(ui, &dim, w, &format!("The last run: {}", v.last)) {
                ui.text(dim, x, y, line_h, &l);
                y += line_h;
            }
        }
        y += gap;

        // Make kits when low.
        y = flat::section(ui, x, y, w, "Make Kits When Low");
        let check_w = ui.px(160.0);
        if let Some(on) = flat::check(
            ui,
            "kits when low",
            Rect::new(x, y, check_w, ctl),
            "Make Kits When Low",
            v.when_low,
            Look::Plain,
        ) {
            words.push(vec![
                "kits".into(),
                "auto".into(),
                if on { "on" } else { "off" }.into(),
            ]);
        }
        if ui.ctx.over_quiet(&Rect::new(x, y, check_w, ctl)) {
            ui.tip(
                "Make Kits When Low",
                &[
                    "While the run is going, when you carry fewer Plentiful Healing Kits than",
                    "When Fewer Than, it makes up to Make Up To from your pack at Min Chance.",
                    "It waits for a quiet moment with no monster within 35 m, or your Monster",
                    "Range if that is more, no hit for 20 s and no healing, buffing, looting or",
                    "fight. The run waits meanwhile, and a monster, a hit, a heal or moving",
                    "stops it at once. Also /ra kits auto on or off.",
                ],
            );
        }
        let bx = x + check_w + gap;
        let label_w = flat::label(ui, bx, y, ctl, "When Fewer Than", t.dim);
        let br = Rect::new(bx + label_w + gap, y, ui.px(56.0), ctl);
        if let Some(n) = self.craft_number(
            ui,
            "kits below",
            br,
            BELOW_FIELD,
            v.below,
            "",
            "A run starts when you carry fewer kits than this, from 1 to 50. Also /ra kits auto below\n\
             with a number.",
        ) {
            if (1..=50).contains(&n) {
                words.push(vec!["kits".into(), "auto".into(), "below".into(), n.to_string()]);
            }
        }
        let ux = br.right() + gap * 2.0;
        let label_w = flat::label(ui, ux, y, ctl, "Make Up To", t.dim);
        let ur = Rect::new(ux + label_w + gap, y, ui.px(56.0), ctl);
        if let Some(n) = self.craft_number(
            ui,
            "kits up to",
            ur,
            UP_TO_FIELD,
            v.up_to,
            "",
            "The most kits one run makes, from 1 to 100. It makes fewer when the pack runs out.\n\
             Also /ra kits auto upto with a number.",
        ) {
            if (1..=100).contains(&n) {
                words.push(vec![
                    "kits".into(),
                    "auto".into(),
                    "upto".into(),
                    n.to_string(),
                ]);
            }
        }
        y += ctl + ui.px(2.0);
        let status = if v.when_low {
            v.auto_status.clone()
        } else {
            "Make Kits When Low is off.".to_owned()
        };
        ui.text(dim, x, y, line_h, &status);
        let foot = "The ingredients are Soft Bandages, Treated Hyssop and Treated Mandrake, and \
                    Healing must be trained. Also /ra kits.";
        let lines = wrapped(ui, &dim, w, foot);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let foot_h = line_h * lines.len() as f32;
        let mut foot_y = (y + line_h + gap).max(panel.bottom() - foot_h);
        for l in lines {
            ui.text(dim, x, foot_y, line_h, &l);
            foot_y += line_h;
        }
        for w in words {
            let rest: Vec<&str> = w.iter().map(String::as_str).collect();
            self.automation_word(&rest);
        }
    }
}
