//! Character creation: one window stepping through the choices a new character is made of, over
//! the shared creation model ([`pyreal_chargen`]). The heritage, the sex, the face and hair, the
//! clothes, the profession, the attributes, the skills, the town and the name are the model's;
//! every rule (the budgets, the costs, what a heritage may choose, the name's length) is the
//! model's too, and the server checks them again. What is here is only how they are shown.
//!
//! The finished character goes to the server as the other interfaces send it
//! ([`UiRequest::CharGenAction`]); its answer comes back as the game's verification notice, and an
//! accepted character goes straight into the world once the character list names it.

use std::rc::Rc;

use pyreal_chargen::presets::{self, Fit, Preset};
use pyreal_chargen::{Attr, CharGenState, CreationEntry, CreationPolicy, CreationTables};
use pyreal_client_contract::pregame::{names_character, CharGenAction};
use pyreal_client_contract::UiRequest;
use pyreal_primitives::{EraFeatures, EraId};
use pyreal_rules::chargen::SkillAdvancementClass;

use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The way the model first faces, in degrees: three-quarters on.
pub const HEADING: f32 = 150.0;

/// The wizard's window's size, in layout units: the room its title bar keeps over its contents
/// and bottom frame.
const WINDOW: (f32, f32) = (760.0, kit::BODY_TOP + 594.0);

/// The room a list row keeps beside its name: 10 before it and 6 after.
const ROW_PAD: f32 = 16.0;

/// The gap between a list's rows and its scroll bar.
const BAR_GAP: f32 = 8.0;

/// The string table the creation wizard's refusals are words of.
pub const CREATION_STRING_TABLE: u32 = 0x1000_0002;

/// The steps, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Heritage,
    Sex,
    Appearance,
    Attire,
    Profession,
    Attributes,
    Skills,
    Town,
    Name,
}

impl Step {
    const ALL: [Self; 9] = [
        Self::Heritage,
        Self::Sex,
        Self::Appearance,
        Self::Attire,
        Self::Profession,
        Self::Attributes,
        Self::Skills,
        Self::Town,
        Self::Name,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Heritage => "Heritage",
            Self::Sex => "Sex",
            Self::Appearance => "Appearance",
            Self::Attire => "Attire",
            Self::Profession => "Profession",
            Self::Attributes => "Attributes",
            Self::Skills => "Skills",
            Self::Town => "Town",
            Self::Name => "Name",
        }
    }

    /// Whether the step is shown for `heritage`: the Olthoi skip the face, the clothes and the
    /// profession, as the game's wizard does.
    fn shown_for(self, heritage: u32) -> bool {
        let olthoi = heritage == pyreal_chargen::HERITAGE_OLTHOI
            || heritage == pyreal_chargen::HERITAGE_OLTHOI_ACID;
        !(olthoi && matches!(self, Self::Appearance | Self::Attire | Self::Profession))
    }
}

/// The attributes in the order the pages list them.
const ATTRIBUTES: [(Attr, &str); 6] = [
    (Attr::Strength, "Strength"),
    (Attr::Endurance, "Endurance"),
    (Attr::Coordination, "Coordination"),
    (Attr::Quickness, "Quickness"),
    (Attr::Focus, "Focus"),
    (Attr::Self_, "Self"),
];

/// A row of the Profession page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Profession {
    /// The world's template at this index, from 1.
    World(usize),
    Preset(&'static Preset),
    Custom,
}

/// A line of the Profession page's list.
enum ProfessionLine {
    Heading(&'static str),
    Gap,
    /// The row, its name, the heritages it needs, and whether it can be chosen.
    Row(Profession, String, String, bool),
}

/// What a profession sets: the attributes, the specialized and trained skills, and the heritage
/// it is shown for.
type Build = ([u32; 6], Vec<u32>, Vec<u32>, u32);

/// The gold of a specialized skill and the blue of a trained one.
const SPECIALIZED: u32 = 0xFFFF_D080;
const TRAINED: u32 = 0xFF90_E0FF;

/// A creation in progress.
#[derive(Debug)]
pub struct Creation {
    pub state: CharGenState,
    tables: Rc<CreationTables>,
    texts: Rc<pyreal_chargen::CreationTexts>,
    pub step: Step,
    name: String,
    name_focus: u32,
    /// Waiting for the server: the character has gone and its answer has not come, or it was
    /// accepted and the character list does not name it yet.
    pub waiting: bool,
    /// The name sent, while its answer is awaited.
    sent_name: Option<String>,
    /// The verification notices seen, so each answer is read once.
    responses_seen: u32,
    /// The server accepted the character.
    accepted: bool,
    /// What the window says under its steps: a refusal, or what it is waiting for.
    pub status: Option<String>,
    skills_scroll: f32,
    /// The Profession page's list and detail scrolls, and the detail's height last frame.
    profession_scroll: f32,
    detail_scroll: f32,
    detail_h: f32,
    /// Where the Profession list was drawn this frame.
    profession_area: Option<Rect>,
    /// A preset this heritage cannot take, shown on the Profession page without being applied.
    blocked_view: Option<&'static Preset>,
    /// The world's era and systems, which choose its presets.
    era: EraId,
    features: EraFeatures,
    /// The skills the world offers; `None` for every one in the files.
    skills: Option<&'static [u32]>,
    /// Where the model is shown this frame.
    pub preview: Option<Rect>,
    /// The way the model faces, turned by dragging it.
    pub turn: crate::ui::turn::Turn,
    /// Asked to spend the attribute credits left before creating.
    confirm_unspent: bool,
    /// Warned that the skill credits left are lost, on a world where they are.
    confirm_lost_skills: bool,
    /// Whether the account may make what the third expansion added, for the Random buttons.
    tod: bool,
    /// The dice have been seeded from the client's start-up, as the other interfaces seed them.
    seeded: bool,
    /// The clothes have been come to: from then on the model wears them.
    attire_seen: bool,
    /// The names the Name page's Random button draws.
    name_rng: pyreal_chargen::names::NameRng,
}

/// A heritage's name as the game shows it to players: the table's own name, but for the two
/// it names by their kind (`Gear`, `OlthoiAcid`).
fn heritage_title(key: u32, name: &str) -> String {
    match key {
        6 => "Gear Knight".to_owned(),
        13 => "Olthoi Spitter".to_owned(),
        _ => name.to_owned(),
    }
}

/// `name` in lines no wider than `w`, two at most, the second cut with an ellipsis if need be.
fn name_lines(p: &Painter<'_>, style: &TextStyle, name: &str, w: f32) -> Vec<String> {
    let mut lines = p.wrap(style, name, w);
    if lines.len() > 2 {
        let rest = lines.split_off(1).join(" ");
        lines.push(p.fit(style, &rest, w));
    }
    lines
}

/// Draws `lines` of `style` from `x`, each `lh` tall, centred down a block `h` tall at `y`.
fn draw_lines(p: &mut Painter<'_>, style: &TextStyle, x: f32, y: f32, h: f32, lines: &[String]) {
    let lh = p.line_height(style);
    #[allow(clippy::cast_precision_loss)]
    let top = y + (h - lh * lines.len() as f32) / 2.0;
    for (i, line) in lines.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let slot = Rect::new(x, top + lh * i as f32, 0.0, lh);
        p.text_in(style, slot, Align::Left, line);
    }
}

/// What is left of a budget, as the creation pages say it.
fn remaining(left: i32, total: i32) -> String {
    format!("Remaining: {left} / {total}")
}

/// The styles a piece of clothing offers: a hat may be left off (the game's style -1), and the
/// shirt, trousers and footwear are always worn, as the server requires.
fn style_names(part: usize, items: &[pyreal_assets::tables::GearItem]) -> Vec<&str> {
    (part == 0)
        .then_some("None")
        .into_iter()
        .chain(items.iter().map(|g| g.name.as_str()))
        .collect()
}

/// The row of [`style_names`] that style `style` of `part` is shown on.
fn style_row(part: usize, style: i32) -> usize {
    usize::try_from(style + i32::from(part == 0)).unwrap_or(0)
}

/// The style the row `row` of [`style_names`] chooses.
fn row_style(part: usize, row: usize) -> i32 {
    i32::try_from(row).unwrap_or(0) - i32::from(part == 0)
}

/// Where a skill of `level` stands in the skills list: specialized, then trained, then the rest.
/// A step cost of this or more is one the skill cannot take: the game's mark for a skill that
/// cannot be specialized (or trained) by this heritage.
pub const UNBUYABLE: i32 = 999;

/// One line of the skills list: a heading over a group, or the skill in a row of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillLine {
    Heading(&'static str),
    Skill(usize),
}

/// The skills list's lines for rows whose levels are `levels`, already sorted specialized, then
/// trained, then untrained: each group under its heading.
#[must_use]
pub fn skill_lines(levels: &[SkillAdvancementClass]) -> Vec<SkillLine> {
    let mut out = Vec::with_capacity(levels.len() + 3);
    let mut last = None;
    for (i, level) in levels.iter().enumerate() {
        let word = match level {
            SkillAdvancementClass::Specialized => "Specialized",
            SkillAdvancementClass::Trained => "Trained",
            _ => "Untrained",
        };
        if last != Some(word) {
            out.push(SkillLine::Heading(word));
            last = Some(word);
        }
        out.push(SkillLine::Skill(i));
    }
    out
}

/// A skill's two steps on the skills page, as the game's arrows offer them: raising, to what and
/// for how much, and whether it can be done now; lowering, to what and for how much back, and
/// whether it may be. A step costing [`UNBUYABLE`] or more, or more than the `credits` left, is
/// not on; a skill the heritage grants (a cost of nothing) may not be lowered past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillSteps {
    pub raise: Option<(SkillAdvancementClass, i32)>,
    pub raise_on: bool,
    pub lower: Option<(SkillAdvancementClass, i32)>,
    pub lower_on: bool,
}

#[must_use]
pub fn skill_steps(
    level: SkillAdvancementClass,
    train: i32,
    spec: i32,
    credits: i32,
) -> SkillSteps {
    use SkillAdvancementClass as L;
    let (raise, lower) = match level {
        L::Untrained => (Some((L::Trained, train)), None),
        L::Trained => (
            Some((L::Specialized, spec - train)),
            Some((L::Untrained, train)),
        ),
        L::Specialized => (None, Some((L::Trained, spec - train))),
        _ => (None, None),
    };
    SkillSteps {
        raise,
        raise_on: raise.is_some_and(|(_, cost)| cost < UNBUYABLE && cost <= credits),
        lower,
        lower_on: match level {
            L::Trained => train != 0,
            L::Specialized => spec != 0,
            _ => false,
        },
    }
}

fn skill_rank(level: SkillAdvancementClass) -> u8 {
    match level {
        SkillAdvancementClass::Specialized => 0,
        SkillAdvancementClass::Trained => 1,
        _ => 2,
    }
}

impl Creation {
    /// Whether the model wears its clothes: not until the clothes are come to (or a step after
    /// them), so the body is chosen unclothed. What is made wears them either way.
    #[must_use]
    pub fn dressed(&self) -> bool {
        let at = |s: Step| Step::ALL.iter().position(|x| *x == s);
        self.attire_seen || at(self.step) >= at(Step::Attire)
    }

    /// Whether the model is shown close, on the face and shoulders: while the face is chosen.
    #[must_use]
    pub fn close_up(&self) -> bool {
        self.step == Step::Appearance
    }

    /// A new creation over `tables`, its choices drawn as the game's wizard draws them on entry.
    /// `responses_seen` is how many verification notices the game has already had.
    #[must_use]
    pub fn new(
        tables: Rc<CreationTables>,
        texts: Rc<pyreal_chargen::CreationTexts>,
        account_has_tod: bool,
        responses_seen: u32,
    ) -> Self {
        let mut state = CharGenState::with_policy(CreationPolicy::Modern);
        state.begin_creation(&tables, CreationEntry::Normal, account_has_tod);
        Self {
            state,
            tables,
            texts,
            step: Step::Heritage,
            name: String::new(),
            name_focus: 0,
            waiting: false,
            sent_name: None,
            responses_seen,
            accepted: false,
            status: None,
            skills_scroll: 0.0,
            profession_scroll: 0.0,
            detail_scroll: 0.0,
            detail_h: 0.0,
            profession_area: None,
            blocked_view: None,
            era: EraId::default(),
            skills: None,
            features: EraFeatures::ALL,
            preview: None,
            turn: crate::ui::turn::Turn::default(),
            confirm_unspent: false,
            confirm_lost_skills: false,
            tod: account_has_tod,
            seeded: false,
            attire_seen: false,
            name_rng: pyreal_chargen::names::NameRng::new(1),
        }
    }

