//! The Loot Editor window: Auto-Loot's loot profiles (VTClassic `.utl` files in the loot folder)
//! edited in game, as RynthAi's Loot Editor edits them (RynthCore `rc/2026.11.next`,
//! `LootEditorFace.cs`).
//!
//! The Rules page lists the profile's rules, first to last (the first rule an item meets decides
//! it), each with its switch, its place (typed to move it), its action, its name, its
//! requirements in words and how many of the items carried it decides now; rules are added,
//! inserted, duplicated, moved and removed there. A rule's page sets its name, action, Keep #
//! count and switch, and each requirement: a property chosen from a list that can be typed to
//! filter, a number typed. A requirement the editor has no editor for (a colour, a type it does
//! not know) is kept as it is and shown read only, with why. The Items page tries the
//! profile as edited on the items carried and in the open corpse or chest, and a rule's page
//! shows, requirement by requirement, how the item selected fares. Save, Save As, New, Rename,
//! Move to Deleted and Reload act on the profile's file, Open Loot Folder opens the folder the
//! profiles are in, and Use for Auto-Loot makes the profile the one Auto-Loot uses.
//!
//! The window only draws and asks: its file requests go out as [`LootEditRequest`]s
//! ([`crate::runtime::HorizonFrontEnd::take_loot_editor_requests`]) and come back as a [`LootEditAnswer`];
//! the test comes back as a [`LootTestView`]. The profile to use goes out as the Automation
//! window's [`LootAsk::Profile`], and the folder to open as its Loot row's Open folder.
//!
//! It opens with [`Windows::open_loot_editor`] (RynthAi's dashboard's Loot row) or by its name,
//! `loot-editor`.

mod draw;
pub mod model;
mod pen;
pub mod vocab;

use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::{AutomationRequest, LootAsk, NamedAct, NamedKind};
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Align, Painter};

pub use model::{LootBlock, LootDoc, LootReq, LootRule};
use pen::{Pen, Typing};

/// What the window asks of the profiles' files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LootEditRequest {
    /// Read the profile of this file name.
    Open(String),
    /// Write the profile under its own name; `force` writes over a change made on disk since it
    /// was opened.
    Save {
        name: String,
        doc: LootDoc,
        force: bool,
    },
    /// Write the profile under a name typed; `replace` moves a file of that name to Deleted.
    SaveAs {
        name: String,
        doc: LootDoc,
        replace: bool,
    },
    /// Make an empty profile of a name typed.
    New(String),
    /// Give the profile's file a name typed.
    Rename { from: String, to: String },
    /// Move the profile's file to the Deleted folder.
    Delete(String),
    /// Try the profile as edited on the items, and on the item `focus`.
    Test { doc: LootDoc, focus: Option<u32> },
}

/// What came of a request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootEditAnswer {
    /// The profile now open, by its file name, as read or written.
    pub file: Option<(String, LootDoc)>,
    pub said: String,
    pub failed: bool,
    /// A save was refused: the file changed on disk since it was opened.
    pub conflict: bool,
    /// A Save As was refused: a file of the name is already there.
    pub exists: bool,
    /// The profile of this name left the folder.
    pub gone: Option<String>,
}

/// What a profile does with an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Only an appraisal can tell.
    Appraise,
    /// The rule at this place decides it.
    Rule(usize),
    /// No rule matches: not looted.
    Nothing,
}

/// One item tried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestedLine {
    pub id: u32,
    pub name: String,
    pub place: String,
    pub verdict: Verdict,
}

/// The item selected, tried rule by rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusLine {
    pub id: u32,
    pub name: String,
    pub appraised: bool,
    pub verdict: Verdict,
    /// Each rule's requirements, in its order: met, not, or only an appraisal can tell.
    pub reqs: Vec<Vec<Option<bool>>>,
}

/// What the test found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LootTestView {
    pub items: Vec<TestedLine>,
    pub focus: Option<FocusLine>,
    pub error: Option<String>,
}

/// The page shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Rules,
    /// One rule, by its place.
    Rule(usize),
    /// What the profile does with the items carried.
    Items,
}

/// A question waiting for a yes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Confirm {
    /// Drop the edits and do this.
    Discard(Then),
    /// The file changed on disk: write over it?
    Conflict,
    /// A file of this name is there: replace it?
    Replace(String),
    /// Move the profile to Deleted?
    Delete,
}

