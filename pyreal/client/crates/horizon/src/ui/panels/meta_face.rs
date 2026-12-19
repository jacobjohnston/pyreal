//! RynthSuite's Meta panel, RynthCore's MetaFace, over Pyreal's meta in RynthSuite's look. A
//! right-click on the RynthAi panel's Meta key opens it, and so does the Open/close the Meta editor
//! hotkey. It has four views:
//!
//! ```text
//!   [file v][refresh][reload][Save As]                          Saved
//!   [Visual][Source][Schedule] | [x Meta][x Debug]
//!   [Filter rules...                  ][Collapse rules][states]
//!        Condition                     | Action
//!   v Hunting  7 rules                                  current · 42 s
//!     [x] 1  Always                    | None
//!   State: [Hunting                  v][target]       [+ New Rule]
//! ```
//!
//! The list ([`list`]) groups the rules by state, each in full or folded to a line, with move,
//! duplicate and delete on the row under the pointer and on its right-click, and a drag to move a
//! rule in its state. The editor ([`editor`]) edits one rule, its state, name, conditions and
//! actions, and saves 0.75 s after the last change. The Source view ([`source`]) edits the .af text
//! in a coloured editor with completion, and Apply sends it. The Schedule view ([`schedule`]) is
//! RynthAi's Meta Manager. The Edit Meta Rule window ([`rule_window`]) is a second face that only
//! shows the editor.
//!
//! What sits where, the words and what each control does are RynthCore's. The look is Pyreal's:
//! the window's frame, the keys, boxes, lists and table rows of the other RynthSuite windows, in
//! the theme's colours by what each colour means (`Pal`).
//!
//! Every change goes to the host as a [`MetaCmd`] and the host writes the meta's file after each.
//! A change shows here at once on a copy of the meta, and the next view from the host replaces it.

pub(crate) mod model;

mod editor;
mod list;
mod rule_window;
mod schedule;
mod source;

use std::collections::{BTreeSet, HashSet};

use pyreal_rynthai_panel::code::CodeEditor;
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::theme::{fixed, Theme};
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_ui_kit::draw::Argb;
use pyreal_ui_kit::input::vk;
use pyreal_ui_kit::paint::TextStyle;

use self::model::clock::{MetaStateClock, MetaStateSnapshot};
use self::model::editing::{
    MetaAutosave, MetaRuleEdit, MetaSaveResult, MetaSaveState, MetaSaveWatch,
};
use self::model::row_text::{MetaLine, MetaRowText, MetaSeg, MetaTextContext};
use self::model::vocab::MetaVocabulary;
use super::automation::{
    AutomationRequest, MetaCmd, MetaEditView, MetaRequest, MetaRuleDto, MetasView,
};
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// What the file picker shows with no meta loaded.
pub const NO_META: &str = "-- None --";

/// The panel's colours by what they mean, every one the RynthSuite theme's own as Pyreal's other
/// RynthSuite windows draw them. RynthCore's own palette isn't brought over.
#[derive(Debug, Clone, Copy)]
#[allow(clippy::struct_field_names)]
struct Pal {
    /// What stands out: the current state, a switch that is on, a first match.
    teal: Argb,
    /// State names and warnings that aren't errors.
    amber: Argb,
    /// Words that say less.
    mute: Argb,
    /// The words themselves.
    text_dim: Argb,
    faint: Argb,
    /// The ground of the editor's columns, the source and the boxes.
    panel_bg: Argb,
    btn_fill: Argb,
    btn_bord: Argb,
    /// The row chosen in a list.
    pick_sel: Argb,
    /// Done and well: Saved, a rule on, a quest ready.
    ok: Argb,
    /// An error or a delete, as Pyreal's other panels show danger.
    danger: Argb,
    /// A rule that fired just now, as a table row that matched.
    fired: Argb,
    /// A key that is on.
    on: Argb,
    /// A state's band, as a table's head.
    head: Argb,
    /// The current state's band.
    current: Argb,
    /// Every other row of a group's parts.
    stripe: Argb,
    /// The window's own ground.
    ground: Argb,
}

impl Pal {
    fn of(t: &Theme) -> Self {
        Self {
            teal: t.accent,
            amber: t.hi,
            mute: t.dim,
            text_dim: t.text,
            faint: t.faint,
            panel_bg: t.inset,
            btn_fill: t.key,
            btn_bord: t.line,
            pick_sel: mix(t.bg, t.accent, 0.16),
            ok: t.accent,
            danger: fixed::HP_TEXT,
            fired: mix(t.bg, t.hi, 0.12),
            on: mix(t.bg, t.accent, 0.22),
            head: t.title,
            current: mix(t.bg, t.accent, 0.16),
            stripe: Theme::a(t.text, 0.04),
            ground: t.bg,
        }
    }
}

/// `look`, or a look that can't be used when `usable` is false.
fn off_unless(look: Look<'static>, usable: bool) -> Look<'static> {
    if usable {
        look
    } else {
        Look::Off("")
    }
}

/// `c` at half its alpha.
const fn faded(c: Argb) -> Argb {
    (c & 0x00FF_FFFF) | ((c >> 25) << 24)
}

/// A text box's id for the keyboard focus, from its name.
fn box_id(name: &str) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for b in name.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h.max(1)
}

/// Whether two strings are the same in any case.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Where `value` is in `items`, in any case.
fn index_of(items: &[String], value: &str) -> Option<usize> {
    items.iter().position(|s| same(s, value))
}

/// The panel's four views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum View {
    #[default]
    List,
    Editor,
    Source,
    Schedule,
}

/// The list open over the panel.
#[derive(Debug, Clone)]
enum Popup {
    /// A picker's list: its name, its rows, the one chosen, the row after them ("+ New state..."),
    /// where its button is, how far it is scrolled, and whether it opened this frame.
    Picker {
        name: String,
        items: Vec<String>,
        selected: Option<usize>,
        extra: Option<String>,
        anchor: Rect,
        scroll: f32,
        fresh: bool,
    },
    /// A rule's right-click menu, where it was opened.
    RuleMenu { index: usize, at: (f32, f32) },
    /// A state header's right-click menu.
    StateMenu { state: String, at: (f32, f32) },
}

/// A text box's look: its hint, and whether it takes figures only.
#[derive(Debug, Clone, Copy, Default)]
struct BoxLook<'a> {
    hint: &'a str,
    /// A glyph before the hint.
    glyph: Option<Glyph>,
    numeric: bool,
    max: usize,
}

/// What a text box did this frame.
#[derive(Debug, Clone, Copy, Default)]
struct Boxed {
    /// Its text changed.
    edited: bool,
    /// Enter was pressed in it.
    entered: bool,
    /// It has the keyboard.
    active: bool,
    /// It let the keyboard go this frame after an edit.
    done: bool,
}

