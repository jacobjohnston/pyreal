//! RynthCore's bar on the HUD (its `ImGuiBar`): a small row of icons, one for each of RynthSuite's
//! main windows, lit while its window is open. A click opens or closes the window. The grip at its
//! start drags it, and its right-click menu has the bar's size and layout; the arrow beside the grip
//! folds the icons away. What it shows is the RynthAi panel's prefs; its place and size are the HUD
//! layout's.

use pyreal_rynthai_panel::bar::{Bar, MOST_ROWS, PER_ROW};
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::rynth_settings::HudAsk;
use super::{WindowId, Windows};
use crate::draw::{Argb, Rect};
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::layout::{Touch, SCALE_RANGE};
use crate::ui::paint::Painter;

/// Its name in the HUD layout, and what the HUD Layout window calls it.
pub const ELEMENT: &str = "rynth-bar";
pub const TITLE: &str = "RynthCore Bar";
/// The layout name of the menu its grip opens.
pub const MENU: &str = "rynth-bar menu";

/// Its icons in order, each a window of RynthSuite's.
pub const ICONS: [(WindowId, Glyph); 11] = [
    (WindowId::RynthAi, Glyph::Robot),
    (WindowId::RynthOracle, Glyph::Sparkle),
    (WindowId::RynthVision, Glyph::Eye),
    (WindowId::Lua, Glyph::FileCode),
    (WindowId::RynthSort, Glyph::SortAscending),
    (WindowId::GlobalInventory, Glyph::Globe),
    (WindowId::CommandButtons, Glyph::SquaresFour),
    (WindowId::TimedCommands, Glyph::Hourglass),
    (WindowId::ActiveGear, Glyph::Battery),
    (WindowId::Crafting, Glyph::Hammer),
    (WindowId::TradeShop, Glyph::Coins),
];

/// Where it starts, in layout units: the top left corner, as RynthCore's Reset puts it.
const HOME: f32 = 12.0;

// Its measures, in RynthAi pixels, as RynthCore's.
const BUTTON: f32 = 20.0;
const GAP: f32 = 3.0;
const PAD: (f32, f32) = (4.0, 3.0);
/// The grip's and the arrow's length along the bar.
const GRIP: f32 = 16.0;
const ARROW: f32 = 12.0;
const ICON: f32 = 14.0;
/// The grip, and the arrow under the pointer: RynthCore's light green.
const GRIP_INK: Argb = 0xFF90_EE90;

const MENU_W: f32 = 236.0;
const MENU_PAD: f32 = 6.0;
const MENU_ROW: f32 = 24.0;

/// The grip's menu and what the HUD layout last said of the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct RynthBar {
    pub menu: bool,
    menu_since: f64,
    /// The grip as drawn this frame, before the layout moves it; none while the bar isn't drawn.
    pub grip: Option<Rect>,
    /// The bar's size in the HUD layout, 1 at 100%.
    pub scale: f32,
    /// The icons drawn this frame, before the layout moves them, for tests.
    pub icons: Vec<(WindowId, Rect)>,
    /// The arrow, likewise.
    pub arrow: Option<Rect>,
    /// The menu's controls as drawn this frame.
    pub controls: Vec<(String, Rect)>,
}

impl Default for RynthBar {
    fn default() -> Self {
        Self {
            menu: false,
            menu_since: 0.0,
            grip: None,
            scale: 1.0,
            icons: Vec::new(),
            arrow: None,
            controls: Vec::new(),
        }
    }
}

/// Where the bar's parts stand in it, in RynthAi pixels.
struct Parts {
    size: (f32, f32),
    grip: Rect,
    arrow: Rect,
    icons: Vec<Rect>,
}

