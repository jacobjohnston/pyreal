//! Command Buttons, a window in RynthSuite's look: buttons, each a label, a colour and one chat
//! line, kept in three lists (this character, every character on this world, every character) in small text
//! files in the settings folder. A click sends its line once, as if typed; nothing repeats and no
//! world permission is needed. A later Repeat Every on a button would sit behind the `macros` key.
//!
//! A button can also stand in a shortcut bar slot. The server keeps only items there, so the
//! character's file keeps which slots hold which buttons, and the runtime is told to leave those
//! slots out when it looks for an empty one. An item the server puts in such a slot wins it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use pyreal_primitives::ObjectId;

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_ui_kit::input::vk;

use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Painter, TextStyle};

/// The label and line boxes of the edit view: the row's number is added to each.
pub const LABEL_FIELD: u32 = 0x0C4A_7400;
pub const LINE_FIELD: u32 = 0x0C4A_7500;

/// The most characters a label and a line hold.
const LABEL_MOST: usize = 32;
const LINE_MOST: usize = 240;

/// Which characters a button shows for, in the order the window shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    Character,
    World,
    Everyone,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Character, Self::World, Self::Everyone];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Character => "This Character",
            Self::World => "This World",
            Self::Everyone => "Every Character",
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// The shortcut bar slots a button can stand in: those of all its rows, shown or not.
pub const BAR_SLOTS: u32 = 36;

/// The colours a button's tile can have, by name.
pub const PALETTE: [(&str, u32); 16] = [
    ("Red", 0xFFA0_3024),
    ("Rust", 0xFFB0_5A20),
    ("Amber", 0xFFB0_8418),
    ("Olive", 0xFF74_7420),
    ("Green", 0xFF3C_7A30),
    ("Teal", 0xFF1F_7A6E),
    ("Sky", 0xFF2A_6FA8),
    ("Blue", 0xFF2E_4A9E),
    ("Violet", 0xFF5E_3C9E),
    ("Plum", 0xFF85_2F7A),
    ("Rose", 0xFFA8_3A5E),
    ("Brown", 0xFF6B_4A2E),
    ("Slate", 0xFF4A_5662),
    ("Stone", 0xFF7A_7468),
    ("Charcoal", 0xFF2C_2C2C),
    ("Gold", 0xFF9A_7A2A),
];

/// One button: what it says, its tile's colour (`0` for the one its id picks), the chat line it
/// sends, and the id the shortcut bar knows it by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandButton {
    pub label: String,
    pub line: String,
    pub colour: u32,
    pub id: u32,
    /// Its line is sent only after the player says so (RynthAi's Ask).
    pub ask: bool,
}

impl CommandButton {
    #[must_use]
    pub fn new(label: &str, line: &str) -> Self {
        Self {
            label: label.to_owned(),
            line: line.to_owned(),
            ..Self::default()
        }
    }

    /// This button with a tile of `colour`.
    #[must_use]
    pub const fn with_colour(mut self, colour: u32) -> Self {
        self.colour = colour;
        self
    }

    /// Its tile's colour: its own, or one of the palette its id picks.
    #[must_use]
    pub fn tile_colour(&self) -> u32 {
        if self.colour == 0 {
            PALETTE[self.id as usize % PALETTE.len()].1
        } else {
            self.colour
        }
    }

    /// The letter on its tile: the first letter or digit of what it shows.
    #[must_use]
    pub fn letter(&self) -> char {
        self.shown()
            .chars()
            .find(char::is_ascii_alphanumeric)
            .map_or('?', |c| c.to_ascii_uppercase())
    }

    /// What the button shows: its label, or its line while it has none.
    #[must_use]
    pub fn shown(&self) -> &str {
        if self.label.trim().is_empty() {
            self.line.trim()
        } else {
            self.label.trim()
        }
    }
}

/// The three lists and the files they are kept in.
#[derive(Debug, Default)]
pub struct CommandButtons {
    lists: [Vec<CommandButton>; 3],
    paths: [Option<PathBuf>; 3],
    loaded_for: Option<String>,
    /// The shortcut bar slots holding a button, by the button's id.
    bar: BTreeMap<u32, u32>,
    /// Slots given to a button whose item shortcut the server has yet to drop.
    displacing: HashMap<u32, ObjectId>,
    /// The ids of the character's equipment sets, which stand in bar slots as buttons do.
    sets: Vec<u32>,
}

/// The files, in the settings folder, the lists are kept in: by world address and character
/// name, by world address, and one for every character.
#[must_use]
pub fn file_names(address: &str, name: &str) -> [String; 3] {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    [
        format!("horizon-buttons-{}-{}.txt", safe(address), safe(name)),
        format!("horizon-buttons-{}.txt", safe(address)),
        "horizon-buttons.txt".to_owned(),
    ]
}

/// A label or line as a file line holds it: no tabs or line breaks.
fn flat(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ")
}

/// What a file holds.
#[derive(Debug, Default, PartialEq)]
pub struct ButtonsFile {
    pub buttons: Vec<CommandButton>,
    /// The shortcut bar slots holding a button, by its id: the character's file only.
    pub bar: BTreeMap<u32, u32>,
}

/// A number kept in hexadecimal, with or without `0x`.
fn hex(field: Option<&str>) -> u32 {
    field
        .map(|v| v.trim().trim_start_matches("0x"))
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .unwrap_or(0)
}

/// A colour kept as `#RRGGBB`; anything else is the default.
fn colour(field: Option<&str>) -> u32 {
    field
        .and_then(|v| v.trim().strip_prefix('#'))
        .filter(|v| v.len() == 6)
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .map_or(0, |rgb| 0xFF00_0000 | rgb)
}

