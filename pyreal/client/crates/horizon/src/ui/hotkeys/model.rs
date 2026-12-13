//! The pure part of the player's hotkeys, ported from RynthCore's `HotkeyModel.cs`: key names and
//! combo text both ways, the built-in actions and what Pyreal does for each, matching a key press
//! against the bindings, the typing rule, conflict warnings, the `/rc hotkey` parser and the file's
//! text, which is RynthCore's `hotkeys.txt` as it is.

use std::fmt;

use pyreal_rynthai_panel::Key;

use crate::ui::panels::WindowId;

pub const VK_BACK: u32 = 0x08;
pub const VK_TAB: u32 = 0x09;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_SHIFT: u32 = 0x10;
pub const VK_CONTROL: u32 = 0x11;
pub const VK_MENU: u32 = 0x12;
pub const VK_PAUSE: u32 = 0x13;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_SPACE: u32 = 0x20;
pub const VK_PRIOR: u32 = 0x21;
pub const VK_NEXT: u32 = 0x22;
pub const VK_END: u32 = 0x23;
pub const VK_HOME: u32 = 0x24;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;
pub const VK_INSERT: u32 = 0x2D;
pub const VK_DELETE: u32 = 0x2E;
pub const VK_LWIN: u32 = 0x5B;
pub const VK_RWIN: u32 = 0x5C;
pub const VK_APPS: u32 = 0x5D;
pub const VK_NUMPAD0: u32 = 0x60;
pub const VK_MULTIPLY: u32 = 0x6A;
pub const VK_ADD: u32 = 0x6B;
pub const VK_SUBTRACT: u32 = 0x6D;
pub const VK_DECIMAL: u32 = 0x6E;
pub const VK_DIVIDE: u32 = 0x6F;
pub const VK_F1: u32 = 0x70;
pub const VK_F24: u32 = 0x87;
pub const VK_SCROLL: u32 = 0x91;
pub const VK_LSHIFT: u32 = 0xA0;
pub const VK_RSHIFT: u32 = 0xA1;
pub const VK_LCONTROL: u32 = 0xA2;
pub const VK_RCONTROL: u32 = 0xA3;
pub const VK_LMENU: u32 = 0xA4;
pub const VK_RMENU: u32 = 0xA5;
pub const VK_OEM_3: u32 = 0xC0;

/// Ctrl, Alt and Shift held with a key, as bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Mods(pub u8);

impl Mods {
    pub const NONE: Self = Self(0);
    pub const CTRL: Self = Self(1);
    pub const ALT: Self = Self(2);
    pub const SHIFT: Self = Self(4);

    #[must_use]
    pub const fn has(self, m: Self) -> bool {
        self.0 & m.0 != 0
    }

    /// The modifiers held: Ctrl, Alt and Shift as the keyboard has them.
    #[must_use]
    pub const fn held(ctrl: bool, alt: bool, shift: bool) -> Self {
        Self((ctrl as u8) | ((alt as u8) << 1) | ((shift as u8) << 2))
    }
}

impl std::ops::BitOr for Mods {
    type Output = Self;
    fn bitor(self, o: Self) -> Self {
        Self(self.0 | o.0)
    }
}

/// A key (a Win32 virtual key) and the modifiers held with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct KeyCombo {
    pub vk: u32,
    pub mods: Mods,
}

impl KeyCombo {
    #[must_use]
    pub const fn new(vk: u32, mods: Mods) -> Self {
        Self { vk, mods }
    }

    /// No key at all.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.vk == 0
    }
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format(*self))
    }
}

/// The key's own name, for the keys that have one.
fn named(vk: u32) -> Option<String> {
    let c = |vk: u32| char::from_u32(vk).map(String::from);
    Some(match vk {
        0x41..=0x5A | 0x30..=0x39 => return c(vk),
        VK_F1..=VK_F24 => format!("F{}", vk - VK_F1 + 1),
        0x60..=0x69 => format!("Num{}", vk - VK_NUMPAD0),
        VK_MULTIPLY => "Num*".into(),
        VK_ADD => "Num+".into(),
        VK_SUBTRACT => "Num-".into(),
        VK_DECIMAL => "Num.".into(),
        VK_DIVIDE => "Num/".into(),
        VK_BACK => "Backspace".into(),
        VK_TAB => "Tab".into(),
        VK_RETURN => "Enter".into(),
        VK_PAUSE => "Pause".into(),
        VK_ESCAPE => "Esc".into(),
        VK_SPACE => "Space".into(),
        VK_PRIOR => "PageUp".into(),
        VK_NEXT => "PageDown".into(),
        VK_END => "End".into(),
        VK_HOME => "Home".into(),
        VK_LEFT => "Left".into(),
        VK_UP => "Up".into(),
        VK_RIGHT => "Right".into(),
        VK_DOWN => "Down".into(),
        VK_INSERT => "Insert".into(),
        VK_DELETE => "Delete".into(),
        VK_SCROLL => "ScrollLock".into(),
        // The US layout's punctuation: the keys keep their codes on other layouts, and the name
        // is the US one.
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        VK_OEM_3 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => return None,
    })
}