#[allow(clippy::cast_precision_loss)] // LINT-OK: a few icons.
fn parts(bar: Bar, icons: usize) -> Parts {
    let (x, y) = PAD;
    let step = BUTTON + GAP;
    let (grip, arrow, first) = if bar.vertical {
        let grip = Rect::new(x, y, BUTTON, GRIP);
        let arrow = Rect::new(x, grip.bottom() + GAP, BUTTON, ARROW);
        (grip, arrow, (x, arrow.bottom() + GAP))
    } else {
        let grip = Rect::new(x, y, GRIP, BUTTON);
        let arrow = Rect::new(grip.right(), y, ARROW, BUTTON);
        (grip, arrow, (arrow.right() + GAP, y))
    };
    let shown = if bar.folded { 0 } else { icons };
    let icons: Vec<Rect> = (0..shown)
        .map(|i| {
            let (across, down) = bar.cell(i, icons);
            Rect::new(
                first.0 + step * across as f32,
                first.1 + step * down as f32,
                BUTTON,
                BUTTON,
            )
        })
        .collect();
    let far = |of: fn(&Rect) -> f32| icons.iter().map(of).fold(of(&arrow), f32::max);
    Parts {
        size: (far(Rect::right) + x, far(Rect::bottom) + y),
        grip,
        arrow,
        icons,
    }
}

/// The bar's size as the menu and `/ra bar` say it.
fn percent(scale: f32) -> String {
    format!("{:.0}%", scale * 100.0)
}

/// The most icons in a row, in words.
fn most_words(bar: Bar) -> String {
    bar.most()
        .map_or_else(|| "No limit".to_owned(), |n| n.to_string())
}

/// What a line of the bar's icons is called.
const fn line_name(vertical: bool) -> &'static str {
    if vertical {
        "column"
    } else {
        "row"
    }
}

const USAGE: &str = "/ra bar takes show, hide, fold, unfold, reset, layout horizontal or vertical, rows 1 to 6, icons 2 to 30 or none, and size 60 to 200.";

impl Windows {
    /// Whether the bar shows: RynthSuite is on and the player has turned it on.
    #[must_use]
    pub const fn rynth_bar_shown(&self) -> bool {
        self.rynthsuite && self.rynthai.state.prefs.bar.is_shown()
    }

    /// Show or hide the bar, and keep that.
    pub fn show_rynth_bar(&mut self, on: bool) {
        self.change_rynth_bar(|b| b.shown = Some(on));
    }

    /// RynthSuite's dashboard opens: the first time, the bar shows with it, unless the player has
    /// said already.
    pub(super) fn meet_rynth_bar(&mut self) {
        if self.rynthai.state.prefs.bar.shown.is_none() {
            self.show_rynth_bar(true);
        }
    }

    /// Change the bar's prefs, and keep them.
    pub fn change_rynth_bar(&mut self, change: impl FnOnce(&mut Bar)) {
        change(&mut self.rynthai.state.prefs.bar);
        self.rynthai.save();
    }

    /// Ask the HUD layout for the bar at `scale`.
    pub(super) fn size_rynth_bar(&mut self, scale: f32) {
        let scale = scale.clamp(SCALE_RANGE.0, SCALE_RANGE.1);
        self.rynth_bar.scale = scale;
        self.rynth_settings
            .hud_asks
            .push(HudAsk::Size(ELEMENT, scale));
    }

