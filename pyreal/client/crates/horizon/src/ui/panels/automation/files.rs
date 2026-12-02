//! The Import Settings and Export Settings windows, opened from the Automation window's Log tab.
//!
//! Import lists the files in the import folder; the file picked is read into a report (what
//! comes in and how much, what is left out by name and why, how the world's rules apply) and
//! nothing changes until Import is clicked. Export writes the character's settings as a Virindi
//! Tank profile or as Pyreal settings, with the parts ticked. Horizon only draws: the host fills
//! the [`FilesView`] and takes the [`FilesRequest`]s.

use std::path::PathBuf;

use crate::art::Family;
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

use super::super::{WindowId, Windows};
use super::Chip;

/// The report of the file picked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// The kind of file, in words.
    pub kind: String,
    /// What comes in: its name and how much.
    pub rows: Vec<(String, String)>,
    /// What is left out: its name and why.
    pub left_out: Vec<(String, String)>,
    /// Names this world doesn't have: the kind of name and the name.
    pub not_in_world: Vec<(String, String)>,
    /// How the world's rules apply: a line and its chip.
    pub rules: Vec<(String, Chip)>,
}

/// What the Import Settings window shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportPage {
    pub files: Vec<String>,
    pub picked: Option<String>,
    /// The character it goes into: "Mira on Thistledown".
    pub into: Option<String>,
    pub report: Option<ImportReport>,
    /// What was done, or why it wasn't.
    pub line: Option<String>,
    /// The file whose import can be undone.
    pub undo: Option<String>,
    pub folder: Option<PathBuf>,
}

/// One part of an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportPart {
    /// The part's number, as the host knows it.
    pub part: u8,
    pub label: String,
    pub count: String,
    pub ticked: bool,
}

/// What the Export Settings window shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportPage {
    pub from: String,
    /// The kinds of file, in words, and the one chosen.
    pub kinds: Vec<String>,
    pub kind: usize,
    /// Whether the parts are ticked one by one (Pyreal settings) or all go (a VTank profile).
    pub ticks: bool,
    pub name: String,
    pub parts: Vec<ExportPart>,
    pub left_out: Vec<String>,
    pub never: String,
    pub line: Option<String>,
    pub folder: Option<PathBuf>,
    /// Where loot profiles and routes are kept, for Show Them.
    pub kept: Option<PathBuf>,
}

/// What the host fills each frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilesView {
    pub import: ImportPage,
    pub export: ExportPage,
}

/// What the windows ask of the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesRequest {
    Pick(String),
    Import,
    Undo,
    Cancel,
    /// Export as the kind at this place in the list.
    Kind(usize),
    Tick(u8, bool),
    Name(String),
    Export,
    /// Show this folder in the system's file browser.
    ShowFolder(PathBuf),
}

/// The windows' own state.
#[derive(Debug, Default)]
pub struct FilesWindows {
    pub view: FilesView,
    requests: Vec<FilesRequest>,
    /// The file list or the kind list is open.
    list_open: bool,
    list_top: usize,
    /// Every left out name shown, not only the first.
    pub show_all: bool,
    scroll: f32,
    name: Option<String>,
    /// The controls drawn this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line shown this frame, for tests.
    pub texts: Vec<String>,
}

impl FilesWindows {
    pub fn take_requests(&mut self) -> Vec<FilesRequest> {
        std::mem::take(&mut self.requests)
    }

    #[must_use]
    pub fn requests(&self) -> &[FilesRequest] {
        &self.requests
    }

    fn ask(&mut self, r: FilesRequest) {
        if !self.requests.contains(&r) {
            self.requests.push(r);
        }
    }
}

/// The export name's text box.
const NAME_FIELD: u32 = 0x0C4A_7600;

/// What the Log tab's buttons say when hovered.
pub const IMPORT_TIP: &str =
    "Brings in settings from Virindi Tank, RynthAi or another Pyreal player, from the import folder.";
pub const EXPORT_TIP: &str =
    "Writes this character's settings for Virindi Tank or another Pyreal player, to the export folder.";

/// The line under the report.
pub const NOT_CHANGED: &str =
    "The file isn't changed. Pyreal keeps its own copy of these settings.";