/// Other names a key is read by, besides its own.
const ALIASES: [(&str, u32); 37] = [
    ("PgUp", VK_PRIOR),
    ("PgDn", VK_NEXT),
    ("PageDn", VK_NEXT),
    ("Ins", VK_INSERT),
    ("Del", VK_DELETE),
    ("Escape", VK_ESCAPE),
    ("Return", VK_RETURN),
    ("Spacebar", VK_SPACE),
    ("Back", VK_BACK),
    ("Plus", 0xBB),
    ("Equals", 0xBB),
    ("Minus", 0xBD),
    ("Comma", 0xBC),
    ("Period", 0xBE),
    ("Slash", 0xBF),
    ("Backslash", 0xDC),
    ("Semicolon", 0xBA),
    ("Quote", 0xDE),
    ("Apostrophe", 0xDE),
    ("Backtick", VK_OEM_3),
    ("Grave", VK_OEM_3),
    ("Tilde", VK_OEM_3),
    ("LBracket", 0xDB),
    ("RBracket", 0xDD),
    ("NumMultiply", VK_MULTIPLY),
    ("NumAdd", VK_ADD),
    ("NumPlus", VK_ADD),
    ("NumSubtract", VK_SUBTRACT),
    ("NumMinus", VK_SUBTRACT),
    ("NumDecimal", VK_DECIMAL),
    ("NumDivide", VK_DIVIDE),
    ("Scroll", VK_SCROLL),
    // The game's own names for a few keys, as Pyreal's key bindings page shows them.
    ("UpArrow", VK_UP),
    ("DownArrow", VK_DOWN),
    ("LeftArrow", VK_LEFT),
    ("RightArrow", VK_RIGHT),
    ("ScrollLck", VK_SCROLL),
];

/// The key a name reads as, its case aside: a key's own name or one of its other names.
fn vk_by_name(name: &str) -> Option<u32> {
    if let Some(vk) = (0..=0xFF).find(|vk| named(*vk).is_some_and(|n| n.eq_ignore_ascii_case(name)))
    {
        return Some(vk);
    }
    if let Some((_, vk)) = ALIASES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        return Some(*vk);
    }
    let lower = name.to_ascii_lowercase();
    for p in ["numpad", "kp"] {
        if let Some(d) = lower.strip_prefix(p) {
            if let Ok(n @ 0..=9) = d.parse::<u32>() {
                return Some(VK_NUMPAD0 + n);
            }
        }
    }
    None
}

/// The key's name ("F1", "Num5", "PageUp", ";"), or "Key 0x.." for one without a name.
#[must_use]
pub fn key_name(vk: u32) -> String {
    named(vk).unwrap_or_else(|| format!("Key 0x{vk:02X}"))
}

/// Shift, Ctrl, Alt (either side) and the Windows keys: held with a key, never bound alone.
#[must_use]
pub const fn is_modifier_key(vk: u32) -> bool {
    matches!(
        vk,
        VK_SHIFT
            | VK_CONTROL
            | VK_MENU
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
            | VK_APPS
    )
}

/// A key a hotkey may use: any named key but Esc, which cancels and closes things.
#[must_use]
pub fn is_bindable(vk: u32) -> bool {
    vk != VK_ESCAPE && named(vk).is_some()
}

#[must_use]
pub const fn is_function_key(vk: u32) -> bool {
    vk >= VK_F1 && vk <= VK_F24
}

/// A key that types nothing in a text box: an F key, Pause or Scroll Lock. These fire while the
/// player is typing too.
#[must_use]
pub const fn types_nothing(vk: u32) -> bool {
    is_function_key(vk) || vk == VK_PAUSE || vk == VK_SCROLL
}

/// A combo as it is written: "Ctrl+Shift+F1", or "(none)".
#[must_use]
pub fn format(c: KeyCombo) -> String {
    if c.is_empty() {
        return "(none)".to_owned();
    }
    let mut s = String::new();
    if c.mods.has(Mods::CTRL) {
        s.push_str("Ctrl+");
    }
    if c.mods.has(Mods::ALT) {
        s.push_str("Alt+");
    }
    if c.mods.has(Mods::SHIFT) {
        s.push_str("Shift+");
    }
    s.push_str(&key_name(c.vk));
    s
}

/// The keys there are, for the sentence that says a key's name isn't one.
pub const KEY_LIST: &str = "The keys are A to Z, 0 to 9, F1 to F24, Num0 to Num9, Num* Num+ Num- Num. Num/, Home End PageUp PageDown Insert Delete, Up Down Left Right, Space Tab Enter Backspace, Minus, and the keys ; = , . / ` [ \\ ] '.";

/// "Ctrl+Shift+F1", "alt+num+", "Shift + PgDn": spaces and case don't matter. The modifiers come
/// first, each followed by `+`, and what is left is the key's name.
///
/// # Errors
/// The sentence for the player: no key, a modifier alone, a name that is no key, or Esc.
pub fn parse(text: &str) -> Result<KeyCombo, String> {
    let s: String = text.chars().filter(|c| *c != ' ' && *c != '\t').collect();
    if s.is_empty() {
        return Err("No key given.".to_owned());
    }
    let mut s = s.as_str();
    let mut mods = Mods::NONE;
    // No modifier is left when `+` is alone or at the end: then it is a key.
    while let Some(plus) = s.find('+').filter(|p| *p > 0 && *p != s.len() - 1) {
        let m = match s[..plus].to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "ctl" => Mods::CTRL,
            "alt" => Mods::ALT,
            "shift" => Mods::SHIFT,
            _ => break,
        };
        mods = mods | m;
        s = &s[plus + 1..];
    }
    if matches!(
        s.to_ascii_lowercase().as_str(),
        "ctrl" | "control" | "alt" | "shift"
    ) {
        return Err(
            "A modifier alone can't be a hotkey. Add a key to it, as in Ctrl+F1.".to_owned(),
        );
    }
    let Some(vk) = vk_by_name(s) else {
        return Err(format!("Unknown key '{s}'. {KEY_LIST}"));
    };
    if vk == VK_ESCAPE {
        return Err("Esc can't be a hotkey. It cancels and closes things.".to_owned());
    }
    Ok(KeyCombo::new(vk, mods))
}

