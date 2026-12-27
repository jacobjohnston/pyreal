//! RynthSuite's Find a Feature window (RynthAi's `FeatureSearchWindow`): a search box, the count
//! line, and the results, each with its name, the plugin it is in, what it does, where to find
//! it and its command. Copy puts the command on the clipboard, and Open opens the place it
//! lives. With nothing typed, the features are listed by group, each a header to fold open.
//! `/ra find` with words opens it with them in the box.

pub mod catalog;

use std::collections::BTreeSet;

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use self::catalog::{FeatureEntry, CATALOG};
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The search box's keyboard id.
const QUERY_FIELD: u32 = 0x0C4A_A000;

/// The window's state.
#[derive(Debug, Default)]
pub struct FindFeature {
    pub query: String,
    /// The groups unfolded, with nothing typed.
    pub open_groups: BTreeSet<String>,
    scroll: f32,
    /// The box takes the keyboard on the next frame.
    focus: bool,
    /// The entry whose command was copied last.
    pub copied: Option<String>,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
}

impl FindFeature {
    /// The words of `/ra find`, in the box, which gets the keyboard.
    pub fn set_query(&mut self, query: &str) {
        query.trim().clone_into(&mut self.query);
        self.focus = true;
        self.scroll = 0.0;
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

/// One line of the list: a group's header, or a line of an entry.
enum Row<'a> {
    Group {
        name: String,
        count: usize,
        open: bool,
    },
    Name(&'a FeatureEntry),
    Text {
        text: String,
        tone: Tone,
    },
    Rule,
    Note(String),
}

#[derive(Clone, Copy)]
enum Tone {
    Plain,
    Dim,
    Command,
}

/// What a click asks for.
enum Do {
    Copy(String, String),
    Open(String),
    Fold(String),
    Clear,
}

impl Windows {
    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn find_feature_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.rynthai.state.prefs.size;
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let now = ctx.time;
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        let asked = self.find_feature_body(&mut ui, state, panel);
        ui.flush_text();
        let (controls, _, tip) = ui.finish();
        self.find_feature.controls = controls;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
        for d in asked {
            match d {
                Do::Copy(id, command) => {
                    ctx.input.copied = Some(command);
                    self.find_feature.copied = Some(id);
                }
                Do::Open(open) => self.feature_open(&open, now),
                Do::Fold(g) => {
                    let groups = &mut self.find_feature.open_groups;
                    if !groups.remove(&g) {
                        groups.insert(g);
                    }
                }
                Do::Clear => {
                    self.find_feature.query.clear();
                    self.find_feature.focus = true;
                    self.find_feature.scroll = 0.0;
                }
            }
        }
    }

    /// Open: a window, a Settings window at a tab or row, or a `/ra` word.
    pub fn feature_open(&mut self, open: &str, now: f64) {
        let Some((kind, what)) = open.split_once(':') else {
            return;
        };
        match kind {
            "window" => {
                if let Some(id) = WindowId::from_name(what.trim()) {
                    self.open(id, now);
                }
            }
            "rsettings" => {
                let tab = what.split('/').next().unwrap_or_default();
                let name = super::rynth_settings::tabs()
                    .iter()
                    .find(|t| slug(t.name) == tab)
                    .map(|t| t.name);
                if let Some(name) = name {
                    self.rynth_settings.show_tab(name);
                }
                self.open(WindowId::RynthSettings, now);
            }
            "settings" => {
                if let Some(i) = super::options::TABS
                    .iter()
                    .position(|t| t.eq_ignore_ascii_case(what.trim()))
                {
                    self.options_page.tab = i;
                }
                self.open(WindowId::Options, now);
            }
            "ra" => {
                let mut words: Vec<&str> = vec![];
                words.extend(what.split_whitespace());
                if !words.is_empty() {
                    self.automation_word(&words);
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_lines)]
    fn find_feature_body(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        state: &GameState,
        panel: Rect,
    ) -> Vec<Do> {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let line_h = ui.px(flat::ROW_H);
        let mut asked = Vec::new();
        // The box, Clear, and the help.
        let clear_w = ui.px(64.0);
        let box_r = Rect::new(panel.x, panel.y, panel.w - clear_w - gap, ctl);
        if std::mem::take(&mut self.find_feature.focus) {
            self.typing_field = QUERY_FIELD;
        }
        let before = self.find_feature.query.clone();
        flat::entry(
            ui,
            "query",
            box_r,
            &mut self.find_feature.query,
            &mut self.typing_field,
            QUERY_FIELD,
            flat::Entry {
                hint: "Search features by name or function",
                max: 96,
                ..flat::Entry::words()
            },
        );
        if self.find_feature.query != before {
            self.find_feature.scroll = 0.0;
        }
        if ui.ctx.over_quiet(&box_r) {
            ui.tip(
                "Find a Feature",
                &[
                    "Enter search terms in any order. All terms must match. Examples include death hunt, vend and loot rares.",
                    "Each result lists the feature's location and command. Select Open to go to the feature. Clear the search to browse by group.",
                    "Enter /ra find followed by search terms to open this window with the results.",
                ],
            );
        }
        let clear_r = Rect::new(box_r.right() + gap, panel.y, clear_w, ctl);
        let look = if self.find_feature.query.is_empty() {
            Look::Off("No search terms entered.")
        } else {
            Look::Plain
        };
        if flat::key_tip(
            ui,
            "clear",
            clear_r,
            "Clear",
            look,
            "Clear\nClear the search and browse features by group.",
        ) {
            asked.push(Do::Clear);
        }
        let query = self.find_feature.query.clone();
        let typed = !catalog::words(&query).is_empty();
        // A server's own options only where the Interface tab shows them.
        let server = state.server_id.as_deref().filter(|_| state.connected);
        let interface = self.server_interfaces;
        let here = |e: &FeatureEntry| e.on(server, interface);
        let mut hits = catalog::search(&CATALOG, &query);
        hits.retain(|(e, _)| here(e));
        let count = hits.len();
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let plain = ui.style(Face::Narrow11, t.text, 0.0);
        let bold = ui.style(Face::NarrowBold11, t.accent, 0.0);
        let command_style = ui.style(Face::Narrow11, t.hi, 0.0);
        let count_y = box_r.bottom() + ui.px(4.0);
        ui.text(
            dim,
            panel.x,
            count_y,
            line_h,
            &format!("{}.", catalog::count_line(count, &query)),
        );
        let area = Rect::new(
            panel.x,
            count_y + line_h + ui.px(2.0),
            panel.w,
            panel.bottom() - count_y - line_h - ui.px(2.0),
        );
        let text_w = area.w - ui.px(flat::SCROLL_W + 10.0);
        // The list's rows, laid out before they are drawn.
        let mut rows: Vec<Row<'_>> = Vec::new();
        let entry_rows = |e: &'static FeatureEntry, rows: &mut Vec<Row<'_>>| {
            rows.push(Row::Name(e));
            for l in wrapped(ui, &plain, text_w, &e.summary) {
                rows.push(Row::Text {
                    text: l,
                    tone: Tone::Plain,
                });
            }
            for w in &e.where_ {
                for l in wrapped(ui, &dim, text_w, &format!("Location: {w}")) {
                    rows.push(Row::Text {
                        text: l,
                        tone: Tone::Dim,
                    });
                }
            }
            if !e.command.is_empty() {
                for l in wrapped(
                    ui,
                    &command_style,
                    text_w,
                    &format!("Command: {}", e.command),
                ) {
                    rows.push(Row::Text {
                        text: l,
                        tone: Tone::Command,
                    });
                }
            }
            rows.push(Row::Rule);
        };
        if CATALOG.is_empty() {
            rows.push(Row::Note("The feature list failed to load.".into()));
        } else if typed {
            if hits.is_empty() {
                rows.push(Row::Note(
                    "No feature matches all terms. Try fewer words or a prefix such as vend for Vendors."
                        .into(),
                ));
            }
            for (e, _) in &hits {
                entry_rows(e, &mut rows);
            }
        } else {
            for (name, mut entries) in catalog::grouped(&CATALOG) {
                entries.retain(|e| here(e));
                if entries.is_empty() {
                    continue;
                }
                let open = self.find_feature.open_groups.contains(&name);
                rows.push(Row::Group {
                    name: name.clone(),
                    count: entries.len(),
                    open,
                });
                if open {
                    for e in entries {
                        entry_rows(e, &mut rows);
                    }
                }
            }
        }
        let header_h = ui.px(24.0);
        let name_h = ui.px(24.0);
        let rule_h = ui.px(8.0);
        let group_h = header_h + ui.px(2.0);
        let height = |r: &Row<'_>| match r {
            Row::Group { .. } => group_h,
            Row::Name(_) => name_h,
            Row::Rule => rule_h,
            Row::Text { .. } | Row::Note(_) => line_h,
        };
        let content: f32 = rows.iter().map(height).sum();
        flat::scroll(ui, "scroll", area, content, &mut self.find_feature.scroll);
        let offset = self.find_feature.scroll;
        ui.flush_text();
        ui.p.list.push_clip(area);
        let mut y = area.y - offset;
        let x0 = area.x + ui.px(4.0);
        for (n, r) in rows.iter().enumerate() {
            let h = height(r);
            let band = Rect::new(area.x, y, text_w + ui.px(6.0), h);
            if band.bottom() < area.y || band.y > area.bottom() {
                ui.ctx.input.nav.note_hidden(band);
                y += h;
                continue;
            }
            match r {
                Row::Group { name, count, open } => {
                    let hr = Rect::new(area.x, y, text_w + ui.px(6.0), header_h);
                    flat::table_row(
                        ui,
                        hr,
                        n,
                        flat::RowMark {
                            active: *open,
                            ..flat::RowMark::default()
                        },
                    );
                    let head = ui.style(Face::NarrowBold11, t.text, 0.0);
                    ui.text(head, x0 + ui.px(16.0), y, header_h, name);
                    let c = count.to_string();
                    let cw = ui.measure(&dim, &c);
                    ui.text(dim, hr.right() - cw - ui.px(8.0), y, header_h, &c);
                    if flat::key_tip(
                        ui,
                        &format!("group {name}"),
                        hr,
                        "",
                        Look::Plain,
                        &if *open {
                            format!("Collapse {name}.")
                        } else {
                            format!("Expand {name}.")
                        },
                    ) {
                        asked.push(Do::Fold(name.clone()));
                    }
                    // After the key, whose ground would cover it.
                    let caret = if *open {
                        Glyph::CaretDown
                    } else {
                        Glyph::CaretRight
                    };
                    flat::icon(
                        ui,
                        caret,
                        Rect::new(x0, y, ui.px(12.0), header_h),
                        10.0,
                        t.dim,
                    );
                }
                Row::Name(e) => {
                    let key_w = ui.px(56.0);
                    let mut bx = area.x + text_w + ui.px(6.0);
                    let ky = y + (name_h - ctl) / 2.0;
                    if !e.open.is_empty() {
                        bx -= key_w;
                        if flat::key_tip(
                            ui,
                            &format!("open {}", e.id),
                            Rect::new(bx, ky, key_w, ctl),
                            "Open",
                            Look::Lit,
                            &format!("Open\nGo to {}.", e.name),
                        ) {
                            asked.push(Do::Open(e.open.clone()));
                        }
                        bx -= ui.px(4.0);
                    }
                    if !e.command.is_empty() {
                        bx -= key_w;
                        let copied = self.find_feature.copied.as_deref() == Some(e.id.as_str());
                        let tip = if copied {
                            "Copy\nCommand copied. Paste it into chat.".to_owned()
                        } else {
                            format!("Copy\nCopy the command {}.", e.command)
                        };
                        if flat::key_tip(
                            ui,
                            &format!("copy {}", e.id),
                            Rect::new(bx, ky, key_w, ctl),
                            "Copy",
                            Look::Plain,
                            &tip,
                        ) {
                            asked.push(Do::Copy(e.id.clone(), e.command.clone()));
                        }
                        bx -= ui.px(4.0);
                    }
                    let name_w = ui.text(bold, x0, y, name_h, &e.name);
                    if !e.plugin.is_empty() && x0 + name_w + ui.px(8.0) < bx {
                        let tag = ui.style(Face::Narrow11, t.dim, 0.0);
                        ui.text(tag, x0 + name_w + ui.px(10.0), y, name_h, &e.plugin);
                    }
                }
                Row::Text { text, tone } => {
                    let style = match tone {
                        Tone::Plain => plain,
                        Tone::Dim => dim,
                        Tone::Command => command_style,
                    };
                    ui.text(style, x0, y, line_h, text);
                }
                Row::Rule => {
                    flat::hairline(ui, x0, y + rule_h / 2.0, text_w, t.line);
                }
                Row::Note(text) => {
                    ui.text(dim, x0, y, line_h, text);
                }
            }
            y += h;
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        asked
    }
}

/// A Settings tab's name as its rows' ids begin: "Spell Combat" is "spell-combat".
fn slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}