/// What follows a discard.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Then {
    Open(String),
    Reload,
    Name(Naming),
}

/// A name being typed for New, Save As or Rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Naming {
    New,
    SaveAs,
    Rename,
}

impl Naming {
    const fn label(self) -> &'static str {
        match self {
            Self::New => "New profile's name",
            Self::SaveAs => "Save as",
            Self::Rename => "Rename to",
        }
    }

    const fn button(self) -> &'static str {
        match self {
            Self::New => "Make",
            Self::SaveAs => "Save As",
            Self::Rename => "Rename",
        }
    }
}

/// A list open over the window.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pop {
    Profiles,
    FileMenu,
    /// The action of the rule at this place.
    Action(usize),
    /// A line of a requirement: the rule, the requirement, the line, and what it holds.
    Line(usize, usize, usize, model::Kind),
    /// A requirement to add to the rule at this place.
    Add(usize),
}

#[derive(Debug, Clone)]
struct Popup {
    pop: Pop,
    anchor: Rect,
}

/// How often the test is asked again while nothing changes, in seconds.
const TEST_EVERY: f64 = 2.0;
/// The kit's text boxes' numbers.
const SEARCH_BOX: u32 = 0x4C6F_6F02;
const NAME_BOX: u32 = 0x4C6F_6F03;
const FILTER_BOX: u32 = 0x4C6F_6F04;

/// The window's state between frames.
#[derive(Debug, Default)]
pub struct LootEditorPanel {
    pub page: Page,
    /// The profile open, by its file name.
    pub file: Option<String>,
    /// The profile as edited, and as last read or written.
    pub doc: Option<LootDoc>,
    saved: Option<LootDoc>,
    /// The rule as it was when its page opened, for Revert.
    rule_was: Option<(usize, LootRule)>,
    /// The window's last sentence, and whether it says something went wrong.
    pub said: String,
    said_bad: bool,
    /// The words typed into the search box.
    pub search: String,
    /// Only the rules of this action.
    pub filter: Option<i64>,
    /// The rule last chosen: Insert puts a new rule before it.
    pub selected: Option<usize>,
    confirm: Option<Confirm>,
    naming: Option<Naming>,
    name_typed: String,
    /// The name offered is still all selected.
    name_fresh: bool,
    popup: Option<Popup>,
    popup_rect: Option<Rect>,
    popup_scroll: f32,
    popup_filter: String,
    list_scroll: f32,
    rule_scroll: f32,
    items_scroll: f32,
    /// The kit's text box with the keyboard.
    focus: u32,
    typing: Vec<Typing>,
    requests: Vec<LootEditRequest>,
    /// A file request is out.
    waiting: bool,
    /// The test as last told, and what was last asked.
    pub tested: Option<LootTestView>,
    test_asked: Option<(LootDoc, Option<u32>, f64)>,
    /// The item clicked on the Items page, tried rule by rule; else the item selected.
    pub focus_item: Option<u32>,
    /// A profile asked for from outside, to open.
    want: Option<String>,
    /// The profile Auto-Loot is to use, asked this frame.
    use_asked: Option<Option<String>>,
    /// The loot folder is to be opened, asked this frame.
    folder_asked: bool,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line of text the window showed this frame, for tests.
    pub texts: Vec<String>,
}

impl LootEditorPanel {
    /// A box of the window has the keyboard.
    #[must_use]
    pub fn typing(&self) -> bool {
        self.focus != 0 || !self.typing.is_empty()
    }