// ── The actions ─────────────────────────────────────────────────────────

/// What Pyreal does for a built-in action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// The RynthAi dashboard's Start and Stop.
    Run,
    /// One of the dashboard's switches, turned the other way.
    Switch(Key),
    /// Cast every buff again now (true), or stop doing so.
    Rebuff(bool),
    /// A chat line the client's automation reads, `{0}` the binding's parameter.
    Chat(&'static str),
    /// Open or close one of Pyreal's windows.
    Window(WindowId),
    /// Open the plugin panel, as the dashboard's Lua button does.
    PluginPanel,
}

/// A built-in action: RynthCore's id and name, its group in the list (empty for the first), a
/// tip, the name of its parameter for one that takes one, and what Pyreal does for it, or why
/// Pyreal leaves it out.
#[derive(Debug, Clone, Copy)]
pub struct HotkeyAction {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub tip: &'static str,
    pub param: Option<&'static str>,
    pub does: Result<Does, &'static str>,
}

impl HotkeyAction {
    #[must_use]
    pub const fn has_param(&self) -> bool {
        self.param.is_some()
    }

    /// Pyreal can do it, so it is listed and can be picked or typed.
    #[must_use]
    pub const fn offered(&self) -> bool {
        self.does.is_ok()
    }

    /// The RynthCore panel it opens or closes, for a panel action.
    #[must_use]
    pub fn panel(&self) -> Option<&'static str> {
        self.id.strip_prefix(PANEL_PREFIX)
    }
}

/// The action id of a binding that runs its chat command.
pub const COMMAND: &str = "command";
pub const PANEL_PREFIX: &str = "panel:";
pub const VTANK_PREFIX: &str = "vt:";
/// The list's group of VirindiTank's hotkey actions, by VTank's names.
pub const VTANK_GROUP: &str = "More bot actions";
/// The action that sets the meta's state: its binding's command is the state's name.
pub const META_STATE_ID: &str = "vt:metastate";

const fn act(id: &'static str, name: &'static str, does: Does) -> HotkeyAction {
    HotkeyAction {
        id,
        name,
        group: "",
        tip: "",
        param: None,
        does: Ok(does),
    }
}

const fn lacks(id: &'static str, name: &'static str, why: &'static str) -> HotkeyAction {
    HotkeyAction {
        id,
        name,
        group: "",
        tip: "",
        param: None,
        does: Err(why),
    }
}

const fn tip(mut a: HotkeyAction, tip: &'static str) -> HotkeyAction {
    a.tip = tip;
    a
}

const fn more(mut a: HotkeyAction) -> HotkeyAction {
    a.group = VTANK_GROUP;
    a
}