    /// Roll the first character again from the client's start-up seeds, once they are known, as
    /// the other interfaces roll it: without them every creation would open on the same one.
    fn seed(&mut self, seeds: Option<(i32, u32)>) {
        let Some((ran2, crt)) = seeds.filter(|_| !self.seeded) else {
            return;
        };
        self.seeded = true;
        self.name_rng = pyreal_chargen::names::NameRng::new(
            u64::from(crt) << 32 | u64::from(ran2.cast_unsigned()),
        );
        let mut state = CharGenState::with_policy(CreationPolicy::Modern);
        state.rng = pyreal_chargen::CharGenRng::new(ran2, crt);
        state.begin_creation(&self.tables, CreationEntry::Normal, self.tod);
        self.state = state;
        self.state.set_era_skills(&self.tables, self.skills);
    }

    /// Take the world's era and its skills, the only ones offered.
    fn follow_world(&mut self, state: &GameState) {
        self.skills = state.creation_skills;
        if state.era_id != self.era || self.state.era_skills != self.skills {
            self.era = state.era_id;
            self.state.set_era_skills(&self.tables, self.skills);
        }
    }

    /// The heritages offered: those the world's era systems allow, and only the original three
    /// on an account without Throne of Destiny.
    fn heritage_keys(&self) -> Vec<u32> {
        let allowed = self.features.heritages();
        let keys = self.tables.heritage_keys().iter().copied();
        keys.filter(|k| self.tod || pyreal_chargen::CLASSIC_RANDOM_HERITAGES.contains(k))
            .filter(|k| allowed.as_ref().is_none_or(|a| a.contains(k)))
            .collect()
    }

    /// The creation tables the model reads.
    #[must_use]
    pub fn tables(&self) -> &CreationTables {
        &self.tables
    }

    fn heritage(&self) -> Option<&pyreal_assets::tables::HeritageGroup> {
        self.tables
            .chargen
            .heritage_groups
            .get(&self.state.heritage_group)
    }

    fn sex(&self) -> Option<&pyreal_assets::tables::SexCg> {
        self.state.sex(&self.tables.chargen)
    }

    /// The steps shown for the heritage chosen.
    fn steps(&self) -> Vec<Step> {
        Step::ALL
            .into_iter()
            .filter(|s| s.shown_for(self.state.heritage_group))
            .collect()
    }

    /// Follow the game's answer to a character sent: a refusal in the game's words, or, once
    /// accepted and listed, the new character into the world. True when it goes into the world.
    pub fn follow_server(&mut self, state: &GameState, out: &mut Outcome) -> bool {
        if state.chargen_response_notices != self.responses_seen {
            self.responses_seen = state.chargen_response_notices;
            if self.sent_name.is_some() {
                match &state.chargen_refusal {
                    None => {
                        self.accepted = true;
                        self.status = Some("Waiting for the character list...".into());
                    }
                    Some(words) => {
                        self.waiting = false;
                        self.sent_name = None;
                        self.status = Some(words.clone());
                    }
                }
            }
        }
        if !self.accepted {
            return false;
        }
        let Some(name) = &self.sent_name else {
            return false;
        };
        // A server may put a mark before a privileged account's names.
        if let Some(c) = state
            .characters
            .iter()
            .find(|c| c.id.0 != 0 && c.delete_seconds == 0 && names_character(&c.name, name))
        {
            out.requests
                .push(UiRequest::CharGenAction(CharGenAction::LogOn(c.id)));
            self.sent_name = None;
            self.accepted = false;
            self.status = Some("Entering the world...".into());
            return true;
        }
        false
    }

    /// Turn the model by dragging it, and say so under it.
    fn turn(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, preview: Rect) {
        let k = p.scale;
        self.turn.step(ctx, k, preview, 0, true);
        let hint = TextStyle::new(Family::Body, 12.0, 0xC0E0_E0E0).edge(0xFF00_0000);
        p.text_in(
            &hint,
            Rect::new(preview.x, preview.bottom() + 6.0 * k, preview.w, 18.0 * k),
            Align::Centre,
            crate::ui::turn::HINT,
        );
    }