/// A file's text: `button label line colour id` a line, tab-separated, the colour as `#RRGGBB`
/// (empty for the default), the id in hexadecimal and `ask` for one that asks first; and for a character a `slot n id` for each
/// bar slot holding a button. A field after those is passed over, and so is a line it cannot read,
/// such as the `place` and `shown` of the window Command Buttons once had.
#[must_use]
pub fn parse(text: &str) -> ButtonsFile {
    let mut file = ButtonsFile::default();
    for line in text.lines() {
        let mut f = line.split('\t');
        match f.next() {
            Some("button") => {
                let (Some(label), Some(line)) = (f.next(), f.next()) else {
                    continue;
                };
                let colour = colour(f.next());
                let id = hex(f.next());
                file.buttons.push(CommandButton {
                    id,
                    ask: f.next().is_some_and(|v| v.trim() == "ask"),
                    ..CommandButton::new(label, line).with_colour(colour)
                });
            }
            Some("slot") => {
                let slot = f.next().and_then(|v| v.trim().parse::<u32>().ok());
                let id = hex(f.next());
                if let Some(slot) = slot.filter(|s| *s < BAR_SLOTS && id != 0) {
                    file.bar.insert(slot, id);
                }
            }
            _ => {}
        }
    }
    file
}

/// The text a file keeps for what `file` holds.
#[must_use]
pub fn to_text(file: &ButtonsFile) -> String {
    let mut text = String::new();
    for b in &file.buttons {
        let colour = if b.colour == 0 {
            String::new()
        } else {
            format!("#{:06X}", b.colour & 0x00FF_FFFF)
        };
        text.push_str(&format!(
            "button\t{}\t{}\t{colour}\t{:08X}{}\n",
            flat(&b.label),
            flat(&b.line),
            b.id,
            if b.ask { "\task" } else { "" }
        ));
    }
    for (slot, id) in &file.bar {
        text.push_str(&format!("slot\t{slot}\t{id:08X}\n"));
    }
    text
}

/// A new button or set id: never `0`, and none of `taken`.
pub(crate) fn new_id(taken: &[u32]) -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| {
            d.subsec_nanos() ^ u32::try_from(d.as_secs() & 0xFFFF_FFFF).unwrap_or(0)
        });
    let mut id = seed.wrapping_mul(0x9E37_79B9) ^ NEXT.fetch_add(0x6C8E_9CF5, Ordering::Relaxed);
    while id == 0 || taken.contains(&id) {
        id = id.wrapping_add(0x9E37_79B9);
    }
    id
}