/// The built-ins, in the order the list shows them, with RynthCore's ids so its file keeps
/// working. Those Pyreal can't do are kept, with why, and are never offered.
pub static BUILT_INS: [HotkeyAction; 49] = [
    act("macro", "Start/stop the macro", Does::Run),
    act("combat", "Toggle Combat", Does::Switch(Key::Combat)),
    act("buffing", "Toggle Buffing", Does::Switch(Key::Buffing)),
    act("navigation", "Toggle Navigation", Does::Switch(Key::Navigation)),
    act("looting", "Toggle Looting", Does::Switch(Key::Looting)),
    act("meta", "Toggle Meta", Does::Switch(Key::Meta)),
    tip(
        act("forcerebuff", "Force rebuff", Does::Rebuff(true)),
        "Casts every buff again now, as the dashboard's Force Rebuff does.",
    ),
    tip(
        act("heal", "Heal now (one touch)", Does::Chat("/ra heal")),
        "Uses the best you have for health now, whatever the lines say, as /ra heal does.",
    ),
    tip(
        act(
            "stamina",
            "Restore stamina now (one touch)",
            Does::Chat("/ra stam"),
        ),
        "Uses the best you have for stamina now, whatever the lines say, as /ra stam does.",
    ),
    tip(
        act(
            "mana",
            "Restore mana now (one touch)",
            Does::Chat("/ra mana"),
        ),
        "Uses the best you have for mana now, whatever the lines say, as /ra mana does.",
    ),
    tip(
        act(
            "patrol",
            "Start dungeon patrol",
            Does::Chat("/ra dunnav-patrol"),
        ),
        "Starts a dungeon patrol from where you stand, as /ra dunnav-patrol does.",
    ),
    tip(
        act("autosort", "Toggle auto-sort", Does::Switch(Key::Sort)),
        "Turns the dashboard's Sort switch on or off, which sorts loot into its packs.",
    ),
    lacks(
        "reload",
        "Reload the engine",
        "Pyreal has no RynthCore engine to reload.",
    ),
    act(
        "panel:RynthAi",
        "Open/close the RynthAi dashboard",
        Does::Window(WindowId::RynthAi),
    ),
    lacks(
        "panel:Radar",
        "Open/close Radar",
        "Pyreal's radar is part of the HUD and has no window to open or close.",
    ),
    act(
        "panel:Dungeon Map",
        "Open/close Dungeon Map",
        Does::Window(WindowId::DungeonMap),
    ),
    act(
        "panel:Inventory",
        "Open/close Inventory",
        Does::Window(WindowId::Inventory),
    ),
    act(
        "panel:Items",
        "Open/close Items",
        Does::Window(WindowId::Items),
    ),
    act(
        "panel:Settings",
        "Open/close Settings",
        Does::Window(WindowId::RynthSettings),
    ),
    lacks(
        "panel:Characters",
        "Open/close Characters",
        "Pyreal has no Characters panel.",
    ),
    lacks(
        "panel:Chat",
        "Open/close Chat",
        "Pyreal's chat is part of the HUD and has no window to open or close.",
    ),
    lacks(
        "panel:Meta",
        "Open/close the Meta editor",
        "Pyreal has no Meta editor window.",
    ),
    act(
        "panel:Nav",
        "Open/close Navigation",
        Does::Window(WindowId::Navigation),
    ),
    tip(
        act(
            "panel:Lua",
            "Open the plugin panel (Lua)",
            Does::PluginPanel,
        ),
        "Opens the plugin panel, which lists the Lua scripts and plugins, as the dashboard's Lua button does.",
    ),
    lacks(
        "panel:Damage",
        "Open/close Monsters",
        "Pyreal has no panel of the damage done to monsters.",
    ),
    lacks(
        "panel:Mini Remote",
        "Open/close Mini Remote",
        "Pyreal's Mini Remote is a drawer of the RynthAi dashboard and has no window of its own.",
    ),
    tip(
        act(
            "panel:Skills",
            "Open/close Skills",
            Does::Window(WindowId::Character),
        ),
        "Opens or closes Pyreal's Character window, which lists the skills.",
    ),
    lacks(
        "panel:Vision",
        "Open/close Vision",
        "Pyreal has no Vision panel.",
    ),
    lacks(
        "panel:Sense",
        "Open/close Sense",
        "Pyreal has no Sense panel to open or close.",
    ),
    lacks(
        "panel:Item Count",
        "Open/close Item Count",
        "Pyreal has no Item Count panel to open or close.",
    ),
    lacks(
        "panel:Spell Bar",
        "Open/close the Rynth spell bar",
        "Pyreal has no Rynth spell bar.",
    ),
    act(
        "panel:Loot Editor",
        "Open/close Loot Editor",
        Does::Window(WindowId::LootEditor),
    ),
    lacks(
        "panel:RynthNav",
        "Open/close RynthNav",
        "Pyreal has no RynthNav panel.",
    ),
    lacks(
        "panel:Bounties",
        "Open/close Bounties (Infinite Leaftide)",
        "This is a panel of RynthILT on Infinite Leaftide, which Pyreal hasn't got.",
    ),
    lacks(
        "panel:Guardian",
        "Open/close Guardian (Infinite Leaftide)",
        "This is a panel of RynthILT on Infinite Leaftide, which Pyreal hasn't got.",
    ),
    // VTank's hotkey actions, by VTank's names.
    more(HotkeyAction {
        id: META_STATE_ID,
        name: "Set the meta state...",
        group: "",
        tip: "Switches the meta to the state you pick, as /vt setmetastate does.",
        param: Some("State"),
        does: Ok(Does::Chat("/vt setmetastate {0}")),
    }),
    more(lacks(
        "vt:targetlock",
        "Target lock",
        "Pyreal's automation has no target lock to set from a key.",
    )),
    more(tip(
        act("vt:cancelforcebuff", "Cancel force buff", Does::Rebuff(false)),
        "Stops a force buff in progress.",
    )),
    more(tip(
        act(
            "vt:meleelow",
            "MeleeLow",
            Does::Chat("/vt opt set defaultmeleeattackheight low"),
        ),
        "Melee attacks go low, as /vt opt set defaultmeleeattackheight low does.",
    )),
    more(tip(
        act(
            "vt:meleemid",
            "MeleeMid",
            Does::Chat("/vt opt set defaultmeleeattackheight medium"),
        ),
        "Melee attacks go to the middle, as /vt opt set defaultmeleeattackheight medium does.",
    )),
    more(tip(
        act(
            "vt:meleehigh",
            "MeleeHigh",
            Does::Chat("/vt opt set defaultmeleeattackheight high"),
        ),
        "Melee attacks go high, as /vt opt set defaultmeleeattackheight high does.",
    )),
    more(lacks(
        "vt:navaddpt",
        "NavAddPt",
        "Pyreal records routes in the Navigation window and has no word that adds a point.",
    )),
    more(tip(
        act("vt:testitem", "TestItem", Does::Chat("/ra loot why")),
        "Says whether RynthAi's looter would loot the selected item and why, as /ra loot why does. It works while RynthAi's looter is picked.",
    )),
    more(lacks(
        "vt:propertydump",
        "PropertyDump",
        "Pyreal has no word that lists an object's properties in chat.",
    )),
    more(tip(
        act("vt:recharge", "Recharge", Does::Chat("/ra recharge")),
        "Tops off one vital now by the top-off lines, as /ra recharge does.",
    )),
    more(lacks(
        "vt:navprio",
        "NavPrio",
        "Pyreal has no word that switches Boost Nav Priority from a key.",
    )),
    more(lacks(
        "vt:lootprio",
        "LootPrio",
        "Pyreal has no word that switches Boost Loot Priority from a key.",
    )),
    more(lacks(
        "vt:navlootprio",
        "NavLootPrio",
        "Pyreal has no word that switches Boost Nav Priority and Boost Loot Priority from a key.",
    )),
    more(lacks(
        "vt:lootthiscont",
        "LootThisCont",
        "Pyreal's automation has no word that loots the container you have open.",
    )),
];

