//! Command Buttons, a tab of the Settings window: buttons, each a label, a colour and one chat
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

use super::options::tab;
use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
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

/// The shortcut bar slots a button can stand in: the twelve of the first bar.
pub const BAR_SLOTS: u32 = 12;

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
/// (empty for the default) and the id in hexadecimal; and for a character a `slot n id` for each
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
            "button\t{}\t{}\t{colour}\t{:08X}\n",
            flat(&b.label),
            flat(&b.line),
            b.id
        ));
    }
    for (slot, id) in &file.bar {
        text.push_str(&format!("slot\t{slot}\t{id:08X}\n"));
    }
    text
}

/// A new button id: never `0`, and none of `taken`.
fn new_id(taken: &[u32]) -> u32 {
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

    /// Every button's id.
    fn ids(&self) -> Vec<u32> {
        self.lists.iter().flatten().map(|b| b.id).collect()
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
    pub fn held_slots(&self) -> u32 {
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
        if slot >= BAR_SLOTS || self.find(id).is_none() {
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
            .filter(|(_, id)| self.find(**id).is_none())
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
    /// Its tile, which follows the pointer.
    pub colour: u32,
    pub letter: char,
}

/// A tile that is a control: ringed in gold while `lit`, in light while the pointer is over it;
/// `true` when clicked.
fn tile_button(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    colour: u32,
    letter: char,
    lit: bool,
) -> bool {
    let k = p.scale;
    let over = ctx.over(&r);
    let clicked = over && ctx.input.clicked(&r);
    draw_tile(p, r, colour, letter);
    let ring = Rect::new(r.x - 3.0 * k, r.y - 3.0 * k, r.w + 6.0 * k, r.h + 6.0 * k);
    if lit {
        p.outline(ring, 2.0 * k, 0xFFF0_C860);
    } else if over {
        p.outline(ring, 1.5 * k, 0xFFEF_E6D2);
    }
    clicked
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

impl Windows {
    /// Read the character's command buttons when a character comes in.
    pub fn follow_command_buttons(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        if self.command_buttons.load_for(dir, address, name) {
            self.buttons_editing = false;
            self.buttons_picking = None;
            self.buttons_list = None;
        }
    }

    /// Open the Settings window at its Command Buttons tab.
    pub fn show_command_buttons(&mut self, now: f64) {
        self.options_page.tab = tab::COMMAND_BUTTONS;
        self.options_page.menu = None;
        if !self.is_open(WindowId::Options) {
            self.open(WindowId::Options, now);
        }
    }

    /// The Command Buttons key: the Settings window at its Command Buttons tab, or shut while it
    /// shows them.
    pub fn toggle_command_buttons(&mut self, now: f64) {
        if self.is_open(WindowId::Options) && self.options_page.tab == tab::COMMAND_BUTTONS {
            self.toggle(WindowId::Options, now);
        } else {
            self.show_command_buttons(now);
        }
    }

    /// The Command Buttons tab: the buttons, or while editing, a row for each.
    pub(super) fn command_buttons_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        self.buttons_controls.clear();
        if self.buttons_picking.is_some() {
            self.command_buttons_colours(p, ctx, panel);
        } else if self.buttons_editing {
            self.command_buttons_edit(p, ctx, panel);
        } else {
            self.command_buttons_use(p, ctx, state, panel);
        }
        if ctx.input.hover(&panel) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }

    /// The footer's button at the right: Edit or Done.
    fn buttons_footer(p: &Painter<'_>, panel: Rect) -> Rect {
        let k = p.scale;
        Rect::new(
            panel.right() - 102.0 * k,
            panel.bottom() - 36.0 * k,
            90.0 * k,
            28.0 * k,
        )
    }

    fn command_buttons_use(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        let k = p.scale;
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let foot = Self::buttons_footer(p, panel);
        let area = Rect::new(
            panel.x,
            panel.y + 8.0 * k,
            panel.w,
            foot.y - 8.0 * k - (panel.y + 8.0 * k),
        );
        // Each list starts a row of its own; a row wraps where the next button would not fit.
        let (h, gap) = (28.0 * k, 6.0 * k);
        let left = panel.x + 12.0 * k;
        let right = panel.right() - 24.0 * k;
        let tile_side = 20.0 * k;
        let mut placed: Vec<(usize, Rect, String, CommandButton)> = Vec::new();
        let (mut x, mut y) = (left, 0.0);
        let mut last = None;
        for (n, (scope, _, b)) in self.command_buttons.all().into_iter().enumerate() {
            let label = p.fit(&body, b.shown(), right - left - 28.0 * k - tile_side);
            let w = (p.measure(&body, &label) + 28.0 * k + tile_side)
                .max(64.0 * k)
                .min(right - left);
            let new_list = last.is_some_and(|l| l != scope);
            if (new_list || x + w > right) && x > left {
                x = left;
                y += h + gap + if new_list { 4.0 * k } else { 0.0 };
            }
            last = Some(scope);
            placed.push((n, Rect::new(x, y, w, h), label, b.clone()));
            x += w + gap;
        }
        if placed.is_empty() {
            let note = "No buttons yet. Click Edit to add one.";
            p.text(&body, left, area.y + 4.0 * k, note);
            self.buttons_controls
                .push((note.into(), Rect::new(left, area.y, area.w, 24.0 * k)));
        }
        let content = y + h + 6.0 * k;
        let offset = kit::scroll(p, ctx, area, content, &mut self.buttons_scroll);
        let top = area.y + 3.0 * k - offset;
        let live = state.in_world && state.connected;
        p.list.push_clip(area);
        for (_, r, label, b) in placed {
            let r = Rect::new(r.x, r.y + top, r.w, r.h);
            if r.bottom() < area.y || r.y > area.bottom() {
                ctx.input.nav.note_hidden(r);
                continue;
            }
            let line = b.line.trim().to_owned();
            let enabled = live && !line.is_empty();
            self.buttons_controls.push((format!("button {label}"), r));
            // Picked up by the press: a release that did not drag it sends its line, and a drag
            // can put it on the shortcut bar.
            if kit::button(p, ctx, r, "", enabled) {
                *ctx.drag = Some(button_in_hand(&b, None, enabled, ctx.input.mouse));
            }
            let fade = p.fade;
            if !enabled {
                p.fade *= 0.5;
            }
            let ir = Rect::new(
                r.x + 10.0 * k,
                r.y + (r.h - tile_side) / 2.0,
                tile_side,
                tile_side,
            );
            draw_tile(p, ir, b.tile_colour(), b.letter());
            let text = Rect::new(
                ir.right() + 6.0 * k,
                r.y,
                r.right() - ir.right() - 14.0 * k,
                r.h,
            );
            p.text_in(&body, text, crate::ui::paint::Align::Left, &label);
            p.fade = fade;
            if ctx.input.hover(&r) {
                let says = if line.is_empty() {
                    "This button has no chat line yet.".to_owned()
                } else {
                    format!("Sends {line}")
                };
                let bar = "Drag it to the shortcut bar to keep it there.".to_owned();
                self.tip = Some((label, vec![says, bar]));
            }
        }
        p.list.pop_clip();
        let count = self.command_buttons.all().len();
        let note = match count {
            0 => String::new(),
            1 => "1 button".to_owned(),
            n => format!("{n} buttons"),
        };
        p.text(&small, left, foot.y + 7.0 * k, &note);
        self.buttons_controls.push(("Edit".into(), foot));
        if kit::button(p, ctx, foot, "Edit", true) {
            self.buttons_editing = true;
            self.buttons_scroll = 0.0;
        }
        if ctx.input.hover(&foot) {
            self.tip = Some((
                "Edit".into(),
                vec!["Add, change, move and remove buttons.".into()],
            ));
        }
    }

    fn command_buttons_edit(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, panel: Rect) {
        let k = p.scale;
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let left = panel.x + 12.0 * k;
        let colour_w = 26.0 * k;
        let label_x = left + colour_w + 6.0 * k;
        let label_w = 120.0 * k;
        let scope_w = 156.0 * k;
        let (up_w, gone_w) = (30.0 * k, 26.0 * k);
        let line_x = label_x + label_w + 6.0 * k;
        let scope_x = panel.right() - 24.0 * k - gone_w - 4.0 * k - up_w - 6.0 * k - scope_w;
        let line_w = scope_x - 6.0 * k - line_x;
        p.text(&small, label_x, panel.y + 8.0 * k, "Label");
        p.text(&small, line_x, panel.y + 8.0 * k, "Chat line");
        p.text(&small, scope_x, panel.y + 8.0 * k, "Shown for");
        let foot = Self::buttons_footer(p, panel);
        let area = Rect::new(
            panel.x,
            panel.y + 28.0 * k,
            panel.w,
            foot.y - 8.0 * k - (panel.y + 28.0 * k),
        );
        let rows: Vec<(Scope, usize, CommandButton)> = self
            .command_buttons
            .all()
            .into_iter()
            .map(|(s, i, b)| (s, i, b.clone()))
            .collect();
        let row_h = 32.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32 + 6.0 * k;
        let offset = kit::scroll(p, ctx, area, content, &mut self.buttons_scroll);
        let top = area.y + 3.0 * k - offset;
        if rows.is_empty() {
            p.text(
                &body,
                left,
                area.y + 4.0 * k,
                "No buttons yet. Click Add Button to make one.",
            );
        }
        let open = self.buttons_list;
        let mut anchors: Vec<(ScopeList, Rect)> = Vec::new();
        let mut remove = None;
        let mut raise = None;
        let mut pick = None;
        p.list.push_clip(area);
        for (n, (scope, i, b)) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = top + n as f32 * row_h;
            let row = Rect::new(left, y, panel.w - 36.0 * k, 26.0 * k);
            if row.bottom() < area.y || row.y > area.bottom() {
                ctx.input.nav.note_hidden(row);
                continue;
            }
            let n32 = u32::try_from(n).unwrap_or(0);
            let colour_r = Rect::new(left, y, colour_w, 26.0 * k);
            self.buttons_controls
                .push((format!("colour {n}"), colour_r));
            let tile = colour_r.inset(2.0 * k);
            if tile_button(p, ctx, tile, b.tile_colour(), b.letter(), false) {
                pick = Some((*scope, *i));
            }
            if ctx.input.hover(&colour_r) {
                self.tip = Some((
                    "Colour".into(),
                    vec!["Picks the colour of this button's tile.".into()],
                ));
            }
            let label_r = Rect::new(label_x, y, label_w, 26.0 * k);
            let line_r = Rect::new(line_x, y, line_w, 26.0 * k);
            self.buttons_controls.push((format!("label {n}"), label_r));
            self.buttons_controls.push((format!("line {n}"), line_r));
            let mut label = b.label.clone();
            kit::text_box_holding(
                p,
                ctx,
                label_r,
                &mut label,
                &mut self.typing_field,
                LABEL_FIELD + n32,
                crate::ui::paint::Align::Left,
                LABEL_MOST,
            );
            let mut line = b.line.clone();
            kit::text_box_holding(
                p,
                ctx,
                line_r,
                &mut line,
                &mut self.typing_field,
                LINE_FIELD + n32,
                crate::ui::paint::Align::Left,
                LINE_MOST,
            );
            if label != b.label || line != b.line {
                self.command_buttons.replace(
                    *scope,
                    *i,
                    CommandButton {
                        label,
                        line,
                        ..b.clone()
                    },
                );
            }
            let scope_r = Rect::new(scope_x, y, scope_w, 26.0 * k);
            let this = ScopeList(*scope, *i);
            self.buttons_controls
                .push((format!("shown for {n}"), scope_r));
            if kit::dropdown_box(p, ctx, scope_r, scope.name(), open == Some(this), true) {
                self.buttons_list = (open != Some(this)).then_some(this);
            }
            anchors.push((this, scope_r));
            if ctx.input.hover(&scope_r) && open.is_none() {
                self.tip = Some((
                    "Shown for".into(),
                    vec!["Which of your characters show this button.".into()],
                ));
            }
            let up_r = Rect::new(scope_r.right() + 6.0 * k, y, up_w, 26.0 * k);
            let first = n == 0;
            self.buttons_controls.push((format!("up {n}"), up_r));
            if kit::button(p, ctx, up_r, "", !first) {
                raise = Some((*scope, *i));
            }
            let side = 12.0 * k;
            let fade = p.fade;
            if first {
                p.fade *= 0.4;
            }
            crate::ui::hud::glyphs::draw(
                p,
                crate::ui::hud::glyphs::UP_ARROW,
                Rect::new(
                    up_r.x + (up_r.w - side) / 2.0,
                    up_r.y + (up_r.h - side) / 2.0,
                    side,
                    side,
                ),
                0xFFEF_E6D2,
                0xFF00_0000,
            );
            p.fade = fade;
            if !first && ctx.input.hover(&up_r) {
                self.tip = Some((
                    "Move Up".into(),
                    vec!["Moves this button one place up.".into()],
                ));
            }
            let gone_r = Rect::new(up_r.right() + 4.0 * k, y, gone_w, 26.0 * k);
            self.buttons_controls.push((format!("remove {n}"), gone_r));
            if kit::button(p, ctx, gone_r, "x", true) {
                remove = Some((*scope, *i));
            }
            if ctx.input.hover(&gone_r) {
                self.tip = Some(("Remove".into(), vec!["Removes this button.".into()]));
            }
        }
        p.list.pop_clip();
        let add = Rect::new(left, foot.y, 120.0 * k, 28.0 * k);
        self.buttons_controls.push(("Add Button".into(), add));
        self.buttons_controls.push(("Done".into(), foot));
        if kit::button(p, ctx, add, "Add Button", true) {
            self.command_buttons
                .add(Scope::Character, CommandButton::default());
            self.buttons_list = None;
            // The new row's label takes the keyboard, scrolled into view.
            let n =
                u32::try_from(self.command_buttons.list(Scope::Character).len() - 1).unwrap_or(0);
            self.typing_field = LABEL_FIELD + n;
            self.buttons_scroll = f32::MAX;
        }
        if kit::button(p, ctx, foot, "Done", true) {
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
        // The open list, over the rows below it; one whose row scrolled away closes.
        let anchor = anchors
            .iter()
            .find(|(l, _)| Some(*l) == self.buttons_list)
            .map(|(_, r)| *r);
        if let (Some(ScopeList(scope, i)), Some(anchor)) = (self.buttons_list, anchor) {
            let names = Scope::ALL.map(Scope::name);
            let list = kit::dropdown_list_rect(p, anchor, names.len());
            self.buttons_controls.push(("list".into(), list));
            if let Some(c) = kit::dropdown_list(
                p,
                ctx,
                anchor,
                &names,
                scope.index(),
                &mut self.buttons_list_top,
            ) {
                self.command_buttons.move_to(scope, i, Scope::ALL[c]);
                self.buttons_list = None;
                self.typing_field = 0;
            } else if kit::dropdown_dismissed(p, ctx, anchor, names.len()) {
                self.buttons_list = None;
            }
        } else if anchor.is_none() {
            self.buttons_list = None;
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
            colour: b.tile_colour(),
            letter: b.letter(),
        }),
    }
}

impl Windows {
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

    /// The palette for the button being given a colour: a tile of each colour with its letter,
    /// and Cancel.
    fn command_buttons_colours(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, panel: Rect) {
        let Some((scope, i)) = self.buttons_picking else {
            return;
        };
        let Some(button) = self.command_buttons.list(scope).get(i).cloned() else {
            self.buttons_picking = None;
            return;
        };
        let k = p.scale;
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let left = panel.x + 12.0 * k;
        let right = panel.right() - 24.0 * k;
        let heading = format!("Colour for {}", button.shown());
        let heading = p.fit(&small, &heading, right - left);
        p.text(&small, left, panel.y + 8.0 * k, &heading);
        let (cell, gap) = (40.0 * k, 6.0 * k);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let cols = ((right - left + gap) / (cell + gap)).floor().max(1.0) as usize;
        let top = panel.y + 30.0 * k;
        let letter = button.letter();
        let mut picked = None;
        for (n, (name, colour)) in PALETTE.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                left + (n % cols) as f32 * (cell + gap),
                top + (n / cols) as f32 * (cell + gap),
                cell,
                cell,
            );
            self.buttons_controls.push((format!("colour {name}"), r));
            let lit = *colour == button.tile_colour();
            if tile_button(p, ctx, r.inset(4.0 * k), *colour, letter, lit) {
                picked = Some(*colour);
            }
            if ctx.input.hover(&r) {
                self.tip = Some(((*name).to_owned(), Vec::new()));
            }
        }
        let foot = Self::buttons_footer(p, panel);
        self.buttons_controls.push(("Cancel".into(), foot));
        let cancel = kit::button(p, ctx, foot, "Cancel", true);
        if let Some(colour) = picked {
            self.command_buttons
                .replace(scope, i, button.with_colour(colour));
        }
        if picked.is_some() || cancel {
            self.buttons_picking = None;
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
                ..CommandButton::new("Start", "/ra start").with_colour(0xFF2E_4A9E)
            },
            CommandButton::new("Snow\tangel", "*snow angel*"),
            CommandButton::new("", "@home"),
        ];
        let file = ButtonsFile {
            buttons: buttons.clone(),
            bar: BTreeMap::from([(3, 0x1234)]),
        };
        let text = to_text(&file);
        assert!(
            text.contains("button\tStart\t/ra start\t#2E4A9E\t00001234\n"),
            "{text}"
        );
        assert!(text.contains("slot\t3\t00001234\n"), "{text}");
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
             slot\t12\t2\nnonsense\nbutton\tC\n",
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