impl CommandButtons {
    /// Read the lists for character `name` on the world at `address` from `dir`, once per
    /// character. Whether they were read now.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) -> bool {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return false;
        }
        let names = file_names(address, name);
        self.bar.clear();
        self.displacing.clear();
        for scope in Scope::ALL {
            let i = scope.index();
            self.paths[i] = dir.map(|d| d.join(&names[i]));
            let text = self.paths[i]
                .as_ref()
                .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok());
            let file = text.as_deref().map(parse).unwrap_or_default();
            self.lists[i] = file.buttons;
            if scope == Scope::Character {
                self.bar = file.bar;
            }
        }
        self.loaded_for = Some(key);
        // A button from a file of an older build gets its id now, kept at once.
        for scope in Scope::ALL {
            let mut changed = false;
            for n in 0..self.list(scope).len() {
                if self.lists[scope.index()][n].id == 0 {
                    let id = new_id(&self.ids());
                    self.lists[scope.index()][n].id = id;
                    changed = true;
                }
            }
            if changed {
                self.save(scope);
            }
        }
        self.drop_lost_slots();
        true
    }

    /// Every button's and set's id.
    fn ids(&self) -> Vec<u32> {
        self.lists
            .iter()
            .flatten()
            .map(|b| b.id)
            .chain(self.sets.iter().copied())
            .collect()
    }

    /// The character's equipment sets are those with ids `ids`; a slot holding one that is gone
    /// leaves the bar.
    pub fn know_sets(&mut self, ids: &[u32]) {
        let gone = self.sets.iter().any(|id| !ids.contains(id));
        self.sets = ids.to_vec();
        if gone && self.loaded_for.is_some() {
            self.drop_lost_slots();
        }
    }

    /// The character's sets were read: their ids, with no slot dropped, as the character's own
    /// bar is read next.
    pub fn sets_loaded(&mut self, ids: &[u32]) {
        self.sets = ids.to_vec();
    }

    /// Whether `id` is a button's or a set's.
    fn known(&self, id: u32) -> bool {
        self.find(id).is_some() || (id != 0 && self.sets.contains(&id))
    }

    /// The set in shortcut bar slot `slot`, by its id.
    #[must_use]
    pub fn set_on_bar(&self, slot: u32) -> Option<u32> {
        self.bar
            .get(&slot)
            .copied()
            .filter(|id| self.sets.contains(id))
    }

    /// The bar slots holding a set, as a mask of slot numbers.
    #[must_use]
    pub fn set_slots(&self) -> u64 {
        self.bar
            .iter()
            .filter(|(_, id)| self.sets.contains(id))
            .fold(0, |m, (s, _)| m | 1 << s)
    }

    /// The buttons kept for `scope`.
    #[must_use]
    pub fn list(&self, scope: Scope) -> &[CommandButton] {
        &self.lists[scope.index()]
    }

    /// Every button in the order the window shows them: this character's, this world's, then
    /// every character's.
    #[must_use]
    pub fn all(&self) -> Vec<(Scope, usize, &CommandButton)> {
        Scope::ALL
            .iter()
            .flat_map(|&s| self.list(s).iter().enumerate().map(move |(i, b)| (s, i, b)))
            .collect()
    }

    /// The button with id `id`.
    #[must_use]
    pub fn find(&self, id: u32) -> Option<&CommandButton> {
        self.lists.iter().flatten().find(|b| b.id == id && id != 0)
    }

    /// Add `button` at the end of `scope`'s list, with a new id when it has none.
    pub fn add(&mut self, scope: Scope, mut button: CommandButton) {
        if button.id == 0 || self.find(button.id).is_some() {
            button.id = new_id(&self.ids());
        }
        self.lists[scope.index()].push(button);
        self.save(scope);
    }

    /// Put `button` in place of button `i` of `scope`, keeping the place's id.
    pub fn replace(&mut self, scope: Scope, i: usize, button: CommandButton) {
        if let Some(b) = self.lists[scope.index()].get_mut(i) {
            *b = CommandButton { id: b.id, ..button };
            self.save(scope);
        }
    }

    /// Take button `i` of `scope` away, off the bar too.
    pub fn remove(&mut self, scope: Scope, i: usize) {
        let list = &mut self.lists[scope.index()];
        if i < list.len() {
            list.remove(i);
            self.save(scope);
            self.drop_lost_slots();
        }
    }

    /// Move button `i` of `scope` one place up; the first of a list goes to the end of the list
    /// before it.
    pub fn raise(&mut self, scope: Scope, i: usize) {
        if i > 0 && i < self.list(scope).len() {
            self.lists[scope.index()].swap(i - 1, i);
            self.save(scope);
        } else if i == 0 && scope != Scope::Character && !self.list(scope).is_empty() {
            let to = Scope::ALL[scope.index() - 1];
            self.move_to(scope, i, to);
        }
    }

    /// Move button `i` of `from` to the end of `to`'s list.
    pub fn move_to(&mut self, from: Scope, i: usize, to: Scope) {
        if from == to || i >= self.list(from).len() {
            return;
        }
        let b = self.lists[from.index()].remove(i);
        self.lists[to.index()].push(b);
        self.save(from);
        self.save(to);
    }

    /// The button in shortcut bar slot `slot`.
    #[must_use]
    pub fn on_bar(&self, slot: u32) -> Option<&CommandButton> {
        self.bar.get(&slot).and_then(|id| self.find(*id))
    }

    /// The bar slots holding a button, as a mask of slot numbers.
    #[must_use]
    pub fn held_slots(&self) -> u64 {
        self.bar.keys().fold(0, |m, s| m | 1 << s)
    }

    /// Put button `id` in bar slot `slot`, from slot `from` when it was dragged off one. A
    /// button already in `slot` goes to `from`, or off the bar. `displaced` is the item whose
    /// shortcut the slot held, which the server is being asked to drop.
    pub fn put_on_bar(
        &mut self,
        slot: u32,
        id: u32,
        from: Option<u32>,
        displaced: Option<ObjectId>,
    ) {
        if slot >= BAR_SLOTS || !self.known(id) {
            return;
        }
        let there = self.bar.remove(&slot);
        if let Some(from) = from.filter(|f| *f != slot) {
            self.bar.remove(&from);
            if let Some(other) = there.filter(|o| *o != id) {
                self.bar.insert(from, other);
            }
        }
        self.bar.insert(slot, id);
        if let Some(item) = displaced {
            self.displacing.insert(slot, item);
        }
        self.save(Scope::Character);
    }

    /// Take the button in bar slot `slot` off the bar; it stays in the window.
    pub fn take_off_bar(&mut self, slot: u32) {
        if self.bar.remove(&slot).is_some() {
            self.displacing.remove(&slot);
            self.save(Scope::Character);
        }
    }

    /// An item shortcut dropped on bar slot `to`, from slot `from` when it was dragged off one:
    /// a button there swaps to `from`, or leaves the bar.
    pub fn item_dropped_on_bar(&mut self, to: u32, from: Option<u32>) {
        if self.bar.contains_key(&to) {
            match from.filter(|f| *f != to) {
                Some(from) => self.move_on_bar(to, from),
                None => self.take_off_bar(to),
            }
        }
    }

    /// Move the button in bar slot `slot` to slot `to`, when `to` holds none.
    pub fn move_on_bar(&mut self, slot: u32, to: u32) {
        if to < BAR_SLOTS && !self.bar.contains_key(&to) {
            if let Some(id) = self.bar.remove(&slot) {
                self.bar.insert(to, id);
                self.save(Scope::Character);
            }
        }
    }

    /// Follow the server's shortcuts, `(slot, item)`: an item in a slot holding a button wins
    /// it, except the item the slot was just taken from while the server still lists it.
    pub fn follow_shortcuts(&mut self, shortcuts: &[(u32, ObjectId)]) {
        self.displacing
            .retain(|slot, item| shortcuts.contains(&(*slot, *item)));
        let lost: Vec<u32> = shortcuts
            .iter()
            .filter(|(slot, item)| {
                self.bar.contains_key(slot) && self.displacing.get(slot) != Some(item)
            })
            .map(|(slot, _)| *slot)
            .collect();
        for slot in lost {
            self.take_off_bar(slot);
        }
    }

    /// Take off the bar the buttons no list holds any more.
    fn drop_lost_slots(&mut self) {
        let lost: Vec<u32> = self
            .bar
            .iter()
            .filter(|(_, id)| !self.known(**id))
            .map(|(slot, _)| *slot)
            .collect();
        for slot in lost {
            self.take_off_bar(slot);
        }
    }

    fn save(&self, scope: Scope) {
        let Some(path) = &self.paths[scope.index()] else {
            return;
        };
        let character = scope == Scope::Character;
        let text = to_text(&ButtonsFile {
            buttons: self.list(scope).to_vec(),
            bar: if character {
                self.bar.clone()
            } else {
                BTreeMap::new()
            },
        });
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text));
        if let Err(e) = written {
            tracing::warn!("the command buttons were not kept: {e}");
        }
    }
}