/// Every built-in, in the list's order.
pub fn built_ins() -> impl Iterator<Item = &'static HotkeyAction> + Clone {
    BUILT_INS.iter()
}

/// Actions folded into others, by their old id: VTank's Start/Stop, Navigation, Looting, Combat,
/// Buffing and Force buff ran the built-ins' code, and the Monsters panel is the Damage panel.
/// A saved binding still finds its action.
const FOLDED: [(&str, &str); 7] = [
    ("vt:startstop", "macro"),
    ("vt:navigation", "navigation"),
    ("vt:looting", "looting"),
    ("vt:combat", "combat"),
    ("vt:buffing", "buffing"),
    ("vt:forcebuff", "forcerebuff"),
    ("panel:Monsters", "panel:Damage"),
];

/// The folded actions' typed names, normalised as [`norm`] has them.
const FOLDED_NAMES: [(&str, &str); 5] = [
    ("startstop", "macro"),
    ("start/stop", "macro"),
    ("forcebuff", "forcerebuff"),
    ("monsters", "panel:Damage"),
    ("panel:monsters", "panel:Damage"),
];

/// The chat command a chat action runs for this binding, its parameter filled in.
#[must_use]
pub fn chat_for(line: &str, b: &HotkeyBinding) -> String {
    line.replace("{0}", b.command.trim()).trim().to_owned()
}

/// Lower case, with spaces, `-` and `_` left out.
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// A built-in Pyreal offers, by its id ("combat", "panel:Dungeon Map") or loosely
/// ("panel dungeonmap", "dungeon map", "Toggle Combat").
#[must_use]
pub fn resolve(text: &str) -> Option<&'static HotkeyAction> {
    resolve_among(text, true)
}

/// [`resolve`] over every built-in, those Pyreal leaves out too.
#[must_use]
pub fn resolve_any(text: &str) -> Option<&'static HotkeyAction> {
    resolve_among(text, false)
}

fn resolve_among(text: &str, offered_only: bool) -> Option<&'static HotkeyAction> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let t = match t.get(..6) {
        Some(head) if head.eq_ignore_ascii_case("panel ") => format!("{PANEL_PREFIX}{}", &t[6..]),
        _ => t.to_owned(),
    };
    let n = norm(&t);
    let ok = |a: &&HotkeyAction| !offered_only || a.offered();
    if let Some(a) = built_ins()
        .filter(ok)
        .find(|a| norm(a.id) == n || norm(a.name) == n)
    {
        return Some(a);
    }
    // A panel's title alone.
    if let Some(a) = built_ins()
        .filter(ok)
        .find(|a| a.panel().is_some_and(|p| norm(p) == n))
    {
        return Some(a);
    }
    // A VTank action's id without "vt:" ("targetlock", "meleemid").
    if let Some(a) = built_ins()
        .filter(ok)
        .find(|a| a.group == VTANK_GROUP && norm(a.id) == format!("{VTANK_PREFIX}{n}"))
    {
        return Some(a);
    }
    // A folded action's old id or name ("vt:startstop", "Start/Stop", "Force buff", "monsters").
    let folded = FOLDED
        .iter()
        .find(|(old, _)| old.eq_ignore_ascii_case(&t))
        .or_else(|| FOLDED_NAMES.iter().find(|(old, _)| *old == n))
        .map(|(_, id)| *id)?;
    find(folded).filter(|a| !offered_only || a.offered())
}

/// A built-in by its exact id, or by a folded action's old id.
#[must_use]
pub fn find(id: &str) -> Option<&'static HotkeyAction> {
    let exact = |id: &str| built_ins().find(|a| a.id.eq_ignore_ascii_case(id));
    exact(id).or_else(|| {
        FOLDED
            .iter()
            .find(|(old, _)| old.eq_ignore_ascii_case(id))
            .and_then(|(_, now)| exact(now))
    })
}

/// What the binding does, for lists ("Toggle Combat", "Chat command /ra start", "Meta state
/// Hunting").
#[must_use]
pub fn describe(b: &HotkeyBinding) -> String {
    if b.is_command() {
        return if b.command.is_empty() {
            "Chat command (none yet)".to_owned()
        } else {
            format!("Chat command {}", b.command)
        };
    }
    let Some(a) = find(&b.action) else {
        return format!("Unknown action '{}'", b.action);
    };
    let param = b.command.trim();
    if a.id.eq_ignore_ascii_case(META_STATE_ID) {
        return if param.is_empty() {
            "Meta state (none picked)".to_owned()
        } else {
            format!("Meta state {param}")
        };
    }
    if let Some(p) = a.param {
        return if param.is_empty() {
            format!("{} (no {})", a.name, p.to_lowercase())
        } else {
            format!("{} {param}", a.name)
        };
    }
    if a.group.is_empty() {
        a.name.to_owned()
    } else {
        format!("{} ({})", a.name, a.group)
    }
}