    /// `/ra bar ...`, and RynthCore's `/rc resetbar` and `/rc ui bar...`: what to tell the player.
    pub(super) fn rynth_bar_word(&mut self, rest: &str) -> String {
        let mut words = rest.split_whitespace();
        let (first, value) = (words.next().unwrap_or(""), words.next());
        let mut bar = self.rynthai.state.prefs.bar;
        let icons = self.rynth_bar_icons().len();
        let up = match value {
            Some("+" | "up") => Some(true),
            Some("-" | "down") => Some(false),
            _ => None,
        };
        let asks = value.is_none_or(|v| v == "status");
        let number = value.and_then(|v| v.trim_end_matches('%').parse::<u8>().ok());
        match first {
            "" | "toggle" => bar.shown = Some(!self.rynth_bar_shown()),
            "show" | "open" | "on" => bar.shown = Some(true),
            "hide" | "close" | "off" => bar.shown = Some(false),
            "fold" => bar.folded = true,
            "unfold" => bar.folded = false,
            "reset" => {
                bar.shown = Some(true);
                self.rynth_settings.hud_asks.push(HudAsk::Home(ELEMENT));
                self.change_rynth_bar(|b| *b = bar);
                return "The RynthCore bar is back at the top left of the screen.".to_owned();
            }
            "horizontal" | "vertical" => bar.vertical = first == "vertical",
            "layout" => match value {
                Some("horizontal" | "h") => bar.vertical = false,
                Some("vertical" | "v") => bar.vertical = true,
                _ if asks => {}
                _ => return USAGE.to_owned(),
            },
            "rows" => match (up, number) {
                (Some(up), _) => bar.step_rows(up),
                (_, Some(n)) if (1..=MOST_ROWS).contains(&n) => bar.set_rows(n),
                _ if asks => {}
                _ => return USAGE.to_owned(),
            },
            "icons" => match (up, number, value) {
                (Some(up), ..) => bar.step_most(up, icons),
                (_, Some(0), _) | (_, _, Some("none")) => bar.set_most(0),
                (_, Some(n), _) if (PER_ROW.0..=PER_ROW.1).contains(&n) => bar.set_most(n),
                _ if asks => {}
                _ => return USAGE.to_owned(),
            },
            "size" => {
                let now = self.rynth_bar.scale;
                match (up, number.map(|n| f32::from(n) / 100.0)) {
                    (Some(up), _) => self.size_rynth_bar(now + if up { 0.1 } else { -0.1 }),
                    (_, Some(s)) if (SCALE_RANGE.0..=SCALE_RANGE.1).contains(&s) => {
                        self.size_rynth_bar(s);
                    }
                    _ if asks => {}
                    _ => return USAGE.to_owned(),
                }
                return format!(
                    "The RynthCore bar's size is {}.",
                    percent(self.rynth_bar.scale)
                );
            }
            _ => return USAGE.to_owned(),
        }
        self.change_rynth_bar(|b| *b = bar);
        match first {
            "fold" => "The RynthCore bar is folded to its grip.".to_owned(),
            "unfold" => "The RynthCore bar shows its icons.".to_owned(),
            "horizontal" | "vertical" | "layout" | "rows" | "icons" => {
                let line = line_name(bar.vertical);
                format!(
                    "The RynthCore bar is {}, with {} {line}{}. Icons in a {line}: {}.",
                    if bar.vertical {
                        "vertical"
                    } else {
                        "horizontal"
                    },
                    bar.rows(),
                    if bar.rows() == 1 { "" } else { "s" },
                    most_words(bar).to_lowercase(),
                )
            }
            _ if bar.is_shown() => "RynthCore bar shown.".to_owned(),
            _ => "RynthCore bar hidden.".to_owned(),
        }
    }

    /// The icons whose windows are to be had here.
    fn rynth_bar_icons(&self) -> Vec<(WindowId, Glyph)> {
        let offered = ICONS.into_iter().filter(|(id, _)| self.offers(*id));
        offered.collect()
    }