/// "a, b and c".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The Left Out lines of a report: the options and tables left out, the rules' parts left out,
/// then the names this world doesn't have.
#[must_use]
pub fn left_out_lines(r: &ImportReport) -> Vec<String> {
    let mut out = Vec::new();
    let (on_rules, rest): (Vec<_>, Vec<_>) = r
        .left_out
        .iter()
        .partition(|(n, _)| n.contains(" monster rule"));
    if !rest.is_empty() {
        let first: Vec<&str> = rest.iter().take(2).map(|(n, _)| n.as_str()).collect();
        out.push(if rest.len() == 1 {
            format!("{} isn't brought in. {}.", first[0], rest[0].1)
        } else {
            format!(
                "{} things aren't brought in, such as {}.",
                rest.len(),
                listed(&first)
            )
        });
    }
    for (n, why) in on_rules {
        out.push(format!("{n} isn't brought in. {why}."));
    }
    let creatures = r
        .not_in_world
        .iter()
        .filter(|(w, _)| w == "monster")
        .count();
    if creatures > 0 {
        out.push(format!(
            "{creatures} monster {} creatures this world doesn't have. They are kept and used on worlds that have them.",
            if creatures == 1 { "rule names" } else { "rules name" }
        ));
    }
    let spells = r.not_in_world.iter().filter(|(w, _)| w == "spell").count();
    if spells > 0 {
        out.push(if spells == 1 {
            "1 spell isn't in this world. It is kept and used on worlds that have it.".to_owned()
        } else {
            format!("{spells} spells aren't in this world. They are kept and used on worlds that have them.")
        });
    }
    out
}

impl Windows {
    fn files_said(&mut self, text: &str) {
        self.automation.files.texts.push(text.to_owned());
    }

