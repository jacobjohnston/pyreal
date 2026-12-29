//! Equipment sets, the Character window's Sets tab: named sets of what to wear and hold, each
//! slot worn, left alone or taken off. Equip, a double-click or a set's shortcut bar slot puts a
//! set on ([`UiRequest::EquipSet`]); the client model works out the order.
//!
//! A character's sets are kept per world in a small text file in the settings folder
//! ([`file_name`]). A set stands in a shortcut bar slot the way a command button does: the
//! Command Buttons' bar map keeps the slot, with the set's id.

use std::path::{Path, PathBuf};

use pyreal_client_contract::view::{EquipSet, EquipSetSlot};
use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;
use pyreal_rules::slots::loc;

use super::Windows;
use crate::art::{AcArt as _, Family};
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The name box's keyboard id.
const NAME_FIELD: u32 = 0x0C4A_7C00;
/// The most characters a set's name holds.
const NAME_MOST: usize = 40;
/// The main hand's locations.
const MAIN: u32 = loc::MELEE_WEAPON | loc::MISSILE_WEAPON | loc::HELD | loc::TWO_HANDED;
/// The gold of a set's corner mark and of the Worn tag.
const GOLD: u32 = 0xFFFF_CF6A;
/// The red of an item that is not in the packs.
const MISSING: u32 = 0xFFF0_6A5A;
/// The width of a picture button, in layout units.
const ICON_W: f32 = 34.0;
/// The width of a slot's choice button and its gap, in layout units.
const CHIP_W: f32 = 30.0;
/// The width of a slot row's include box, in layout units.
const CHECK_W: f32 = 26.0;

/// What a set does with a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Its item goes on.
    Wear,
    /// The set does not touch it.
    Leave,
    /// What is there comes off.
    TakeOff,
}

impl Choice {
    /// The choices a slot included in the set has, as its row's buttons.
    const SHOWN: [Self; 2] = [Self::Wear, Self::TakeOff];

    const fn label(self) -> &'static str {
        match self {
            Self::Wear => "Wear",
            Self::Leave => "Leave",
            Self::TakeOff => "Take Off",
        }
    }

    /// The choice's button picture.
    const fn icon(self) -> &'static str {
        match self {
            Self::Wear => "icon.cuirass",
            Self::Leave => "",
            Self::TakeOff => "icon.bag",
        }
    }

    /// What the choice's button does, for its tooltip.
    const fn tip(self) -> &'static str {
        match self {
            Self::Wear => "Puts this item on.",
            Self::Leave => "Leaves this slot as it is.",
            Self::TakeOff => "Takes off what is in this slot and puts it in your inventory.",
        }
    }

    const fn code(self) -> &'static str {
        match self {
            Self::Wear => "wear",
            Self::Leave => "leave",
            Self::TakeOff => "off",
        }
    }
}

/// One slot of a set: where, what is done there, and the item it remembers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetSlot {
    pub location: u32,
    pub choice: Choice,
    pub item: Option<ObjectId>,
    pub name: String,
}

/// The three held slots, as the tab's rows show them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Weapon,
    OffHand,
    Ammo,
}

impl Held {
    pub const ALL: [Self; 3] = [Self::Weapon, Self::OffHand, Self::Ammo];

    /// The locations the row covers.
    #[must_use]
    pub const fn mask(self) -> u32 {
        match self {
            Self::Weapon => MAIN,
            Self::OffHand => loc::SHIELD,
            Self::Ammo => loc::MISSILE_AMMO,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Weapon => "Weapon",
            Self::OffHand => "Off Hand",
            Self::Ammo => "Ammunition",
        }
    }

    /// Where `item` goes in this row, when it goes there at all.
    #[must_use]
    pub fn location_for(self, item: &Item) -> Option<u32> {
        let valid = item.equip_locations;
        match self {
            Self::Weapon => [
                loc::MELEE_WEAPON,
                loc::TWO_HANDED,
                loc::MISSILE_WEAPON,
                loc::HELD,
            ]
            .into_iter()
            .find(|l| valid & l != 0),
            // A one-handed melee weapon goes in the off hand for dual wield.
            Self::OffHand => (valid & (loc::SHIELD | loc::MELEE_WEAPON) != 0
                && valid & loc::TWO_HANDED == 0)
                .then_some(loc::SHIELD),
            Self::Ammo => (valid & loc::MISSILE_AMMO != 0).then_some(loc::MISSILE_AMMO),
        }
    }

    /// The held row `location` is in.
    #[must_use]
    pub fn of(location: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|h| location & h.mask() != 0)
    }
}

/// A named set.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EquipmentSet {
    pub id: u32,
    pub name: String,
    pub slots: Vec<SetSlot>,
}

impl EquipmentSet {
    /// A set of what `equipped` holds and wears: what is held is worn by the set, the rest is
    /// remembered and left alone.
    #[must_use]
    pub fn from_worn(id: u32, name: &str, equipped: &[Item]) -> Self {
        let slots = equipped
            .iter()
            .filter(|i| i.worn != 0)
            .map(|i| SetSlot {
                location: i.worn,
                choice: if Held::of(i.worn).is_some() {
                    Choice::Wear
                } else {
                    Choice::Leave
                },
                item: Some(i.id),
                name: i.name.clone(),
            })
            .collect();
        Self {
            id,
            name: name.to_owned(),
            slots,
        }
    }

    /// What the set asks the game for.
    #[must_use]
    pub fn request(&self) -> EquipSet {
        EquipSet {
            name: self.shown_name().to_owned(),
            slots: self
                .slots
                .iter()
                .filter_map(|s| match s.choice {
                    Choice::Leave => None,
                    Choice::Wear => s.item.map(|item| EquipSetSlot {
                        location: s.location,
                        item: Some(item),
                        name: s.name.clone(),
                    }),
                    Choice::TakeOff => Some(EquipSetSlot {
                        location: s.location,
                        item: None,
                        name: s.name.clone(),
                    }),
                })
                .collect(),
        }
    }