/// The Meta panel, or the Edit Meta Rule window when `rule_only`.
#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct MetaFace {
    rule_only: bool,
    /// A rule for the Edit Meta Rule window to open at its next frame.
    rule_asked: Option<(Option<usize>, MetaRuleDto)>,
    /// When the host's last view came, on the panel's clock.
    snap_at: f64,
    /// The meta as the panel shows it: the host's last view, with the panel's own changes made on
    /// it until the next view comes.
    data: MetaEditView,
    /// The host's last view as it came, to tell a new one.
    seen: Option<MetaEditView>,
    /// Whether the meta is on, as the panel shows it.
    meta_on: bool,
    seen_on: Option<bool>,
    groups: Vec<(String, Vec<usize>)>,
    group_firing: Vec<bool>,
    state_picks: Vec<String>,
    states_only: Vec<String>,
    route_labels: Vec<String>,
    route_values: Vec<String>,
    file_displays: Vec<String>,
    file_display: String,
    source_file_label: String,
    completion_navs: Vec<String>,
    /// States made with "+ New state..." that the host doesn't list yet, and the meta they are of.
    local_states: Vec<String>,
    states_path: String,
    view: View,
    clock: MetaStateClock,
    /// The states folded in the list.
    collapsed: BTreeSet<String>,
    /// The Save As box, while it is open.
    save_as: Option<String>,
    save_as_focus: bool,
    /// Delete on a rule row: the rule, its place and until when the second click deletes it.
    confirm_delete: Option<(MetaRuleDto, usize, f64)>,
    autosave: MetaAutosave,
    save_watch: MetaSaveWatch,
    // The rule editor.
    edit_index: Option<usize>,
    edit_rule: MetaRuleDto,
    edit_original: Option<MetaRuleDto>,
    last_saved: Option<MetaRuleDto>,
    edit_changed: bool,
    typing_now: bool,
    edit_typing: bool,
    edit_confirm_delete: bool,
    edit_file: String,
    list_note: String,
    list_note_at: f64,
    /// The state picker turned into a name box, by its name, and what is typed in it.
    naming: Option<String>,
    name_buf: String,
    name_focus: bool,
    name_problem: Option<String>,
    focus_rule_name: bool,
    /// The editor's columns: how far each is scrolled and how tall it was.
    column_scroll: [f32; 2],
    column_h: [f32; 2],
    /// The edited rule's state, while the rule is out being drawn.
    drawing_state: String,
    /// A press on a rule row: the rule, its place in its state and where, until it is let go or
    /// becomes a drag.
    row_press: Option<(usize, usize, (f32, f32))>,
    /// Group boxes and stripes of the column being drawn: their box, fill, edge, bar and order.
    backs: Vec<(Rect, Argb, Argb, Argb, usize)>,
    // The Source view.
    editor: Option<CodeEditor>,
    source_baseline: String,
    source_stale: bool,
    cursor: Option<(usize, usize)>,
    cursor_label: String,
    last_change: u32,
    apply_seq_before: Option<i64>,
    apply_sent_at: f64,
    msg: String,
    msg_ok: bool,
    msg_at: f64,
    comp: source::Completion,
    // The list.
    cond_lines: Vec<Vec<MetaLine>>,
    act_lines: Vec<Vec<MetaLine>>,
    cond_compact: Vec<Vec<MetaSeg>>,
    act_compact: Vec<Vec<MetaSeg>>,
    search_text: Vec<String>,
    rule_key: Vec<String>,
    full_lines: Vec<usize>,
    compact: bool,
    rule_flip: HashSet<String>,
    filter_text: String,
    filter: String,
    filter_hit: Vec<bool>,
    scroll_to_state: Option<String>,
    drag: Option<list::Drag>,
    drag_swallow_click: bool,
    cond_frac: f32,
    split_held: bool,
    list_scroll: f32,
    list_inner_w: f32,
    // The Schedule view.
    sched: schedule::Sched,
    // The panel's widgets.
    /// The text box with the keyboard, by its id.
    focus: u32,
    /// What each text box held when it took the keyboard, to tell an edit.
    focus_was: Option<(u32, String)>,
    popup: Option<Popup>,
    /// Where the lists over the panel were last frame: the pointer there is theirs.
    popups_last: Vec<Rect>,
    /// A picker's row chosen last frame, for the picker to give back this frame.
    picked: Option<(String, usize)>,
    picker_scroll_to_selected: bool,
    /// The panel's clock, in seconds.
    now: f64,
    /// The commands this frame, for the host.
    out: Vec<MetaRequest>,
    /// Whether the panel was drawn last frame.
    shown: bool,
    /// The window asks to be shut (the Edit Meta Rule window once its editor ends).
    close: bool,
    /// The character's spells by id, for spell conditions.
    spells: Vec<(u32, String)>,
}

/// A menu row: its glyph, its words, whether it can be chosen and its own colour. `None` is a
/// line between rows.
type MenuRow = (Glyph, String, bool, Option<Argb>);

/// What the panel leaves for its window: its controls, its tooltip and whether to shut.
pub(crate) type FaceOut = (
    Vec<(String, Rect)>,
    Option<(String, Vec<String>)>,
    Vec<MetaRequest>,
    bool,
);

impl MetaFace {
    /// Whether a text box or the source editor has the keyboard.
    pub(crate) fn typing(&self) -> bool {
        self.focus != 0 || self.naming.is_some()
    }

    /// Whether Escape is the panel's: a list or a box open in it, a rule being dragged.
    pub(crate) fn takes_escape(&self) -> bool {
        self.popup.is_some()
            || self.focus != 0
            || self.naming.is_some()
            || self.drag.is_some()
            || self.comp.open
            || self.save_as.is_some()
    }

    /// Whether a list is open over the panel.
    pub(crate) fn list_open(&self) -> bool {
        self.popup.is_some() || self.comp.open
    }

    /// The panel was shut: the rule being edited saves at once.
    pub(crate) fn hidden(&mut self) -> Vec<MetaRequest> {
        if self.shown {
            self.shown = false;
            self.flush_edit();
            self.cancel_naming();
            self.popup = None;
            self.focus = 0;
            self.comp = source::Completion::default();
        }
        std::mem::take(&mut self.out)
    }