/// An action that takes a parameter, and the text after it: "metastate Hunting" or
/// "vt:metastate Hunting" is Set the meta state with "Hunting". `None` when the text doesn't
/// start with one.
#[must_use]
pub fn resolve_with_param(text: &str) -> Option<(&'static HotkeyAction, String)> {
    let t = text.trim();
    t.char_indices()
        .filter(|(i, c)| *c == ' ' && *i > 0)
        .find_map(|(sp, _)| {
            resolve(&t[..sp])
                .filter(|a| a.has_param())
                .map(|a| (a, t[sp + 1..].trim().to_owned()))
        })
}

/// One hotkey: the combo, a built-in action's id or [`COMMAND`], its chat command or parameter,
/// and whether it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub combo: KeyCombo,
    pub action: String,
    pub command: String,
    pub enabled: bool,
}

impl HotkeyBinding {
    #[must_use]
    pub fn new(combo: KeyCombo, action: &str, command: &str) -> Self {
        Self {
            combo,
            action: action.to_owned(),
            command: command.to_owned(),
            enabled: true,
        }
    }

    #[must_use]
    pub fn is_command(&self) -> bool {
        self.action.eq_ignore_ascii_case(COMMAND)
    }

    /// Pyreal can run it: a chat command, or a built-in it offers.
    #[must_use]
    pub fn available(&self) -> bool {
        self.is_command() || find(&self.action).is_some_and(HotkeyAction::offered)
    }

    /// It fires on its key: switched on, and something Pyreal can run. A binding whose action
    /// Pyreal lacks is kept and never fires, so its key stays the game's.
    #[must_use]
    pub fn fires(&self) -> bool {
        self.enabled && self.available()
    }
}

// ── Matching ────────────────────────────────────────────────────────────

/// The virtual key a binding is matched on: left and right modifiers fold into Shift, Ctrl and
/// Alt, and the numpad's Enter (the extended Return) gives 0, as the game keeps it for its own.
#[must_use]
pub const fn normalize_vk(vk: u32, extended: bool) -> u32 {
    if vk == VK_RETURN && extended {
        return 0;
    }
    match vk {
        VK_LSHIFT | VK_RSHIFT => VK_SHIFT,
        VK_LCONTROL | VK_RCONTROL => VK_CONTROL,
        VK_LMENU | VK_RMENU => VK_MENU,
        _ => vk,
    }
}

/// The first binding that fires for exactly this key and these modifiers: Ctrl+F1 doesn't fire
/// on Ctrl+Shift+F1.
#[must_use]
pub fn find_binding(bindings: &[HotkeyBinding], pressed: KeyCombo) -> Option<&HotkeyBinding> {
    if pressed.is_empty() {
        return None;
    }
    bindings.iter().find(|b| b.fires() && b.combo == pressed)
}

// ── The typing rule ─────────────────────────────────────────────────────

/// Whether a bound key fires, or why it is held back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gate {
    #[default]
    Fire,
    NotInWorld,
    /// A text box has the keyboard and the key could be typing.
    Typing,
}

impl Gate {
    /// Why, in words.
    #[must_use]
    pub const fn says(self) -> &'static str {
        match self {
            Self::Fire => "hotkeys fire",
            Self::NotInWorld => "no character was in the world",
            Self::Typing => {
                "a text box had the keyboard, where only F keys, Pause and Scroll Lock fire"
            }
        }
    }
}

/// Whether a bound key may fire: in the world, and not while the player types in a text box,
/// but for an F key, Pause or Scroll Lock with or without modifiers, which type nothing.
#[must_use]
pub const fn gate(in_world: bool, typing: bool, combo: KeyCombo) -> Gate {
    if !in_world {
        Gate::NotInWorld
    } else if typing && !types_nothing(combo.vk) {
        Gate::Typing
    } else {
        Gate::Fire
    }
}

// ── Conflicts ───────────────────────────────────────────────────────────

/// Why the game may want this key itself, where Pyreal's own key bindings can't be read.
#[must_use]
pub fn common_game_key(c: KeyCombo) -> Option<String> {
    if c.mods.has(Mods::CTRL) || c.mods.has(Mods::ALT) {
        return None;
    }
    let shift = c.mods.has(Mods::SHIFT);
    let vk = c.vk;
    let letters = b"WASDQEZXC".map(u32::from);
    // Movement, with or without Shift, which switches walking and running while held.
    if letters.contains(&vk) || matches!(vk, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) {
        return Some(format!("The game moves your character with {c}."));
    }
    if shift {
        return None;
    }
    Some(match vk {
        VK_SPACE => "The game jumps with Space.".to_owned(),
        VK_RETURN => "The game opens its chat with Enter.".to_owned(),
        0x30..=0x39 => "The game's shortcut bar uses the number keys.".to_owned(),
        VK_TAB | VK_BACK | VK_OEM_3 | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_INSERT
        | VK_DELETE => format!("The game's default key map uses {c}."),
        _ => return None,
    })
}