    /// Its name, or a stand-in while it has none.
    #[must_use]
    pub fn shown_name(&self) -> &str {
        let n = self.name.trim();
        if n.is_empty() {
            "Unnamed Set"
        } else {
            n
        }
    }

    /// The slot of held row `h`.
    #[must_use]
    pub fn held(&self, h: Held) -> Option<&SetSlot> {
        self.slots.iter().find(|s| Held::of(s.location) == Some(h))
    }

    /// Whether the set puts `item` on. The name must fit too: the server gives a destroyed
    /// item's id to a new one.
    #[must_use]
    pub fn wears(&self, item: &Item) -> bool {
        self.slots.iter().any(|s| {
            s.choice == Choice::Wear
                && s.item == Some(item.id)
                && (s.name.is_empty() || s.name == item.name)
        })
    }

    /// The slots that are not held, in the order they were added.
    pub fn worn_slots(&self) -> impl Iterator<Item = (usize, &SetSlot)> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| Held::of(s.location).is_none())
    }

    /// The items its tile shows: the weapon, and the off hand or ammunition in the corner. With
    /// nothing held, the first thing it puts on.
    #[must_use]
    pub fn tile_items(&self) -> (Option<ObjectId>, Option<ObjectId>) {
        let worn = |h| {
            self.held(h)
                .filter(|s| s.choice == Choice::Wear)
                .and_then(|s| s.item)
        };
        let first = || {
            self.slots
                .iter()
                .find(|s| s.choice == Choice::Wear)
                .and_then(|s| s.item)
        };
        let corner = worn(Held::OffHand).or_else(|| worn(Held::Ammo));
        match worn(Held::Weapon) {
            Some(w) => (Some(w), corner),
            None => (corner.or_else(first), None),
        }
    }

    /// What its row says under its name: what it puts on, and what it takes off.
    #[must_use]
    pub fn summary(&self) -> String {
        let on: Vec<&str> = self
            .slots
            .iter()
            .filter(|s| s.choice == Choice::Wear && s.item.is_some())
            .map(|s| s.name.as_str())
            .collect();
        let off = self.slots.iter().any(|s| s.choice == Choice::TakeOff);
        let mut text = match on.len() {
            0 => "Puts nothing on".to_owned(),
            1..=3 => on.join(", "),
            n => format!("{}, {} and {} more", on[0], on[1], n - 2),
        };
        if off {
            text.push_str(", takes some off");
        }
        text
    }

    /// Whether what `equipped` holds and wears is what the set asks for.
    #[must_use]
    pub fn is_worn(&self, equipped: &[Item]) -> bool {
        let mut asks = false;
        for s in &self.slots {
            match (s.choice, s.item) {
                (Choice::Wear, Some(id)) => {
                    asks = true;
                    if !equipped
                        .iter()
                        .any(|i| i.id == id && i.worn & s.location != 0)
                    {
                        return false;
                    }
                }
                (Choice::TakeOff, _) => {
                    asks = true;
                    if equipped.iter().any(|i| i.worn & s.location != 0) {
                        return false;
                    }
                }
                _ => {}
            }
        }
        asks
    }

    /// Choose `choice` for held row `h`. Wear needs an item there; Take Off with none empties
    /// the whole row.
    pub fn choose_held(&mut self, h: Held, choice: Choice) {
        match (
            self.slots
                .iter()
                .position(|s| Held::of(s.location) == Some(h)),
            choice,
        ) {
            (Some(i), Choice::Leave) if self.slots[i].item.is_none() => {
                self.slots.remove(i);
            }
            (Some(i), c) if c != Choice::Wear || self.slots[i].item.is_some() => {
                self.slots[i].choice = c;
            }
            (None, Choice::TakeOff) => self.slots.push(SetSlot {
                location: h.mask(),
                choice: Choice::TakeOff,
                item: None,
                name: String::new(),
            }),
            _ => {}
        }
    }

    /// Put `item` in held row `h`, worn. Answers whether it goes there.
    pub fn put_held(&mut self, h: Held, item: &Item) -> bool {
        let Some(location) = h.location_for(item) else {
            return false;
        };
        self.slots.retain(|s| Held::of(s.location) != Some(h));
        self.slots.push(SetSlot {
            location,
            choice: Choice::Wear,
            item: Some(item.id),
            name: item.name.clone(),
        });
        true
    }

    /// Put `item`, armor, clothing or jewelry, in the set, worn, in place of what covers the same
    /// places. A ring or bracelet goes where it is worn now, else on the side the set has free.
    /// Answers whether it goes in.
    pub fn put_worn(&mut self, item: &Item) -> bool {
        let valid = item.equip_locations & !loc::READY_SLOT;
        if valid == 0 {
            return false;
        }
        let taken = |set: &Self, bit: u32| set.slots.iter().any(|s| s.location & bit != 0);
        let location = if item.worn & valid != 0 {
            item.worn & valid
        } else {
            let mut at = valid;
            for (pair, right, left) in [
                (loc::WRIST_WEAR, loc::WRIST_WEAR_RIGHT, loc::WRIST_WEAR_LEFT),
                (
                    loc::FINGER_WEAR,
                    loc::FINGER_WEAR_RIGHT,
                    loc::FINGER_WEAR_LEFT,
                ),
            ] {
                if at & pair == pair {
                    let side = if taken(self, right) { left } else { right };
                    at = (at & !pair) | side;
                }
            }
            at
        };
        self.slots
            .retain(|s| s.location & location == 0 || s.item == Some(item.id));
        self.slots.retain(|s| s.item != Some(item.id));
        self.slots.push(SetSlot {
            location,
            choice: Choice::Wear,
            item: Some(item.id),
            name: item.name.clone(),
        });
        true
    }
}

/// The file, in the settings folder, a character's sets are kept in.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("horizon-sets-{}-{}.txt", safe(address), safe(name))
}

/// A number kept in hexadecimal.
fn hex(field: Option<&str>) -> u32 {
    field
        .map(|v| v.trim().trim_start_matches("0x"))
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .unwrap_or(0)
}