    /// One frame of the panel over `body`.
    pub(crate) fn frame(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        body: Rect,
        snap: Option<&MetaEditView>,
        metas: Option<&MetasView>,
        game: &GameState,
    ) -> FaceOut {
        self.now = ui.time();
        self.close = false;
        if self.cond_frac <= 0.0 {
            // Made with the windows: the list's split starts halfway, the file is none yet.
            self.cond_frac = 0.5;
            self.msg_ok = true;
            NO_META.clone_into(&mut self.file_display);
            "File: Unsaved".clone_into(&mut self.source_file_label);
        }
        if !self.shown {
            // Shown again: a new editing session.
            self.shown = true;
            self.save_watch.reset();
        }
        self.spells = game.spells.iter().map(|s| (s.id, s.name.clone())).collect();
        self.take_snapshot(snap, metas);
        if self.rule_only && !self.rule_window_frame() {
            self.close = true;
            return (Vec::new(), None, std::mem::take(&mut self.out), true);
        }
        if self.view == View::Editor {
            self.editor_guard();
        }
        if self.view == View::Editor
            && self.autosave.due(self.now, self.edit_typing)
            && (self.edit_index.is_some() || MetaRuleEdit::ready_to_add(&self.edit_rule))
        {
            self.commit_edit();
        }

        // The pointer over an open list is the list's.
        let real = (ui.ctx.input.mouse, ui.ctx.input.pressed, ui.ctx.input.wheel);
        let (mx, my) = real.0;
        let masked = self.popups_last.iter().any(|r| r.contains(mx, my));
        if masked {
            ui.ctx.input.mouse = (-1.0e6, -1.0e6);
            ui.ctx.input.pressed = [false; 3];
            ui.ctx.input.wheel = 0.0;
        }
        let open_before = self.popup_key();
        // Drawn on the window's own ground, inside Pyreal's frame.
        let inner = body;
        match self.view {
            View::List => self.list_view(ui, inner),
            View::Editor => self.editor_view(ui, inner),
            View::Source => self.source_view(ui, inner),
            View::Schedule => self.schedule_view(ui, inner),
        }
        if masked {
            ui.ctx.input.mouse = real.0;
            ui.ctx.input.pressed = real.1;
            ui.ctx.input.wheel = real.2;
        }
        ui.flush_text();
        self.popups_last.clear();
        // A pick from last frame's list that no picker took is dropped.
        self.picked = None;
        // The press that opened a list this frame doesn't close it.
        let opened_now = self.popup.is_some() && self.popup_key() != open_before;
        self.draw_popup(ui, (real.1[0] || real.1[1]) && !opened_now);
        if self.view == View::Source {
            self.draw_completion(ui);
        }
        ui.flush_text();
        if self.rule_only && self.view != View::Editor {
            self.close = true;
        }
        (Vec::new(), None, std::mem::take(&mut self.out), self.close)
    }

    /// A new view from the host: the panel's copy of the meta becomes it.
    fn take_snapshot(&mut self, snap: Option<&MetaEditView>, metas: Option<&MetasView>) {
        let on = metas.is_some_and(|m| m.on);
        if self.seen_on != Some(on) {
            self.seen_on = Some(on);
            self.meta_on = on;
        }
        let fresh = snap.cloned().unwrap_or_default();
        if self.seen.as_ref() == Some(&fresh) {
            return;
        }
        self.clock.snapshot(
            Some(MetaStateSnapshot {
                seconds_in_state: f64::from(fresh.seconds_in_state),
                watchdog_active: fresh.watchdog.is_some(),
                watchdog_state: fresh
                    .watchdog
                    .as_ref()
                    .map(|w| w.0.clone())
                    .unwrap_or_default(),
                watchdog_seconds_remaining: fresh.watchdog.as_ref().map_or(0.0, |w| f64::from(w.1)),
            }),
            self.now,
        );
        self.check_apply_result(&fresh);
        self.snap_at = self.now;
        self.seen = Some(fresh.clone());
        let source_changed = fresh.source_text != self.data.source_text;
        self.data = fresh;
        self.rebuild_caches();
        // The source editor keeps to the host's text unless it has edits not applied.
        if let Some(ed) = &self.editor {
            if source_changed || self.data.source_text != self.source_baseline {
                if ed.is_dirty() {
                    self.source_stale = self.data.source_text != self.source_baseline;
                } else if self.data.source_text != self.source_baseline {
                    let text = self.data.source_text.clone();
                    self.load_source(&text);
                }
            }
        }
    }

    fn rebuild_caches(&mut self) {
        self.groups = MetaVocabulary::group_by_state(&self.data.rules);
        self.group_firing = self
            .groups
            .iter()
            .map(|(_, members)| {
                members.iter().any(|&i| {
                    self.data
                        .rules
                        .get(i)
                        .is_some_and(|r| r.last_fired_ms < 1500)
                })
            })
            .collect();
        // States made here that the host doesn't list yet: dropped once it does, or on a meta switch.
        if !same(&self.states_path, &self.data.current_path) {
            self.states_path.clone_from(&self.data.current_path);
            self.local_states.clear();
        }
        let listed = self.data.states.clone();
        self.local_states
            .retain(|s| !listed.iter().any(|l| same(l, s)));
        self.state_picks = MetaVocabulary::state_picks(&self.data.states);
        self.states_only.clone_from(&self.data.states);
        for s in &self.local_states {
            self.state_picks.push(s.clone());
            self.states_only.push(s.clone());
        }
        let (labels, values) =
            MetaVocabulary::route_picks(&self.data.nav_files, &self.data.embedded_nav_keys);
        self.route_labels = labels;
        self.route_values = values;
        self.file_displays = self.data.files.iter().map(|f| f.1.clone()).collect();
        self.file_display = self
            .current_file_index()
            .and_then(|i| self.data.files.get(i))
            .map_or_else(|| NO_META.to_owned(), |f| f.1.clone());
        let name = file_name(&self.data.current_path);
        self.source_file_label = if name.is_empty() {
            "File: Unsaved".to_owned()
        } else {
            format!("File: {name}")
        };
        self.completion_navs =
            MetaVocabulary::completion_navs(&self.data.nav_files, &self.data.embedded_nav_keys);
        self.rebuild_list_text();
        self.refresh_schedule_picks();
    }

    /// The picker's row of the loaded meta's file: none with no file, the first row (None).
    fn current_file_index(&self) -> Option<usize> {
        let name = file_name(&self.data.current_path);
        if name.is_empty() {
            return (!self.data.files.is_empty()).then_some(0);
        }
        self.data
            .files
            .iter()
            .position(|(f, _)| !f.is_empty() && same(f, &name))
    }

    /// The rules' text in the list, rebuilt with each view.
    fn rebuild_list_text(&mut self) {
        let spells = &self.spells;
        let lookup = |id: u32| -> Option<String> {
            spells
                .iter()
                .find(|(s, _)| *s == id)
                .map(|(_, n)| n.clone())
        };
        let (navs, emb) = (&self.data.nav_files, &self.data.embedded_nav_keys);
        let route = |name: &str| MetaVocabulary::has_route(navs, emb, name);
        let mut ctx = MetaTextContext {
            spell_name: Some(&lookup),
            states: Some(&self.states_only),
            route_exists: Some(&route),
            missed_spell_name: false,
        };
        let rules = &self.data.rules;
        let n = rules.len();
        let mut cond_lines = Vec::with_capacity(n);
        let mut act_lines = Vec::with_capacity(n);
        let mut cond_compact = Vec::with_capacity(n);
        let mut act_compact = Vec::with_capacity(n);
        let mut search = Vec::with_capacity(n);
        let mut keys = Vec::with_capacity(n);
        let mut full = Vec::with_capacity(n);
        for r in rules {
            let cl = MetaRowText::condition_lines(r, &mut ctx);
            let al = MetaRowText::action_lines(r, &mut ctx);
            let cc = MetaRowText::condition_compact(r, &mut ctx);
            let ac = MetaRowText::action_compact(r, &mut ctx);
            let s = format!(
                "{}\n{}\n{}",
                r.name,
                MetaRowText::plain(&cc),
                MetaRowText::plain(&ac)
            )
            .to_lowercase();
            keys.push(format!("{}\u{1}{s}", r.state));
            full.push(cl.len().max(al.len()).max(1) + usize::from(!r.name.is_empty()));
            search.push(s);
            cond_lines.push(cl);
            act_lines.push(al);
            cond_compact.push(cc);
            act_compact.push(ac);
        }
        self.cond_lines = cond_lines;
        self.act_lines = act_lines;
        self.cond_compact = cond_compact;
        self.act_compact = act_compact;
        self.search_text = search;
        self.rule_key = keys;
        self.full_lines = full;
        self.refilter_rules();
    }