/// A command button in hand: its id, its line, the bar slot it was picked up from, whether a
/// click on it sends its line, and its tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonDrag {
    pub id: u32,
    pub line: String,
    pub from_slot: Option<u32>,
    pub send: bool,
    pub ask: bool,
    /// An equipment set rather than a button.
    pub set: bool,
    /// Its tile, which follows the pointer.
    pub colour: u32,
    pub letter: char,
}

/// Draw a button's tile over `r`: `colour`, with `letter` on it.
pub fn draw_tile(p: &mut Painter<'_>, r: Rect, colour: u32, letter: char) {
    let k = p.scale;
    p.fill(r, colour);
    // A lighter top half and a dark rim, so it reads as a tile.
    p.fill(Rect::new(r.x, r.y, r.w, r.h / 2.0), 0x22FF_FFFF);
    p.outline(r, (r.w / 24.0).max(1.0), 0xC000_0000);
    let style = TextStyle::new(Family::Banner, 0.62 * r.h / k, 0xFFFF_FFFF).edge(0xFF00_0000);
    p.text_in(
        &style,
        r,
        crate::ui::paint::Align::Centre,
        &letter.to_string(),
    );
}

/// What the edit view's open list is: the list a row's button is kept in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeList(pub Scope, pub usize);

/// What each list's row in the Shown For list says it does.
const SHOWN_FOR: [&str; 3] = [
    "Only this character shows it.",
    "Every character on this world shows it.",
    "Every character shows it.",
];

/// The pointer as the frame began: where it was, whether it pressed, and what the open list took
/// from the rows under it (its buttons pressed and the wheel).
#[derive(Debug, Clone, Copy)]
struct Pointer {
    mouse: (f32, f32),
    pressed: bool,
    taken: Option<([bool; 3], f32)>,
}

impl Windows {
    /// Read the character's command buttons when a character comes in.
    pub fn follow_command_buttons(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        if self.command_buttons.load_for(dir, address, name) {
            self.buttons_editing = false;
            self.buttons_picking = None;
            self.buttons_list = None;
        }
    }

    /// Open the Command Buttons window.
    pub fn show_command_buttons(&mut self, now: f64) {
        self.open(WindowId::CommandButtons, now);
    }

    /// Whether the window's Shown For list is open, which takes Escape.
    pub(super) fn buttons_list_open(&self) -> bool {
        self.buttons_list.is_some() && self.is_open(WindowId::CommandButtons)
    }

    /// The window's body: the buttons, or while editing, a row for each, or the colours for one;
    /// in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn command_buttons_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.rynthai.state.prefs.size;
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mouse = ctx.input.mouse;
        // The open list takes the pointer from the rows under it.
        let list_at = self.buttons_list.and(self.buttons_list_at);
        let masked = list_at
            .filter(|r| ctx.input.hover(r))
            .map(|_| (ctx.input.pressed, ctx.input.wheel));
        if masked.is_some() {
            ctx.input.mouse = (-1.0e6, -1.0e6);
            ctx.input.pressed = [false; 3];
            ctx.input.wheel = 0.0;
        }
        let mut in_hand = None;
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        if self.buttons_picking.is_some() {
            self.buttons_colours(&mut ui, panel);
        } else if self.buttons_editing {
            let pointer = Pointer {
                mouse,
                pressed,
                taken: masked,
            };
            self.buttons_edit(&mut ui, panel, pointer);
        } else {
            self.buttons_use(&mut ui, state, panel, &mut in_hand);
        }
        ui.flush_text();
        let (controls, _, tip) = ui.finish();
        self.buttons_controls = controls;
        if tip.is_some() {
            self.tip = tip;
        }
        if let Some(d) = in_hand {
            *ctx.drag = Some(d);
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }

    /// The footer's band at the bottom of `panel`.
    fn buttons_foot(ui: &Ui<'_, '_, '_>, panel: Rect) -> Rect {
        let h = ui.px(flat::CONTROL_H);
        Rect::new(panel.x, panel.bottom() - h, panel.w, h)
    }