    /// Escape is the window's own while it has a list, a question or a name box open.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.typing() || self.popup.is_some() || self.confirm.is_some() || self.naming.is_some()
    }

    /// Escape on a page other than the rules goes back to them. Whether it did.
    pub fn leave_page(&mut self) -> bool {
        let on = self.page != Page::Rules;
        self.page = Page::Rules;
        on
    }

    /// The window is closed: what was open in it is let go; the edits stay.
    pub fn closed(&mut self) {
        self.focus = 0;
        self.typing.clear();
        self.popup = None;
        self.popup_rect = None;
        self.confirm = None;
        self.naming = None;
        self.test_asked = None;
    }

    /// The profile has edits not yet saved.
    #[must_use]
    pub fn dirty(&self) -> bool {
        self.doc.is_some() && self.doc != self.saved
    }

    /// The requests since the last call, oldest first.
    pub fn take_requests(&mut self) -> Vec<LootEditRequest> {
        std::mem::take(&mut self.requests)
    }

    /// The requests waiting, for tests.
    #[must_use]
    pub fn requests(&self) -> &[LootEditRequest] {
        &self.requests
    }

    fn say(&mut self, s: impl Into<String>) {
        self.said = s.into();
        self.said_bad = false;
    }

    fn say_bad(&mut self, s: impl Into<String>) {
        self.said = s.into();
        self.said_bad = true;
    }

    fn ask(&mut self, r: LootEditRequest) {
        if !matches!(r, LootEditRequest::Test { .. }) {
            self.waiting = true;
        }
        self.requests.push(r);
    }

    /// What came of a file request.
    pub fn answer(&mut self, a: LootEditAnswer) {
        self.waiting = false;
        if a.failed {
            self.say_bad(a.said.clone());
        } else if !a.said.is_empty() {
            self.say(a.said.clone());
        }
        if a.conflict {
            self.confirm = Some(Confirm::Conflict);
        }
        if a.exists {
            self.confirm = Some(Confirm::Replace(self.name_typed.clone()));
        }
        if let Some(gone) = &a.gone {
            if self
                .file
                .as_ref()
                .is_some_and(|f| f.eq_ignore_ascii_case(gone))
                && a.file.is_none()
            {
                self.file = None;
                self.doc = None;
                self.saved = None;
                self.page = Page::Rules;
            }
        }
        if let Some((name, doc)) = a.file {
            // A rename changes the file's name alone: edits not saved stay.
            let edits = (a.gone.is_some() && self.dirty())
                .then(|| self.doc.take())
                .flatten();
            let same = self.file.as_deref() == Some(name.as_str());
            self.file = Some(name);
            self.doc = Some(edits.unwrap_or_else(|| doc.clone()));
            self.saved = Some(doc);
            self.test_asked = None;
            self.rule_was = None;
            self.naming = None;
            if !same {
                self.page = Page::Rules;
                self.selected = None;
                self.list_scroll = 0.0;
            }
            let rules = self.doc.as_ref().map_or(0, |d| d.rules.len());
            if let Page::Rule(i) = self.page {
                if i >= rules {
                    self.page = Page::Rules;
                }
            }
        }
    }

    /// What the test found.
    pub fn set_tested(&mut self, t: LootTestView) {
        self.tested = Some(t);
    }

    /// Opens profile `name` once the window is drawn, asking first when there are edits.
    pub fn want(&mut self, name: &str) {
        self.want = Some(name.to_owned());
    }
}

/// What a frame is drawn from.
pub(super) struct Data {
    /// The profiles in the loot folder, and the one Auto-Loot uses.
    pub profiles: Vec<String>,
    pub in_use: Option<String>,
    /// Why the world refuses Auto-Loot, where it does.
    pub refused: Option<String>,
    /// The object selected.
    pub target: Option<(u32, String)>,
    pub now: f64,
}

impl Windows {
    /// Opens the Loot Editor, on profile `profile` when one is named (else the one it has open,
    /// or the one Auto-Loot uses). RynthAi's dashboard's Loot row opens it here.
    pub fn open_loot_editor(&mut self, profile: Option<&str>) {
        self.pending.push(WindowId::LootEditor);
        if let Some(p) = profile {
            self.loot_editor.want(p);
        }
    }

    /// The Loot Editor's body.
    pub(super) fn loot_editor_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let loot = self.automation.view.loot.clone().unwrap_or_default();
        let g = super::automation::feature_gate(
            state,
            &self.automation.view.gate_context,
            pyreal_plugin_api::BotFeature::Loot,
        );
        let data = Data {
            profiles: loot.profiles,
            in_use: loot.profile,
            refused: g.is_refused().then(|| {
                g.sentence()
                    .unwrap_or_else(|| "This server blocks Auto-Loot.".into())
            }),
            target: state.target.as_ref().map(|t| (t.id.0, t.name.clone())),
            now: ctx.time,
        };
        let size = self.drawn_size();
        let panel = &mut self.loot_editor;
        panel.controls.clear();
        panel.texts.clear();
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let mut pen = Pen {
            ui: Ui::with_theme(p, ctx, size, theme),
            s: panel,
        };
        pen.frame(body, state.in_world, &data);
        let Pen { mut ui, s } = pen;
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        s.controls.extend(controls);
        s.texts.extend(texts);
        if self.tip.is_none() {
            self.tip = tip;
        }
        if let Some(choice) = self.loot_editor.use_asked.take() {
            if let Some(l) = self.automation.view.loot.as_mut() {
                l.profile.clone_from(&choice);
            }
            self.automation
                .request(AutomationRequest::Loot(LootAsk::Profile(choice)));
        }
        if std::mem::take(&mut self.loot_editor.folder_asked) {
            self.automation.request(AutomationRequest::Named(
                NamedKind::Loot,
                NamedAct::OpenFolder,
            ));
        }
    }
}