    // =====================================================================
    //  Saving
    // =====================================================================

    /// The result seq the panel has seen.
    fn seen_save_seq(&self) -> i64 {
        self.data.save.seq
    }

    fn save_result(&self) -> MetaSaveResult {
        MetaSaveResult {
            seq: self.data.save.seq,
            ok: self.data.save.ok,
            text: self.data.save.text.clone(),
            path: self.data.save.path.clone(),
        }
    }

    fn save_state(&mut self) -> MetaSaveState {
        let r = self.save_result();
        self.save_watch.state(self.now, Some(&r), 0)
    }

    /// Every command that changes the rules goes through here: the indicator shows Saving until
    /// the host answers. The host keeps the file as it was in `<file>.bak` on its first save.
    fn send_edit(&mut self, cmd: MetaCmd) {
        self.out.push(MetaRequest::Cmd(cmd));
        let seq = self.seen_save_seq();
        self.save_watch.sent(self.now, seq, 0);
    }

    fn send(&mut self, cmd: MetaCmd) {
        self.out.push(MetaRequest::Cmd(cmd));
    }

    /// The indicator's words, glyph, colour and tooltip.
    fn save_status(&mut self, pal: &Pal) -> (Glyph, &'static str, Argb, String, bool) {
        let file = file_name(&self.data.current_path);
        let warn = Glyph::Warning;
        // The colours are set by the caller from the theme: true is amber, false the given one.
        if file.is_empty() {
            return (
                warn,
                "Not saved",
                0,
                "This meta has no file yet. Save As names one, and after that every change saves on its own."
                    .to_owned(),
                true,
            );
        }
        if self.view == View::Editor
            && self.autosave.dirty()
            && self.edit_index.is_none()
            && !self.edit_typing
            && !MetaRuleEdit::ready_to_add(&self.edit_rule)
        {
            return (
                Glyph::PencilSimple,
                "Not added yet",
                0,
                format!(
                    "A new rule is added once its condition and action are filled in, or when you {}",
                    if self.rule_only {
                        "close the window."
                    } else {
                        "go Back."
                    }
                ),
                true,
            );
        }
        if self.view == View::Editor && self.autosave.dirty() {
            return if self.edit_typing {
                (
                    Glyph::PencilSimple,
                    "Editing",
                    0,
                    "Saves when you leave the box with Enter, Tab or a click elsewhere.".to_owned(),
                    true,
                )
            } else {
                (
                    Glyph::FloppyDisk,
                    "Saving...",
                    0,
                    "Saving in a moment...".to_owned(),
                    true,
                )
            };
        }
        match self.save_state() {
            MetaSaveState::Saving => {
                return (
                    Glyph::FloppyDisk,
                    "Saving...",
                    0,
                    format!("Saving {file}..."),
                    true,
                );
            }
            MetaSaveState::Failed | MetaSaveState::NotSent => {
                return (warn, "Not saved", pal.danger, self.save_problem(), false);
            }
            MetaSaveState::Unconfirmed => {
                return (warn, "Not confirmed", 0, self.save_problem(), true);
            }
            MetaSaveState::Saved => {}
        }
        let written = if file.to_lowercase().ends_with(".met") {
            format!("{}.af", &file[..file.len() - 4])
        } else {
            file.clone()
        };
        let last = if self.data.save.seq > 0 && !self.data.save.text.is_empty() {
            format!("\nLast: {}", self.data.save.text)
        } else {
            String::new()
        };
        (
            Glyph::Check,
            "Saved",
            pal.ok,
            format!(
                "Every change saves to {file} on its own. The first change after opening this panel keeps the file as it was in {written}.bak.{last}"
            ),
            false,
        )
    }

    /// Why the last change isn't saved, or empty when it is.
    fn save_problem(&mut self) -> String {
        if self.data.current_path.is_empty() {
            return String::new();
        }
        match self.save_state() {
            MetaSaveState::Failed => self.data.save.text.clone(),
            MetaSaveState::NotSent => "Not saved, because the change never reached RynthSuite. Make the change again.".to_owned(),
            MetaSaveState::Unconfirmed => "RynthSuite hasn't confirmed the last change. If this stays, it may not have been saved. Check the rule after reopening the meta.".to_owned(),
            _ => String::new(),
        }
    }

    /// How wide the indicator's room is.
    fn save_indicator_width(&self, ui: &Ui<'_, '_, '_>, editor: bool) -> f32 {
        let style = ui.style(Face::Narrow10, ui.t.text, 0.0);
        let mut words = vec![
            "Saved",
            "Saving...",
            "Editing",
            "Not saved",
            "Not confirmed",
        ];
        if editor {
            words.push("Not added yet");
        }
        let m = words
            .iter()
            .map(|w| ui.measure(&style, w))
            .fold(0.0, f32::max);
        m + ui.px(10.0 + 4.0) + ui.px(6.0)
    }

    /// The save status against the right of `r`, its tooltip on hover.
    fn save_indicator(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect) {
        if r.w < ui.px(8.0) {
            return;
        }
        let pal = Pal::of(&ui.t);
        let (g, text, colour, tip, amber) = self.save_status(&pal);
        let colour = if amber { pal.amber } else { colour };
        let style = ui.style(Face::Narrow10, colour, 0.0);
        let tw = label_width(ui, &style, Some(g), text);
        ui.note(&format!("save indicator {text}"), r);
        draw_label(
            ui,
            &style,
            r.x + (r.w - tw).max(0.0),
            r.y,
            r.h,
            Some(g),
            text,
        );
        tip_on(ui, r, &tip);
    }

    // =====================================================================
    //  File bar and mode row
    // =====================================================================