    /// The buttons, a section a list, each sending its line on a click and picked up by a drag.
    fn buttons_use(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        state: &GameState,
        panel: Rect,
        in_hand: &mut Option<crate::ui::Drag>,
    ) {
        let t = ui.t;
        let (gap, h) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let foot = Self::buttons_foot(ui, panel);
        let area = Rect::new(panel.x, panel.y, panel.w, foot.y - gap - panel.y);
        let w = area.w - ui.px(flat::SCROLL_W + 4.0);
        let body = ui.style(Face::Narrow11, t.text, 0.0);
        let (tile, inner) = (ui.px(14.0), ui.px(8.0));
        let section_h = ui.px(20.0);
        // Laid out from the top: each list under its own heading, its buttons wrapping in rows.
        let mut heads: Vec<(f32, &str)> = Vec::new();
        let mut placed: Vec<(Rect, CommandButton)> = Vec::new();
        let mut y = 0.0;
        for scope in Scope::ALL {
            let list = self.command_buttons.list(scope);
            if list.is_empty() {
                continue;
            }
            if !heads.is_empty() {
                y += gap;
            }
            heads.push((y, scope.name()));
            y += section_h;
            let mut x = 0.0;
            for b in list {
                let bw = (ui.measure(&body, b.shown()) + tile + 3.0 * inner)
                    .max(ui.px(56.0))
                    .min(w);
                if x > 0.0 && x + bw > w {
                    x = 0.0;
                    y += h + gap;
                }
                placed.push((Rect::new(x, y, bw, h), b.clone()));
                x += bw + gap;
            }
            y += h;
        }
        if placed.is_empty() {
            let note = "No buttons yet. Click Edit to add one.";
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            let r = Rect::new(area.x, area.y, area.w, ui.px(flat::ROW_H));
            ui.text(style, r.x, r.y, r.h, note);
            ui.note(note, r);
        }
        let offset = flat::scroll(ui, "scroll", area, y, &mut self.buttons_scroll);
        let top = area.y - offset;
        let live = state.in_world && state.connected;
        // What was queued above the list is drawn now, outside its clip.
        ui.flush_text();
        ui.p.list.push_clip(area);
        for (hy, name) in heads {
            flat::section(ui, area.x, top + hy, w, name);
        }
        for (r, b) in placed {
            let r = Rect::new(area.x + r.x, top + r.y, r.w, r.h);
            if r.bottom() < area.y || r.y > area.bottom() {
                ui.ctx.input.nav.note_hidden(r);
                continue;
            }
            let line = b.line.trim().to_owned();
            let enabled = live && !line.is_empty();
            let look = if enabled { Look::Plain } else { Look::Off("") };
            // Picked up by the press: a release that did not drag it sends its line, and a drag
            // can put it on the shortcut bar.
            if flat::key(ui, &format!("button {}", b.shown()), r, "", look) {
                *in_hand = Some(button_in_hand(&b, None, enabled, ui.ctx.input.mouse));
            }
            let ir = Rect::new(r.x + inner, r.y + (r.h - tile) / 2.0, tile, tile);
            flat::tile(ui, ir, b.tile_colour(), &b.letter().to_string(), !enabled);
            let x = ir.right() + inner * 0.75;
            let style = ui.style(Face::Narrow11, if enabled { t.text } else { t.faint }, 0.0);
            ui.text_clipped(
                style,
                x,
                r.y,
                r.h,
                b.shown(),
                Rect::new(x, r.y, r.right() - x - inner / 2.0, r.h),
            );
            if ui.ctx.input.hover(&r) {
                let says = if line.is_empty() {
                    "No chat command assigned.".to_owned()
                } else if live && b.ask {
                    format!("Request confirmation before sending {line}")
                } else if live {
                    format!("Sends {line}")
                } else {
                    format!("Sends {line} once you are in the world.")
                };
                ui.tip(
                    b.shown(),
                    &[&says, "Drag it to the shortcut bar to keep it there."],
                );
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        let count = self.command_buttons.all().len();
        if count > 0 {
            let n = ui.style(Face::Dash10, t.dim, 0.0);
            let nw = ui.text(n, foot.x, foot.y, foot.h, &count.to_string());
            let word = if count == 1 { "button" } else { "buttons" };
            let style = ui.style(Face::Narrow10, t.dim, 0.0);
            ui.text(style, foot.x + nw + ui.px(4.0), foot.y, foot.h, word);
        }
        let edit = Rect::new(foot.right() - ui.px(64.0), foot.y, ui.px(64.0), foot.h);
        if flat::key_tip(
            ui,
            "Edit",
            edit,
            "Edit",
            Look::Plain,
            "Edit\nAdd, change, move and remove buttons.",
        ) {
            self.buttons_editing = true;
            self.buttons_scroll = 0.0;
        }
    }

    /// A row a button: its colour, label, chat line, list, Move Up and Remove; Add Button and
    /// Done under them, and the Shown For list over them while it is open. `pointer` is the pointer
    /// as the frame began.
    #[allow(clippy::too_many_lines)]
    fn buttons_edit(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect, pointer: Pointer) {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let row_h = ui.px(26.0);
        let foot = Self::buttons_foot(ui, panel);
        let head = Rect::new(panel.x, panel.y, panel.w, ui.px(flat::ROW_H));
        let area = Rect::new(
            panel.x,
            head.bottom() + ui.px(2.0),
            panel.w,
            foot.y - gap - head.bottom() - ui.px(2.0),
        );
        let w = area.w - ui.px(flat::SCROLL_W + 4.0);
        let x0 = area.x + ui.px(4.0);
        let colour_x = x0;
        let label_x = colour_x + ctl + gap;
        let label_w = ui.px(110.0);
        let line_x = label_x + label_w + gap;
        let gone_x = area.x + w - ctl;
        let up_x = gone_x - ui.px(2.0) - ctl;
        let scope_w = ui.px(132.0);
        let scope_x = up_x - gap - scope_w;
        let ask_w = ui.px(24.0);
        let ask_x = scope_x - gap - ask_w;
        let line_w = (ask_x - gap - line_x).max(ui.px(40.0));
        flat::table_head(
            ui,
            head,
            &[
                ("Label", label_x + ui.px(2.0)),
                ("Chat line", line_x + ui.px(2.0)),
                ("Ask", ask_x),
                ("Shown for", scope_x + ui.px(2.0)),
            ],
        );
        let rows: Vec<(Scope, usize, CommandButton)> = self
            .command_buttons
            .all()
            .into_iter()
            .map(|(s, i, b)| (s, i, b.clone()))
            .collect();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
        let content = row_h * rows.len() as f32;
        let offset = flat::scroll(ui, "scroll", area, content, &mut self.buttons_scroll);
        let top = area.y - offset;
        if rows.is_empty() {
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            let note = "No buttons yet. Click Add Button to make one.";
            ui.text(style, x0, area.y, ui.px(flat::ROW_H), note);
        }
        let open = self.buttons_list;
        let mut anchor = None;
        let (mut remove, mut raise, mut pick, mut toggled) = (None, None, None, false);
        // What was queued above the list is drawn now, outside its clip.
        ui.flush_text();
        ui.p.list.push_clip(area);
        for (n, (scope, i, b)) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen rows.
            let y = top + n as f32 * row_h;
            let band = Rect::new(area.x, y, w, row_h);
            let this = ScopeList(*scope, *i);
            if band.bottom() < area.y || band.y > area.bottom() {
                ui.ctx.input.nav.note_hidden(band);
                continue;
            }
            flat::table_row(ui, band, n, flat::RowMark::default());
            let cy = y + (row_h - ctl) / 2.0;
            let n32 = u32::try_from(n).unwrap_or(0);
            let colour_r = Rect::new(colour_x, cy, ctl, ctl);
            if flat::swatch(
                ui,
                &format!("color {n}"),
                colour_r,
                b.tile_colour(),
                Look::Plain,
            ) {
                pick = Some((*scope, *i));
            }
            let side = ui.px(2.0);
            flat::tile(
                ui,
                colour_r.inset(side),
                b.tile_colour(),
                &b.letter().to_string(),
                false,
            );
            if ui.ctx.input.hover(&colour_r) {
                ui.tip("Color", &["Picks the color of this button's tile."]);
            }
            let mut label = b.label.clone();
            flat::entry(
                ui,
                &format!("label {n}"),
                Rect::new(label_x, cy, label_w, ctl),
                &mut label,
                &mut self.typing_field,
                LABEL_FIELD + n32,
                flat::Entry {
                    max: LABEL_MOST,
                    ..flat::Entry::words()
                },
            );
            let mut line = b.line.clone();
            flat::entry(
                ui,
                &format!("line {n}"),
                Rect::new(line_x, cy, line_w, ctl),
                &mut line,
                &mut self.typing_field,
                LINE_FIELD + n32,
                flat::Entry {
                    max: LINE_MOST,
                    ..flat::Entry::words()
                },
            );
            let ask_r = Rect::new(ask_x + ui.px(4.0), cy, ui.px(16.0), ctl);
            let ask = flat::check(ui, &format!("ask {n}"), ask_r, "", b.ask, Look::Plain);
            if ui.ctx.input.hover(&ask_r) {
                ui.tip(
                    "Ask Before Sending",
                    &["Request confirmation before sending this button's command."],
                );
            }
            if label != b.label || line != b.line || ask.is_some() {
                let changed = CommandButton {
                    label,
                    line,
                    ask: ask.unwrap_or(b.ask),
                    ..b.clone()
                };
                self.command_buttons.replace(*scope, *i, changed);
            }
            let scope_r = Rect::new(scope_x, cy, scope_w, ctl);
            if flat::dropdown(
                ui,
                &format!("shown for {n}"),
                scope_r,
                scope.name(),
                if open == Some(this) {
                    Look::Lit
                } else {
                    Look::Plain
                },
            ) {
                self.buttons_list = (open != Some(this)).then_some(this);
                toggled = true;
            }
            if open == Some(this) {
                anchor = Some(scope_r);
            } else if ui.ctx.input.hover(&scope_r) {
                ui.tip("Shown for", &["Which of your characters show this button."]);
            }
            let first = n == 0;
            let up_look = if first { Look::Off("") } else { Look::Plain };
            let up_r = Rect::new(up_x, cy, ctl, ctl);
            let up_tip = "Move Up\nMoves this button one place up.";
            if flat::icon_key(
                ui,
                &format!("up {n}"),
                up_r,
                Glyph::CaretUp,
                up_look,
                None,
                up_tip,
            ) {
                raise = Some((*scope, *i));
            }
            let gone_r = Rect::new(gone_x, cy, ctl, ctl);
            let gone_tip = "Remove\nRemoves this button.";
            if flat::icon_key(
                ui,
                &format!("remove {n}"),
                gone_r,
                Glyph::X,
                Look::Danger,
                None,
                gone_tip,
            ) {
                remove = Some((*scope, *i));
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        let add = Rect::new(foot.x, foot.y, ui.px(96.0), foot.h);
        if flat::key_tip(
            ui,
            "Add Button",
            add,
            "Add Button",
            Look::Plain,
            "Add Button\nAdds a button for this character.",
        ) {
            self.command_buttons
                .add(Scope::Character, CommandButton::default());
            self.buttons_list = None;
            // The new row's label takes the keyboard, scrolled into view.
            let n =
                u32::try_from(self.command_buttons.list(Scope::Character).len() - 1).unwrap_or(0);
            self.typing_field = LABEL_FIELD + n;
            self.buttons_scroll = f32::MAX;
        }
        let done = Rect::new(foot.right() - ui.px(64.0), foot.y, ui.px(64.0), foot.h);
        if flat::key(ui, "Done", done, "Done", Look::Plain) {
            self.buttons_editing = false;
            self.buttons_list = None;
            self.buttons_scroll = 0.0;
            if (LABEL_FIELD..LINE_FIELD + 0x100).contains(&self.typing_field) {
                self.typing_field = 0;
            }
        }
        if let Some((scope, i)) = remove {
            self.command_buttons.remove(scope, i);
            self.buttons_list = None;
            self.typing_field = 0;
        }
        if let Some((scope, i)) = raise {
            self.command_buttons.raise(scope, i);
            self.buttons_list = None;
            self.typing_field = 0;
        }
        if let Some(at) = pick {
            self.buttons_picking = Some(at);
            self.buttons_list = None;
            self.typing_field = 0;
        }
        // The open list, over the rows below it, with the pointer the rows were kept from; one
        // whose row scrolled away closes, and so does one pressed outside or Escape.
        let Pointer {
            mouse,
            pressed,
            taken,
        } = pointer;
        if let Some((was, wheel)) = taken {
            ui.ctx.input.mouse = mouse;
            ui.ctx.input.pressed = was;
            ui.ctx.input.wheel = wheel;
        }
        self.buttons_list_at = None;
        match (self.buttons_list, anchor) {
            (Some(ScopeList(scope, i)), Some(anchor)) if !toggled => {
                let rows: Vec<(&str, &str)> = Scope::ALL
                    .iter()
                    .zip(SHOWN_FOR)
                    .map(|(s, says)| (s.name(), says))
                    .collect();
                let within = Rect::new(0.0, 0.0, ui.p.screen.0, ui.p.screen.1);
                let (r, chosen) =
                    flat::menu(ui, "shown for", anchor, within, &rows, Some(scope.index()));
                ui.note("list", r);
                self.buttons_list_at = Some(r);
                if let Some(c) = chosen {
                    self.command_buttons.move_to(scope, i, Scope::ALL[c]);
                    self.buttons_list = None;
                    self.typing_field = 0;
                } else if ui.ctx.input.take_key(vk::ESCAPE)
                    || (pressed && !r.contains(mouse.0, mouse.1))
                {
                    self.buttons_list = None;
                }
            }
            (Some(_), None) if !toggled => self.buttons_list = None,
            _ => {}
        }
    }

    /// The colours for the button being given one: a tile of each with its letter, and Cancel.
    fn buttons_colours(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect) {
        let Some((scope, i)) = self.buttons_picking else {
            return;
        };
        let Some(button) = self.command_buttons.list(scope).get(i).cloned() else {
            self.buttons_picking = None;
            return;
        };
        let t = ui.t;
        let gap = ui.px(6.0);
        let heading = format!("Color for {}", button.shown());
        let top = flat::section(ui, panel.x, panel.y, panel.w, &heading);
        let cell = ui.px(30.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a few columns.
        let cols = ((panel.w + gap) / (cell + gap)).floor().clamp(1.0, 8.0) as usize;
        let letter = button.letter().to_string();
        let mut picked = None;
        for (n, (name, colour)) in PALETTE.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: sixteen colours.
            let r = Rect::new(
                panel.x + (n % cols) as f32 * (cell + gap),
                top + (n / cols) as f32 * (cell + gap),
                cell,
                cell,
            );
            if flat::swatch(ui, &format!("color {name}"), r, *colour, Look::Plain) {
                picked = Some(*colour);
            }
            flat::tile(ui, r.inset(ui.px(2.0)), *colour, &letter, false);
            if *colour == button.tile_colour() {
                let ring = ui.px(2.0);
                flat::edge(ui, r.inset(-ring), 5.0, t.accent);
            }
            if ui.ctx.input.hover(&r) {
                ui.tip(name, &[]);
            }
        }
        let foot = Self::buttons_foot(ui, panel);
        let cancel = Rect::new(foot.right() - ui.px(64.0), foot.y, ui.px(64.0), foot.h);
        let cancelled = flat::key(ui, "Cancel", cancel, "Cancel", Look::Plain);
        if let Some(colour) = picked {
            self.command_buttons
                .replace(scope, i, button.with_colour(colour));
        }
        if picked.is_some() || cancelled {
            self.buttons_picking = None;
        }
    }
}

/// Button `b` picked up at `origin`, from bar slot `from_slot` when it stood in one; `send` when a
/// click on it sends its line.
#[must_use]
pub fn button_in_hand(
    b: &CommandButton,
    from_slot: Option<u32>,
    send: bool,
    origin: (f32, f32),
) -> crate::ui::Drag {
    crate::ui::Drag {
        item: ObjectId(0),
        from_shortcut: None,
        icon: None,
        look: None,
        spell_look: None,
        origin,
        active: false,
        on_click: None,
        spell: None,
        from_spell_slot: None,
        component: false,
        stance: None,
        command: None,
        button: Some(ButtonDrag {
            id: b.id,
            line: b.line.trim().to_owned(),
            from_slot,
            send,
            ask: b.ask,
            colour: b.tile_colour(),
            letter: b.letter(),
            set: false,
        }),
    }
}

impl Windows {
    /// The question before a button that asks sends its line.
    pub fn button_question(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        out: &mut crate::ui::Outcome,
    ) {
        let Some(line) = self.button_asked.clone() else {
            return;
        };
        let text = format!("Send {line}?");
        let title = "Command Button";
        let keys = ["Send", "Cancel"];
        if let Some(b) = crate::ui::pregame::dialog_box(p, ctx, title, &text, &keys, true, 0) {
            self.button_asked = None;
            if b == 0 {
                out.chat.push(line);
            }
        }
    }

    /// The command button in shortcut bar slot `slot`. None while RynthSuite is off: its buttons
    /// leave the bar until it is on again.
    #[must_use]
    pub fn bar_button(&self, slot: u32) -> Option<&CommandButton> {
        self.command_buttons
            .on_bar(slot)
            .filter(|_| self.rynthsuite)
    }

    /// The bar slots holding a command button or a set, as a mask; the buttons' only while
    /// RynthSuite is on, and the sets' only while Equipment Sets is on.
    #[must_use]
    pub fn bar_button_slots(&self) -> u64 {
        let sets = self.command_buttons.set_slots();
        let buttons = self.command_buttons.held_slots() & !sets;
        (if self.rynthsuite { buttons } else { 0 }) | (if self.sets_shown { sets } else { 0 })
    }

    /// A command button dropped by a drag: on bar slot `to`, taking off the item shortcut there,
    /// or off the bar when it came from slot `from` and landed on none.
    pub fn place_command_button(
        &mut self,
        state: &GameState,
        id: u32,
        from: Option<u32>,
        to: Option<u32>,
        requests: &mut Vec<pyreal_client_contract::UiRequest>,
    ) {
        match (to, from) {
            (Some(slot), _) => {
                let displaced = state
                    .shortcuts
                    .iter()
                    .find(|s| s.index == slot)
                    .and_then(|s| s.object);
                if let Some(item) = displaced {
                    requests.push(pyreal_client_contract::UiRequest::RemoveShortcut(item));
                }
                self.command_buttons.put_on_bar(slot, id, from, displaced);
            }
            (None, Some(from)) => self.command_buttons.take_off_bar(from),
            (None, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_kept_as_text_and_read_back() {
        let buttons = vec![
            CommandButton {
                id: 0x1234,
                ask: true,
                ..CommandButton::new("Start", "/ra start").with_colour(0xFF2E_4A9E)
            },
            CommandButton::new("Snow\tangel", "*snow angel*"),
            CommandButton::new("", "@home"),
        ];
        let file = ButtonsFile {
            buttons: buttons.clone(),
            bar: BTreeMap::from([(3, 0x1234), (35, 0x1234)]),
        };
        let text = to_text(&file);
        assert!(
            text.contains("button\tStart\t/ra start\t#2E4A9E\t00001234\task\n"),
            "{text}"
        );
        assert!(text.contains("slot\t3\t00001234\n"), "{text}");
        assert!(text.contains("slot\t35\t00001234\n"), "{text}");
        let read = parse(&text);
        assert_eq!(read.buttons[0], buttons[0]);
        assert_eq!(read.buttons[1].label, "Snow angel", "a tab is made a space");
        assert_eq!(read.buttons[2].shown(), "@home", "no label shows the line");
        assert_eq!(read.bar, file.bar);
        // A file of the first kind has no colour or id, and one with a picture number where the
        // colour goes reads as the default colour; a later field (a Repeat Every), a slot off
        // the bar, the old window's place and a line it cannot read are passed over.
        let read = parse(
            "place\t60\t540\nshown\tyes\nbutton\tA\t/a\nbutton\tB\t/b\t0600127E\t2\t300\n\
             slot\t36\t2\nnonsense\nbutton\tC\n",
        );
        assert_eq!(
            read.buttons,
            [
                CommandButton::new("A", "/a"),
                CommandButton {
                    id: 2,
                    ..CommandButton::new("B", "/b")
                }
            ]
        );
        assert!(read.bar.is_empty());
    }

    #[test]
    fn a_button_on_the_bar_moves_swaps_and_gives_its_slot_to_a_server_item() {
        let mut b = CommandButtons::default();
        b.add(Scope::Character, CommandButton::new("A", "/a"));
        b.add(Scope::World, CommandButton::new("B", "/b"));
        let (a, bb) = (b.list(Scope::Character)[0].id, b.list(Scope::World)[0].id);
        assert_ne!(a, bb);
        assert!(a != 0 && bb != 0);
        b.put_on_bar(2, a, None, None);
        b.put_on_bar(5, bb, None, Some(ObjectId(9)));
        assert_eq!(b.held_slots(), 1 << 2 | 1 << 5);
        // B dragged from 5 onto A's slot: A goes to 5.
        b.put_on_bar(2, bb, Some(5), None);
        assert_eq!(b.on_bar(2).map(|x| x.id), Some(bb));
        assert_eq!(b.on_bar(5).map(|x| x.id), Some(a));
        // The item the slot was taken from, still listed, does not win it back.
        b.put_on_bar(7, a, Some(5), Some(ObjectId(9)));
        b.follow_shortcuts(&[(7, ObjectId(9))]);
        assert!(b.on_bar(7).is_some());
        // Once the server dropped it, an item there wins the slot.
        b.follow_shortcuts(&[]);
        b.follow_shortcuts(&[(7, ObjectId(9))]);
        assert!(b.on_bar(7).is_none());
        assert!(b.find(a).is_some(), "the button stays in the window");
        // The third row's last slot takes one too.
        b.put_on_bar(35, a, None, None);
        assert_eq!(b.held_slots(), 1 << 2 | 1 << 35);
        b.take_off_bar(35);
        // Removing a button takes it off the bar.
        b.remove(Scope::World, 0);
        assert_eq!(b.held_slots(), 0);
    }

    #[test]
    fn the_lists_come_in_order_and_a_first_button_moves_up_into_the_list_before() {
        let mut b = CommandButtons::default();
        b.add(Scope::Everyone, CommandButton::new("E", "/e"));
        b.add(Scope::World, CommandButton::new("W", "/w"));
        b.add(Scope::Character, CommandButton::new("C", "/c"));
        let order: Vec<&str> = b.all().iter().map(|(_, _, b)| b.shown()).collect();
        assert_eq!(order, ["C", "W", "E"]);
        b.raise(Scope::Everyone, 0);
        assert_eq!(b.list(Scope::World).len(), 2);
        assert_eq!(b.list(Scope::World)[1].label, "E");
        b.raise(Scope::World, 1);
        assert_eq!(b.list(Scope::World)[0].label, "E");
        b.move_to(Scope::World, 0, Scope::Character);
        let order: Vec<&str> = b.all().iter().map(|(_, _, b)| b.shown()).collect();
        assert_eq!(order, ["C", "E", "W"]);
    }

    #[test]
    fn a_tile_shows_its_colour_or_one_its_id_picks_and_the_first_letter() {
        let mut b = CommandButton::new("", "/fixcombat");
        assert_eq!(b.letter(), 'F', "the line's first letter");
        b.id = 3;
        assert_eq!(b.tile_colour(), PALETTE[3].1);
        assert_eq!(
            b.clone().with_colour(0xFF11_2233).tile_colour(),
            0xFF11_2233
        );
        assert_eq!(CommandButton::new("2 Buff", "").letter(), '2');
        assert_eq!(CommandButton::new("*", "").letter(), '?');
    }

    #[test]
    fn each_list_has_its_own_file() {
        let [c, w, e] = file_names("play.example:9000", "Snow Angel");
        assert_eq!(c, "horizon-buttons-play_example_9000-Snow_Angel.txt");
        assert_eq!(w, "horizon-buttons-play_example_9000.txt");
        assert_eq!(e, "horizon-buttons.txt");
    }
}