    /// The bar on the HUD, and what the pointer does to it this frame. Its tooltip goes in `tip`.
    pub fn rynth_core_bar(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        tip: &mut Option<(String, Vec<String>)>,
    ) -> Touch {
        let mut touch = Touch::default();
        self.rynth_bar.icons.clear();
        self.rynth_bar.arrow = None;
        self.rynth_bar.grip = None;
        if !self.rynth_bar_shown() || !state.in_world {
            self.rynth_bar.menu = false;
            return touch;
        }
        let bar = self.rynthai.state.prefs.bar;
        let icons = self.rynth_bar_icons();
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let now = ctx.time;
        let home = (HOME * p.scale).round();
        let mut ui = Ui::with_theme(p, &mut ctx.kit, 100, theme);
        let t = ui.t;
        let parts = parts(bar, icons.len());
        let k = ui.px(1.0);
        let at = |r: Rect| {
            let (x, y) = ((home + r.x * k).round(), (home + r.y * k).round());
            Rect::new(
                x,
                y,
                (home + r.right() * k).round() - x,
                (home + r.bottom() * k).round() - y,
            )
        };
        let whole = at(Rect::new(0.0, 0.0, parts.size.0, parts.size.1));
        flat::fill(&mut ui, whole, flat::RADIUS, Theme::a(t.bg, 0.9));

        let grip = at(parts.grip);
        let hit = ui.hit("bar grip", grip, true);
        touch.take = hit.click;
        flat::icon(&mut ui, Glyph::DotsSixVertical, grip, ICON, GRIP_INK);
        if hit.right {
            self.rynth_bar.menu = !self.rynth_bar.menu;
            self.rynth_bar.menu_since = now;
        }
        if hit.over && !ui.ctx.input.down[0] && !self.rynth_bar.menu {
            ui.tip(
                TITLE,
                &["Drag to move the bar. Right-click for its size and layout. Ctrl and the mouse wheel over the bar change its size."],
            );
        }

        let arrow = at(parts.arrow);
        let hit = ui.hit("bar arrow", arrow, true);
        let glyph = match (bar.vertical, bar.folded) {
            (false, false) => Glyph::CaretLeft,
            (false, true) => Glyph::CaretRight,
            (true, false) => Glyph::CaretUp,
            (true, true) => Glyph::CaretDown,
        };
        let ink = if hit.over { GRIP_INK } else { t.dim };
        flat::icon(&mut ui, glyph, arrow, 10.0, ink);
        if hit.over {
            ui.tip(
                if bar.folded {
                    "Show the Bar"
                } else {
                    "Fold the Bar"
                },
                &[],
            );
        }
        let fold = hit.click;

        let mut toggled = None;
        for ((id, glyph), r) in icons.iter().zip(&parts.icons) {
            let r = at(*r);
            let hit = ui.hit(id.title(), r, true);
            let open = self.is_open(*id);
            let look = if open { Look::Lit } else { Look::Plain };
            let down = hit.over && ui.ctx.input.down[0];
            flat::key_face(&mut ui, r, look, hit.over, down);
            flat::icon(&mut ui, *glyph, r, ICON, t.text);
            if hit.over {
                ui.tip(id.title(), &[]);
            }
            if hit.click {
                toggled = Some(*id);
            }
            self.rynth_bar.icons.push((*id, r));
        }

        // What is left of the bar takes the pointer too, and the wheel with Ctrl.
        if ui.hit(ELEMENT, whole, true).over && ui.ctx.input.ctrl {
            touch.wheel = std::mem::take(&mut ui.ctx.input.wheel);
        }
        *tip = ui.finish().2;
        self.rynth_bar.grip = Some(grip);
        self.rynth_bar.arrow = Some(arrow);
        if fold || toggled.is_some() || touch.take {
            self.rynth_bar.menu = false;
        }
        if fold {
            self.change_rynth_bar(|b| b.folded = !b.folded);
        }
        if let Some(id) = toggled {
            self.toggle(id, now);
        }
        touch
    }