    /// [file v]\[refresh\][reload][Save As]   Saved, or the Save As box.
    fn load_save_bar(&mut self, ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, w: f32) {
        let h = ui.px(22.0);
        if self.save_as.is_some() {
            let btn = self.btn_w(ui, Some(Glyph::FloppyDisk), "Save", 52.0);
            let box_w = w - btn - ui.px(26.0 + 8.0);
            let mut name = self.save_as.take().unwrap_or_default();
            if self.save_as_focus {
                self.focus = box_id("save name");
                self.save_as_focus = false;
            }
            let b = self.text_box(
                ui,
                "save name",
                Rect::new(x, y, box_w, h),
                &mut name,
                BoxLook {
                    hint: "File name without .af",
                    ..BoxLook::default()
                },
            );
            let mut open = true;
            let go = self.button(
                ui,
                "save as go",
                Rect::new(x + box_w + ui.px(4.0), y, btn, h),
                Some(Glyph::FloppyDisk),
                "Save",
                Look::Plain,
            );
            if go || b.entered {
                let n = name.trim();
                if !n.is_empty() {
                    self.out
                        .push(MetaRequest::Cmd(MetaCmd::SaveFile(format!("{n}.af"))));
                    let seq = self.seen_save_seq();
                    self.save_watch.sent(self.now, seq, 0);
                }
                open = false;
            }
            let xr = Rect::new(x + box_w + ui.px(8.0) + btn, y, ui.px(26.0), h);
            if self.icon_button(ui, "save as cancel", xr, Glyph::X, 13.0, Look::Plain) {
                open = false;
            }
            tip_on(ui, xr, "Cancel");
            if open {
                self.save_as = Some(name);
            } else {
                self.focus = 0;
            }
            return;
        }

        let refresh_w = ui.px(26.0);
        let save_as_w = self.btn_w(ui, None, "Save As", 60.0);
        let ind_w = self.save_indicator_width(ui, false);
        let pick_w = (w - refresh_w * 2.0 - save_as_w - ind_w - ui.px(16.0)).max(ui.px(60.0));
        let shown = self.file_display.clone();
        let items = self.file_displays.clone();
        let sel = self.current_file_index();
        if let Some(i) = self.picker(
            ui,
            "file",
            &shown,
            &items,
            sel,
            Rect::new(x, y, pick_w, h),
            None,
            None,
        ) {
            if let Some((file, _)) = self.data.files.get(i).cloned() {
                // A meta switch saves a pending edit first.
                self.flush_edit();
                self.send(MetaCmd::LoadFile(file));
            }
        }
        let mut bx = x + pick_w + ui.px(4.0);
        let look = Look::Plain;
        let rr = Rect::new(bx, y, refresh_w, h);
        // The host reads the Meta folder each second by itself, so the list is fresh already.
        self.icon_button(ui, "refresh", rr, Glyph::ArrowsClockwise, 13.0, look);
        tip_on(ui, rr, "Refresh file list");
        bx += refresh_w + ui.px(4.0);
        let reload = self
            .current_file_index()
            .and_then(|i| self.data.files.get(i))
            .map(|f| f.0.clone())
            .filter(|f| !f.is_empty())
            .or_else(|| Some(file_name(&self.data.current_path)).filter(|f| !f.is_empty()));
        let lr = Rect::new(bx, y, refresh_w, h);
        if self.icon_button(ui, "reload", lr, Glyph::Undo, 13.0, look) {
            if let Some(f) = reload {
                self.flush_edit();
                self.send(MetaCmd::LoadFile(f));
            }
        }
        tip_on(ui, lr, "Reload this meta from its file");
        bx += refresh_w + ui.px(4.0);
        let no_file = self.data.current_path.is_empty();
        let sr = Rect::new(bx, y, save_as_w, h);
        if self.button(
            ui,
            "save as",
            sr,
            None,
            "Save As",
            if no_file { Look::Lit } else { look },
        ) {
            self.save_as = Some(String::new());
            self.save_as_focus = true;
        }
        tip_on(
            ui,
            sr,
            if no_file {
                "Name a file for this meta. After that every change saves on its own."
            } else {
                "Save a copy under a new name and keep editing that copy."
            },
        );
        bx += save_as_w + ui.px(4.0);
        self.save_indicator(ui, Rect::new(bx, y, x + w - bx, h));
    }

    /// \[Visual\]\[Source\]\[Schedule\] | [x Meta][x Debug], or the source editor's place.
    fn mode_row(&mut self, ui: &mut Ui<'_, '_, '_>, x0: f32, y: f32, w: f32) {
        let pal = Pal::of(&ui.t);
        let mut x = x0;
        let source = self.view == View::Source;
        let schedule = self.view == View::Schedule;
        if self.toggle(
            ui,
            "mode visual",
            &mut x,
            y,
            None,
            "Visual",
            !source && !schedule,
        ) {
            self.show_list();
        }
        if self.toggle(ui, "mode source", &mut x, y, None, "Source", source) {
            self.show_source();
        }
        if self.toggle(
            ui,
            "mode schedule",
            &mut x,
            y,
            Some(Glyph::Hourglass),
            "Schedule",
            schedule,
        ) {
            self.show_schedule();
        }
        if !source && !schedule {
            ui.fill(
                Rect::new(x + ui.px(2.0), y + ui.px(2.0), 1.0, ui.px(18.0)),
                pal.btn_bord,
            );
            x += ui.px(8.0);
            let on = self.meta_on;
            let g = if on {
                Glyph::CheckSquare
            } else {
                Glyph::Square
            };
            if self.toggle(ui, "meta on", &mut x, y, Some(g), "Meta", on) {
                self.meta_on = !on;
                self.out.push(MetaRequest::Switch(self.meta_on));
            }
            let dbg = self.data.debug;
            let g = if dbg {
                Glyph::CheckSquare
            } else {
                Glyph::Square
            };
            if self.toggle(ui, "meta debug", &mut x, y, Some(g), "Debug", dbg) {
                self.data.debug = !dbg;
                self.send(MetaCmd::SetDebug(self.data.debug));
            }
        } else if source {
            if let Some(ed) = &self.editor {
                let dirty = ed.is_dirty();
                let right = if dirty {
                    format!("● unapplied   {}", self.cursor_label)
                } else {
                    self.cursor_label.clone()
                };
                let style = ui.style(
                    Face::Narrow10,
                    if dirty { pal.amber } else { pal.mute },
                    0.0,
                );
                let tw = ui.measure(&style, &right);
                ui.text(style, x0 + w - tw, y, ui.px(22.0), &right);
            }
        }
    }

    fn show_list(&mut self) {
        self.view = View::List;
    }

    // =====================================================================
    //  Widgets
    // =====================================================================

    /// A key in RynthSuite's flat look with its label (and glyph) in its spaced capitals.
    /// Whether it was clicked.
    #[allow(clippy::unused_self)]
    fn button(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        g: Option<Glyph>,
        label: &str,
        look: Look<'_>,
    ) -> bool {
        let usable = !matches!(look, Look::Off(_));
        let h = ui.hit(name, r, usable);
        let down = h.over && ui.ctx.input.down[0];
        let words = flat::key_face(ui, r, look, h.over, down);
        if !label.is_empty() || g.is_some() {
            flat::key_words(ui, r, g, label, false, words);
        }
        h.click && usable
    }

    /// A key with a glyph `px` across in its middle.
    #[allow(clippy::too_many_arguments)]
    fn icon_button(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        g: Glyph,
        px: f32,
        look: Look<'_>,
    ) -> bool {
        let usable = !matches!(look, Look::Off(_));
        let h = ui.hit(name, r, usable);
        let down = h.over && ui.ctx.input.down[0];
        let colour = flat::key_face(ui, r, look, h.over, down);
        flat::icon(ui, g, r, px, colour);
        h.click && usable
    }