    /// One frame of the window. `Some(false)` when the player backs out to the lobby.
    pub fn frame(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) -> Option<bool> {
        self.seed(state.chargen_seeds);
        self.follow_world(state);
        self.features = state.era.unwrap_or(EraFeatures::ALL);
        if self.step != Step::Profession {
            self.blocked_view = None;
        }
        let k = p.scale;
        let (sw, sh) = p.screen;
        let (w, h) = WINDOW;
        let mut ws = kit::WindowState {
            open: true,
            pos: Some((sw - (w + 60.0) * k, (sh - h * k) / 2.0)),
            ..kit::WindowState::default()
        };
        let win = kit::window(p, ctx, &mut ws, "Character Creation", (w, h), (0.0, 0.0));
        // The model, to the left of the window, in a portrait-shaped frame.
        let room = (win.rect.x - 80.0 * k).max(0.0);
        let (ph, pw) = (sh * 0.8, (sh * 0.8 * 0.6).min(room));
        let preview = Rect::new(40.0 * k + (room - pw) / 2.0, sh * 0.1, pw, ph);
        self.preview = Some(preview);
        self.turn(p, ctx, preview);
        if win.closed {
            return Some(false);
        }
        let body = win.body;
        // The steps down the left of the window.
        let steps = self.steps();
        if !steps.contains(&self.step) {
            self.step = Step::Heritage;
        }
        let list = Rect::new(body.x, body.y, 150.0 * k, body.h - 50.0 * k);
        let row_h = 30.0 * k;
        let item = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        for (i, s) in steps.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(list.x, list.y + row_h * i as f32, list.w, row_h);
            crate::ui::pregame::list_highlight(p, r, *s == self.step);
            p.text_in(&item, r.offset(10.0 * k, 0.0), Align::Left, s.label());
            if !self.waiting && ctx.over(&r) && ctx.input.clicked(&r) {
                self.step = *s;
            }
        }
        let page = Rect::new(
            list.right() + 16.0 * k,
            body.y,
            body.right() - list.right() - 16.0 * k,
            body.h - 50.0 * k,
        );
        if !self.waiting {
            match self.step {
                Step::Heritage => self.heritage_page(p, ctx, page),
                Step::Sex => self.sex_page(p, ctx, page),
                Step::Appearance => self.appearance_page(p, ctx, page),
                Step::Attire => {
                    self.attire_seen = true;
                    self.attire_page(p, ctx, page);
                }
                Step::Profession => self.profession_page(p, ctx, page),
                Step::Attributes => self.attributes_page(p, ctx, page),
                Step::Skills => self.skills_page(p, ctx, page),
                Step::Town => self.town_page(p, ctx, page, state),
                Step::Name => self.name_page(p, ctx, page),
            }
        }
        // The foot: what the window is waiting for, Back and Next or Create.
        let foot = Rect::new(body.x, body.bottom() - 40.0 * k, body.w, 36.0 * k);
        if let Some(s) = &self.status {
            let note = TextStyle::new(Family::Body, 13.0, 0xFFFF_D080).edge(0xFF00_0000);
            p.text_in(&note, foot, Align::Left, s);
        }
        let at = steps.iter().position(|s| *s == self.step).unwrap_or(0);
        let bw = 130.0 * k;
        let back = Rect::new(foot.right() - 2.0 * bw - 10.0 * k, foot.y, bw, foot.h);
        let next = Rect::new(foot.right() - bw, foot.y, bw, foot.h);
        // The pad's cancel steps back, as this button does.
        ctx.input.nav.cancel(back);
        if kit::button(
            p,
            ctx,
            back,
            if at == 0 { "Cancel" } else { "Back" },
            !self.waiting,
        ) {
            if at == 0 {
                return Some(false);
            }
            self.step = steps[at - 1];
        }
        let last = at + 1 == steps.len();
        let label = if last { "Create" } else { "Next" };
        ctx.input.nav.home(next);
        if kit::button(
            p,
            ctx,
            next,
            label,
            !self.waiting && (!last || self.can_create()),
        ) {
            if last {
                self.create(state, out);
            } else {
                self.step = steps[at + 1];
            }
        }
        if self.confirm_unspent {
            match crate::ui::pregame::message_box(
                p,
                ctx,
                "Character Creation",
                "Create this character with unspent attribute credits?",
                &["Create", "Cancel"],
            ) {
                Some(0) => {
                    self.confirm_unspent = false;
                    self.after_attribute_credits(state, out);
                }
                Some(_) => self.confirm_unspent = false,
                None => {}
            }
        }
        if self.confirm_lost_skills {
            match crate::ui::pregame::message_box(
                p,
                ctx,
                "Character Creation",
                pyreal_client_contract::era::LOST_SKILL_CREDITS_WARNING,
                &["Create", "Cancel"],
            ) {
                Some(0) => {
                    self.confirm_lost_skills = false;
                    self.send(state, out);
                }
                Some(_) => self.confirm_lost_skills = false,
                None => {}
            }
        }
        None
    }

    /// Whether the character can be sent: it has a name.
    fn can_create(&self) -> bool {
        !self.name.trim().is_empty()
    }

    /// Make the character named `name` as a scripted run does: the first heritage and its first
    /// town (the two that need no expansion), the rest as the wizard starts them, sent at once,
    /// unspent credits and all.
    pub fn create_now(&mut self, name: &str, state: &GameState, out: &mut Outcome) {
        self.follow_world(state);
        if let Some(k) = self.heritage_keys().first().copied() {
            self.state.choose_heritage(&self.tables, k);
        }
        if let Some(a) = self
            .heritage()
            .and_then(|h| h.primary_start_areas.first().copied())
        {
            self.state.set_start_area(a);
        }
        name.clone_into(&mut self.name);
        self.send(state, out);
    }

    /// Create: asked about unspent credits first, as the game asks.
    fn create(&mut self, state: &GameState, out: &mut Outcome) {
        if self.state.remaining_atrb_credits > 0 {
            self.confirm_unspent = true;
            return;
        }
        self.after_attribute_credits(state, out);
    }

    /// Past the attribute credits: asked about the skill credits on a world that loses them.
    fn after_attribute_credits(&mut self, state: &GameState, out: &mut Outcome) {
        if state.era.is_some_and(|f| {
            pyreal_client_contract::era::loses_skill_credits(f, self.state.remaining_skill_credits)
        }) {
            self.confirm_lost_skills = true;
            return;
        }
        self.send(state, out);
    }

    /// Send the character, in the first free slot of the account.
    fn send(&mut self, state: &GameState, out: &mut Outcome) {
        if !self.state.set_name(self.name.trim()) {
            self.status = Some("That name is unusable.".into());
            return;
        }
        let Some(slot) = state.free_slot else {
            self.status = Some("All character slots are full.".into());
            return;
        };
        self.state.prepare_summary(&self.tables);
        self.state.set_slot(slot);
        out.requests
            .push(UiRequest::CharGenAction(CharGenAction::SendCharGenResult(
                Box::new(self.state.result_for_server(&self.tables.chargen)),
            )));
        self.sent_name = Some(self.name.trim().to_owned());
        self.waiting = true;
        self.status = Some("Creating the character...".into());
    }

    fn heading(p: &mut Painter<'_>, ctx: &Ctx<'_>, r: Rect, text: &str) -> f32 {
        let k = p.scale;
        let style = TextStyle::new(Family::Heading, 23.0, ctx.colours.heading()).edge(0xFF00_0000);
        p.text(&style, r.x, r.y, text);
        r.y + 34.0 * k
    }

    /// Wrapped body text; the y below its last line.
    fn paragraph(p: &mut Painter<'_>, ctx: &Ctx<'_>, x: f32, y: f32, w: f32, text: &str) -> f32 {
        let style = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let lh = p.line_height(&style);
        let mut ly = y;
        let lines: Vec<String> = text.lines().flat_map(|l| p.wrap(&style, l, w)).collect();
        for line in lines {
            p.text(&style, x, ly, &line);
            ly += lh;
        }
        ly
    }

    /// A list of choices; the index clicked.
    fn choices(
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        names: &[String],
        at: Option<usize>,
    ) -> Option<usize> {
        let k = p.scale;
        let row_h = 28.0 * k;
        let style = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let lh = p.line_height(&style);
        let mut chosen = None;
        let mut y = r.y;
        for (i, n) in names.iter().enumerate() {
            let lines = name_lines(p, &style, n, r.w - ROW_PAD * k);
            #[allow(clippy::cast_precision_loss)]
            let row = Rect::new(r.x, y, r.w, row_h + lh * (lines.len().max(1) - 1) as f32);
            y = row.bottom();
            if row.bottom() > r.bottom() {
                break;
            }
            crate::ui::pregame::list_highlight(p, row, Some(i) == at);
            draw_lines(p, &style, row.x + 10.0 * k, row.y, row.h, &lines);
            if ctx.over(&row) && ctx.input.clicked(&row) {
                chosen = Some(i);
            }
        }
        chosen
    }

    /// A labelled row with a stepper over `count` numbered choices; the choice made.
    fn numbered(
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        row: Rect,
        label: &str,
        count: usize,
        at: i32,
    ) -> Option<i32> {
        if count == 0 {
            return None;
        }
        let (x, y, w) = (row.x, row.y, row.w);
        let k = p.scale;
        let style = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        p.text(&style, x, y + 4.0 * k, label);
        let names: Vec<String> = (1..=count).map(|n| format!("{n} of {count}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let current = usize::try_from(at).unwrap_or(0).min(count - 1);
        kit::stepper(
            p,
            ctx,
            Rect::new(x + w * 0.4, y, w * 0.6, 26.0 * k),
            &refs,
            current,
        )
        .and_then(|i| i32::try_from(i).ok())
    }

    /// A labelled shade slider, 0 to 1; the shade chosen.
    fn shade(
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        row: Rect,
        label: &str,
        value: f64,
    ) -> Option<f64> {
        let (x, y, w) = (row.x, row.y, row.w);
        let k = p.scale;
        let style = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        p.text(&style, x, y + 4.0 * k, label);
        #[allow(clippy::cast_possible_truncation)]
        let v = value.clamp(0.0, 1.0) as f32;
        kit::slider(
            p,
            ctx,
            Rect::new(x + w * 0.4, y, w * 0.6, 26.0 * k),
            v,
            0.0,
            1.0,
        )
        .map(f64::from)
    }

    fn random_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        page: pyreal_chargen::CreationRandom,
    ) {
        let k = p.scale;
        let b = Rect::new(r.right() - 110.0 * k, r.y, 110.0 * k, 28.0 * k);
        if kit::button(p, ctx, b, "Random", true) {
            self.blocked_view = None;
            self.state.randomize_page(&self.tables, page, self.tod);
        }
    }

    fn heritage_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let k = p.scale;
        let y = Self::heading(p, ctx, r, "Heritage");
        self.random_button(p, ctx, r, pyreal_chargen::CreationRandom::Heritage);
        let keys = self.heritage_keys();
        let names: Vec<String> = keys
            .iter()
            .map(|k| {
                self.tables
                    .chargen
                    .heritage_groups
                    .get(k)
                    .map_or_else(String::new, |h| heritage_title(*k, &h.name))
            })
            .collect();
        let at = keys.iter().position(|k| *k == self.state.heritage_group);
        let list = Rect::new(r.x, y, r.w * 0.45, r.bottom() - y);
        if let Some(i) = Self::choices(p, ctx, list, &names, at) {
            self.state.choose_heritage(&self.tables, keys[i]);
        }
        if let Some(text) = self.heritage().and_then(|h| self.texts.get(h.description)) {
            let text = text.to_owned();
            let _ = Self::paragraph(
                p,
                ctx,
                list.right() + 16.0 * k,
                y,
                r.w * 0.55 - 16.0 * k,
                &text,
            );
        }
    }

    fn sex_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let y = Self::heading(p, ctx, r, "Sex");
        self.random_button(p, ctx, r, pyreal_chargen::CreationRandom::Sex);
        let keys = self.tables.sex_keys(self.state.heritage_group).to_vec();
        let names: Vec<String> = keys
            .iter()
            .map(|k| {
                self.heritage()
                    .and_then(|h| h.sexes.get(k))
                    .map_or_else(String::new, |s| s.name.clone())
            })
            .collect();
        let at = keys.iter().position(|k| *k == self.state.gender);
        if let Some(i) = Self::choices(
            p,
            ctx,
            Rect::new(r.x, y, r.w * 0.45, r.bottom() - y),
            &names,
            at,
        ) {
            self.state.choose_gender(&self.tables, keys[i]);
        }
    }

    fn appearance_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let k = p.scale;
        let mut y = Self::heading(p, ctx, r, "Appearance");
        self.random_button(p, ctx, r, pyreal_chargen::CreationRandom::Appearance);
        let Some(sex) = self.sex().cloned() else {
            return;
        };
        let step = 34.0 * k;
        let s = &mut self.state;
        if let Some(v) = Self::numbered(
            p,
            ctx,
            Rect::new(r.x, y, r.w, 26.0 * k),
            "Eyes",
            sex.eye_strips.len(),
            s.eyes_strip,
        ) {
            s.eyes_strip = v;
        }
        y += step;
        if let Some(v) = Self::numbered(
            p,
            ctx,
            Rect::new(r.x, y, r.w, 26.0 * k),
            "Nose",
            sex.nose_strips.len(),
            s.nose_strip,
        ) {
            s.nose_strip = v;
        }
        y += step;
        if let Some(v) = Self::numbered(
            p,
            ctx,
            Rect::new(r.x, y, r.w, 26.0 * k),
            "Mouth",
            sex.mouth_strips.len(),
            s.mouth_strip,
        ) {
            s.mouth_strip = v;
        }
        y += step;
        if let Some(v) = Self::numbered(
            p,
            ctx,
            Rect::new(r.x, y, r.w, 26.0 * k),
            "Hair style",
            sex.hair_styles.len(),
            s.hair_style,
        ) {
            s.set_hair_style(v);
        }
        y += step;
        if let Some(v) = Self::numbered(
            p,
            ctx,
            Rect::new(r.x, y, r.w, 26.0 * k),
            "Hair color",
            sex.hair_colors.len(),
            s.hair_color,
        ) {
            s.set_hair_color(v);
        }
        y += step;
        if let Some(v) = Self::shade(
            p,
            ctx,
            Rect::new(r.x, y, r.w, 26.0 * k),
            "Hair shade",
            s.hair_shade,
        ) {
            s.set_hair_shade(v);
        }
        y += step;
        if let Some(v) = Self::numbered(
            p,
            ctx,
            Rect::new(r.x, y, r.w, 26.0 * k),
            "Eye color",
            sex.eye_colors.len(),
            s.eye_color,
        ) {
            s.set_eye_color(v);
        }
        y += step;
        if let Some(v) = Self::shade(
            p,
            ctx,
            Rect::new(r.x, y, r.w, 26.0 * k),
            "Skin",
            s.skin_shade,
        ) {
            s.set_skin_shade(v);
        }
    }

    fn attire_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let k = p.scale;
        let mut y = Self::heading(p, ctx, r, "Attire");
        self.random_button(p, ctx, r, pyreal_chargen::CreationRandom::Clothing);
        let Some(sex) = self.sex().cloned() else {
            return;
        };
        self.state.prepare_clothing(&self.tables);
        let cg = &self.tables.chargen;
        let style = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let parts: [(&str, &[pyreal_assets::tables::GearItem]); 4] = [
            ("Headgear", &sex.headgear),
            ("Shirt", &sex.shirts),
            ("Trousers", &sex.pants),
            ("Footwear", &sex.footwear),
        ];
        for (part, (label, items)) in parts.into_iter().enumerate() {
            if items.is_empty() {
                continue;
            }
            let s = &mut self.state;
            let (style_at, colour_at, colours, shade) = match part {
                0 => (
                    s.headgear_style,
                    s.headgear_color,
                    s.num_headgear_colors,
                    s.headgear_shade,
                ),
                1 => (
                    s.shirt_style,
                    s.shirt_color,
                    s.num_shirt_colors,
                    s.shirt_shade,
                ),
                2 => (
                    s.trousers_style,
                    s.trousers_color,
                    s.num_trousers_colors,
                    s.trousers_shade,
                ),
                _ => (
                    s.footwear_style,
                    s.footwear_color,
                    s.num_footwear_colors,
                    s.footwear_shade,
                ),
            };
            p.text(
                &style.colour(ctx.colours.heading()),
                r.x,
                y + 4.0 * k,
                label,
            );
            y += 30.0 * k;
            let names = style_names(part, items);
            let at = style_row(part, style_at).min(names.len() - 1);
            p.text(&style, r.x, y + 4.0 * k, "Style");
            if let Some(i) = kit::stepper(
                p,
                ctx,
                Rect::new(r.x + r.w * 0.4, y, r.w * 0.6, 26.0 * k),
                &names,
                at,
            ) {
                let i = row_style(part, i);
                match part {
                    0 => s.set_headgear_style(cg, i),
                    1 => s.set_shirt_style(cg, i),
                    2 => s.set_trousers_style(cg, i),
                    _ => s.set_footwear_style(cg, i),
                }
            }
            y += 30.0 * k;
            let count = usize::try_from(colours).unwrap_or(0);
            if let Some(v) = Self::numbered(
                p,
                ctx,
                Rect::new(r.x, y, r.w, 26.0 * k),
                "Color",
                count,
                colour_at,
            ) {
                match part {
                    0 => s.headgear_color = v,
                    1 => s.shirt_color = v,
                    2 => s.trousers_color = v,
                    _ => s.footwear_color = v,
                }
            }
            y += 30.0 * k;
            if let Some(v) = Self::shade(p, ctx, Rect::new(r.x, y, r.w, 26.0 * k), "Shade", shade) {
                match part {
                    0 => s.headgear_shade = v,
                    1 => s.shirt_shade = v,
                    2 => s.trousers_shade = v,
                    _ => s.footwear_shade = v,
                }
            }
            y += 36.0 * k;
        }
    }

    /// Choose the world's preset `id` on the Profession page, as a click on its row does. `false`
    /// when the world offers none by that id.
    pub fn show_preset(&mut self, id: &str) -> bool {
        let Some(p) = presets::presets(self.era).iter().find(|p| p.id == id) else {
            return false;
        };
        self.choose_profession(Profession::Preset(p));
        true
    }

    /// The row the character's choices come from: template 0 (the world's Adventurer) is Custom.
    fn current_profession(&self) -> Profession {
        if let Some(p) = self.state.preset {
            return Profession::Preset(p);
        }
        match usize::try_from(self.state.template) {
            Ok(i) if i > 0 => Profession::World(i),
            _ => Profession::Custom,
        }
    }

    /// The row the Profession page describes.
    fn shown_profession(&self) -> Profession {
        self.blocked_view
            .map_or_else(|| self.current_profession(), Profession::Preset)
    }

    /// The world's presets it can hold, each with its fit for the heritage chosen.
    fn presets(&self) -> Vec<(&'static Preset, Fit)> {
        presets::presets(self.era)
            .iter()
            .map(|p| {
                let fit = p.fit(&self.tables, self.state.heritage_group, self.features);
                (p, fit)
            })
            .filter(|(_, f)| *f != Fit::Unusable)
            .collect()
    }

    /// The heritages' names, joined as a choice: "Gharu'ndim or Sho".
    fn heritage_names(&self, keys: &[u32]) -> String {
        let names: Vec<String> = keys
            .iter()
            .filter_map(|k| {
                let h = self.tables.chargen.heritage_groups.get(k)?;
                Some(heritage_title(*k, &h.name))
            })
            .collect();
        match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            _ => names.join(""),
        }
    }

    /// The world's rule on skill credits, as the Profession page states it.
    fn era_rule(&self) -> String {
        let f = self.features;
        let mut rule = match (f.creation_credit_carry_over, f.skill_alteration) {
            (true, true) => "Skill credits you leave unspent are kept for later.".to_owned(),
            (true, false) => "You keep unspent skill credits. Skills you specialize now stay \
                              specialized permanently."
                .to_owned(),
            (false, true) => "Unspent skill credits are lost on this server.".to_owned(),
            (false, false) => "Unspent skill credits are lost on this server. Specializations \
                               selected now are permanent."
                .to_owned(),
        };
        if self.era == EraId::Eor {
            rule.push_str(" Every heritage starts with Arcane Lore trained.");
        }
        rule
    }

    fn profession_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let k = p.scale;
        let mut y = Self::heading(p, ctx, r, "Profession");
        self.random_button(p, ctx, r, pyreal_chargen::CreationRandom::Template);
        if self.heritage().is_none() {
            return;
        }
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let lh = p.line_height(&small);
        for line in p.wrap(&small, &self.era_rule(), r.w) {
            p.text(&small, r.x, y, &line);
            y += lh;
        }
        y += 6.0 * k;
        let foot = p.wrap(
            &small,
            "A profession sets your starting attributes and skills. You can adjust them on the \
             next pages.",
            r.w,
        );
        #[allow(clippy::cast_precision_loss)]
        let foot_y = r.bottom() - lh * foot.len() as f32;
        for (i, line) in foot.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            p.text(&small, r.x, foot_y + lh * i as f32, line);
        }
        let bottom = foot_y - 8.0 * k;
        let list = Rect::new(r.x, y, r.w * 0.4, bottom - y);
        let detail = Rect::new(
            list.right() + 14.0 * k,
            y,
            r.right() - list.right() - 14.0 * k,
            bottom - y,
        );
        if let Some(row) = self.profession_list(p, ctx, list) {
            self.choose_profession(row);
        }
        self.profession_detail(p, ctx, detail);
    }

    /// The Profession page's three groups.
    fn profession_lines(&self) -> Vec<ProfessionLine> {
        let mut lines = Vec::new();
        if let Some(h) = self.heritage() {
            if h.templates.len() > 1 {
                lines.push(ProfessionLine::Heading("From this world"));
                for (i, t) in h.templates.iter().enumerate().skip(1) {
                    lines.push(ProfessionLine::Row(
                        Profession::World(i),
                        t.name.clone(),
                        String::new(),
                        true,
                    ));
                }
            }
        }
        let presets = self.presets();
        if !presets.is_empty() {
            lines.push(ProfessionLine::Heading("Community Presets"));
            for (p, fit) in presets {
                let note = match &fit {
                    Fit::NeedsHeritage(keys) => self.heritage_names(keys),
                    _ => String::new(),
                };
                let usable = matches!(fit, Fit::Usable { .. });
                lines.push(ProfessionLine::Row(
                    Profession::Preset(p),
                    p.name.to_owned(),
                    note,
                    usable,
                ));
            }
        }
        lines.push(ProfessionLine::Gap);
        lines.push(ProfessionLine::Row(
            Profession::Custom,
            "Custom".to_owned(),
            String::new(),
            true,
        ));
        lines
    }

    /// The list of professions; the row clicked.
    fn profession_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        area: Rect,
    ) -> Option<Profession> {
        self.profession_area = Some(area);
        let k = p.scale;
        let (row_h, heading_h, gap_h) = (28.0 * k, 26.0 * k, 10.0 * k);
        let item = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = item.colour(ctx.colours.dim());
        let note = TextStyle::new(Family::Body, 11.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let heading =
            TextStyle::new(Family::Body, 12.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let (lh, note_h) = (p.line_height(&item), 14.0 * k);
        let lines = self.profession_lines();
        // Each row's name and note in the room its row leaves them, beside the bar if it scrolls.
        let wrap = |p: &Painter<'_>, bar: f32| {
            let w = area.w - bar - ROW_PAD * k;
            let rows: Vec<(Vec<String>, Vec<String>)> = lines
                .iter()
                .map(|l| match l {
                    ProfessionLine::Row(_, name, needs, _) => (
                        name_lines(p, &item, name, w),
                        if needs.is_empty() {
                            Vec::new()
                        } else {
                            name_lines(p, &note, &format!("Needs {needs}"), w - 8.0 * k)
                        },
                    ),
                    _ => (Vec::new(), Vec::new()),
                })
                .collect();
            rows
        };
        #[allow(clippy::cast_precision_loss)]
        let height = |l: &ProfessionLine, (name, needs): &(Vec<String>, Vec<String>)| match l {
            ProfessionLine::Heading(_) => heading_h,
            ProfessionLine::Gap => gap_h,
            ProfessionLine::Row(..) => {
                row_h + lh * (name.len().max(1) - 1) as f32 + note_h * needs.len() as f32
            }
        };
        let total = |rows: &[(Vec<String>, Vec<String>)]| -> f32 {
            lines.iter().zip(rows).map(|(l, r)| height(l, r)).sum()
        };
        let mut rows = wrap(p, 0.0);
        let mut content = total(&rows);
        let bar = if content > area.h {
            let bar = (kit::scrollbar_width(p).unwrap_or(4.0) + BAR_GAP) * k;
            rows = wrap(p, bar);
            content = total(&rows);
            bar
        } else {
            0.0
        };
        let offset = kit::scroll(p, ctx, area, content, &mut self.profession_scroll);
        let shown = self.shown_profession();
        let mut chosen = None;
        let mut y = area.y - offset;
        p.list.push_clip(area);
        for (line, wrapped) in lines.iter().zip(&rows) {
            match line {
                ProfessionLine::Heading(word) => {
                    p.text(&heading, area.x, y + 9.0 * k, word);
                    y += heading_h;
                }
                ProfessionLine::Gap => y += gap_h,
                ProfessionLine::Row(row, _, _, usable) => {
                    let (name, needs) = wrapped;
                    let r = Rect::new(area.x, y, area.w - bar, height(line, wrapped));
                    y += r.h;
                    if r.bottom() < area.y || r.y > area.bottom() {
                        continue;
                    }
                    crate::ui::pregame::list_highlight(p, r, *row == shown);
                    let style = if *usable { &item } else { &dim };
                    #[allow(clippy::cast_precision_loss)]
                    let block = row_h + lh * (name.len().max(1) - 1) as f32;
                    draw_lines(p, style, r.x + 10.0 * k, r.y, block, name);
                    for (i, l) in needs.iter().enumerate() {
                        #[allow(clippy::cast_precision_loss)]
                        let under = Rect::new(
                            r.x + 18.0 * k,
                            r.y + block - 6.0 * k + note_h * i as f32,
                            0.0,
                            note_h,
                        );
                        p.text_in(&note, under, Align::Left, l);
                    }
                    let hit = r.intersect(&area).unwrap_or(r);
                    if ctx.over(&hit) && ctx.input.clicked(&hit) {
                        chosen = Some(*row);
                    }
                }
            }
        }
        p.list.pop_clip();
        chosen
    }

    /// Choose a row: a world template or a preset applies, Custom keeps the choices made, and a
    /// preset this heritage cannot take is only shown.
    fn choose_profession(&mut self, row: Profession) {
        if row != self.shown_profession() {
            self.detail_scroll = 0.0;
        }
        self.blocked_view = None;
        match row {
            Profession::World(i) => {
                self.state
                    .choose_template(&self.tables, i32::try_from(i).unwrap_or(-1));
            }
            Profession::Custom => {
                self.state.choose_template(&self.tables, -1);
            }
            Profession::Preset(p) => {
                let fit = p.fit(&self.tables, self.state.heritage_group, self.features);
                if !matches!(fit, Fit::Usable { .. }) || !self.state.apply_preset(&self.tables, p) {
                    self.blocked_view = Some(p);
                }
            }
        }
    }

    /// What a row sets, for the heritage it would be made with: the attributes, the specialized
    /// and trained skills, and that heritage.
    fn profession_build(&self, row: Profession) -> Option<Build> {
        let heritage = self.state.heritage_group;
        match row {
            Profession::Custom => None,
            Profession::World(i) => {
                let t = self.heritage()?.templates.get(i)?;
                let trained = t
                    .normal_skills
                    .iter()
                    .copied()
                    .filter(|s| !t.primary_skills.contains(s))
                    .collect();
                Some((t.attributes, t.primary_skills.clone(), trained, heritage))
            }
            Profession::Preset(p) => {
                // A preset this heritage cannot take shows the first heritage's variant.
                let heritage = match p.fit(&self.tables, heritage, self.features) {
                    Fit::NeedsHeritage(keys) => *keys.first()?,
                    _ => heritage,
                };
                let v = p.variant(heritage)?;
                Some((
                    v.attributes,
                    v.specialized.to_vec(),
                    v.trained.to_vec(),
                    heritage,
                ))
            }
        }
    }

    fn skill_name(&self, id: u32) -> String {
        self.tables
            .skills
            .skills
            .get(&id)
            .map_or_else(String::new, |s| s.name.clone())
    }

    /// The right half of the Profession page: the row's name, what it sets and how it plays.
    #[allow(clippy::too_many_lines)]
    fn profession_detail(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, area: Rect) {
        let k = p.scale;
        let row = self.shown_profession();
        let offset = kit::scroll(p, ctx, area, self.detail_h, &mut self.detail_scroll);
        let w = area.w - (kit::scrollbar_width(p).unwrap_or(4.0) + 8.0) * k;
        let x = area.x;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let heading =
            TextStyle::new(Family::Body, 12.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let title = TextStyle::new(Family::Heading, 18.0, ctx.colours.heading()).edge(0xFF00_0000);
        let mut y = area.y - offset;
        let top = y;
        p.list.push_clip(area);
        let para = |p: &mut Painter<'_>, y: &mut f32, style: &TextStyle, s: &str, gap: f32| {
            let lh = p.line_height(style);
            for line in p.wrap(style, s, w) {
                p.text(style, x, *y, &line);
                *y += lh;
            }
            *y += gap * k;
        };
        let (name, kind, tag) = match row {
            Profession::World(i) => (
                self.heritage()
                    .and_then(|h| h.templates.get(i))
                    .map_or_else(String::new, |t| t.name.clone()),
                "From this world",
                "The world\u{2019}s own template.",
            ),
            Profession::Preset(pr) => (pr.name.to_owned(), "Community preset", pr.tag),
            Profession::Custom => (
                "Custom".to_owned(),
                "Your own",
                "Build the character from nothing.",
            ),
        };
        let th = p.line_height(&title);
        p.text_in(&small, Rect::new(x, y, w, th), Align::Right, kind);
        // The name wraps short of the kind beside it.
        let room = w - p.measure(&small, kind) - 12.0 * k;
        for line in p.wrap(&title, &name, room) {
            p.text(&title, x, y, &line);
            y += th;
        }
        y += 2.0 * k;
        para(p, &mut y, &text, tag, 8.0);
        if let Some(pr) = self.blocked_view {
            let lines = p.wrap(&text, pr.needs, w - 16.0 * k);
            let lh = p.line_height(&text);
            #[allow(clippy::cast_precision_loss)]
            let bh = lh * lines.len() as f32 + 12.0 * k;
            p.outline(Rect::new(x, y, w, bh), k.max(1.0), 0xFF6B_5230);
            for (i, line) in lines.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                p.text(&text, x + 8.0 * k, y + 6.0 * k + lh * i as f32, line);
            }
            y += bh + 8.0 * k;
        }
        if row == Profession::Custom {
            para(
                p,
                &mut y,
                &text,
                "Choose your own attributes and skills on the next two pages. You will start with \
                 the Adventurer title.",
                8.0,
            );
        }
        if let Some((attributes, specialized, trained, heritage)) = self.profession_build(row) {
            let (cg, skills) = (&self.tables.chargen, &self.tables.skills);
            let hg = cg.heritage_groups.get(&heritage);
            let total = hg.map_or(0, |h| i32::try_from(h.skill_credits).unwrap_or(0));
            if let Some(used) = presets::credits_used(cg, skills, heritage, &specialized, &trained)
            {
                let left = total - used;
                let credits = match (left > 0, self.features.creation_credit_carry_over) {
                    (false, _) => format!("Uses {used} of {total} skill credits."),
                    (true, true) => {
                        format!("Uses {used} of {total} skill credits. The remaining {left} are available for later use.")
                    }
                    (true, false) => format!(
                        "Uses {used} of {total} skill credits. The remaining {left} will be lost."
                    ),
                };
                para(p, &mut y, &small, &credits, 6.0);
            }
            // The six attributes, two to a row, each with a bar.
            let cell = (w - 16.0 * k) / 2.0;
            let lh = p.line_height(&small);
            for (i, ((_, label), value)) in ATTRIBUTES.iter().zip(attributes).enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let cx = x + (cell + 16.0 * k) * (i % 2) as f32;
                #[allow(clippy::cast_precision_loss)]
                let cy = y + (lh + 10.0 * k) * (i / 2) as f32;
                p.text(&small, cx, cy, label);
                p.text_in(
                    &text,
                    Rect::new(cx, cy, cell, lh),
                    Align::Right,
                    &value.to_string(),
                );
                let bar = Rect::new(cx, cy + lh + 2.0 * k, cell, 3.0 * k);
                p.fill(bar, 0x40D6_AA60);
                #[allow(clippy::cast_precision_loss)]
                p.fill(
                    Rect::new(bar.x, bar.y, bar.w * value as f32 / 100.0, bar.h),
                    0xFFD6_AA60,
                );
            }
            y += (lh + 10.0 * k) * 3.0 + 4.0 * k;
            // The skills it sets, with what each starts at.
            let lh = p.line_height(&text);
            for (ids, level, word, colour) in [
                (
                    &specialized,
                    SkillAdvancementClass::Specialized,
                    "Specialized",
                    SPECIALIZED,
                ),
                (&trained, SkillAdvancementClass::Trained, "Trained", TRAINED),
            ] {
                for id in ids.iter() {
                    let value = presets::start_value(skills, *id, level, attributes);
                    p.text(&text, x, y, &self.skill_name(*id));
                    p.text_in(
                        &text.colour(colour),
                        Rect::new(x, y, w, lh),
                        Align::Right,
                        &format!("{word} {value}"),
                    );
                    y += lh + 2.0 * k;
                }
            }
            // The heritage's own free skills the row does not list.
            let free: Vec<String> = hg
                .map(|h| {
                    h.skills
                        .iter()
                        .filter(|(id, train, _)| {
                            *train == 0 && !specialized.contains(id) && !trained.contains(id)
                        })
                        .map(|(id, _, _)| self.skill_name(*id))
                        .filter(|n| !n.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            if !free.is_empty() {
                let who = self.heritage_names(&[heritage]);
                let line = format!("Also trained free for {who}: {}.", free.join(", "));
                para(p, &mut y, &small, &line, 0.0);
            }
            y += 8.0 * k;
            let about = match row {
                Profession::World(i) => self.heritage().and_then(|h| {
                    let shown = h.template_presentation(self.state.gender, i)?;
                    self.texts.get(shown.description).map(str::to_owned)
                }),
                Profession::Preset(pr) => Some(pr.about.to_owned()),
                Profession::Custom => None,
            };
            if let Some(about) = about {
                para(p, &mut y, &text, &about, 8.0);
            }
            if let Profession::Preset(pr) = row {
                let later = pr.variant(heritage).map_or(pr.later, |v| pr.later_for(v));
                if !later.is_empty() {
                    para(p, &mut y, &heading, "As you level", 2.0);
                    for line in later {
                        para(p, &mut y, &text, line, 0.0);
                    }
                    y += 8.0 * k;
                }
                para(p, &mut y, &heading, "Heritage", 2.0);
                para(p, &mut y, &text, pr.heritage_note, 8.0);
                para(p, &mut y, &small, pr.source, 0.0);
            } else {
                para(
                    p,
                    &mut y,
                    &small,
                    "From the world\u{2019}s creation table.",
                    0.0,
                );
            }
        }
        p.list.pop_clip();
        self.detail_h = y - top + 4.0 * k;
    }

    fn attributes_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let k = p.scale;
        let mut y = Self::heading(p, ctx, r, "Attributes");
        self.random_button(p, ctx, r, pyreal_chargen::CreationRandom::Attributes);
        let style = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let left = remaining(
            self.state.remaining_atrb_credits,
            self.state.total_atrb_credits,
        );
        p.text(&style, r.x, y, &left);
        y += 26.0 * k;
        y = self.preset_banner(p, ctx, r.x, y, r.w) + 8.0 * k;
        for (attr, name) in ATTRIBUTES {
            p.text(&style, r.x, y + 4.0 * k, name);
            let v = self.state.get(attr);
            let (lo, hi) = (self.state.atrb_min, self.state.atrb_max);
            #[allow(clippy::cast_precision_loss)]
            if let Some(nv) = kit::slider(
                p,
                ctx,
                Rect::new(r.x + r.w * 0.3, y, r.w * 0.6, 26.0 * k),
                v as f32,
                lo as f32,
                hi as f32,
            ) {
                let nv = pyreal_primitives::num::to_i32(nv.round());
                self.state.set_attribute(attr, nv);
            }
            y += 34.0 * k;
        }
    }

    /// What the preset in use leads to next: the credits left and the first of its level plan.
    fn preset_next_step(&self, preset: &Preset) -> String {
        let left = self.state.remaining_skill_credits;
        let mut out = match (left, self.features.creation_credit_carry_over) {
            (..=0, _) => String::new(),
            (1, true) => "The credit left is kept. ".to_owned(),
            (1, false) => "The credit left is lost if you do not spend it. ".to_owned(),
            (n, true) => format!("The {n} credits left are kept. "),
            (n, false) => format!("The {n} credits left are lost if you do not spend them. "),
        };
        let later = preset
            .variant(self.state.heritage_group)
            .map_or(preset.later, |v| preset.later_for(v));
        if let Some(first) = later.first() {
            out.push_str(first);
        }
        out.trim_end().to_owned()
    }

    /// The banner over the Attributes and Skills pages while a preset is in use, with its next
    /// step and Restore preset; where the page goes on.
    fn preset_banner(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        x: f32,
        y: f32,
        w: f32,
    ) -> f32 {
        let Some(preset) = self.state.preset else {
            return y;
        };
        let k = p.scale;
        let changed = self.state.preset_changed();
        let title = if changed {
            format!("Changed from the {} preset", preset.name)
        } else {
            format!("Built from the {} preset", preset.name)
        };
        let head =
            TextStyle::new(Family::Body, 13.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let label = "Restore preset";
        let bw = kit::button_label_width(p, label) + 24.0 * k;
        let bh = 24.0 * k;
        let pad = 8.0 * k;
        let next = p.wrap(&small, &self.preset_next_step(preset), w - pad * 2.0);
        let lh = p.line_height(&small);
        #[allow(clippy::cast_precision_loss)]
        let h = pad + bh + 2.0 * k + lh * next.len() as f32 + pad;
        let r = Rect::new(x, y, w, h);
        p.fill(r, 0x8020_180F);
        p.outline(r, k.max(1.0), 0xFF6B_5230);
        p.text_in(
            &head,
            Rect::new(x + pad, y + pad, w - bw - pad * 3.0, bh),
            Align::Left,
            &title,
        );
        let b = Rect::new(r.right() - pad - bw, y + pad, bw, bh);
        if kit::button(p, ctx, b, label, changed) {
            self.state.apply_preset(&self.tables, preset);
        }
        for (i, line) in next.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            p.text(
                &small,
                x + pad,
                y + pad + bh + 2.0 * k + lh * i as f32,
                line,
            );
        }
        r.bottom() + 6.0 * k
    }

    /// The skills a character of this heritage can have, each with its training and
    /// specialization costs: specialized first, then trained, then untrained, each by name.
    fn skill_rows(&self) -> Vec<(u32, String, (i32, i32))> {
        let mut rows: Vec<(u32, String, (i32, i32))> = self
            .tables
            .skills
            .skills
            .iter()
            .filter(|(id, _)| {
                self.state
                    .skill_levels
                    .get(**id as usize)
                    .is_some_and(|l| *l != SkillAdvancementClass::Inactive)
            })
            .map(|(id, s)| {
                (
                    *id,
                    s.name.clone(),
                    CharGenState::skill_costs(
                        &self.tables.chargen,
                        &self.tables.skills,
                        self.state.heritage_group,
                        *id,
                    ),
                )
            })
            .collect();
        rows.sort_by_key(|(id, name, _)| (skill_rank(self.state.skill_level(*id)), name.clone()));
        rows
    }

    fn skills_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let k = p.scale;
        let mut y = Self::heading(p, ctx, r, "Skills");
        self.random_button(p, ctx, r, pyreal_chargen::CreationRandom::Skills);
        let style = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let left = remaining(
            self.state.remaining_skill_credits,
            self.state.total_skill_credits,
        );
        p.text(&style, r.x, y, &left);
        y += 26.0 * k;
        y = if self.state.preset.is_some() {
            self.preset_banner(p, ctx, r.x, y, r.w)
        } else {
            y + 4.0 * k
        };
        let rows = self.skill_rows();
        let levels: Vec<SkillAdvancementClass> = rows
            .iter()
            .map(|(id, _, _)| self.state.skill_level(*id))
            .collect();
        let lines = skill_lines(&levels);
        let row_h = 26.0 * k;
        let area = Rect::new(r.x, y, r.w, r.bottom() - y);
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * lines.len() as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.skills_scroll);
        let credits = self.state.remaining_skill_credits;
        let heading =
            TextStyle::new(Family::Body, 12.0, ctx.colours.heading()).edge(ctx.colours.edge());
        p.list.push_clip(area);
        for (i, line) in lines.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let ry = area.y + row_h * i as f32 - offset;
            if ry + row_h < area.y || ry > area.bottom() {
                continue;
            }
            let row = match line {
                SkillLine::Heading(word) => {
                    p.text(&heading, r.x, ry + 8.0 * k, word);
                    continue;
                }
                SkillLine::Skill(row) => *row,
            };
            let (id, name, (train, spec)) = &rows[row];
            let level = levels[row];
            let (word, colour) = match level {
                SkillAdvancementClass::Specialized => ("Specialized", 0xFFFF_D080),
                SkillAdvancementClass::Trained => ("Trained", 0xFF90_E0FF),
                _ => ("Untrained", ctx.colours.text()),
            };
            p.text(&style, r.x, ry + 4.0 * k, name);
            p.text(&style.colour(colour), r.x + r.w * 0.42, ry + 4.0 * k, word);
            // Each step's cost on its own button: what raising costs, what lowering returns.
            let raise = Rect::new(
                r.right() - 120.0 * k,
                ry + 2.0 * k,
                54.0 * k,
                row_h - 4.0 * k,
            );
            let lower = Rect::new(
                r.right() - 60.0 * k,
                ry + 2.0 * k,
                54.0 * k,
                row_h - 4.0 * k,
            );
            // Over the row, left of its buttons: what the skill does.
            let stop = Rect::new(r.x, ry, raise.x - 4.0 * k - r.x, row_h);
            ctx.stop(&stop);
            if ctx.input.hover(&stop) && ctx.input.hover(&area) {
                let words = self.tables.skills.skills.get(id).map(|s| &s.description);
                let lines = words.map(|d| kit::spaced(kit::paragraphs(d)));
                if let Some(lines) = lines.filter(|l| !l.is_empty()) {
                    ctx.tip(name.as_str(), lines);
                }
            }
            let steps = skill_steps(level, *train, *spec, credits);
            let up = steps.raise.map(|(to, _)| to);
            let down = steps.lower.map(|(to, _)| to);
            // A step that cannot be bought (a skill that cannot be specialized costs 999 or
            // more) shows greyed with no cost, as one the credits cannot pay for does.
            let raise_label = steps
                .raise
                .filter(|(_, cost)| *cost < UNBUYABLE)
                .map_or_else(String::new, |(_, cost)| cost.to_string());
            let lower_label = steps
                .lower
                .filter(|_| steps.lower_on)
                .map_or_else(String::new, |(_, back)| back.to_string());
            let up = up.filter(|_| steps.raise_on);
            let down = down.filter(|_| steps.lower_on);
            if kit::step_button(p, ctx, raise, true, &raise_label, up.is_some()) {
                if let Some(to) = up {
                    self.state
                        .set_skill_level(&self.tables.chargen, &self.tables.skills, *id, to);
                }
            }
            if kit::step_button(p, ctx, lower, false, &lower_label, down.is_some()) {
                if let Some(to) = down {
                    self.state
                        .set_skill_level(&self.tables.chargen, &self.tables.skills, *id, to);
                }
            }
        }
        p.list.pop_clip();
    }

    fn town_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, state: &GameState) {
        let y = Self::heading(p, ctx, r, "Starting Town");
        self.random_button(p, ctx, r, pyreal_chargen::CreationRandom::Town);
        let Some(h) = self.heritage() else {
            return;
        };
        let areas: Vec<u32> = h
            .primary_start_areas
            .iter()
            .chain(&h.secondary_start_areas)
            .copied()
            .collect();
        let names: Vec<String> = areas
            .iter()
            .map(|a| {
                self.tables
                    .chargen
                    .starter_areas
                    .get(*a as usize)
                    .map_or_else(|| format!("Town {a}"), |s| s.name.clone())
            })
            .collect();
        let at = areas.iter().position(|a| *a == self.state.start_area);
        if let Some(i) = Self::choices(
            p,
            ctx,
            Rect::new(r.x, y, r.w * 0.5, r.bottom() - y),
            &names,
            at,
        ) {
            self.state.set_start_area(areas[i]);
        }
        let _ = state;
    }

    /// The Name page's Random: a name for the heritage and sex chosen, as the world's naming help
    /// describes, that the world's taboo table does not refuse.
    pub fn random_name(&mut self) {
        let texts = Rc::clone(&self.texts);
        if let Some(name) = pyreal_chargen::names::generate_where(
            self.state.heritage_group,
            self.state.gender,
            &mut self.name_rng,
            |n| !texts.refuses_name(n),
        ) {
            self.name = name;
            self.status = None;
        }
    }

    fn name_page(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect) {
        let k = p.scale;
        let mut y = Self::heading(p, ctx, r, "Name");
        let style = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let (heritage, sex) = (self.state.heritage_group, self.state.gender);
        if let Some(help) = self
            .sex()
            .and_then(|s| self.texts.naming_help(s.naming_help, heritage, sex))
        {
            let help = help.to_owned();
            y = Self::paragraph(p, ctx, r.x, y, r.w, help.trim_end()) + 16.0 * k;
        }
        // The box a little taller than the name's face needs, with Random beside it for a
        // heritage the world's era has.
        p.text(&style, r.x, y + 7.0 * k, "Name");
        let random = pyreal_chargen::names::offered(self.era, heritage);
        let button_w = if random { 110.0 * k } else { 0.0 };
        let gap = if random { 10.0 * k } else { 0.0 };
        let box_r = Rect::new(r.x + 80.0 * k, y, r.w - 80.0 * k - button_w - gap, 34.0 * k);
        kit::text_box(p, ctx, box_r, &mut self.name, &mut self.name_focus, 1);
        let button = Rect::new(r.right() - button_w, y + 3.0 * k, button_w, 28.0 * k);
        if random && kit::button(p, ctx, button, "Random", true) {
            self.random_name();
        }
        // The name's length is the model's: at most the buffer the game keeps it in.
        if self.name.chars().count() > 32 {
            self.name = self.name.chars().take(32).collect();
        }
        y += 50.0 * k;
        // The summary of the choices.
        let summary =
            TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let heritage = self
            .heritage()
            .map(|h| heritage_title(self.state.heritage_group, &h.name))
            .unwrap_or_default();
        let sex = self.sex().map(|s| s.name.clone()).unwrap_or_default();
        let profession = self
            .heritage()
            .and_then(|h| {
                usize::try_from(self.state.template)
                    .ok()
                    .and_then(|t| h.templates.get(t))
            })
            .map_or_else(|| "Custom".to_owned(), |t| t.name.clone());
        let profession = self.state.preset.map_or(profession, |p| p.name.to_owned());
        let town = self
            .tables
            .chargen
            .starter_areas
            .get(self.state.start_area as usize)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        for line in [
            format!("{heritage} {sex}, {profession}"),
            ATTRIBUTES
                .iter()
                .map(|(a, n)| format!("{} {}", &n[..3], self.state.get(*a)))
                .collect::<Vec<_>>()
                .join("  "),
            format!("Starting in {town}"),
        ] {
            p.text(&summary, r.x, y, &line);
            y += p.line_height(&summary);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use pyreal_primitives::DataId;

    /// A world of one heritage, one sex and two towns, as a test's creation tables.
    pub(crate) fn tables() -> pyreal_chargen::CreationTables {
        use pyreal_assets::tables::*;
        use std::collections::BTreeMap;
        use std::rc::Rc;
        let desc = ObjDesc {
            version: 0x11,
            palette: None,
            subpalettes: vec![],
            texture_changes: vec![],
            anim_part_changes: vec![],
        };
        let clothes = vec![
            GearItem {
                name: "First".into(),
                clothing_table: DataId(0x10000001),
                weenie_default: 0,
            },
            GearItem {
                name: "Last".into(),
                clothing_table: DataId(0x10000002),
                weenie_default: 0,
            },
        ];
        let sex = SexCg {
            naming_help: None,
            name: "Female".into(),
            scale: 100,
            setup: DataId(0x2000001),
            sound_table: DataId(0),
            icon: 0,
            base_palette: DataId(0),
            skin_palset: DataId(0),
            physics_table: DataId(0),
            motion_table: DataId(0),
            combat_table: DataId(0),
            base_objdesc: desc.clone(),
            hair_colors: vec![],
            hair_styles: vec![],
            eye_colors: vec![],
            eye_strips: vec![],
            nose_strips: vec![],
            mouth_strips: vec![],
            headgear: clothes.clone(),
            shirts: clothes,
            pants: vec![],
            footwear: vec![],
            clothing_colors: vec![1, 2, 3, 4, 5, 6],
        };
        let heritage = HeritageGroup {
            description: None,
            name: "Aluvian".into(),
            icon: 0,
            setup: DataId(0),
            environment_setup: DataId(0),
            attribute_credits: 330,
            skill_credits: 100,
            primary_start_areas: vec![0, 1],
            secondary_start_areas: vec![],
            skills: vec![],
            templates: vec![CharGenTemplate {
                name: "Adventurer".into(),
                icon: 0,
                title: 0,
                attributes: [50; 6],
                normal_skills: vec![],
                primary_skills: vec![],
            }],
            sex_table_marker: 0,
            sex_order: vec![2],
            sexes: BTreeMap::from([(2, sex)]),
            template_presentations: BTreeMap::new(),
        };
        let skills = BTreeMap::from([
            (1, ("Unused", 0, 0, 0)),
            (7, ("First skill", 1, 4, 8)),
            (8, ("Second skill", 1, 6, 12)),
        ])
        .into_iter()
        .map(
            |(id, (name, chargen_use, trained_cost, specialized_cost))| {
                (
                    id,
                    SkillBase {
                        description: String::new(),
                        name: name.into(),
                        icon: 0,
                        trained_cost,
                        specialized_cost,
                        category: 0,
                        chargen_use,
                        min_level: 1,
                        formula: SkillFormula {
                            w: 0,
                            x: 1,
                            y: 1,
                            z: 4,
                            attr1: 1,
                            attr2: 4,
                        },
                        upper_bound: 0.0,
                        lower_bound: 0.0,
                        learn_mod: 0.0,
                    },
                )
            },
        )
        .collect();
        let clothing = (1..=2)
            .map(|n| {
                let id = DataId(0x10000000 + n);
                (
                    id,
                    pyreal_assets::motion::ClothingTable {
                        id,
                        clothing_base_buckets: 0,
                        clothing_bases: BTreeMap::new(),
                        palette_template_buckets: 1,
                        palette_templates: if n == 1 {
                            (1..=6)
                                .map(|i| {
                                    (
                                        i,
                                        pyreal_assets::motion::PaletteTemplate {
                                            icon: DataId(0),
                                            subpalette_effects: vec![
                                                pyreal_assets::motion::PaletteEffect {
                                                    ranges: vec![],
                                                    palette_set: DataId(0),
                                                },
                                            ],
                                        },
                                    )
                                })
                                .collect()
                        } else {
                            BTreeMap::new()
                        },
                    },
                )
            })
            .collect();
        pyreal_chargen::CreationTables {
            chargen: CharGen {
                help_strings: vec![],
                id: DataId(0),
                second_data_id: DataId(0),
                starter_areas: vec![
                    StarterArea {
                        name: "North".into(),
                        locations: vec![],
                    },
                    StarterArea {
                        name: "South".into(),
                        locations: vec![],
                    },
                ],
                hg_table_marker: 0,
                heritage_order: vec![1],
                heritage_groups: BTreeMap::from([(1, heritage)]),
            },
            skills: SkillTable {
                id: DataId(0),
                buckets: 0,
                skills,
            },
            clothing: Rc::new(clothing),
        }
    }

    fn creation() -> Creation {
        Creation::new(
            Rc::new(tables()),
            Rc::new(pyreal_chargen::CreationTexts::default()),
            false,
            0,
        )
    }

    fn lobby() -> GameState {
        GameState {
            free_slot: Some(2),
            ..GameState::default()
        }
    }

    #[test]
    fn a_preset_the_heritage_cannot_take_is_only_shown_and_the_adventurer_is_custom() {
        let mut c = creation();
        let before = c.state.get_char_gen_result();
        let template = c.state.template;
        c.choose_profession(Profession::Preset(&presets::LAUNCH[1]));
        assert_eq!(c.blocked_view.map(|p| p.id), Some("fourmana"));
        assert_eq!(
            c.shown_profession(),
            Profession::Preset(&presets::LAUNCH[1])
        );
        assert_eq!(c.state.get_char_gen_result(), before);
        assert_eq!(c.state.template, template);
        c.choose_profession(Profession::Custom);
        assert!(c.blocked_view.is_none());
        c.state.template = 0;
        assert_eq!(c.current_profession(), Profession::Custom);
        assert!(!c
            .profession_lines()
            .iter()
            .any(|l| matches!(l, ProfessionLine::Row(Profession::World(0), ..))));
    }

    #[test]
    fn creation_stands_whole_on_the_smallest_windows_each_interface_scale_is_offered_on() {
        let mut cases = vec![((1920.0, 1080.0), 1.0), ((2560.0, 1440.0), 1.5)];
        for step in [1.5, 2.0, 3.0] {
            let (w, h) = crate::scale::smallest_window(step);
            #[allow(clippy::cast_precision_loss)]
            let (w, h) = (w as f32, h as f32);
            cases.push(((w, h), step));
            cases.push((((h * 16.0 / 9.0).ceil(), h), step));
        }
        let pieces = crate::pieces::Pieces::built_in();
        let art = std::sync::Arc::new(crate::art::Art::new(std::sync::Arc::new(pieces)));
        for (screen, step) in cases {
            let mut ui = crate::ui::HorizonUi::new(
                std::sync::Arc::clone(&art),
                crate::options::HorizonOptions {
                    scale: Some(step),
                    ..crate::options::HorizonOptions::default()
                },
            );
            ui.screen = crate::ui::Screen::Creation;
            ui.pregame.creation = Some(creation());
            let state = GameState {
                full_screen: Some(false),
                ..lobby()
            };
            let k = ui.layout_scale(screen);
            assert!((k - step).abs() < 1e-4, "{screen:?} at {step}");
            // The wizard's window, at the right and centred down the screen.
            let window = Rect::new(
                screen.0 - (WINDOW.0 + 60.0) * k,
                (screen.1 - WINDOW.1 * k) / 2.0,
                WINDOW.0 * k,
                WINDOW.1 * k,
            );
            let mut list = crate::draw::DrawList::default();
            let mut input = crate::ui::input::InputFrame::default();
            let steps = creation().steps();
            // The Profession page also with a preset's detail, and one this heritage cannot take.
            let views = [None, Some(&presets::EOR[0]), Some(&presets::LAUNCH[1])];
            let pages = steps.iter().flat_map(|s| {
                let n = if *s == Step::Profession { 3 } else { 1 };
                views[..n].iter().map(move |v| (*s, *v))
            });
            for (page, view) in pages {
                if let Some(c) = ui.pregame.creation.as_mut() {
                    c.step = page;
                    c.blocked_view = view;
                    // The Attributes and Skills pages with a preset's banner over them.
                    c.state.preset = Some(&presets::EOR[0]);
                    c.detail_scroll = f32::MAX;
                    c.profession_scroll = f32::MAX;
                }
                for _ in 0..2 {
                    let _ = ui.frame(&mut list, screen, 1.0 / 60.0, &state, &mut input);
                    input.next_frame();
                }
                let what = format!("{screen:?} at {step}, {page:?}, {:?}", view.map(|p| p.id));
                let off: Vec<Rect> = list
                    .quads
                    .iter()
                    .filter(|q| q.turn == 0.0)
                    .filter_map(|q| q.clip.map_or(Some(q.dst), |c| q.dst.intersect(&c)))
                    .filter(|r| {
                        r.x < -0.5
                            || r.y < -0.5
                            || r.right() > screen.0 + 0.5
                            || r.bottom() > screen.1 + 0.5
                    })
                    .collect();
                assert!(off.is_empty(), "{what}: drawn off the screen: {off:?}");
                let preview = ui
                    .pregame
                    .creation
                    .as_ref()
                    .and_then(|c| c.preview)
                    .expect("the model's frame");
                assert!(
                    preview.x >= 0.0
                        && preview.y >= 0.0
                        && preview.right() <= window.x
                        && preview.bottom() <= screen.1
                        && preview.w >= 300.0 * k,
                    "{what}: the model's frame {preview:?} beside the window {window:?}"
                );
                assert!(window.x >= 0.0 && window.y >= 0.0, "{what}: {window:?}");
            }
        }
    }

    #[test]
    fn no_profession_row_reaches_the_list_s_scroll_bar_and_a_long_name_reads_whole() {
        let long = "Covenant Warrior, Two Handed, Sword and Board";
        let mut tables = tables();
        let heritage = tables.chargen.heritage_groups.get_mut(&1).expect("Aluvian");
        let template = heritage.templates[0].clone();
        heritage
            .templates
            .extend((0..20).map(|i| pyreal_assets::tables::CharGenTemplate {
                name: if i == 6 {
                    long.into()
                } else {
                    format!("Template {i}")
                },
                ..template.clone()
            }));
        let pieces = crate::pieces::Pieces::built_in();
        let art = std::sync::Arc::new(crate::art::Art::new(std::sync::Arc::new(pieces)));
        let tables = Rc::new(tables);
        for scale in [1.0, 1.5, 2.0] {
            let mut ui = crate::ui::HorizonUi::new(
                std::sync::Arc::clone(&art),
                crate::options::HorizonOptions {
                    scale: Some(scale),
                    ..crate::options::HorizonOptions::default()
                },
            );
            let mut c = Creation::new(
                Rc::clone(&tables),
                Rc::new(pyreal_chargen::CreationTexts::default()),
                false,
                0,
            );
            c.step = Step::Profession;
            c.state.template = 7;
            ui.screen = crate::ui::Screen::Creation;
            ui.pregame.creation = Some(c);
            let state = GameState {
                full_screen: Some(false),
                era_id: EraId::Eor,
                ..lobby()
            };
            let screen = (3840.0, 2160.0);
            let mut list = crate::draw::DrawList::default();
            let mut input = crate::ui::input::InputFrame::default();
            for _ in 0..2 {
                let _ = ui.frame(&mut list, screen, 1.0 / 60.0, &state, &mut input);
                input.next_frame();
            }
            let c = ui.pregame.creation.as_ref().expect("creating");
            let area = c.profession_area.expect("the Profession list");
            let k = ui.layout_scale(screen);
            let bar = art
                .piece("scroll.track-top", 1.0)
                .expect("the built-in scroll bar")
                .w
                * k;
            let rows: Vec<Rect> = list
                .quads
                .iter()
                .filter(|q| q.clip == Some(area))
                .map(|q| q.dst)
                .collect();
            assert!(!rows.is_empty(), "at {scale}: nothing drawn in the list");
            let drawn_bar = list.quads.iter().any(|q| {
                q.clip != Some(area)
                    && (q.dst.x - (area.right() - bar)).abs() < 1.0
                    && q.dst.y >= area.y - 1.0
                    && q.dst.bottom() <= area.bottom() + 1.0
            });
            assert!(
                drawn_bar,
                "at {scale}: the list scrolls, so its bar is drawn"
            );
            let over: Vec<&Rect> = rows
                .iter()
                .filter(|r| r.right() > area.right() - bar - 4.0 * k)
                .collect();
            assert!(
                over.is_empty(),
                "at {scale}: rows reach the bar at {}: {over:?}",
                area.right() - bar
            );
            // The chosen row's highlight is tall enough for the long name's two lines.
            let lines = c.profession_lines();
            assert!(lines
                .iter()
                .any(|l| matches!(l, ProfessionLine::Row(_, n, ..) if n == long)));
            let tall = rows.iter().any(|r| r.h > 40.0 * k && r.w > area.w / 4.0);
            assert!(
                tall,
                "at {scale}: the long name's row is not two lines tall"
            );
        }
    }

    #[test]
    fn the_creation_screen_has_the_switch_between_full_screen_and_a_window_at_its_top_right() {
        use pyreal_client_contract::options::names::DISPLAY_FULL_SCREEN;
        use pyreal_client_contract::view::PrefValue;
        let mut ui = crate::ui::HorizonUi::new(
            std::sync::Arc::new(crate::art::Art::empty()),
            crate::options::HorizonOptions::default(),
        );
        ui.screen = crate::ui::Screen::Creation;
        ui.pregame.creation = Some(creation());
        let state = GameState {
            full_screen: Some(true),
            ..lobby()
        };
        let screen = (1920.0, 1080.0);
        let mut list = crate::draw::DrawList::default();
        let mut input = crate::ui::input::InputFrame::default();
        let mut requests = Vec::new();
        // The switch's middle, then a press and a release there.
        input.mouse = (1920.0 - 190.0 + 75.0, 22.0 + 15.0);
        for press in [None, Some(true), Some(false)] {
            match press {
                Some(true) => {
                    input.down[0] = true;
                    input.pressed[0] = true;
                }
                Some(false) => {
                    input.down[0] = false;
                    input.released[0] = true;
                }
                None => {}
            }
            requests.extend(
                ui.frame(&mut list, screen, 1.0 / 60.0, &state, &mut input)
                    .requests,
            );
            input.next_frame();
        }
        assert_eq!(
            ui.screen,
            crate::ui::Screen::Creation,
            "still making a character"
        );
        assert!(
            requests.contains(&UiRequest::SetPreference(
                DISPLAY_FULL_SCREEN,
                PrefValue::Bool(false)
            )),
            "{requests:?}"
        );
    }

    #[test]
    fn a_named_character_goes_to_the_server_in_the_first_free_slot() {
        let mut c = creation();
        c.name = "Aurelia".into();
        let mut out = Outcome::default();
        c.send(&lobby(), &mut out);
        let sent = out.requests.iter().find_map(|r| match r {
            UiRequest::CharGenAction(CharGenAction::SendCharGenResult(r)) => Some(r.clone()),
            _ => None,
        });
        let sent = sent.expect("the character went to the server");
        assert_eq!(sent.slot, 2);
        assert_eq!(sent.name, "Aurelia");
        assert!(c.waiting);
    }

    #[test]
    fn random_fills_a_new_name_that_goes_to_the_server_as_drawn() {
        let mut c = creation();
        c.random_name();
        let first = c.name.clone();
        assert!(pyreal_chargen::names::is_valid(&first));
        c.random_name();
        assert_ne!(c.name, first, "each press draws again");
        let drawn = c.name.clone();
        let mut out = Outcome::default();
        c.send(&lobby(), &mut out);
        let sent = out.requests.iter().find_map(|r| match r {
            UiRequest::CharGenAction(CharGenAction::SendCharGenResult(r)) => Some(r.clone()),
            _ => None,
        });
        assert_eq!(sent.expect("the character went").name, drawn);
    }

    /// A 2005 world: only its skills can be trained, and a custom character goes as the template
    /// it most resembles, as servers refuse -1 and the later skills.
    #[test]
    fn a_2005_world_is_sent_only_its_skills_and_a_template() {
        let mut c = creation();
        let state = GameState {
            era_id: EraId::Infiltration,
            creation_skills: EraId::Infiltration.creation_skills(),
            ..lobby()
        };
        c.follow_world(&state);
        let t = Rc::clone(&c.tables);
        let train = SkillAdvancementClass::Trained;
        c.state.set_skill_level(&t.chargen, &t.skills, 8, train);
        c.state.set_skill_level(&t.chargen, &t.skills, 7, train);
        assert_eq!(c.state.skill_level(8), SkillAdvancementClass::Inactive);
        assert_eq!(c.state.skill_level(7), train);
        c.state.template = -1;
        c.name = "Aldric".into();
        let mut out = Outcome::default();
        c.send(&state, &mut out);
        let sent = out.requests.iter().find_map(|r| match r {
            UiRequest::CharGenAction(CharGenAction::SendCharGenResult(r)) => Some(r.clone()),
            _ => None,
        });
        let sent = sent.expect("the character went to the server");
        assert_eq!(sent.template_num, 0);
        assert_eq!(sent.skill_advancement_classes[8], 0);
        assert_eq!(sent.skill_advancement_classes[7], train as i32);
        assert_eq!(c.state.template, -1, "the page still shows Custom");
    }

    /// Dark Destiny: a 2005 world that offers skills from after 2005 beside the era's.
    #[test]
    fn a_world_s_own_skills_are_offered_in_place_of_its_era_s() {
        let mut c = creation();
        let mut state = GameState {
            era_id: EraId::Infiltration,
            creation_skills: Some(&[7, 8]),
            ..lobby()
        };
        let t = Rc::clone(&c.tables);
        let train = SkillAdvancementClass::Trained;
        c.follow_world(&state);
        c.state.set_skill_level(&t.chargen, &t.skills, 8, train);
        assert_eq!(c.state.skill_level(8), train);
        c.follow_world(&state);
        assert_eq!(c.state.skill_level(8), train, "kept from frame to frame");
        c.seed(Some((1, 1)));
        c.state.set_skill_level(&t.chargen, &t.skills, 8, train);
        assert_eq!(c.state.skill_level(8), train, "and through the seeds");
        state.creation_skills = EraId::Infiltration.creation_skills();
        c.follow_world(&state);
        assert_eq!(c.state.skill_level(8), SkillAdvancementClass::Inactive);
    }

    #[test]
    fn an_account_without_throne_of_destiny_is_offered_the_original_heritages() {
        let with_later = || {
            let mut t = tables();
            let later = t.chargen.heritage_groups[&1].clone();
            t.chargen.heritage_groups.insert(5, later);
            t.chargen.heritage_order.push(5);
            Rc::new(t)
        };
        let texts = Rc::new(pyreal_chargen::CreationTexts::default());
        let without = Creation::new(with_later(), Rc::clone(&texts), false, 0);
        let with = Creation::new(with_later(), texts, true, 0);
        assert_eq!(without.heritage_keys(), [1]);
        assert_eq!(with.heritage_keys(), [1, 5]);
    }

    #[test]
    fn a_heritage_the_worlds_era_systems_leave_out_is_not_offered() {
        let mut t = tables();
        let later = t.chargen.heritage_groups[&1].clone();
        t.chargen.heritage_groups.insert(5, later);
        t.chargen.heritage_order.push(5);
        let texts = Rc::new(pyreal_chargen::CreationTexts::default());
        let mut c = Creation::new(Rc::new(t), texts, true, 0);
        assert_eq!(c.heritage_keys(), [1, 5]);
        c.features.heritage_umbraen = false;
        assert_eq!(c.heritage_keys(), [1], "Umbraen is heritage 5");
    }

    #[test]
    fn a_scripted_character_is_the_first_heritage_in_its_first_town_and_goes_at_once() {
        let mut c = creation();
        c.state.set_start_area(1);
        let mut out = Outcome::default();
        c.create_now("Aurelia", &lobby(), &mut out);
        let sent = out
            .requests
            .iter()
            .find_map(|r| match r {
                UiRequest::CharGenAction(CharGenAction::SendCharGenResult(r)) => Some(r.clone()),
                _ => None,
            })
            .expect("the character went to the server");
        assert_eq!(sent.name, "Aurelia");
        assert_eq!((sent.heritage_group, sent.start_area), (1, 0));
        assert!(c.waiting);
    }

    #[test]
    fn an_account_with_no_free_slot_sends_nothing_and_says_so() {
        let mut c = creation();
        c.name = "Aurelia".into();
        let mut out = Outcome::default();
        c.send(&GameState::default(), &mut out);
        assert!(out.requests.is_empty());
        assert!(!c.waiting);
        assert_eq!(c.status.as_deref(), Some("All character slots are full."));
    }

    #[test]
    fn a_refusal_is_shown_in_the_game_s_words_and_the_choices_can_be_changed_again() {
        let mut c = creation();
        c.name = "Aurelia".into();
        let mut out = Outcome::default();
        c.send(&lobby(), &mut out);
        let refused = GameState {
            chargen_response: Some(3),
            chargen_response_notices: 1,
            chargen_refusal: Some("That name is reserved.".into()),
            ..lobby()
        };
        assert!(!c.follow_server(&refused, &mut out));
        assert!(!c.waiting);
        assert_eq!(c.status.as_deref(), Some("That name is reserved."));
        // The same answer read again is not a second answer.
        c.status = None;
        c.follow_server(&refused, &mut out);
        assert_eq!(c.status, None);
    }

    #[test]
    fn creating_with_skill_credits_left_asks_first_only_where_they_are_lost() {
        let features = pyreal_primitives::EraFeatures {
            creation_credit_carry_over: false,
            ..pyreal_primitives::EraFeatures::ALL
        };
        let world = GameState {
            era: Some(features),
            ..lobby()
        };
        let mut c = creation();
        c.name = "Aurelia".into();
        c.state.remaining_atrb_credits = 0;
        c.state.remaining_skill_credits = 3;
        let mut out = Outcome::default();
        c.create(&world, &mut out);
        assert!(c.confirm_lost_skills, "asked");
        assert!(out.requests.is_empty(), "before anything is sent");
        // After the attribute credits' own question it is still asked.
        c.confirm_lost_skills = false;
        c.after_attribute_credits(&world, &mut out);
        assert!(c.confirm_lost_skills);
        // A world that carries them over does not ask; nor one not yet known.
        let mut c = creation();
        c.name = "Aurelia".into();
        c.state.remaining_atrb_credits = 0;
        c.state.remaining_skill_credits = 3;
        let carries = GameState {
            era: Some(pyreal_primitives::EraFeatures::ALL),
            ..lobby()
        };
        c.create(&carries, &mut out);
        assert!(!c.confirm_lost_skills);
        assert_eq!(out.requests.len(), 1, "sent at once");
    }

    #[test]
    fn an_accepted_character_goes_into_the_world_once_the_list_names_it() {
        let mut c = creation();
        c.name = "Aurelia".into();
        let mut out = Outcome::default();
        c.send(&lobby(), &mut out);
        let mut accepted = GameState {
            chargen_response: Some(1),
            chargen_response_notices: 1,
            ..lobby()
        };
        let mut out = Outcome::default();
        assert!(!c.follow_server(&accepted, &mut out), "not listed yet");
        assert!(out.requests.is_empty());
        accepted.characters.push(crate::ui::game::CharacterEntry {
            id: pyreal_primitives::ObjectId(0x5000_0042),
            name: "+Aurelia".into(),
            delete_seconds: 0,
        });
        assert!(c.follow_server(&accepted, &mut out));
        assert_eq!(
            out.requests,
            [UiRequest::CharGenAction(CharGenAction::LogOn(
                pyreal_primitives::ObjectId(0x5000_0042)
            ))]
        );
    }

    #[test]
    fn unspent_attribute_credits_are_asked_about_before_anything_is_sent() {
        let mut c = creation();
        c.name = "Aurelia".into();
        c.state.remaining_atrb_credits = 5;
        let mut out = Outcome::default();
        c.create(&lobby(), &mut out);
        assert!(out.requests.is_empty());
        assert!(c.confirm_unspent);
    }

    #[test]
    fn the_olthoi_skip_the_face_the_clothes_and_the_profession() {
        let olthoi = pyreal_chargen::HERITAGE_OLTHOI;
        let shown: Vec<Step> = Step::ALL
            .into_iter()
            .filter(|s| s.shown_for(olthoi))
            .collect();
        assert_eq!(
            shown,
            [
                Step::Heritage,
                Step::Sex,
                Step::Attributes,
                Step::Skills,
                Step::Town,
                Step::Name
            ]
        );
        assert_eq!(Step::ALL.into_iter().filter(|s| s.shown_for(1)).count(), 9);
    }

    /// One frame of turning the model shown at (100, 100, 200, 400), with no art behind it.
    fn turn_frame(c: &mut Creation, input: &mut crate::ui::input::InputFrame) -> bool {
        let art = crate::art::Art::empty();
        let colours = crate::ui::colours::Colours::default();
        let mut list = crate::draw::DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let mut drag = None;
        let mut ctx = Ctx {
            kit: pyreal_ui_kit::widgets::Ctx {
                time: 0.0,
                dt: 1.0 / 60.0,
                input,
                colours: &colours,
                hot: false,
            },
            drag: &mut drag,
            drops: Vec::new(),
            magic: Vec::new(),
            airborne: false,
            pad_family: pyreal_input::pad::PadFamily::default(),
        };
        c.turn(&mut p, &mut ctx, Rect::new(100.0, 100.0, 200.0, 400.0));
        let hot = ctx.kit.hot;
        input.next_frame();
        hot
    }

    /// The press that begins a turn stays with the interface, so the game's camera doesn't hold the
    /// pointer: the interface says the pointer is its own before the press, not only during it.
    #[test]
    fn the_pointer_over_the_model_is_the_interfaces_before_the_press() {
        let mut c = creation();
        let mut input = crate::ui::input::InputFrame {
            mouse: (150.0, 300.0),
            ..Default::default()
        };
        assert!(turn_frame(&mut c, &mut input), "over the model");
        input.mouse = (50.0, 50.0);
        assert!(!turn_frame(&mut c, &mut input), "beside it");
    }

    #[test]
    fn the_model_stands_still_and_turns_only_while_dragged() {
        let mut c = creation();
        let mut input = crate::ui::input::InputFrame {
            mouse: (150.0, 300.0),
            ..Default::default()
        };
        for _ in 0..120 {
            turn_frame(&mut c, &mut input);
        }
        assert_eq!(
            c.turn.heading(HEADING),
            HEADING,
            "left alone, it does not turn"
        );
        input.pressed[0] = true;
        input.down[0] = true;
        turn_frame(&mut c, &mut input);
        input.down[0] = true;
        input.mouse = (200.0, 300.0);
        turn_frame(&mut c, &mut input);
        // A drag to the right turns its front to the right.
        assert!(
            (c.turn.heading(HEADING) - (HEADING - 50.0 * crate::ui::turn::DEGREES_PER_POINT)).abs()
                < 1e-3
        );
        // Let go, and moving the pointer turns it no further.
        input.down[0] = false;
        turn_frame(&mut c, &mut input);
        let held = c.turn.turned;
        input.mouse = (260.0, 300.0);
        turn_frame(&mut c, &mut input);
        assert_eq!(c.turn.turned, held);
    }

    #[test]
    fn the_skills_list_puts_specialized_then_trained_then_untrained() {
        let mut c = creation();
        let set = |c: &mut Creation, id: usize, level| c.state.skill_levels[id] = level;
        set(&mut c, 1, SkillAdvancementClass::Inactive);
        set(&mut c, 7, SkillAdvancementClass::Untrained);
        set(&mut c, 8, SkillAdvancementClass::Specialized);
        let order = |c: &Creation| c.skill_rows().iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(order(&c), [8, 7]);
        set(&mut c, 7, SkillAdvancementClass::Trained);
        set(&mut c, 8, SkillAdvancementClass::Untrained);
        assert_eq!(order(&c), [7, 8]);
    }

    #[test]
    fn the_budgets_read_what_remains_of_the_whole() {
        assert_eq!(remaining(12, 330), "Remaining: 12 / 330");
    }

    #[test]
    fn a_hat_may_be_left_off_and_the_rest_of_the_clothes_may_not() {
        let gear = |name: &str| pyreal_assets::tables::GearItem {
            name: name.into(),
            clothing_table: pyreal_primitives::DataId(0),
            weenie_default: 0,
        };
        let items = [gear("Cap"), gear("Hood")];
        assert_eq!(style_names(0, &items), ["None", "Cap", "Hood"]);
        assert_eq!(style_names(1, &items), ["Cap", "Hood"]);
        // No hat is the first row, and the first row chooses no hat.
        assert_eq!(style_row(0, -1), 0);
        assert_eq!(row_style(0, 0), -1);
        assert_eq!(row_style(0, 2), 1);
        assert_eq!(style_row(1, 1), 1);
        assert_eq!(row_style(1, 1), 1);
    }

    #[test]
    fn a_skill_that_cannot_be_specialized_offers_no_step_up_and_shows_no_999() {
        use SkillAdvancementClass as L;
        let steps = skill_steps(L::Trained, 6, 6 + UNBUYABLE, 5000);
        assert!(!steps.raise_on, "999 or more cannot be bought");
        assert!(steps.lower_on);
        let steps = skill_steps(L::Trained, 6, 12, 50);
        assert!(steps.raise_on);
        assert_eq!(steps.raise, Some((L::Specialized, 6)));
        assert!(
            !skill_steps(L::Untrained, 8, 16, 4).raise_on,
            "more than the credits left"
        );
        assert!(
            !skill_steps(L::Trained, 0, 4, 50).lower_on,
            "granted by the heritage"
        );
    }

    #[test]
    fn the_skills_list_has_a_heading_over_each_group() {
        use SkillAdvancementClass as L;
        let lines = skill_lines(&[L::Specialized, L::Trained, L::Trained, L::Untrained]);
        assert_eq!(
            lines,
            [
                SkillLine::Heading("Specialized"),
                SkillLine::Skill(0),
                SkillLine::Heading("Trained"),
                SkillLine::Skill(1),
                SkillLine::Skill(2),
                SkillLine::Heading("Untrained"),
                SkillLine::Skill(3),
            ]
        );
        assert_eq!(
            skill_lines(&[L::Untrained]),
            [SkillLine::Heading("Untrained"), SkillLine::Skill(0)],
            "a group with no skills has no heading"
        );
    }

    #[test]
    fn the_model_is_unclothed_until_the_clothes_are_come_to() {
        let mut c = creation();
        assert!(!c.dressed(), "the body is chosen unclothed");
        c.step = Step::Appearance;
        assert!(!c.dressed());
        c.step = Step::Profession;
        assert!(c.dressed(), "a step after the clothes shows them");
        c.step = Step::Sex;
        assert!(!c.dressed(), "the clothes not yet seen");
        c.attire_seen = true;
        assert!(c.dressed(), "once seen, worn on every step");
    }

    #[test]
    fn the_model_is_shown_close_while_the_face_is_chosen() {
        let mut c = creation();
        assert!(!c.close_up());
        c.step = Step::Appearance;
        assert!(c.close_up());
        c.step = Step::Attire;
        assert!(!c.close_up());
    }

    #[test]
    fn the_first_character_is_rolled_from_the_client_s_start_up_seeds() {
        let next = |c: &Creation| c.state.rng.crt.clone().next_u16();
        let unseeded = creation();
        let mut c = creation();
        c.seed(Some((7, 99)));
        let mut reference = CharGenState::with_policy(CreationPolicy::Modern);
        reference.rng = pyreal_chargen::CharGenRng::new(7, 99);
        reference.begin_creation(&c.tables, CreationEntry::Normal, false);
        assert_eq!(next(&c), reference.rng.crt.clone().next_u16());
        assert_ne!(next(&c), next(&unseeded), "the seeds took");
        // Once only: the player's choices are not rolled over again.
        let before = next(&c);
        c.seed(Some((8, 100)));
        assert_eq!(next(&c), before);
    }

    /// The Skills page's rows say what each skill does, left of their buttons; a skill without a
    /// text shows no tooltip.
    #[test]
    fn a_skill_s_row_says_what_the_skill_does() {
        let mut tables = tables();
        tables
            .skills
            .skills
            .get_mut(&7)
            .expect("a skill")
            .description = "What the first does.".into();
        let pieces = crate::pieces::Pieces::built_in();
        let art = crate::art::Art::new(std::sync::Arc::new(pieces));
        let mut ui = crate::ui::HorizonUi::new(std::sync::Arc::new(art), Default::default());
        ui.screen = crate::ui::Screen::Creation;
        let mut c = Creation::new(
            Rc::new(tables),
            Rc::new(pyreal_chargen::CreationTexts::default()),
            false,
            0,
        );
        c.step = Step::Skills;
        let rows: Vec<u32> = c.skill_rows().iter().map(|r| r.0).collect();
        assert!(rows.contains(&7) && rows.contains(&8), "{rows:?}");
        ui.pregame.creation = Some(c);
        let (state, screen) = (lobby(), (1920.0, 1080.0));
        let mut list = crate::draw::DrawList::default();
        let mut input = crate::ui::input::InputFrame::default();
        let _ = ui.frame(&mut list, screen, 1.0 / 60.0, &state, &mut input);
        input.next_frame();
        // The rows are the page's only stops this wide.
        let mut stops: Vec<Rect> = input.nav.last.targets.iter().map(|t| t.rect).collect();
        stops.retain(|r| r.w > 250.0 && r.h < 30.0);
        stops.sort_by(|a, b| a.y.total_cmp(&b.y));
        assert_eq!(stops.len(), rows.len(), "{stops:?}");
        for (id, r) in rows.iter().zip(stops) {
            input.mouse = (r.x + 20.0, r.y + r.h / 2.0);
            let _ = ui.frame(&mut list, screen, 1.0 / 60.0, &state, &mut input);
            input.next_frame();
            // A tooltip's ground is the last, over the page's letters.
            let tip = list.backdrops.last().is_some_and(|(g, _)| {
                (g.x - input.mouse.0 - 18.0).abs() < 1.0 && (g.y - input.mouse.1 - 18.0).abs() < 1.0
            });
            assert_eq!(tip, *id == 7, "skill {id}");
        }
    }

    /// The Attributes page's sliders, dragged and pressed as the mouse and the pad do: with no
    /// credits left a raise goes nowhere and no other attribute moves.
    #[test]
    fn the_attribute_sliders_stop_at_the_unassigned_credits() {
        use pyreal_ui_kit::nav::Kind;
        let mut ui = crate::ui::HorizonUi::new(
            std::sync::Arc::new(crate::art::Art::empty()),
            crate::options::HorizonOptions::default(),
        );
        ui.screen = crate::ui::Screen::Creation;
        let mut c = creation();
        c.step = Step::Attributes;
        c.state.total_atrb_credits = 330;
        for (a, _) in ATTRIBUTES {
            c.state.write_attribute(a, 55);
        }
        assert_eq!(c.state.remaining_atrb_credits, 0);
        ui.pregame.creation = Some(c);
        let state = lobby();
        let screen = (1920.0, 1080.0);
        let mut list = crate::draw::DrawList::default();
        let mut input = crate::ui::input::InputFrame::default();
        let mut frame = |ui: &mut crate::ui::HorizonUi,
                         input: &mut crate::ui::input::InputFrame| {
            let _ = ui.frame(&mut list, screen, 1.0 / 60.0, &state, input);
            input.next_frame();
        };
        frame(&mut ui, &mut input);
        frame(&mut ui, &mut input);
        let mut sliders: Vec<_> = input
            .nav
            .last
            .targets
            .iter()
            .filter(|t| matches!(t.kind, Kind::Slider { .. }))
            .copied()
            .collect();
        sliders.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
        assert_eq!(sliders.len(), 6, "one slider per attribute");
        let ends = |i: usize| {
            let Kind::Slider { x0, x1, .. } = sliders[i].kind else {
                unreachable!()
            };
            (x0, x1, sliders[i].centre().1)
        };
        // Press on a slider at `from`, drag to `to`, let go.
        let mut drag = |ui: &mut crate::ui::HorizonUi, i: usize, from: f32, to: f32| {
            let (x0, x1, y) = ends(i);
            input.mouse = (x0 + (x1 - x0) * from, y);
            input.down[0] = true;
            input.pressed[0] = true;
            frame(ui, &mut input);
            input.mouse = (x0 + (x1 - x0) * to, y);
            frame(ui, &mut input);
            input.down[0] = false;
            input.released[0] = true;
            frame(ui, &mut input);
        };
        let values = |ui: &crate::ui::HorizonUi| {
            let c = ui.pregame.creation.as_ref().expect("still creating");
            ATTRIBUTES.map(|(a, _)| c.state.get(a))
        };
        // Strength dragged from its knob to the far end, then Self pressed at its far end.
        drag(&mut ui, 0, 0.5, 1.2);
        assert_eq!(values(&ui), [55; 6], "the drag stopped at the wall");
        drag(&mut ui, 5, 1.0, 1.0);
        assert_eq!(values(&ui), [55; 6], "the press stopped at the wall");
        // Self lowered to the floor frees 45, and Strength takes exactly those.
        drag(&mut ui, 5, 0.5, -0.2);
        assert_eq!(values(&ui), [55, 55, 55, 55, 55, 10]);
        drag(&mut ui, 0, 0.5, 1.0);
        assert_eq!(values(&ui), [100, 55, 55, 55, 55, 10]);
    }
}
