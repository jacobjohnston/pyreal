//! The Metas tab: the meta's row (its switch, what it is doing, the strictest rule of its chain),
//! Choose a Meta from the metas folder, Add a Meta File, Reload and Reset; before it runs, the
//! report of what it does; while it runs, its states and what the current state waits on. The run
//! controller fills [`MetasView`]; each control goes back as an [`AutomationRequest::Meta`].

use std::path::PathBuf;

use pyreal_plugin_api::BotFeature;

use super::{feature_gate, AutomationRequest, Chip, Windows, AT, KEPT, NO, OK};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Painter, TextStyle};
use crate::ui::Outcome;

/// The empty folder's line.
pub const NO_METAS: &str =
    "No metas yet. Add a .met or .af file, or bring a VTank folder in with Import Settings.";

/// One state of the meta, for the States list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaState {
    pub name: String,
    pub rules: usize,
    pub now: bool,
    /// "Now", "Last here 6 minutes ago" or "Not visited".
    pub when: String,
}

/// One rule of the current state, for Waiting On.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaRule {
    pub words: String,
    /// What it reads now: "Now 41."
    pub reading: Option<String>,
    /// It ran in this stay.
    pub ran: bool,
    /// Turned off in the file.
    pub disabled: bool,
    /// Pyreal can't read its condition.
    pub cannot: bool,
}

/// What the run controller says of the meta.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetasView {
    /// The folder's metas: file name, name and how many states.
    pub files: Vec<(String, String, usize)>,
    pub chosen: Option<String>,
    pub name: Option<String>,
    pub on: bool,
    /// Its row's status line.
    pub status: String,
    /// Its row's one warning line, when something stops it.
    pub warning: Option<String>,
    /// Its info tooltip.
    pub details: Vec<String>,
    /// Read before it runs.
    pub report: Vec<String>,
    pub states: Vec<MetaState>,
    pub waiting: Vec<MetaRule>,
    /// The last rule that ran, in a sentence.
    pub last_rule: Option<String>,
    /// Automation is paused: Check Once shows.
    pub paused: bool,
    /// The metas folder.
    pub folder: Option<PathBuf>,
}

/// What the Metas tab asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaRequest {
    /// Choose the meta in this file of the folder.
    Choose(String),
    Switch(bool),
    Reload,
    Reset,
    GoTo(String),
    CheckOnce,
    /// Copy this file into the folder; replace one of the same name, or keep both.
    Add(PathBuf, bool),
    OpenFolder,
}

/// The tab's own state between frames.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetasTab {
    /// Choose a Meta is open.
    pub choosing: bool,
    /// The state chosen in the States list.
    pub selected: Option<String>,
    /// A file to add whose name is in the folder already, waiting for Replace or Keep Both.
    pub adding: Option<PathBuf>,
    /// Add a Meta File was pressed: the client opens the system's file window.
    pub pick: bool,
}

/// The strictest of the chips of a meta's chain: Auto-Combat and what it keeps on.
fn chain_chip(state: &GameState, ctx: &pyreal_plugin_api::GateContext) -> Chip {
    let rank = |c: Chip| match c {
        Chip::Allowed => 0,
        Chip::Unknown => 1,
        Chip::AtTheKeyboard => 2,
        Chip::NotAllowed => 3,
    };
    std::iter::once(BotFeature::Combat)
        .chain(BotFeature::Combat.keeps().iter().copied())
        .map(|f| Chip::of(state, &feature_gate(state, ctx, f), f))
        .max_by_key(|c| rank(*c))
        .unwrap_or(Chip::Allowed)
}

impl Windows {
    fn meta_ask(&mut self, r: MetaRequest) {
        self.automation.request(AutomationRequest::Meta(r));
    }