    /// A glyph with no frame, brighter under the pointer.
    fn glyph_button(
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        g: Glyph,
        colour: Argb,
        hover: Argb,
    ) -> bool {
        let h = ui.hit(name, r, true);
        flat::icon(ui, g, r, 13.0, if h.over { hover } else { colour });
        h.click
    }

    /// A key as wide as its label needs, at least `min`.
    #[allow(clippy::unused_self)]
    fn btn_w(&self, ui: &Ui<'_, '_, '_>, g: Option<Glyph>, label: &str, min: f32) -> f32 {
        (flat::key_width(ui, g, label) + ui.px(8.0)).max(ui.px(min))
    }

    /// The Visual, Source and Schedule kind of toggle at (`x`, `y`), lit while `on`. `x` moves
    /// past it.
    #[allow(clippy::too_many_arguments)]
    fn toggle(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        x: &mut f32,
        y: f32,
        g: Option<Glyph>,
        label: &str,
        on: bool,
    ) -> bool {
        let w = self.btn_w(ui, g, label, 0.0);
        let r = Rect::new(*x, y, w, ui.px(22.0));
        let look = if on { Look::Lit } else { Look::Plain };
        let clicked = self.button(ui, name, r, g, label, look);
        *x += r.w + ui.px(4.0);
        clicked
    }

    /// A line across from `x`, as the panel's separators are: drawn 2 px down, 5 px taken.
    fn separator(ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, w: f32) -> f32 {
        let pal = Pal::of(&ui.t);
        flat::hairline(ui, x, y + ui.px(2.0), w, pal.btn_bord);
        y + ui.px(5.0)
    }