/// Every warning for giving `combo` to a binding; `ignore` is the binding being edited, which
/// doesn't conflict with itself. `game_keys` are Pyreal's own key bindings, each key with what it
/// does, where they can be read; elsewhere the game's common keys are warned about. Warnings
/// only: the binding is allowed.
#[must_use]
pub fn warnings(
    bindings: &[HotkeyBinding],
    combo: KeyCombo,
    ignore: Option<usize>,
    game_keys: Option<&[(KeyCombo, String)]>,
) -> Vec<String> {
    let mut list = Vec::new();
    if combo.is_empty() {
        return list;
    }
    for (i, b) in bindings.iter().enumerate() {
        if Some(i) == ignore || b.combo != combo {
            continue;
        }
        let first_wins = ignore.is_none_or(|e| i < e);
        let which = if !b.enabled {
            "That one is switched off."
        } else if first_wins {
            "That one fires because it is higher in the list."
        } else {
            "This one fires because it is higher in the list."
        };
        list.push(format!(
            "{combo} is also bound to \"{}\". {which}",
            describe(b)
        ));
    }
    let game = match game_keys {
        Some(keys) => {
            let mut what: Vec<&str> = keys
                .iter()
                .filter(|(k, _)| *k == combo)
                .map(|(_, w)| w.as_str())
                .collect();
            what.dedup();
            (!what.is_empty())
                .then(|| format!("Pyreal's key bindings use {combo} for {}.", and_list(&what)))
        }
        None => common_game_key(combo),
    };
    if let Some(why) = game {
        list.push(format!(
            "{why} While the hotkey is on, the game doesn't get that key."
        ));
    }
    list
}

/// "a", "a and b", "a, b and c".
fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The places of the bindings that would fire but never do, as an earlier one that fires has
/// their key.
#[must_use]
pub fn shadowed(bindings: &[HotkeyBinding]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    bindings
        .iter()
        .enumerate()
        .filter(|(_, b)| b.fires())
        .filter(|(_, b)| !seen.insert(b.combo))
        .map(|(i, _)| i)
        .collect()
}

/// A key name as Pyreal's key bindings page shows it ("Ctrl + W", "Up Arrow"), read as a combo
/// where it is a key a hotkey could have.
#[must_use]
pub fn read_game_key(label: &str) -> Option<KeyCombo> {
    let squeezed: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    parse(&squeezed).ok()
}

// ── /rc hotkey ──────────────────────────────────────────────────────────

/// What `/rc hotkey` asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verb {
    Help,
    List,
    Actions,
    Status,
    Add {
        combo: KeyCombo,
        action: String,
        command: String,
    },
    Remove(KeyCombo),
    Enable(KeyCombo),
    Disable(KeyCombo),
    On,
    Off,
    /// What to tell the player.
    Error(String),
}

/// What `/rc hotkey` with nothing after it says.
pub const USAGE: &str = "/rc hotkey list, add <combo> <action or /command>, remove <combo>, enable <combo>, disable <combo>, actions, status, on or off. A combo is a key like F5, Ctrl+1 or Alt+Shift+Num3. /rc hotkeys opens Settings on the Hotkeys tab.";

/// The words after `/rc hotkey`, read.
#[must_use]
pub fn parse_command(args: &str) -> Verb {
    let a = args.trim();
    if a.is_empty() {
        return Verb::Help;
    }
    let (verb, rest) = match a.find(' ') {
        Some(sp) => (&a[..sp], a[sp + 1..].trim()),
        None => (a, ""),
    };
    let verb = verb.to_ascii_lowercase();
    match verb.as_str() {
        "help" | "?" => Verb::Help,
        "list" | "ls" => Verb::List,
        "actions" => Verb::Actions,
        "status" => Verb::Status,
        "on" if rest.is_empty() => Verb::On,
        "off" if rest.is_empty() => Verb::Off,
        "on" | "enable" => with_combo("enable", rest, Verb::Enable),
        "off" | "disable" => with_combo("disable", rest, Verb::Disable),
        "remove" | "rm" | "del" | "delete" => with_combo("remove", rest, Verb::Remove),
        "add" | "bind" | "set" => parse_add(rest),
        _ => Verb::Error(format!("Pyreal doesn't know /rc hotkey {verb}. {USAGE}")),
    }
}

fn with_combo(word: &str, rest: &str, verb: fn(KeyCombo) -> Verb) -> Verb {
    if rest.is_empty() {
        return Verb::Error(format!("Which key? For example /rc hotkey {word} Ctrl+F1."));
    }
    match parse(rest) {
        Ok(c) => verb(c),
        Err(e) => Verb::Error(e),
    }
}

fn parse_add(rest: &str) -> Verb {
    // The combo is one word, with no spaces in it ("Ctrl+Shift+F1"), and the rest is the action.
    let Some(sp) = rest.find(' ').filter(|_| !rest.is_empty()) else {
        return Verb::Error("/rc hotkey add <combo> <action or /command>, for example /rc hotkey add F5 macro or /rc hotkey add Ctrl+F1 /ra start.".to_owned());
    };
    let combo_text = &rest[..sp];
    let what = rest[sp + 1..].trim();
    let combo = match parse(combo_text) {
        Ok(c) => c,
        Err(e) => return Verb::Error(e),
    };
    let add = |action: &str, command: &str| Verb::Add {
        combo,
        action: action.to_owned(),
        command: command.to_owned(),
    };
    if what.starts_with('/') {
        return add(COMMAND, what);
    }
    let action = resolve(what);
    if action.is_none() {
        if let Some((a, param)) = resolve_with_param(what) {
            if param.is_empty() {
                return Verb::Error(format!(
                    "'{}' needs a {}.",
                    a.name,
                    a.param.unwrap_or_default().to_lowercase()
                ));
            }
            return add(a.id, &param);
        }
    }
    match action {
        Some(a) if a.has_param() => {
            let p = a.param.unwrap_or_default().to_lowercase();
            Verb::Error(format!(
                "'{}' needs a {p}, as in /rc hotkey add {combo_text} {} <{p}>.",
                a.name, a.id
            ))
        }
        Some(a) => add(a.id, ""),
        None => match resolve_any(what).and_then(|a| a.does.err().map(|why| (a, why))) {
            Some((a, why)) => Verb::Error(format!("Pyreal can't do {}. {why}", a.name)),
            None => Verb::Error(format!(
                "Unknown action '{what}'. Use a chat command starting with / or a built-in action, which /rc hotkey actions lists."
            )),
        },
    }
}