    fn files_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        label: &str,
        enabled: bool,
    ) -> bool {
        self.automation.files.controls.push((label.to_owned(), r));
        self.files_said(label);
        kit::button(p, ctx, r, label, enabled)
    }

    /// Lines wrapped to `w` from `y`: where they end.
    fn files_lines(
        &mut self,
        p: &mut Painter<'_>,
        style: &TextStyle,
        x: f32,
        y: f32,
        w: f32,
        text: &str,
    ) -> f32 {
        let k = p.scale;
        let mut y = y;
        for l in p.wrap(style, text, w) {
            p.text(style, x, y, &l);
            y += 17.0 * k;
        }
        self.files_said(text);
        y
    }

    /// The Import Settings window.
    pub(in crate::ui) fn import_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        body: Rect,
    ) {
        self.automation.files.controls.clear();
        self.automation.files.texts.clear();
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let head =
            TextStyle::new(Family::Body, 14.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let page = self.automation.files.view.import.clone();
        let left = body.x + 10.0 * k;
        let label_w = 64.0 * k;
        let value_x = left + label_w;
        let value_w = body.w - label_w - 20.0 * k;
        let mut y = body.y + 6.0 * k;
        // The file picked, from the import folder.
        p.text(&dim, left, y + 5.0 * k, "File");
        self.files_said("File");
        let pick = Rect::new(value_x, y, value_w.min(300.0 * k), 26.0 * k);
        if page.files.is_empty() {
            let none = "No files in the import folder yet. Put one there, then pick it here.";
            y = self.files_lines(p, &dim, value_x, y + 5.0 * k, value_w, none) + 4.0 * k;
        } else {
            let shown = page
                .picked
                .clone()
                .unwrap_or_else(|| "Pick a file".to_owned());
            self.automation.files.controls.push(("file".into(), pick));
            self.files_said(&shown);
            if kit::dropdown_box(p, ctx, pick, &shown, self.automation.files.list_open, true) {
                self.automation.files.list_open = !self.automation.files.list_open;
            }
            y += 32.0 * k;
        }
        let kv = |s: &mut Self, p: &mut Painter<'_>, y: &mut f32, label: &str, value: &str| {
            p.text(&dim, left, *y, label);
            s.files_said(label);
            *y = s.files_lines(p, &text, value_x, *y, value_w, value) + 2.0 * k;
        };
        if let Some(r) = &page.report {
            kv(self, p, &mut y, "Kind", &r.kind);
        }
        match &page.into {
            Some(into) => kv(self, p, &mut y, "Into", into),
            None => kv(
                self,
                p,
                &mut y,
                "Into",
                "Log in with the character to import into.",
            ),
        }
        // The report, scrolled when it is long.
        let foot_h = 34.0 * k;
        let line_h = if page.line.is_some() { 40.0 * k } else { 0.0 };
        let area = Rect::new(
            body.x,
            y + 4.0 * k,
            body.w,
            body.bottom() - foot_h - line_h - y - 8.0 * k,
        );
        if let Some(r) = page.report.clone() {
            let content = self.automation.files.scroll_content(p, &r);
            let offset = kit::scroll(p, ctx, area, content, &mut self.automation.files.scroll);
            p.list.push_clip(area);
            let mut y = area.y - offset;
            let w = area.w - 34.0 * k;
            p.text(&head, left, y, "What Comes In");
            self.files_said("What Comes In");
            y += 22.0 * k;
            for (label, n) in &r.rows {
                p.text(&text, left + 8.0 * k, y, label);
                p.text_in(&dim, Rect::new(left, y, w, 18.0 * k), Align::Right, n);
                self.files_said(label);
                self.files_said(n);
                y += 20.0 * k;
            }
            let lines = left_out_lines(&r);
            if !lines.is_empty() {
                y += 6.0 * k;
                p.text(&head, left, y, "Left Out");
                self.files_said("Left Out");
                let all = Rect::new(area.x + w - 70.0 * k, y - 3.0 * k, 80.0 * k, 22.0 * k);
                let label = if self.automation.files.show_all {
                    "Show Less"
                } else {
                    "Show All"
                };
                if self.files_button(p, ctx, all, label, true) {
                    self.automation.files.show_all = !self.automation.files.show_all;
                }
                y += 24.0 * k;
                for l in &lines {
                    y = self.files_lines(p, &text, left + 8.0 * k, y, w - 8.0 * k, l) + 2.0 * k;
                }
                if self.automation.files.show_all {
                    for (n, why) in &r.left_out {
                        y = self.files_lines(
                            p,
                            &dim,
                            left + 16.0 * k,
                            y,
                            w - 16.0 * k,
                            &format!("{n}: {why}."),
                        ) + 1.0 * k;
                    }
                    for (_, n) in &r.not_in_world {
                        y = self.files_lines(
                            p,
                            &dim,
                            left + 16.0 * k,
                            y,
                            w - 16.0 * k,
                            &format!("{n}: Not in this world."),
                        ) + 1.0 * k;
                    }
                }
            }
            if !r.rules.is_empty() {
                y += 6.0 * k;
                p.text(&head, left, y, "Server Rules");
                self.files_said("Server Rules");
                y += 24.0 * k;
                for (line, chip) in &r.rules {
                    let chip_r =
                        self.automation_chip_said(p, ctx, *chip, area.x + w + 4.0 * k, y + 8.0 * k);
                    y = self.files_lines(
                        p,
                        &text,
                        left + 8.0 * k,
                        y,
                        chip_r.x - left - 16.0 * k,
                        line,
                    ) + 4.0 * k;
                }
            }
            y += 4.0 * k;
            self.files_lines(p, &dim, left, y, w, NOT_CHANGED);
            p.list.pop_clip();
        }
        if let Some(l) = &page.line {
            self.files_lines(
                p,
                &text,
                left,
                body.bottom() - foot_h - line_h,
                body.w - 20.0 * k,
                l,
            );
        }
        // The buttons.
        let fy = body.bottom() - 30.0 * k;
        let show = "Show the Import Folder";
        let sw = kit::button_label_width(p, show) + 28.0 * k;
        if self.files_button(
            p,
            ctx,
            Rect::new(left, fy, sw, 26.0 * k),
            show,
            page.folder.is_some(),
        ) {
            if let Some(f) = &page.folder {
                self.automation
                    .files
                    .ask(FilesRequest::ShowFolder(f.clone()));
            }
        }
        let iw = 90.0 * k;
        let import_r = Rect::new(body.right() - 10.0 * k - iw, fy, iw, 26.0 * k);
        let cancel_r = Rect::new(import_r.x - 8.0 * k - iw, fy, iw, 26.0 * k);
        if self.files_button(
            p,
            ctx,
            import_r,
            "Import",
            page.report.is_some() && page.into.is_some(),
        ) {
            self.automation.files.ask(FilesRequest::Import);
            self.automation.files.scroll = 0.0;
        }
        if self.files_button(p, ctx, cancel_r, "Cancel", true) {
            self.automation.files.ask(FilesRequest::Cancel);
            self.automation.files.list_open = false;
            self.close(WindowId::ImportSettings);
        }
        if let Some(file) = &page.undo {
            let label = "Undo Import";
            let uw = kit::button_label_width(p, label) + 28.0 * k;
            let undo_r = Rect::new(cancel_r.x - 8.0 * k - uw, fy, uw, 26.0 * k);
            if self.files_button(p, ctx, undo_r, label, true) {
                self.automation.files.ask(FilesRequest::Undo);
            }
            if ctx.input.hover(&undo_r) {
                self.automation_tip(
                    label,
                    vec![format!(
                        "Puts the settings back as they were before {file} was imported."
                    )],
                );
            }
        }
        // The file list, over the rest.
        if self.automation.files.list_open && !page.files.is_empty() {
            let names: Vec<&str> = page.files.iter().map(String::as_str).collect();
            let at = page
                .picked
                .as_ref()
                .and_then(|f| page.files.iter().position(|n| n == f))
                .unwrap_or(0);
            let list = kit::dropdown_list_rect(p, pick, names.len());
            self.automation
                .files
                .controls
                .push(("file list".into(), list));
            if let Some(c) = kit::dropdown_list(
                p,
                ctx,
                pick,
                &names,
                at,
                &mut self.automation.files.list_top,
            ) {
                self.automation
                    .files
                    .ask(FilesRequest::Pick(page.files[c].clone()));
                self.automation.files.list_open = false;
                self.automation.files.show_all = false;
                self.automation.files.scroll = 0.0;
            } else if kit::dropdown_dismissed(p, ctx, pick, names.len()) {
                self.automation.files.list_open = false;
            }
        }
        if ctx.input.hover(&body) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }

    /// A chip, its text noted for the files windows' tests.
    fn automation_chip_said(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &Ctx<'_>,
        c: Chip,
        right: f32,
        cy: f32,
    ) -> Rect {
        self.files_said(c.text());
        self.automation_chip(p, ctx, c, right, cy)
    }

    /// The Export Settings window.
    pub(in crate::ui) fn export_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        body: Rect,
    ) {
        self.automation.files.controls.clear();
        self.automation.files.texts.clear();
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let head =
            TextStyle::new(Family::Body, 14.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let page = self.automation.files.view.export.clone();
        let left = body.x + 10.0 * k;
        let value_x = left + 64.0 * k;
        let value_w = (body.w - 84.0 * k).min(300.0 * k);
        let mut y = body.y + 6.0 * k;
        p.text(&dim, left, y, "From");
        p.text(&text, value_x, y, &page.from);
        self.files_said("From");
        self.files_said(&page.from);
        y += 24.0 * k;
        p.text(&dim, left, y + 5.0 * k, "Kind");
        self.files_said("Kind");
        let kind_r = Rect::new(value_x, y, value_w, 26.0 * k);
        let kind_name = page.kinds.get(page.kind).cloned().unwrap_or_default();
        self.automation.files.controls.push(("kind".into(), kind_r));
        self.files_said(&kind_name);
        if kit::dropdown_box(
            p,
            ctx,
            kind_r,
            &kind_name,
            self.automation.files.list_open,
            true,
        ) {
            self.automation.files.list_open = !self.automation.files.list_open;
        }
        y += 32.0 * k;
        p.text(&dim, left, y + 5.0 * k, "File");
        self.files_said("File");
        let name_r = Rect::new(value_x, y, value_w, 26.0 * k);
        self.automation
            .files
            .controls
            .push(("file name".into(), name_r));
        let mut name = self
            .automation
            .files
            .name
            .clone()
            .unwrap_or_else(|| page.name.clone());
        let before = name.clone();
        kit::text_box_holding(
            p,
            ctx,
            name_r,
            &mut name,
            &mut self.typing_field,
            NAME_FIELD,
            Align::Left,
            80,
        );
        if name != before {
            self.automation.files.ask(FilesRequest::Name(name.clone()));
        }
        self.automation.files.name = Some(name.clone());
        if self.typing_field != NAME_FIELD && name == page.name {
            self.automation.files.name = None;
        }
        self.files_said(&name);
        y += 36.0 * k;
        p.text(&head, left, y, "What Goes Out");
        self.files_said("What Goes Out");
        y += 22.0 * k;
        for part in &page.parts {
            let row = Rect::new(left + 8.0 * k, y, body.w - 36.0 * k, 20.0 * k);
            let mut x = row.x;
            if page.ticks {
                let cb = Rect::new(x, y, 20.0 * k, 18.0 * k);
                self.automation
                    .files
                    .controls
                    .push((format!("tick {}", part.label), cb));
                if let Some(on) = kit::checkbox(p, ctx, cb, part.ticked) {
                    self.automation.files.ask(FilesRequest::Tick(part.part, on));
                }
                x += 28.0 * k;
            }
            p.text(&text, x, y + 1.0 * k, &part.label);
            p.text_in(
                &dim,
                Rect::new(row.x, y, row.w, row.h),
                Align::Right,
                &part.count,
            );
            self.files_said(&part.label);
            self.files_said(&part.count);
            y += 22.0 * k;
        }
        y += 6.0 * k;
        p.text(&head, left, y, "Left Out");
        self.files_said("Left Out");
        y += 22.0 * k;
        let w = body.w - 28.0 * k;
        let last = page.left_out.len().saturating_sub(1);
        for (i, l) in page.left_out.iter().enumerate() {
            let wide = if i == last { w - 110.0 * k } else { w };
            let end = self.files_lines(p, &text, left + 8.0 * k, y, wide, l);
            if i == last {
                let them = Rect::new(body.right() - 110.0 * k, y - 3.0 * k, 100.0 * k, 22.0 * k);
                if self.files_button(p, ctx, them, "Show Them", page.kept.is_some()) {
                    if let Some(f) = &page.kept {
                        self.automation
                            .files
                            .ask(FilesRequest::ShowFolder(f.clone()));
                    }
                }
            }
            y = end + 2.0 * k;
        }
        y += 4.0 * k;
        self.files_lines(p, &dim, left, y, w, &page.never);
        if let Some(l) = &page.line {
            self.files_lines(p, &text, left, body.bottom() - 74.0 * k, w, l);
        }
        let fy = body.bottom() - 30.0 * k;
        let show = "Show the Export Folder";
        let sw = kit::button_label_width(p, show) + 28.0 * k;
        if self.files_button(
            p,
            ctx,
            Rect::new(left, fy, sw, 26.0 * k),
            show,
            page.folder.is_some(),
        ) {
            if let Some(f) = &page.folder {
                self.automation
                    .files
                    .ask(FilesRequest::ShowFolder(f.clone()));
            }
        }
        let bw = 90.0 * k;
        let export_r = Rect::new(body.right() - 10.0 * k - bw, fy, bw, 26.0 * k);
        let cancel_r = Rect::new(export_r.x - 8.0 * k - bw, fy, bw, 26.0 * k);
        if self.files_button(p, ctx, export_r, "Export", !page.from.is_empty()) {
            self.automation.files.ask(FilesRequest::Export);
        }
        if self.files_button(p, ctx, cancel_r, "Cancel", true) {
            self.automation.files.list_open = false;
            self.close(WindowId::ExportSettings);
        }
        if self.automation.files.list_open {
            let names: Vec<&str> = page.kinds.iter().map(String::as_str).collect();
            let list = kit::dropdown_list_rect(p, kind_r, names.len());
            self.automation
                .files
                .controls
                .push(("kind list".into(), list));
            if let Some(c) = kit::dropdown_list(
                p,
                ctx,
                kind_r,
                &names,
                page.kind,
                &mut self.automation.files.list_top,
            ) {
                self.automation.files.ask(FilesRequest::Kind(c));
                self.automation.files.list_open = false;
                self.automation.files.name = None;
            } else if kit::dropdown_dismissed(p, ctx, kind_r, names.len()) {
                self.automation.files.list_open = false;
            }
        }
        if ctx.input.hover(&body) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }

    /// The Log tab's Import Settings and Export Settings buttons, from `y`: where the row ends.
    pub(super) fn files_buttons(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        page: Rect,
        y: f32,
    ) -> f32 {
        let k = p.scale;
        let left = page.x + 8.0 * k;
        let import = "Import Settings";
        let export = "Export Settings";
        let iw = kit::button_label_width(p, import) + 28.0 * k;
        let ew = kit::button_label_width(p, export) + 28.0 * k;
        let ir = Rect::new(left, y, iw, 26.0 * k);
        let er = Rect::new(ir.right() + 8.0 * k, y, ew, 26.0 * k);
        self.automation.controls.push((import.into(), ir));
        self.automation.controls.push((export.into(), er));
        self.said(import);
        self.said(export);
        if kit::button(p, ctx, ir, import, true) {
            self.open(WindowId::ImportSettings, ctx.time);
        }
        if kit::button(p, ctx, er, export, true) {
            self.open(WindowId::ExportSettings, ctx.time);
        }
        if ctx.input.hover(&ir) {
            self.automation_tip(import, vec![IMPORT_TIP.to_owned()]);
        }
        if ctx.input.hover(&er) {
            self.automation_tip(export, vec![EXPORT_TIP.to_owned()]);
        }
        ir.bottom() + 8.0 * k
    }
}

impl FilesWindows {
    /// How tall the report is drawn, for its scroll.
    fn scroll_content(&self, p: &Painter<'_>, r: &ImportReport) -> f32 {
        let k = p.scale;
        let mut h = 22.0 * k + 20.0 * k * r.rows.len() as f32;
        let lines = left_out_lines(r).len();
        if lines > 0 {
            h += 30.0 * k + 36.0 * k * lines as f32;
            if self.show_all {
                h += 18.0 * k * (r.left_out.len() + r.not_in_world.len()) as f32 * 1.4;
            }
        }
        h += 30.0 * k + 40.0 * k * r.rules.len() as f32 + 30.0 * k;
        h
    }
}