    /// A text box over `r`, bound to `text`, in the panel's look.
    fn text_box(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        r: Rect,
        text: &mut String,
        look: BoxLook<'_>,
    ) -> Boxed {
        use pyreal_ui_kit::edit;
        let pal = Pal::of(&ui.t);
        let id = box_id(name);
        ui.note(name, r);
        let was_focused = self.focus == id;
        let mut pressed_in = false;
        if ui.ctx.input.pressed[0] {
            if ui.ctx.input.hover(&r) {
                self.focus = id;
                pressed_in = true;
                ui.ctx.input.pressed[0] = false;
                ui.ctx.input.captured = true;
            } else if self.focus == id {
                self.focus = 0;
            }
        }
        ui.ctx.over(&r);
        let mut focused = self.focus == id;
        if focused && !was_focused {
            self.focus_was = Some((id, text.clone()));
        }
        // A typed box as Pyreal's RynthSuite windows draw one.
        let over = ui.ctx.input.hover(&r);
        flat::fill(ui, r, 3.0, pal.panel_bg);
        let rim = if focused {
            pal.teal
        } else if over {
            mix(pal.btn_bord, pal.teal, 0.5)
        } else {
            pal.btn_bord
        };
        flat::edge(ui, r, 3.0, rim);
        let pad = ui.px(6.0);
        let inner = Rect::new(r.x + pad, r.y, (r.w - 2.0 * pad).max(0.0), r.h);
        let mut out = Boxed::default();
        if focused {
            ui.ctx.input.text_focus = true;
            let style = ui.style(Face::Narrow11, pal.text_dim, 0.0);
            let before = text.clone();
            edit::begin(ui.ctx.input, edit::line_key(r, id), text);
            let double = pressed_in && ui.ctx.input.double;
            edit::pointer(ui.p, ui.ctx.input, &style, text, inner, pressed_in, double);
            if look.numeric {
                ui.ctx
                    .input
                    .chars
                    .retain(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
            }
            edit::keys(
                ui.ctx.input,
                text,
                if look.max == 0 { 255 } else { look.max },
            );
            out.entered = ui.ctx.input.take_key(vk::ENTER);
            let tab = ui.ctx.input.take_key(vk::TAB);
            if ui.ctx.input.take_key(vk::ESCAPE) || out.entered || tab {
                self.focus = 0;
            }
            out.edited = *text != before;
            let top = ui.p.text_top(&style, r.y, r.h);
            let caret_top = (r.y + (r.h - ui.p.line_height(&style)) / 2.0).round();
            let blink = self.focus == id && (ui.ctx.time * 2.0).fract() < 0.5;
            let sel = flat_selection(ui);
            ui.flush_text();
            ui.p.list.push_clip(inner);
            edit::draw_selected(
                ui.p,
                &mut ui.ctx.input.edit,
                &style,
                text,
                inner,
                top,
                caret_top,
                blink,
                sel,
            );
            ui.p.list.pop_clip();
        } else if text.is_empty() {
            let style = ui.style(Face::Narrow11, pal.faint, 0.0);
            let mut hx = r.x + pad;
            if let Some(g) = look.glyph {
                draw_label(ui, &style, hx, r.y, r.h, Some(g), "");
                hx += ui.px(10.0 + 8.0);
            }
            let shown = fit(ui, &style, look.hint, (r.right() - pad - hx).max(0.0));
            ui.text(style, hx, r.y, r.h, &shown);
        } else {
            let style = ui.style(Face::Narrow11, pal.teal, 0.0);
            let shown = fit(ui, &style, text, inner.w);
            ui.text(style, inner.x, r.y, r.h, &shown);
        }
        focused = focused && self.focus == id;
        out.active = focused;
        if was_focused && self.focus != id {
            out.done = self
                .focus_was
                .take()
                .is_some_and(|(fid, t)| fid == id && t != *text);
        }
        out
    }

    /// A picker button showing `shown`, cut before its arrow, with `badge` at its right. A click
    /// opens its list of `items` and `extra` after them. The row picked in the list last frame:
    /// `items.len()` for `extra`.
    #[allow(clippy::too_many_arguments)]
    fn picker(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        shown: &str,
        items: &[String],
        selected: Option<usize>,
        r: Rect,
        extra: Option<&str>,
        badge: Option<&str>,
    ) -> Option<usize> {
        let pal = Pal::of(&ui.t);
        let rows = items.len() + usize::from(extra.is_some());
        let h = ui.hit(name, r, true);
        if h.click && rows > 0 {
            let open_here = matches!(&self.popup, Some(Popup::Picker { name: n, .. }) if n == name);
            self.popup = if open_here {
                None
            } else {
                self.picker_scroll_to_selected = true;
                Some(Popup::Picker {
                    name: name.to_owned(),
                    items: items.to_vec(),
                    selected,
                    extra: extra.map(str::to_owned),
                    anchor: r,
                    scroll: 0.0,
                    fresh: true,
                })
            };
        }
        // The open list follows what the picker shows now.
        if let Some(Popup::Picker {
            name: n,
            items: it,
            selected: s,
            anchor,
            ..
        }) = &mut self.popup
        {
            if n == name {
                it.clear();
                it.extend(items.iter().cloned());
                *s = selected;
                *anchor = r;
            }
        }
        // A dropdown as Pyreal's RynthSuite windows draw one, lit while its list is open.
        let open = matches!(&self.popup, Some(Popup::Picker { name: n, .. }) if n == name);
        flat::fill(ui, r, 3.0, pal.panel_bg);
        let rim = if open {
            pal.teal
        } else if h.over {
            mix(pal.btn_bord, pal.teal, 0.5)
        } else {
            pal.btn_bord
        };
        flat::edge(ui, r, 3.0, rim);
        let caret_w = ui.px(16.0);
        let caret = Rect::new(r.right() - caret_w - ui.px(2.0), r.y, caret_w, r.h);
        let (g, c) = if open {
            (Glyph::CaretUp, pal.teal)
        } else {
            (Glyph::CaretDown, pal.mute)
        };
        flat::icon(ui, g, caret, 10.0, c);
        let style = ui.style(Face::Narrow11, pal.teal, 0.0);
        let mut badge_w = 0.0;
        if let Some(b) = badge.filter(|b| !b.is_empty()) {
            let bs = ui.style(Face::Narrow10, pal.mute, 0.0);
            badge_w = ui.measure(&bs, b) + ui.px(8.0);
            if badge_w > r.w * 0.5 {
                badge_w = 0.0;
            } else {
                ui.text(bs, caret.x - badge_w + ui.px(2.0), r.y, r.h, b);
            }
        }
        let room = r.w - ui.px(6.0) - caret_w - ui.px(6.0) - badge_w;
        let cut = fit(ui, &style, shown, room);
        ui.text(style, r.x + ui.px(6.0), r.y, r.h, &cut);
        match &self.picked {
            Some((n, i)) if n == name => {
                let i = *i;
                self.picked = None;
                Some(i)
            }
            _ => None,
        }
    }

    /// Which list is open, to tell one opened this frame.
    fn popup_key(&self) -> Option<String> {
        self.popup.as_ref().map(|p| match p {
            Popup::Picker { name, .. } => format!("picker {name}"),
            Popup::RuleMenu { index, at } => format!("rule {index} {at:?}"),
            Popup::StateMenu { state, at } => format!("state {state} {at:?}"),
        })
    }

    /// The open list, over everything under it. A press outside it closes it.
    #[allow(clippy::too_many_lines)]
    fn draw_popup(&mut self, ui: &mut Ui<'_, '_, '_>, pressed: bool) {
        let Some(popup) = self.popup.clone() else {
            return;
        };
        let screen = Rect::new(0.0, 0.0, ui.p.screen.0, ui.p.screen.1);
        let (mx, my) = ui.ctx.input.mouse;
        let r = match popup {
            Popup::Picker {
                name,
                items,
                selected,
                extra,
                anchor,
                mut scroll,
                fresh,
            } => {
                let rows = items.len() + usize::from(extra.is_some());
                let w = ui.px(240.0).max(anchor.w);
                let row_h = ui.px(20.0);
                let step = row_h + ui.px(1.0);
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a list's rows.
                let content = rows as f32 * step;
                let h = (content + ui.px(4.0)).min(ui.px(320.0));
                let x = anchor.x.clamp(0.0, (screen.w - w).max(0.0));
                let mut y = anchor.bottom();
                if y + h > screen.h {
                    y = (screen.h - h).max(0.0);
                }
                let r = Rect::new(x, y, w, h);
                flat::popup(ui, r);
                let area = Rect::new(
                    r.x + ui.px(2.0),
                    r.y + ui.px(2.0),
                    r.w - ui.px(4.0),
                    r.h - ui.px(4.0),
                );
                if fresh && self.picker_scroll_to_selected {
                    if let Some(s) = selected {
                        #[allow(clippy::cast_precision_loss)] // LINT-OK: a list's rows.
                        let at = s as f32 * step;
                        scroll = at;
                    }
                    self.picker_scroll_to_selected = false;
                }
                let bar = flat::scroll(
                    ui,
                    &format!("{name} list scroll"),
                    area,
                    content,
                    &mut scroll,
                );
                let iw = area.w - bar;
                ui.flush_text();
                ui.p.list.push_clip(area);
                let mut picked = None;
                for i in 0..rows {
                    #[allow(clippy::cast_precision_loss)] // LINT-OK: a list's rows.
                    let ry = area.y - scroll + i as f32 * step;
                    if ry + row_h < area.y || ry > area.bottom() {
                        continue;
                    }
                    let ir = Rect::new(area.x, ry, iw, row_h);
                    let is_extra = i == items.len();
                    let label = if is_extra {
                        extra.clone().unwrap_or_default()
                    } else {
                        items[i].clone()
                    };
                    // A popup list's row, as the dashboard's menus have them.
                    let sel = !is_extra && Some(i) == selected;
                    let item = format!("{name} item {label}");
                    if flat::menu_row(ui, &item, ir, &label, sel, Look::Plain) {
                        picked = Some(i);
                    }
                }
                ui.flush_text();
                ui.p.list.pop_clip();
                if let Some(i) = picked {
                    self.picked = Some((name, i));
                    self.popup = None;
                } else if let Some(Popup::Picker {
                    scroll: s,
                    fresh: f,
                    ..
                }) = &mut self.popup
                {
                    *s = scroll;
                    *f = false;
                }
                r
            }
            Popup::RuleMenu { index, at } => self.rule_menu(ui, index, at),
            Popup::StateMenu { state, at } => self.state_menu(ui, &state, at),
        };
        ui.ctx.input.popup(r);
        self.popups_last.push(r);
        if self.popup.is_some()
            && (ui.ctx.input.take_key(vk::ESCAPE) || (pressed && !r.contains(mx, my)))
        {
            self.popup = None;
        }
    }

    /// A menu of `rows` at `at`: each a glyph, its words, whether it can be chosen and its colour.
    /// `None` a line between. Its box, and the row chosen.
    fn menu(
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        at: (f32, f32),
        rows: &[Option<MenuRow>],
    ) -> (Rect, Option<usize>) {
        let pal = Pal::of(&ui.t);
        let style = ui.style(Face::Narrow10, pal.text_dim, 0.0);
        let pad = ui.px(6.0);
        let row_h = ui.px(18.0);
        let sep_h = ui.px(7.0);
        let icon = ui.px(14.0);
        let widest = rows
            .iter()
            .flatten()
            .map(|(_, l, _, _)| ui.measure(&style, l))
            .fold(0.0, f32::max);
        let w = widest + icon + 2.0 * pad + ui.px(12.0);
        let h: f32 = 2.0 * pad
            + rows
                .iter()
                .map(|r| if r.is_some() { row_h } else { sep_h })
                .sum::<f32>();
        let screen = (ui.p.screen.0, ui.p.screen.1);
        let x = at.0.clamp(0.0, (screen.0 - w).max(0.0));
        let y = at.1.clamp(0.0, (screen.1 - h).max(0.0));
        let r = Rect::new(x, y, w, h);
        flat::popup(ui, r);
        let mut yy = y + pad;
        let mut chosen = None;
        for (i, row) in rows.iter().enumerate() {
            let Some((g, label, usable, colour)) = row else {
                flat::hairline(ui, x + pad, yy + sep_h / 2.0, w - 2.0 * pad, pal.btn_bord);
                yy += sep_h;
                continue;
            };
            let ir = Rect::new(x + pad / 2.0, yy, w - pad, row_h);
            let h = ui.hit(&format!("{name} {label}"), ir, *usable);
            if h.over && *usable {
                flat::fill(ui, ir, 3.0, pal.btn_fill);
            }
            let c = if *usable {
                colour.unwrap_or(if h.over { pal.text_dim } else { pal.mute })
            } else {
                pal.faint
            };
            flat::icon(
                ui,
                *g,
                Rect::new(ir.x + pad / 2.0, yy, icon, row_h),
                10.0,
                c,
            );
            let st = ui.style(Face::Narrow11, c, 0.0);
            ui.text(st, ir.x + pad / 2.0 + icon + ui.px(4.0), yy, row_h, label);
            if h.click && *usable {
                chosen = Some(i);
            }
            yy += row_h;
        }
        ui.flush_text();
        (r, chosen)
    }
}

/// A file's name from its path, whichever system's separators the path has.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// A text box's selection colour.
fn flat_selection(ui: &Ui<'_, '_, '_>) -> Argb {
    let c = Theme::a(ui.t.accent, 0.4);
    if ui.t.fills_as_is(c) {
        c
    } else {
        ui.p.art.fill_colour(c)
    }
}

/// `text` cut with "…" to fit `w`.
fn fit(ui: &Ui<'_, '_, '_>, style: &TextStyle, text: &str, w: f32) -> String {
    if ui.measure(style, text) <= w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len().saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if ui.measure(style, &s) <= w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// How wide a label with its glyph is.
fn label_width(ui: &Ui<'_, '_, '_>, style: &TextStyle, g: Option<Glyph>, text: &str) -> f32 {
    let icon = if g.is_some() {
        ui.px(10.0) + if text.is_empty() { 0.0 } else { ui.px(4.0) }
    } else {
        0.0
    };
    icon + if text.is_empty() {
        0.0
    } else {
        ui.measure(style, text)
    }
}

/// A label with its glyph at `x`, centred down the band from `y`, `h` tall.
fn draw_label(
    ui: &mut Ui<'_, '_, '_>,
    style: &TextStyle,
    x: f32,
    y: f32,
    h: f32,
    g: Option<Glyph>,
    text: &str,
) {
    let mut x = x;
    if let Some(g) = g {
        let side = ui.px(10.0);
        flat::icon(ui, g, Rect::new(x, y, side, h), 10.0, style.colour);
        x += side + ui.px(4.0);
    }
    if !text.is_empty() {
        ui.text(*style, x.round(), y, h, text);
    }
}

/// `tip` as the tooltip while the pointer is on `r`.
fn tip_on(ui: &mut Ui<'_, '_, '_>, r: Rect, tip: &str) {
    if !tip.is_empty() && ui.ctx.input.hover(&r) {
        ui.tip_text(tip);
    }
}

impl Windows {
    /// Open the Meta window.
    pub fn show_meta(&mut self, now: f64) {
        self.open(WindowId::Meta, now);
    }

    /// Opens the Edit Meta Rule window on rule `index` of the meta, as it is in `rule`.
    pub fn edit_meta_rule_in_window(&mut self, index: usize, rule: MetaRuleDto, now: f64) {
        self.meta_rule.ask_window(Some(index), rule);
        self.open(WindowId::MetaRule, now);
    }

    /// Opens the Edit Meta Rule window on a new rule in `state`, Default when none is given. It is
    /// added once it is filled in, or on Close.
    pub fn new_meta_rule_in_window(&mut self, state: &str, now: f64) {
        let rule = MetaRuleDto {
            state: if state.is_empty() {
                "Default".to_owned()
            } else {
                state.to_owned()
            },
            action: 1,
            ..MetaRuleDto::default()
        };
        self.meta_rule.ask_window(None, rule);
        self.open(WindowId::MetaRule, now);
    }

    /// Whether a list is open over the Meta panel or the Edit Meta Rule window.
    pub(super) fn meta_list_open(&self) -> bool {
        (self.meta_face.list_open() && self.is_open(WindowId::Meta))
            || (self.meta_rule.list_open() && self.is_open(WindowId::MetaRule))
    }

    /// A Meta window that was shut since last frame saves the rule it was editing.
    pub(super) fn follow_meta(&mut self) {
        if !self.is_open(WindowId::Meta) {
            for ask in self.meta_face.hidden() {
                self.meta_ask(ask);
            }
        }
        if !self.is_open(WindowId::MetaRule) {
            for ask in self.meta_rule.hidden() {
                self.meta_ask(ask);
            }
        }
    }

    /// The Meta window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn meta_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        let (controls, tip, asks, _) = self.meta_face_frame(p, ctx, state, panel, false);
        self.meta_controls = controls;
        if tip.is_some() {
            self.tip = tip;
        }
        for ask in asks {
            self.meta_ask(ask);
        }
    }

    /// The Edit Meta Rule window's body. It shuts once its editor ends.
    pub(super) fn meta_rule_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        let (controls, tip, asks, close) = self.meta_face_frame(p, ctx, state, panel, true);
        self.meta_rule_controls = controls;
        if tip.is_some() {
            self.tip = tip;
        }
        for ask in asks {
            self.meta_ask(ask);
        }
        if close {
            self.close(WindowId::MetaRule);
        }
    }