// ── The file ────────────────────────────────────────────────────────────

/// The bindings and the master switch, as saved. `defaults_applied` is RynthCore's version of
/// its default keys already offered to the file, kept as it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyFile {
    pub enabled: bool,
    pub bindings: Vec<HotkeyBinding>,
    pub defaults_applied: i32,
}

impl Default for HotkeyFile {
    fn default() -> Self {
        Self {
            enabled: true,
            bindings: Vec::new(),
            defaults_applied: 0,
        }
    }
}

/// The file's text: a line for the master switch, then one a binding, "on|off TAB combo TAB
/// action TAB chat command", as RynthCore's `hotkeys.txt` has it.
#[must_use]
pub fn serialize(file: &HotkeyFile) -> String {
    let mut s = String::new();
    s.push_str("# Pyreal hotkeys (RynthSuite Settings, Hotkeys tab, and /rc hotkey). Shared by every character on this PC.\n");
    s.push_str("# One a line, on or off, the key, the action and its chat command, with a tab between each. The action \"command\" runs the chat command.\n");
    s.push_str(&format!("enabled={}\n", if file.enabled { 1 } else { 0 }));
    if file.defaults_applied > 0 {
        s.push_str(&format!("defaults={}\n", file.defaults_applied));
    }
    for b in &file.bindings {
        if b.combo.is_empty() {
            continue;
        }
        // A chat command, or a parameter.
        let keeps_text = b.is_command() || find(&b.action).is_some_and(HotkeyAction::has_param);
        let cmd = if keeps_text {
            b.command.replace(['\t', '\r', '\n'], " ").trim().to_owned()
        } else {
            String::new()
        };
        s.push_str(&format!(
            "{}\t{}\t{}\t{cmd}\n",
            if b.enabled { "on" } else { "off" },
            format(b.combo),
            b.action
        ));
    }
    s
}

/// The file read from its text; a bad line is skipped.
#[must_use]
pub fn parse_file(text: &str) -> HotkeyFile {
    let mut file = HotkeyFile::default();
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("enabled=") {
            file.enabled = line[8..].trim() != "0";
            continue;
        }
        if lower.starts_with("defaults=") {
            file.defaults_applied = line[9..].trim().parse::<i32>().unwrap_or(0).max(0);
            continue;
        }
        let f: Vec<&str> = line.splitn(4, '\t').collect();
        if f.len() < 3 {
            continue;
        }
        let Ok(combo) = parse(f[1]) else {
            continue;
        };
        let action = f[2].trim();
        if action.is_empty() {
            continue;
        }
        let cmd = f.get(3).map_or("", |c| c.trim());
        let on = !f[0].trim().eq_ignore_ascii_case("off");
        file.bindings.push(HotkeyBinding {
            combo,
            action: action.to_owned(),
            command: cmd.to_owned(),
            enabled: on,
        });
    }
    file
}

// ── The keystroke a hotkey took ─────────────────────────────────────────

/// Which keys are down, and which of them a hotkey took: a hotkey's key-down is the hotkey's,
/// and so are its repeats, which the game never sees. The host's key events carry no repeat flag,
/// so a press of a key already down is a repeat.
#[derive(Debug, Clone)]
pub struct KeyTracker {
    down: [bool; 256],
    eaten: [bool; 256],
}

impl Default for KeyTracker {
    fn default() -> Self {
        Self {
            down: [false; 256],
            eaten: [false; 256],
        }
    }
}

impl KeyTracker {
    /// A key went down: whether it was down already, a repeat.
    pub fn press(&mut self, vk: u32) -> bool {
        let Some(d) = self.down.get_mut(vk as usize) else {
            return false;
        };
        std::mem::replace(d, true)
    }

    /// A key came up: whether a hotkey had taken it.
    pub fn release(&mut self, vk: u32) -> bool {
        let i = vk as usize;
        if let Some(d) = self.down.get_mut(i) {
            *d = false;
        }
        self.eaten.get_mut(i).is_some_and(std::mem::take)
    }

    /// A hotkey took this key-down: the rest of the keystroke is its too.
    pub fn took(&mut self, vk: u32) {
        if let Some(e) = self.eaten.get_mut(vk as usize) {
            *e = true;
        }
    }

    /// Whether this key's keystroke is a hotkey's.
    #[must_use]
    pub fn is_eaten(&self, vk: u32) -> bool {
        self.eaten.get(vk as usize).copied().unwrap_or(false)
    }

    /// The window lost the focus: no key-ups come for the keys still down, so they are forgotten.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