    /// A button at `r` named `label` with its tooltip; whether it was pressed.
    fn meta_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        label: &str,
        tip: &str,
    ) -> bool {
        self.automation.controls.push((label.to_owned(), r));
        self.said(label);
        let pressed = kit::button(p, ctx, r, label, true);
        if ctx.input.hover(&r) {
            self.automation_tip(label, vec![tip.to_owned()]);
        }
        pressed
    }

    /// The Metas tab.
    #[allow(clippy::too_many_lines)]
    pub(super) fn metas_tab(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        page: Rect,
        _out: &mut Outcome,
    ) {
        let k = p.scale;
        let v = self.automation.view.metas.clone().unwrap_or_default();
        let name = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let body = TextStyle::new(Family::Body, 12.0, ctx.colours.text()).edge(ctx.colours.edge());
        let left = page.x + 8.0 * k;
        let width = page.w - 16.0 * k;
        let mut y = page.y;
        let top_line = self.automation_rules_line(state);
        for l in p.wrap(&small, &top_line, width) {
            p.text(&small, left, y, &l);
            y += 16.0 * k;
        }
        self.said(&top_line);
        y += 8.0 * k;
        // The meta's row.
        let chip = chain_chip(state, &self.automation.view.gate_context);
        let refused = chip == Chip::NotAllowed;
        let sw = Rect::new(left, y, 22.0 * k, 20.0 * k);
        self.automation.controls.push(("switch Meta".into(), sw));
        let x = left + 32.0 * k;
        let title = v
            .name
            .as_ref()
            .map_or_else(|| "No meta chosen".to_owned(), |n| format!("Meta: {n}"));
        p.text(&name, x, y, &title);
        self.said(&title);
        let chip_r = self.automation_chip(p, ctx, chip, page.right() - 12.0 * k, y + 10.0 * k);
        self.automation.controls.push(("chip Meta".into(), chip_r));
        let status = if v.chosen.is_none() && v.files.is_empty() {
            NO_METAS.to_owned()
        } else {
            v.status.clone()
        };
        let status_style = if v.on { small.colour(OK) } else { small };
        let mut ly = y + 22.0 * k;
        let shown = p.fit(&small, &status, width - 60.0 * k);
        p.text(&status_style, x, ly, &shown);
        self.said(&status);
        let mut details = v.details.clone();
        if shown != status {
            details.insert(0, status.clone());
        }
        let after = x + p.measure(&small, &shown) + 6.0 * k;
        self.info_icon(p, ctx, after, ly, "Meta", &details);
        ly += 16.0 * k;
        if let Some(w) = &v.warning {
            let style = small.colour(if refused { NO } else { AT });
            for l in p.wrap(&small, w, width - 40.0 * k) {
                p.text(&style, x, ly, &l);
                ly += 16.0 * k;
            }
            self.said(w);
        }
        let mut lines = vec![status];
        lines.extend(v.warning.clone());
        self.automation.row_lines.push(("Meta".into(), lines));
        self.automation.row_details.push(("Meta".into(), details));
        if v.chosen.is_none() || refused {
            kit::checkbox_greyed(p, sw, v.on);
            if ctx.input.hover(&sw) {
                let why = if refused {
                    v.warning.clone().unwrap_or_default()
                } else {
                    "Choose a meta first.".to_owned()
                };
                self.automation_tip("Meta", vec![why]);
            }
        } else {
            if let Some(now) = kit::checkbox(p, ctx, sw, v.on) {
                if let Some(m) = self.automation.view.metas.as_mut() {
                    m.on = now;
                }
                self.meta_ask(MetaRequest::Switch(now));
            }
            if ctx.input.hover(&sw) {
                let tip = if v.on {
                    "Click to turn it off. What it turned on goes off with it."
                } else {
                    "Click to turn it on. It keeps Auto-Combat, Auto-Heal and Auto-Buff on with it."
                };
                self.automation_tip("Meta", vec![tip.to_owned()]);
            }
        }
        // The buttons.
        y = ly + 6.0 * k;
        let mut bx = x;
        let mut place = |p: &mut Painter<'_>, label: &str| {
            let w = kit::button_label_width(p, label) + 24.0 * k;
            let r = Rect::new(bx, y, w, 22.0 * k);
            bx += w + 6.0 * k;
            r
        };
        let r = place(p, "Choose a Meta");
        if self.meta_button(
            p,
            ctx,
            r,
            "Choose a Meta",
            "Lists the metas in your metas folder. Choosing one reads it, and nothing runs until you turn it on.",
        ) {
            self.automation.metas.choosing = !self.automation.metas.choosing;
        }
        let r = place(p, "Add a Meta File");
        if self.meta_button(
            p,
            ctx,
            r,
            "Add a Meta File",
            "Opens your system's file window and copies a .met or .af file into your metas folder.",
        ) {
            self.automation.metas.pick = true;
        }
        if v.chosen.is_some() {
            let r = place(p, "Reload");
            if self.meta_button(
                p,
                ctx,
                r,
                "Reload",
                "Reads the meta's file again. It starts over from its first state.",
            ) {
                self.meta_ask(MetaRequest::Reload);
            }
            let r = place(p, "Reset");
            if self.meta_button(
                p,
                ctx,
                r,
                "Reset",
                "Sends the meta back to its first state.",
            ) {
                self.meta_ask(MetaRequest::Reset);
            }
        }
        if v.on && v.paused {
            let r = place(p, "Check Once");
            if self.meta_button(
                p,
                ctx,
                r,
                "Check Once",
                "Runs the current state's rules one time while automation is paused. What they do is real.",
            ) {
                self.meta_ask(MetaRequest::CheckOnce);
            }
        }
        y += 30.0 * k;
        // A file of the same name, waiting for the player's word.
        if let Some(path) = self.automation.metas.adding.clone() {
            let file = path
                .file_name()
                .and_then(|f| f.to_str())
                .unwrap_or_default()
                .to_owned();
            let line = format!("A meta named {file} is in your metas folder already.");
            p.text(&body.colour(AT), x, y, &line);
            self.said(&line);
            y += 20.0 * k;
            bx = x;
            let mut place = |p: &mut Painter<'_>, label: &str| {
                let w = kit::button_label_width(p, label) + 24.0 * k;
                let r = Rect::new(bx, y, w, 22.0 * k);
                bx += w + 6.0 * k;
                r
            };
            let r = place(p, "Replace");
            if self.meta_button(p, ctx, r, "Replace", "Writes over the meta of that name.") {
                self.automation.metas.adding = None;
                self.meta_ask(MetaRequest::Add(path.clone(), true));
            }
            let r = place(p, "Keep Both");
            if self.meta_button(
                p,
                ctx,
                r,
                "Keep Both",
                "Adds it under a new name beside the other.",
            ) {
                self.automation.metas.adding = None;
                self.meta_ask(MetaRequest::Add(path, false));
            }
            y += 30.0 * k;
        }
        // Choose a Meta's list.
        if self.automation.metas.choosing {
            let w = (360.0 * k).min(width - (x - left));
            for (file, n, states) in &v.files {
                let r = Rect::new(x, y, w, 22.0 * k);
                let label = n.clone();
                self.automation.controls.push((format!("meta {file}"), r));
                self.said(&label);
                if kit::button_lit(p, ctx, r, &label, true, v.chosen.as_deref() == Some(file)) {
                    self.automation.metas.choosing = false;
                    self.automation.metas.selected = None;
                    self.meta_ask(MetaRequest::Choose(file.clone()));
                }
                let count = if *states == 1 {
                    "1 state".to_owned()
                } else {
                    format!("{states} states")
                };
                p.text(&small, r.right() + 8.0 * k, y + 4.0 * k, &count);
                self.said(&count);
                y += 26.0 * k;
            }
            let r = Rect::new(
                x,
                y,
                kit::button_label_width(p, "Open the Metas Folder") + 24.0 * k,
                22.0 * k,
            );
            if self.meta_button(
                p,
                ctx,
                r,
                "Open the Metas Folder",
                "Opens your metas folder in your system's file window.",
            ) {
                self.meta_ask(MetaRequest::OpenFolder);
            }
            y += 30.0 * k;
        }
        if v.chosen.is_none() {
            return;
        }
        // Before it runs: the report.
        if !v.on {
            let rw = width - (x - left);
            let top = y;
            for (i, l) in v.report.iter().enumerate() {
                let style = if i == 0 { body } else { small };
                for w in p.wrap(&style, l, rw - 12.0 * k) {
                    p.text(&style, x + 4.0 * k, y, &w);
                    y += 16.0 * k;
                }
                self.said(l);
            }
            p.fill(Rect::new(x - 4.0 * k, top, 2.0 * k, y - top), KEPT);
            return;
        }
        // While it runs: its states, and what the chosen one waits on.
        let col = 180.0 * k;
        let head = TextStyle::new(Family::Body, 13.0, KEPT).edge(ctx.colours.edge());
        p.text(&head, x, y, "States");
        self.said("States");
        let current = v.states.iter().find(|s| s.now).map(|s| s.name.clone());
        let selected = self
            .automation
            .metas
            .selected
            .clone()
            .filter(|s| v.states.iter().any(|x| x.name == *s))
            .or_else(|| current.clone());
        let mut sy = y + 20.0 * k;
        for s in &v.states {
            let r = Rect::new(x, sy, col - 8.0 * k, 22.0 * k);
            self.automation
                .controls
                .push((format!("state {}", s.name), r));
            self.said(&s.name);
            if kit::button_lit(
                p,
                ctx,
                r,
                &s.name,
                true,
                selected.as_deref() == Some(&s.name),
            ) {
                self.automation.metas.selected = Some(s.name.clone());
            }
            if ctx.input.hover(&r) {
                self.automation_tip(&s.name, vec![s.when.clone(), format!("{} rules.", s.rules)]);
            }
            sy += 26.0 * k;
        }
        if selected != current {
            if let Some(s) = selected.clone() {
                let r = Rect::new(
                    x,
                    sy,
                    kit::button_label_width(p, "Go to This State") + 24.0 * k,
                    22.0 * k,
                );
                if self.meta_button(
                    p,
                    ctx,
                    r,
                    "Go to This State",
                    "Sends the meta to this state now, as VTank's setmetastate does.",
                ) {
                    self.meta_ask(MetaRequest::GoTo(s));
                }
            }
        }
        let wx = x + col;
        let ww = page.right() - 12.0 * k - wx;
        let heading = match (&current, &selected) {
            (Some(c), Some(s)) if c == s => format!("Waiting on, in {c}"),
            (_, Some(s)) => format!("Rules in {s}"),
            _ => "Waiting on".to_owned(),
        };
        p.text(&head, wx, y, &heading);
        self.said(&heading);
        let mut wy = y + 20.0 * k;
        if selected == current {
            if let Some(l) = &v.last_rule {
                for w in p.wrap(&small, l, ww) {
                    p.text(&small, wx, wy, &w);
                    wy += 16.0 * k;
                }
                self.said(l);
            }
            for r in &v.waiting {
                let (mark, mc) = if r.cannot {
                    ("x", NO)
                } else if r.ran {
                    ("+", OK)
                } else {
                    ("-", ctx.colours.dim())
                };
                p.text(&small.colour(mc), wx, wy, mark);
                let style = if r.disabled { small } else { body };
                for w in p.wrap(&style, &r.words, ww - 16.0 * k) {
                    p.text(&style, wx + 14.0 * k, wy, &w);
                    wy += 16.0 * k;
                }
                self.said(&r.words);
                if let Some(rd) = &r.reading {
                    p.text(&small, wx + 14.0 * k, wy, rd);
                    self.said(rd);
                    wy += 16.0 * k;
                }
                wy += 2.0 * k;
            }
        } else {
            let n = v
                .states
                .iter()
                .find(|s| Some(&s.name) == selected.as_ref())
                .map_or(0, |s| s.rules);
            let line = format!("{n} rules. They show here while the meta is in this state.");
            p.text(&small, wx, wy, &line);
            self.said(&line);
        }
    }
}