    fn meta_face_frame(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
        rule_only: bool,
    ) -> FaceOut {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.rynthai.state.prefs.size;
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let metas = self.automation.view.metas.clone();
        let snap = metas.as_ref().and_then(|m| m.edit.clone());
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        let face = if rule_only {
            &mut self.meta_rule
        } else {
            &mut self.meta_face
        };
        face.rule_only = rule_only;
        let (_, _, asks, close) = face.frame(&mut ui, panel, snap.as_ref(), metas.as_ref(), state);
        ui.flush_text();
        let (controls, _, tip) = ui.finish();
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
        (controls, tip, asks, close)
    }

    /// Hand `ask` to the run controller.
    fn meta_ask(&mut self, ask: MetaRequest) {
        self.automation.request(AutomationRequest::Meta(ask));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_faded_colour_keeps_its_hue_at_half_its_alpha() {
        assert_eq!(faded(0xFF33_CC66), 0x7F33_CC66);
        assert_eq!(faded(0x8012_3456), 0x4012_3456);
    }

    #[test]
    fn a_box_s_id_comes_from_its_name_and_is_never_none() {
        assert_eq!(box_id("filter"), box_id("filter"));
        assert_ne!(box_id("filter"), box_id("name"));
        assert_ne!(box_id(""), 0);
    }

    #[test]
    fn the_loaded_meta_s_row_is_found_by_its_file_name() {
        let mut f = MetaFace::default();
        f.data.files = vec![
            (String::new(), NO_META.to_owned()),
            ("Hunt.af".to_owned(), "[af]  Hunt".to_owned()),
        ];
        assert_eq!(f.current_file_index(), Some(0));
        f.data.current_path = "C:\\Metas\\hunt.af".to_owned();
        assert_eq!(f.current_file_index(), Some(1));
        f.rebuild_caches();
        assert_eq!(f.file_display, "[af]  Hunt");
        assert_eq!(f.source_file_label, "File: hunt.af");
    }
}