/// A file's sets: a `set id name` line, then a `slot location choice item name` line for each
/// of its slots, tab-separated, the numbers in hexadecimal. A line it cannot read is passed over.
#[must_use]
pub fn parse(text: &str) -> Vec<EquipmentSet> {
    let mut sets: Vec<EquipmentSet> = Vec::new();
    for line in text.lines() {
        let mut f = line.split('\t');
        match f.next() {
            Some("set") => {
                let id = hex(f.next());
                if id != 0 {
                    sets.push(EquipmentSet {
                        id,
                        name: f.next().unwrap_or_default().to_owned(),
                        slots: Vec::new(),
                    });
                }
            }
            Some("slot") => {
                let location = hex(f.next());
                let choice = match f.next() {
                    Some("wear") => Choice::Wear,
                    Some("off") => Choice::TakeOff,
                    _ => Choice::Leave,
                };
                let item = Some(ObjectId(hex(f.next()))).filter(|i| i.0 != 0);
                let name = f.next().unwrap_or_default().to_owned();
                if let Some(set) = sets.last_mut().filter(|_| location != 0) {
                    set.slots.push(SetSlot {
                        location,
                        choice,
                        item,
                        name,
                    });
                }
            }
            _ => {}
        }
    }
    sets
}

/// The text a file keeps for `sets`.
#[must_use]
pub fn to_text(sets: &[EquipmentSet]) -> String {
    let flat = |t: &str| t.replace(['\t', '\r', '\n'], " ");
    let mut text = String::new();
    for set in sets {
        text.push_str(&format!("set\t{:08X}\t{}\n", set.id, flat(&set.name)));
        for s in &set.slots {
            text.push_str(&format!(
                "slot\t{:08X}\t{}\t{:08X}\t{}\n",
                s.location,
                s.choice.code(),
                s.item.map_or(0, |i| i.0),
                flat(&s.name)
            ));
        }
    }
    text
}

/// A character's sets, the file they are kept in, and the tab's state.
#[derive(Debug, Default)]
pub struct EquipmentSets {
    pub sets: Vec<EquipmentSet>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    /// The set chosen in the list.
    pub chosen: Option<u32>,
    /// The set being edited.
    pub editing: Option<u32>,
    scroll: f32,
    /// The editor's armor, clothing and jewelry rows are shown.
    worn_open: bool,
    /// The set whose name the name box holds.
    name_for: Option<u32>,
    /// The set the player asked to delete, until they answer the question.
    pub delete_asked: Option<u32>,
    /// The tab's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// The Character window is to show the Sets tab.
    pub(super) show_tab: bool,
}

impl EquipmentSets {
    /// Read the sets for character `name` on the world at `address` from `dir`, once per
    /// character. Whether they were read now.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) -> bool {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return false;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.sets = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .as_deref()
            .map(parse)
            .unwrap_or_default();
        self.loaded_for = Some(key);
        self.chosen = None;
        self.editing = None;
        self.scroll = 0.0;
        true
    }

    /// Every set's id.
    #[must_use]
    pub fn ids(&self) -> Vec<u32> {
        self.sets.iter().map(|s| s.id).collect()
    }

    /// The set with id `id`.
    #[must_use]
    pub fn find(&self, id: u32) -> Option<&EquipmentSet> {
        self.sets.iter().find(|s| s.id == id)
    }

    fn find_mut(&mut self, id: u32) -> Option<&mut EquipmentSet> {
        self.sets.iter_mut().find(|s| s.id == id)
    }

    /// Add `set`, kept at once.
    pub fn add(&mut self, set: EquipmentSet) {
        self.sets.push(set);
        self.save();
    }

    /// Take set `id` away.
    pub fn remove(&mut self, id: u32) {
        self.sets.retain(|s| s.id != id);
        if self.chosen == Some(id) {
            self.chosen = None;
        }
        if self.editing == Some(id) {
            self.editing = None;
        }
        self.save();
    }

    /// A name for a new set: "Set 1", "Set 2", the first not taken.
    #[must_use]
    pub fn new_name(&self) -> String {
        (1..)
            .map(|n| format!("Set {n}"))
            .find(|n| !self.sets.iter().any(|s| s.name.trim() == n))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, to_text(&self.sets)));
        if let Err(e) = written {
            tracing::warn!("the equipment sets were not kept: {e}");
        }
    }
}

/// `text` in `r`, wrapped to its width from its top.
fn wrapped(p: &mut Painter<'_>, style: &TextStyle, r: Rect, text: &str) {
    let lh = p.line_height(style);
    let mut y = r.y;
    for line in p.wrap(style, text, r.w) {
        if y + lh > r.bottom() + 1.0 {
            break;
        }
        p.text_in(style, Rect::new(r.x, y, r.w, lh), Align::Left, &line);
        y += lh;
    }
}

/// A button showing the piece `icon`, lit while `lit`; `true` when clicked. The picture is dimmed
/// by `dim` when not lit, and further when not `enabled`.
pub(super) fn icon_button(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    icon: &str,
    enabled: bool,
    lit: bool,
    dim: f32,
) -> bool {
    let clicked = kit::button_lit(p, ctx, r, "", enabled, lit);
    button_picture(p, ctx, r, icon, enabled, lit, dim);
    clicked
}

/// The piece `icon` drawn in the middle of button `r`.
fn button_picture(
    p: &mut Painter<'_>,
    ctx: &Ctx<'_>,
    r: Rect,
    icon: &str,
    enabled: bool,
    lit: bool,
    dim: f32,
) {
    if let Some(s) = p.piece(icon) {
        let side = (r.h - 6.0 * p.scale).min(r.w).max(0.0);
        let pressed = if enabled && ctx.input.hover(&r) && ctx.input.down[0] {
            1.0
        } else {
            0.0
        };
        let at = Rect::new(
            r.x + (r.w - side) / 2.0,
            r.y + (r.h - side) / 2.0 + pressed,
            side,
            side,
        );
        let fade = p.fade;
        if !enabled {
            p.fade *= 0.35;
        } else if !lit {
            p.fade *= dim;
        }
        p.sprite(&s, at, crate::draw::WHITE);
        p.fade = fade;
    }
}