impl Pen<'_, '_, '_> {
    fn frame(&mut self, body: Rect, in_world: bool, data: &Data) {
        if !in_world {
            let dim = self.t().dim;
            self.text(
                body,
                Face::Narrow11,
                dim,
                Align::Centre,
                "No character in the world.",
            );
            return;
        }
        self.escape();
        self.first_open(data);
        self.ask_test(data);
        let covered = self.cover();
        let top = self.toolbar(body, data);
        let foot = self.u(32.0);
        let area = Rect::new(body.x, top, body.w, body.bottom() - foot - top);
        match self.s.page {
            Page::Rules => self.rules_page(area),
            Page::Rule(i) => self.rule_page(area, i, data),
            Page::Items => self.items_page(area, data),
        }
        self.footer(Rect::new(body.x, body.bottom() - foot, body.w, foot), data);
        // The words drawn so far go under the list open over them.
        self.ui.flush_text();
        self.popup(body, covered, data);
    }

    /// Escape outside a box closes the list, the question or the name box open; the windows
    /// leave the page.
    fn escape(&mut self) {
        use crate::ui::input::vk;
        if !self.ui.ctx.input.keys.contains(&vk::ESCAPE) {
            return;
        }
        // A list, or the name box, closes on Escape while its own box has the keyboard.
        let own_box = self.s.focus == FILTER_BOX || self.s.focus == NAME_BOX;
        if self.s.typing() && !own_box {
            return;
        }
        if self.s.popup.is_some() {
            self.s.popup = None;
            self.s.focus = 0;
        } else if self.s.naming.is_some() {
            self.s.naming = None;
            self.s.focus = 0;
        } else if own_box {
            return;
        } else if self.s.confirm.is_some() {
            self.s.confirm = None;
        } else {
            return;
        }
        self.ui.ctx.input.take_key(vk::ESCAPE);
    }

    /// With nothing open, the profile asked for, else the one Auto-Loot uses, is opened.
    fn first_open(&mut self, data: &Data) {
        if self.s.waiting {
            return;
        }
        if let Some(want) = self.s.want.take() {
            if self.s.file.as_deref() != Some(want.as_str()) {
                self.open_profile(&want);
            }
            return;
        }
        if self.s.doc.is_none() && self.s.file.is_none() && self.s.said.is_empty() {
            if let Some(p) = data
                .in_use
                .as_ref()
                .filter(|p| data.profiles.iter().any(|x| x.eq_ignore_ascii_case(p)))
            {
                let p = p.clone();
                self.s.ask(LootEditRequest::Open(p));
            }
        }
    }

    /// Opens `name`, asking first when there are edits.
    fn open_profile(&mut self, name: &str) {
        if self.s.dirty() {
            self.s.confirm = Some(Confirm::Discard(Then::Open(name.to_owned())));
        } else {
            self.s.ask(LootEditRequest::Open(name.to_owned()));
        }
    }

    /// The item tried rule by rule: the one clicked on the Items page, else the one selected.
    fn focus(&self, data: &Data) -> Option<u32> {
        self.s.focus_item.or(data.target.as_ref().map(|t| t.0))
    }

    /// Asks for the test when the profile or the item tried changed, and every few seconds.
    fn ask_test(&mut self, data: &Data) {
        let Some(doc) = self.s.doc.as_ref() else {
            return;
        };
        let focus = self.focus(data);
        let due = match &self.s.test_asked {
            Some((d, f, at)) => {
                d != doc || *f != focus || data.now - at >= TEST_EVERY || data.now < *at
            }
            None => true,
        };
        if due {
            let doc = doc.clone();
            self.s.test_asked = Some((doc.clone(), focus, data.now));
            self.s.ask(LootEditRequest::Test { doc, focus });
        }
    }

    /// The window's place for an edit: the profile as edited.
    fn doc(&mut self) -> Option<&mut LootDoc> {
        self.s.doc.as_mut()
    }
}