    /// The grip's menu, hung from `grip` where the HUD layout put it. Its tooltip goes in `tip`.
    pub fn rynth_bar_menu(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        grip: Rect,
        tip: &mut Option<(String, Vec<String>)>,
    ) {
        let bar = self.rynthai.state.prefs.bar;
        let icons = self.rynth_bar_icons().len();
        let scale = self.rynth_bar.scale;
        let line = line_name(bar.vertical);
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let screen = p.screen;
        let mut ui = Ui::with_theme(p, &mut ctx.kit, 100, theme);
        let t = ui.t;
        let (pad, row_h) = (ui.px(MENU_PAD), ui.px(MENU_ROW).round());
        let (w, h) = (ui.px(MENU_W).round(), (2.0 * pad + 8.0 * row_h).round());
        let x = grip.x.min(screen.0 - w).max(0.0).round();
        let under = grip.bottom() + ui.px(6.0);
        let y = if under + h <= screen.1 {
            under
        } else {
            (grip.y - h - ui.px(6.0)).max(0.0)
        };
        let menu = Rect::new(x, y.round(), w, h);
        flat::popup(&mut ui, menu);
        let mut next = Rect::new(menu.x + pad, menu.y + pad, w - 2.0 * pad, row_h);
        let mut row = || {
            let r = next;
            next = next.offset(0.0, row_h);
            r
        };
        let r = row();
        let head = ui.style(Face::NarrowBold11, t.dim, 0.0);
        ui.text(head, r.x + ui.px(4.0), r.y, r.h, TITLE);

        let vertical = flat::menu_row(
            &mut ui,
            "bar vertical",
            row(),
            "Vertical Bar",
            bar.vertical,
            Look::Plain,
        );
        // Each number: its name, its value, and whether it can go down and up.
        let (rows, most) = (bar.rows(), bar.most());
        let rows_name = if bar.vertical { "Columns" } else { "Rows" };
        let most_name = format!("Icons per {}", if bar.vertical { "Column" } else { "Row" });
        let fewer = format!("The bar has more {line}s when a {line} holds fewer icons.");
        let mut steps = [0; 3];
        for (step, (name, value, down, up, says)) in steps.iter_mut().zip([
            (
                "Bar Size",
                percent(scale),
                scale > SCALE_RANGE.0 + 0.01,
                scale < SCALE_RANGE.1 - 0.01,
                "Ctrl and the mouse wheel over the bar change it too.",
            ),
            (rows_name, rows.to_string(), rows > 1, rows < MOST_ROWS, ""),
            (
                most_name.as_str(),
                most_words(bar),
                most != Some(PER_ROW.0),
                most.is_some(),
                fewer.as_str(),
            ),
        ]) {
            let r = row();
            let style = ui.style(Face::Narrow11, t.text, 0.0);
            ui.text(style, r.x + ui.px(22.0), r.y, r.h, name);
            let keys = Rect::new(
                r.right() - ui.px(108.0),
                r.y + ui.px(2.0),
                ui.px(108.0),
                r.h - ui.px(4.0),
            );
            let look = |can: bool| if can { Look::Plain } else { Look::Off("") };
            let names = [format!("{name} down"), format!("{name} up")];
            let names = [names[0].as_str(), names[1].as_str()];
            let (mid, by) = flat::plus_minus(&mut ui, names, keys, [look(down), look(up)]);
            *step = by;
            let vw = ui.measure(&style, &value);
            ui.text(
                style,
                (mid.x + (mid.w - vw) / 2.0).round(),
                r.y,
                r.h,
                &value,
            );
            if !says.is_empty() && ui.ctx.over_quiet(&r) {
                ui.tip(name, &[says]);
            }
        }
        let normal = (scale - 1.0).abs() < 0.01;
        let reset = flat::menu_row(
            &mut ui,
            "bar size reset",
            row(),
            "Reset Bar Size",
            false,
            if normal {
                Look::Off("The bar is at its normal size.")
            } else {
                Look::Plain
            },
        );
        let hide = flat::menu_row(
            &mut ui,
            "bar hide",
            row(),
            "Hide the Bar",
            false,
            Look::Plain,
        );
        let report = flat::menu_row(
            &mut ui,
            "bar report",
            row(),
            "Report a Bug",
            false,
            Look::Plain,
        );
        ui.flush_text();
        let over = ui.ctx.over_quiet(&menu) || ui.ctx.over_quiet(&grip);
        let (controls, _, said) = ui.finish();
        self.rynth_bar.controls = controls;
        if said.is_some() {
            *tip = said;
        }
        let input = &mut *ctx.input;
        if over && (input.pressed[0] || input.pressed[1]) {
            input.captured = true;
        } else if input.pressed[0] || input.pressed[1] {
            self.rynth_bar.menu = false;
        }
        // Escape closes the menu, but a window opened since takes it first.
        let since = self.rynth_bar.menu_since;
        let window_since = self.latest_opened_at().is_some_and(|t| t > since);
        if !window_since && ctx.input.take_key(crate::ui::input::vk::ESCAPE) {
            self.rynth_bar.menu = false;
        }

        let [size, rows, most] = steps;
        if vertical || rows != 0 || most != 0 {
            self.change_rynth_bar(|b| {
                b.vertical ^= vertical;
                if rows != 0 {
                    b.step_rows(rows > 0);
                }
                if most != 0 {
                    b.step_most(most > 0, icons);
                }
            });
        }
        if size != 0 {
            self.size_rynth_bar(scale + if size > 0 { 0.1 } else { -0.1 });
        }
        if reset {
            self.size_rynth_bar(1.0);
        }
        if hide {
            self.rynth_bar.menu = false;
            self.show_rynth_bar(false);
        }
        if report {
            self.rynth_bar.menu = false;
            if !self.is_open(WindowId::BugReport) {
                self.bug_report.from_automation = true;
            }
            let now = ctx.time;
            self.open(WindowId::BugReport, now);
        }
    }
}