/// The item with id `id` the character holds, wears or carries.
#[must_use]
pub fn carried(state: &GameState, id: ObjectId) -> Option<&Item> {
    state
        .equipped
        .iter()
        .chain(&state.pack)
        .chain(
            state
                .side_packs
                .iter()
                .flat_map(|(pack, items)| std::iter::once(pack).chain(items)),
        )
        .find(|i| i.id == id)
}

/// What a set's bar slot's tooltip says under "Equipment Set": what goes where, what comes off,
/// and that the rest stays.
#[must_use]
pub fn tip_lines(set: &EquipmentSet) -> Vec<String> {
    let mut lines = Vec::new();
    for s in &set.slots {
        let place = match Held::of(s.location) {
            Some(Held::Weapon) => "in the weapon slot",
            Some(Held::OffHand) => "in the off hand",
            Some(Held::Ammo) => "in the ammunition slot",
            None => "worn",
        };
        match (s.choice, s.item) {
            (Choice::Wear, Some(_)) => lines.push(format!("{} {place}", s.name)),
            (Choice::TakeOff, _) => lines.push(match Held::of(s.location) {
                Some(h) => format!("Empties the {} slot", h.label().to_lowercase()),
                None => format!(
                    "Takes off what is on the {}",
                    pyreal_rules::slots::slot_name(s.location)
                        .unwrap_or_default()
                        .to_lowercase()
                ),
            }),
            _ => {}
        }
    }
    if lines.len() > 6 {
        let more = lines.len() - 5;
        lines.truncate(5);
        lines.push(format!("And {more} more"));
    }
    lines.push("Everything else stays as it is.".into());
    lines
}

/// Draw a set's tile's extras over its slot `r`: the item in the corner, small, and the gold
/// corner mark. The slot draws the main item itself.
pub fn draw_set_marks(p: &mut Painter<'_>, r: Rect, corner: Option<&Item>) {
    let k = p.scale;
    let icon = kit::icon_rect(r);
    if let Some(sprite) = corner.and_then(|i| p.art.ac_item(i)) {
        let s = icon.w * 0.5;
        let small = Rect::new(icon.right() - s, icon.bottom() - s, s, s);
        p.fill(small.inset(-k), 0xE010_1010);
        p.sprite(&sprite, small, crate::draw::WHITE);
    }
    let (w, t) = (icon.w * 0.3, 2.0 * k);
    p.fill(Rect::new(icon.x, icon.y, w, t), GOLD);
    p.fill(Rect::new(icon.x, icon.y, t, w), GOLD);
}

/// A set in hand: picked up from the tab or a bar slot, it lands on a bar slot; clicked, it
/// is put on.
#[must_use]
pub fn set_in_hand(
    state: &GameState,
    set: &EquipmentSet,
    from_slot: Option<u32>,
    origin: (f32, f32),
) -> crate::ui::Drag {
    let main = set
        .tile_items()
        .0
        .and_then(|id| carried(state, id))
        .cloned();
    crate::ui::Drag {
        item: ObjectId(0),
        from_shortcut: None,
        icon: None,
        look: main,
        spell_look: None,
        origin,
        active: false,
        on_click: (state.in_world && state.connected).then(|| UiRequest::EquipSet(set.request())),
        spell: None,
        from_spell_slot: None,
        component: false,
        stance: None,
        command: None,
        button: Some(super::command_buttons::ButtonDrag {
            id: set.id,
            line: String::new(),
            from_slot,
            send: false,
            ask: false,
            colour: GOLD,
            letter: set.shown_name().chars().next().unwrap_or('?'),
            set: true,
        }),
    }
}

impl Windows {
    /// Read the character's equipment sets when a character comes in, before its command
    /// buttons, whose bar map holds the sets' slots too.
    pub fn follow_equipment_sets(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        if self.equipment_sets.load_for(dir, address, name) {
            self.command_buttons.sets_loaded(&self.equipment_sets.ids());
            self.set_name_typed.clear();
        }
    }

    /// The names of the sets that put `item` on; none while Equipment Sets is off.
    #[must_use]
    pub fn sets_with(&self, item: &Item) -> Vec<&str> {
        self.equipment_sets
            .sets
            .iter()
            .filter(|s| self.sets_shown && s.wears(item))
            .map(EquipmentSet::shown_name)
            .collect()
    }

    /// Open the Character window on its Sets tab.
    pub fn show_sets(&mut self, now: f64) {
        self.open(super::WindowId::Character, now);
        self.equipment_sets.show_tab = true;
    }

    /// The set in shortcut bar slot `slot`; none while Equipment Sets is off.
    #[must_use]
    pub fn bar_set(&self, slot: u32) -> Option<&EquipmentSet> {
        self.command_buttons
            .set_on_bar(slot)
            .filter(|_| self.sets_shown)
            .and_then(|id| self.equipment_sets.find(id))
    }

    /// The Sets tab: the list and its footer, or the set being edited.
    pub(super) fn sets_tab(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        self.equipment_sets.controls.clear();
        if let Some(id) = self.equipment_sets.editing {
            if self.equipment_sets.find(id).is_some() {
                self.set_editor(p, ctx, state, area, id);
                return;
            }
            self.equipment_sets.editing = None;
        }
        self.set_list(p, ctx, state, area, out);
    }

    /// The sets, each a row with its tile, name, summary and Equip; and the footer.
    fn set_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let name_style =
            TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let gold = TextStyle::new(Family::Body, 11.0, GOLD).edge(ctx.colours.edge());
        let (il, _, ir, _) = kit::panel_inset(p);
        let x = area.x + il.max(14.0 * k);
        let right = area.right() - ir.max(14.0 * k);
        let foot = super::stats::frame_foot(p, area);
        let n = self.equipment_sets.sets.len();
        // At the top: how to use a set, or how to make one, over a rule.
        let note_h = 2.0 * p.line_height(&small) + 4.0 * k;
        wrapped(
            p,
            &small,
            Rect::new(x, area.y, right - x, note_h),
            if n == 0 {
                "No sets yet. Put on what a set should hold and wear, then click New."
            } else {
                "Drag a set onto the shortcut bar to equip it with one key. Double-click a set to equip it."
            },
        );
        let rule = area.y + note_h + 2.0 * k;
        p.fill(Rect::new(x, rule, right - x, 1.0 * k), 0x60C8_B27A);
        let top = rule + 6.0 * k;
        let list = Rect::new(x, top, right - x, (foot - top).max(0.0));
        let live = state.in_world && state.connected;
        let row_h = 50.0 * k;
        // The sets, then the New button under the last.
        let scroll =
            kit::ScrollList::begin(p, ctx, list, n + 1, row_h, &mut self.equipment_sets.scroll);
        let mut equip: Option<u32> = None;
        let mut edit: Option<u32> = None;
        let mut delete: Option<u32> = None;
        let mut picked: Option<u32> = None;
        for i in 0..n {
            let Some(r) = scroll.row(i, row_h) else {
                continue;
            };
            let set = self.equipment_sets.sets[i].clone();
            let chosen = self.equipment_sets.chosen == Some(set.id);
            if chosen || ctx.input.hover(&r) {
                kit::list_highlight(p, r, chosen);
            }
            let slot = 42.0 * k;
            let tile = Rect::new(r.x + 4.0 * k, r.y + (r.h - slot) / 2.0, slot, slot);
            let (main, corner) = set.tile_items();
            let main = main.and_then(|id| carried(state, id));
            let icon = main.and_then(|i| p.art.ac_item(i));
            let pressed = kit::icon_slot_as(
                p,
                ctx,
                tile,
                icon.as_ref(),
                crate::draw::WHITE,
                kit::PLAIN_SLOT,
            );
            draw_set_marks(p, tile, corner.and_then(|id| carried(state, id)));
            if pressed {
                picked = Some(set.id);
            }
            let controls = &mut self.equipment_sets.controls;
            controls.push((format!("tile {}", set.shown_name()), tile));
            controls.push((format!("row {}", set.shown_name()), r));
            // Equip, Edit and Delete, at the row's right.
            let (bw, bh, gap) = (ICON_W * k, 26.0 * k, 4.0 * k);
            let by = r.y + (r.h - bh) / 2.0;
            let first = r.right() - 4.0 * k - 3.0 * bw - 2.0 * gap;
            let at = |n: f32| Rect::new(first + n * (bw + gap), by, bw, bh);
            let (button, edit_r, delete_r) = (at(0.0), at(1.0), at(2.0));
            let tx = tile.right() + 10.0 * k;
            let tw = (button.x - 8.0 * k - tx).max(0.0);
            let name = set.shown_name();
            let name = kit::end_ellipsis(p, &name_style, name, tw - 44.0 * k).0;
            let name = name.as_str();
            p.text_in(
                &name_style,
                Rect::new(tx, r.y + 5.0 * k, tw, 20.0 * k),
                Align::Left,
                name,
            );
            if set.is_worn(&state.equipped) {
                let nw = p.measure(&name_style, name).min(tw);
                p.text_in(
                    &gold,
                    Rect::new(tx + nw + 8.0 * k, r.y + 7.0 * k, 40.0 * k, 18.0 * k),
                    Align::Left,
                    "Worn",
                );
            }
            let summary = kit::end_ellipsis(p, &small, &set.summary(), tw).0;
            p.text_in(
                &small,
                Rect::new(tx, r.y + 26.0 * k, tw, 18.0 * k),
                Align::Left,
                &summary,
            );
            let shown = set.shown_name();
            let controls = &mut self.equipment_sets.controls;
            controls.push((format!("Equip {shown}"), button));
            controls.push((format!("Edit {shown}"), edit_r));
            controls.push((format!("Delete {shown}"), delete_r));
            let tips = [
                (
                    button,
                    "Equip",
                    if live {
                        format!("Puts on {shown}.")
                    } else {
                        "Sets can be put on in the world.".into()
                    },
                ),
                (
                    edit_r,
                    "Edit",
                    format!("Changes the name and slots of {shown}."),
                ),
                (delete_r, "Delete", format!("Deletes {shown}.")),
            ];
            for (b, title, line) in tips {
                if ctx.input.hover(&b) {
                    self.tip = Some((title.into(), vec![line]));
                }
            }
            let equip_hit = icon_button(p, ctx, button, "icon.cuirass", live, false, 1.0);
            let edit_hit = icon_button(p, ctx, edit_r, "icon.quill", true, false, 1.0);
            let delete_hit = icon_button(p, ctx, delete_r, "icon.bin-red", true, false, 1.0);
            if equip_hit {
                equip = Some(set.id);
            } else if edit_hit {
                edit = Some(set.id);
            } else if delete_hit {
                delete = Some(set.id);
            } else if ctx.over(&r) && ctx.input.double_clicked(&r) {
                self.equipment_sets.chosen = Some(set.id);
                equip = live.then_some(set.id);
            } else if ctx.over(&r) && ctx.input.clicked(&r) {
                self.equipment_sets.chosen = Some(set.id);
            }
        }
        let mut new_r = None;
        if let Some(r) = scroll.row(n, row_h) {
            let label = "New";
            let h = 28.0 * k;
            let b = Rect::new(
                r.x + 4.0 * k,
                r.y + (r.h - h) / 2.0,
                kit::button_label_width(p, label) + 52.0 * k,
                h,
            );
            new_r = Some(b);
        }
        let has_any = state.equipped.iter().any(|i| i.worn != 0);
        let new = new_r.is_some_and(|b| self.new_button(p, ctx, b, has_any));
        scroll.end(p, ctx);
        if let Some(id) = picked {
            self.equipment_sets.chosen = Some(id);
            if let Some(set) = self.equipment_sets.find(id) {
                *ctx.drag = Some(set_in_hand(state, set, None, ctx.input.mouse));
            }
        }
        if let Some(set) = equip.and_then(|id| self.equipment_sets.find(id)) {
            out.requests.push(UiRequest::EquipSet(set.request()));
        }
        if new {
            let taken: Vec<u32> = self
                .equipment_sets
                .ids()
                .into_iter()
                .chain(self.command_buttons.all().iter().map(|(_, _, b)| b.id))
                .collect();
            let id = super::command_buttons::new_id(&taken);
            let name = self.equipment_sets.new_name();
            self.equipment_sets
                .add(EquipmentSet::from_worn(id, &name, &state.equipped));
            self.equipment_sets.name_for = None;
            self.command_buttons.know_sets(&self.equipment_sets.ids());
            self.equipment_sets.chosen = Some(id);
            self.equipment_sets.editing = Some(id);
        }
        if let Some(id) = edit {
            self.equipment_sets.chosen = Some(id);
            self.equipment_sets.editing = Some(id);
        }
        if delete.is_some() {
            self.equipment_sets.delete_asked = delete;
        }
    }

    /// The "+ New" button over `r`: the plus picture and the word; `true` when clicked.
    fn new_button(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, on: bool) -> bool {
        let k = p.scale;
        let label = "New";
        self.equipment_sets.controls.push((label.to_owned(), r));
        if ctx.input.hover(&r) {
            let line = if on {
                "Makes a new set of what you hold and wear now."
            } else {
                "Put something on to save it as a set."
            };
            self.tip = Some(("New Set".into(), vec![line.into()]));
        }
        let clicked = kit::button(p, ctx, r, "", on);
        let pal = *p.art.palette();
        let colour = if on { pal.label } else { pal.label_disabled };
        let style = TextStyle::new(Family::Body, 14.0, colour).edge(pal.edge);
        let side = r.h - 10.0 * k;
        let tw = p.measure(&style, label);
        let gap = 5.0 * k;
        let left = r.x + (r.w - side - gap - tw) / 2.0;
        button_picture(
            p,
            ctx,
            Rect::new(left, r.y + 5.0 * k, side, side),
            "icon.plus",
            on,
            true,
            1.0,
        );
        p.text_in(
            &style,
            Rect::new(left + side + gap, r.y, tw + 2.0 * k, r.h),
            Align::Left,
            label,
        );
        clicked
    }

    /// The question before a set is deleted.
    pub(super) fn set_delete_question(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        let Some(id) = self.equipment_sets.delete_asked else {
            return;
        };
        let Some(name) = self
            .equipment_sets
            .find(id)
            .map(|s| s.shown_name().to_owned())
        else {
            self.equipment_sets.delete_asked = None;
            return;
        };
        let text = format!("Delete {name}? This can't be undone.");
        if let Some(b) = crate::ui::pregame::dialog_box(
            p,
            ctx,
            "Delete Set",
            &text,
            &["Delete", "Keep"],
            true,
            0,
        ) {
            self.equipment_sets.delete_asked = None;
            if b == 0 {
                self.equipment_sets.remove(id);
                self.command_buttons.know_sets(&self.equipment_sets.ids());
            }
        }
    }

    /// The set being edited: its name, its held rows, its other slots, and an item dropped on a
    /// row put in the set.
    fn set_editor(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        id: u32,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let red = TextStyle::new(Family::Body, 13.0, MISSING).edge(ctx.colours.edge());
        let head = TextStyle::new(Family::Heading, 13.0, GOLD).edge(ctx.colours.edge());
        let (il, _, ir, _) = kit::panel_inset(p);
        let x = area.x + il.max(14.0 * k);
        let right = area.right() - ir.max(14.0 * k);
        let w = right - x;
        let foot = super::stats::frame_foot(p, area);
        let Some(mut set) = self.equipment_sets.find(id).cloned() else {
            return;
        };
        // The name, as the set has it whenever the editor opens on it.
        if self.equipment_sets.name_for != Some(id) {
            self.equipment_sets.name_for = Some(id);
            self.set_name_typed = set.name.clone();
        }
        // At the top: the hint over a rule.
        p.text_in(
            &small,
            Rect::new(x, area.y, w, 18.0 * k),
            Align::Left,
            "Drop an item on a row to put it in the set.",
        );
        p.fill(Rect::new(x, area.y + 20.0 * k, w, 1.0 * k), 0x60C8_B27A);
        // Done at the bottom right.
        let h = 24.0 * k;
        let dw = kit::button_label_width(p, "Done") + 28.0 * k;
        let done_r = Rect::new(right - dw, foot - h - 6.0 * k, dw, h);
        let mut y = area.y + 28.0 * k;
        let field = Rect::new(x, y, w, 26.0 * k);
        let entered = kit::text_box(
            p,
            ctx,
            field,
            &mut self.set_name_typed,
            &mut self.typing_field,
            NAME_FIELD,
        );
        if self.set_name_typed.chars().count() > NAME_MOST {
            self.set_name_typed = self.set_name_typed.chars().take(NAME_MOST).collect();
        }
        let mut changed = false;
        if set.name != self.set_name_typed {
            set.name.clone_from(&self.set_name_typed);
            changed = true;
        }
        y += 34.0 * k;
        // An item let go over a row goes in the set there.
        let released = !ctx.input.down[0];
        let dropped: Option<Item> = ctx
            .drag
            .as_ref()
            .filter(|d| d.active && released && d.button.is_none() && d.spell.is_none())
            .and_then(|d| d.look.clone());
        let row_h = 44.0 * k;
        let mut chips: Vec<(String, Rect)> = vec![("name".into(), field)];
        let tip = &mut self.tip;
        // One row: whether the set includes the slot, the item's picture, the slot's name over
        // the item's, and Wear or Take Off. Leave is a row not included.
        let mut row = |p: &mut Painter<'_>,
                       ctx: &mut Ctx<'_>,
                       r: Rect,
                       label: &str,
                       slot: Option<&SetSlot>|
         -> Option<Choice> {
            let now = slot.map_or(Choice::Leave, |s| s.choice);
            let item = slot.and_then(|s| s.item);
            let mut picked = None;
            let check_r = Rect::new(r.x, r.y, CHECK_W * k, r.h);
            chips.push((format!("{label} include"), check_r));
            if ctx.input.hover(&check_r) {
                *tip = Some((
                    "Include This Slot".into(),
                    vec![
                        "A checked slot is worn or emptied when the set goes on.".into(),
                        "Unchecked slots are ignored.".into(),
                    ],
                ));
            }
            match kit::checkbox(p, ctx, check_r, now != Choice::Leave) {
                Some(true) => {
                    picked = Some(if item.is_some() {
                        Choice::Wear
                    } else {
                        Choice::TakeOff
                    });
                }
                Some(false) => picked = Some(Choice::Leave),
                None => {}
            }
            // The rest of an unchecked row is dimmed.
            let fade = p.fade;
            if now == Choice::Leave {
                p.fade *= 0.45;
            }
            let side = r.h - 6.0 * k;
            let icon_r = Rect::new(check_r.right() + 6.0 * k, r.y + 3.0 * k, side, side);
            let have = item.and_then(|i| carried(state, i));
            let sprite = have.and_then(|i| p.art.ac_item(i));
            kit::icon_slot_as(
                p,
                ctx,
                icon_r,
                sprite.as_ref(),
                crate::draw::WHITE,
                kit::PLAIN_SLOT,
            );
            let widths = [CHIP_W * k; 2];
            let chips_x = r.right() - widths.iter().sum::<f32>();
            let tx = icon_r.right() + 8.0 * k;
            let tw = (chips_x - 6.0 * k - tx).max(0.0);
            let fit =
                |p: &Painter<'_>, style: &TextStyle, t: &str| kit::end_ellipsis(p, style, t, tw).0;
            let top = Rect::new(tx, r.y + 3.0 * k, tw, 18.0 * k);
            let under = Rect::new(tx, r.y + 21.0 * k, tw, 20.0 * k);
            let l = fit(p, &small, label);
            p.text_in(&small, top, Align::Left, &l);
            match (item, have) {
                (Some(_), Some(i)) => {
                    let n = fit(p, &text, &i.name);
                    p.text_in(&text, under, Align::Left, &n);
                }
                (Some(_), None) => {
                    let name = slot.map_or("", |s| s.name.as_str());
                    let n = fit(p, &red, name);
                    p.text_in(&red, under, Align::Left, &n);
                    if ctx.input.hover(&r) && !ctx.input.hover(&check_r) {
                        *tip = Some((
                            name.to_owned(),
                            vec!["This item is not in your packs.".into()],
                        ));
                    }
                }
                (None, _) => {
                    p.text_in(&small, under, Align::Left, "Nothing");
                }
            }
            let mut cx = chips_x;
            for (c, cw) in Choice::SHOWN.into_iter().zip(widths) {
                let cr = Rect::new(cx, r.y + (r.h - 24.0 * k) / 2.0, cw - 2.0 * k, 24.0 * k);
                cx += cw;
                let can = c != Choice::Wear || item.is_some();
                chips.push((format!("{label} {}", c.label()), cr));
                if ctx.input.hover(&cr) {
                    let line = if can {
                        c.tip()
                    } else {
                        "Drop an item on this row to wear it here."
                    };
                    *tip = Some((c.label().to_owned(), vec![line.to_owned()]));
                }
                if icon_button(p, ctx, cr, c.icon(), can, now == c, 0.55) && now != c {
                    picked = Some(c);
                }
            }
            p.fade = fade;
            picked
        };
        for h in Held::ALL {
            let r = Rect::new(x, y, w, row_h);
            if let Some(c) = row(p, ctx, r, h.label(), set.held(h)) {
                set.choose_held(h, c);
                changed = true;
            }
            if let Some(item) = dropped.as_ref().filter(|_| ctx.input.hover(&r)) {
                changed |= set.put_held(h, item);
            }
            ctx.drops.push((r, None));
            y += row_h + 2.0 * k;
        }
        // Armor, clothing and jewelry: a heading with how many the set includes, its rows shown
        // by the expand button.
        y += 6.0 * k;
        let others: Vec<(usize, SetSlot)> = set.worn_slots().map(|(i, s)| (i, s.clone())).collect();
        let open = self.equipment_sets.worn_open;
        let fold = Rect::new(x, y, 26.0 * k, 22.0 * k);
        let caption = "Armor, Clothing and Jewelry";
        self.equipment_sets
            .controls
            .push((caption.to_owned(), fold));
        // Set once the rows, which hold the tooltip, are drawn.
        let fold_tip = ctx.input.hover(&fold).then(|| {
            let what = if open { "Hides" } else { "Shows" };
            (
                caption.to_owned(),
                vec![format!(
                    "{what} the armor, clothing and jewelry this set remembers."
                )],
            )
        });
        if kit::button_lit(p, ctx, fold, "", true, open) {
            self.equipment_sets.worn_open = !open;
        }
        let a = 8.0 * k;
        let (cx, cy) = (fold.x + fold.w / 2.0, fold.y + fold.h / 2.0);
        if open {
            kit::down_arrow(p, Rect::new(cx - a / 2.0, cy - a / 3.0, a, a * 0.66), GOLD);
        } else {
            kit::side_arrow(
                p,
                Rect::new(cx - a / 3.0, cy - a / 2.0, a * 0.66, a),
                false,
                GOLD,
            );
        }
        let count = match others
            .iter()
            .filter(|(_, s)| s.choice != Choice::Leave)
            .count()
        {
            0 => "NONE SELECTED".to_owned(),
            1 => "1 ITEM".to_owned(),
            n => format!("{n} ITEMS"),
        };
        p.text_in(
            &head,
            Rect::new(
                fold.right() + 8.0 * k,
                y,
                (right - fold.right() - 8.0 * k).max(0.0),
                fold.h,
            ),
            Align::Left,
            &format!("ARMOR, CLOTHING AND JEWELRY ({count})"),
        );
        y += 28.0 * k;
        let zone = Rect::new(x, y, w, (done_r.y - 4.0 * k - y).max(0.0));
        if self.equipment_sets.worn_open {
            let mut ry = y;
            for (i, s) in &others {
                if ry + row_h > zone.bottom() {
                    break;
                }
                let label = pyreal_rules::slots::slot_name(s.location).unwrap_or_default();
                if let Some(c) = row(p, ctx, Rect::new(x, ry, w, row_h), &label, Some(s)) {
                    if let Some(slot) = set.slots.get_mut(*i) {
                        slot.choice = c;
                        changed = true;
                    }
                }
                ry += row_h + 2.0 * k;
            }
        }
        if let Some(item) = dropped.as_ref().filter(|_| ctx.input.hover(&zone)) {
            changed |= set.put_worn(item);
        }
        if fold_tip.is_some() {
            self.tip = fold_tip;
        }
        ctx.drops.push((zone, None));
        self.equipment_sets.controls.extend(chips);
        let mut controls = std::mem::take(&mut self.equipment_sets.controls);
        controls.push(("Done".to_owned(), done_r));
        let done = kit::button(p, ctx, done_r, "Done", true) || entered;
        self.equipment_sets.controls = controls;
        if changed {
            if let Some(s) = self.equipment_sets.find_mut(id) {
                *s = set;
            }
            self.equipment_sets.save();
        }
        if done {
            self.equipment_sets.editing = None;
            self.equipment_sets.name_for = None;
            self.typing_field = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, name: &str, valid: u32, worn: u32) -> Item {
        Item {
            id: ObjectId(id),
            name: name.into(),
            equip_locations: valid,
            worn,
            ..Item::default()
        }
    }

    #[test]
    fn a_set_saved_from_what_is_worn_wears_what_is_held_and_leaves_the_rest() {
        let worn = [
            item(2, "Long Sword", loc::MELEE_WEAPON, loc::MELEE_WEAPON),
            item(3, "Kite Shield", loc::SHIELD, loc::SHIELD),
            item(9, "Breastplate", loc::CHEST_ARMOR, loc::CHEST_ARMOR),
        ];
        let set = EquipmentSet::from_worn(7, "Sword and Board", &worn);
        let asks = set.request();
        assert_eq!(asks.name, "Sword and Board");
        let on: Vec<_> = asks.slots.iter().map(|s| (s.item, s.location)).collect();
        assert_eq!(
            on,
            [
                (Some(ObjectId(2)), loc::MELEE_WEAPON),
                (Some(ObjectId(3)), loc::SHIELD)
            ]
        );
        assert!(set.is_worn(&worn));
        assert_eq!(set.tile_items(), (Some(ObjectId(2)), Some(ObjectId(3))));
        assert_eq!(set.summary(), "Long Sword, Kite Shield");
    }

    #[test]
    fn a_dagger_goes_in_the_off_hand_and_a_greatsword_does_not() {
        let dagger = item(4, "Dagger", loc::MELEE_WEAPON, 0);
        let great = item(1, "Greatsword", loc::TWO_HANDED, 0);
        let mut set = EquipmentSet::default();
        assert!(set.put_held(Held::Weapon, &great));
        assert!(!set.put_held(Held::OffHand, &great));
        assert!(set.put_held(Held::OffHand, &dagger));
        assert_eq!(
            set.held(Held::OffHand).map(|s| s.location),
            Some(loc::SHIELD)
        );
        // Another weapon replaces the first.
        assert!(set.put_held(Held::Weapon, &dagger));
        assert_eq!(
            set.held(Held::Weapon).map(|s| s.location),
            Some(loc::MELEE_WEAPON)
        );
        assert_eq!(set.slots.len(), 2);
    }

    #[test]
    fn take_off_with_no_item_empties_the_row_and_leave_forgets_it() {
        let mut set = EquipmentSet::default();
        set.choose_held(Held::OffHand, Choice::Wear);
        assert!(set.slots.is_empty(), "Wear needs an item");
        set.choose_held(Held::OffHand, Choice::TakeOff);
        let asks = set.request();
        assert_eq!(asks.slots.len(), 1);
        assert_eq!(asks.slots[0].item, None);
        assert_eq!(asks.slots[0].location, loc::SHIELD);
        set.choose_held(Held::OffHand, Choice::Leave);
        assert!(set.slots.is_empty());
    }

    #[test]
    fn rings_go_on_the_free_side_and_armor_replaces_what_covers_the_same_places() {
        let mut set = EquipmentSet::default();
        assert!(set.put_worn(&item(20, "Ring", loc::FINGER_WEAR, 0)));
        assert!(set.put_worn(&item(21, "Ring", loc::FINGER_WEAR, 0)));
        let sides: Vec<u32> = set.slots.iter().map(|s| s.location).collect();
        assert_eq!(sides, [loc::FINGER_WEAR_RIGHT, loc::FINGER_WEAR_LEFT]);
        assert!(set.put_worn(&item(
            30,
            "Coat",
            loc::CHEST_ARMOR | loc::UPPER_ARM_ARMOR,
            0
        )));
        assert!(set.put_worn(&item(31, "Breastplate", loc::CHEST_ARMOR, 0)));
        assert!(set.slots.iter().all(|s| s.item != Some(ObjectId(30))));
        assert!(!set.put_worn(&item(2, "Long Sword", loc::MELEE_WEAPON, 0)));
    }

    #[test]
    fn sets_are_kept_in_their_file_and_read_back() {
        let mut set = EquipmentSet::from_worn(
            0x1234,
            "Dual\tDaggers",
            &[item(4, "Dagger", loc::MELEE_WEAPON, loc::MELEE_WEAPON)],
        );
        set.choose_held(Held::OffHand, Choice::TakeOff);
        let back = parse(&to_text(&[set.clone()]));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "Dual Daggers");
        assert_eq!(back[0].slots, set.slots);
        assert_eq!(parse("junk\nslot\t1\twear\t2\tno set yet\n"), []);
    }
}
