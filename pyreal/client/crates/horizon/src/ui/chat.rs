//! The log window: its tabs, the windows that hold them, and the input line.
//!
//! The tabs are this interface's own ([`crate::chat_tabs`]): any number of them, each showing
//! the chat types its channels let through, by the shared routing rule's mask. Every tab stands in
//! a window: the docked one, with the input line, or one of its own, for reading. A tab is moved
//! along its row, to another window's row or away to a window of its own by dragging it, and its
//! menu sets its name, channels, unread count and window. The input line speaks to the game's
//! talk-focus destination, chosen from the game's own list of destinations the player may use now;
//! what is typed is the game's chat entry, so its draft, recalled lines, replies and tells are the
//! game's, the same in every interface.

use pyreal_client_contract::chat::entry::{EntryAction, ReplyTarget};
use pyreal_client_contract::chat::interface::{route, window, Routed};
use pyreal_client_contract::UiRequest;
use pyreal_client_model::chat_entry::{
    bare_tell, name_slot, reply_command, seed_name, split_tell, tell_line,
};

use crate::art::Family;
use crate::draw::{Argb, Rect};
use std::collections::BTreeMap;

use crate::chat_rules::{ChatRules, Compiled, Verdict};
use crate::chat_settings::ChatSettings;
use crate::chat_tabs::{ChatTabs, Tab};
use crate::ui::colours::{chat_colour, line_colour};
use crate::ui::command_suggestions::{self, filled, own, suggest, Command};
use crate::ui::game::{BlipKind, ChatLine, ChatWindow, GameState, Relation};
use crate::ui::hud::{chat_links, Link, LinkTarget};
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx};
use crate::ui::layout::HudLayout;
use crate::ui::on_top::{LOG_MENUS, LOG_SUGGESTIONS};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The side of a log window's corner it is sized by, in layout units.
const GRIP: f32 = 12.0;
/// How much of a right-hand corner a finger takes hold of.
const TOUCH_GRIP: f32 = 30.0;

/// The height of a log window's row of tabs, over the box its lines are in, in layout units.
const TABS_H: f32 = 24.0;

/// How far the lines stand in from the sides and the top of their box, in layout units: a press
/// there takes hold of the box's top edge and corners, and one on the lines does not.
const LINES_IN: (f32, f32) = (8.0, 4.0);

/// The height of the input line's bar, in layout units.
const INPUT_H: f32 = 30.0;

/// How far the destination's chip stands in from the input bar's top line and its foot.
const CHIP_PAD: f32 = 5.0;

/// The destinations' menu's narrowest and widest, in layout units: a longer name is cut short.
const FOCUS_MENU_W: (f32, f32) = (200.0, 320.0);

/// A corner of the box a log window's lines are in, or its top edge, which the window is made
/// larger or smaller by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// The top edge between the corners: it changes the height alone.
    Top,
}

impl Corner {
    /// The corners before the edge, so a press on both takes the corner.
    const ALL: [Self; 5] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
        Self::Top,
    ];

    const fn left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    const fn top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight | Self::Top)
    }

    /// The caption of log window `slot`'s corner, for a scripted run or a test to find it.
    fn caption(self, slot: usize) -> String {
        let n = slot + 1;
        match self {
            Self::BottomRight => format!("Resize {n}"),
            Self::TopLeft => format!("Resize {n} Top Left"),
            Self::TopRight => format!("Resize {n} Top Right"),
            Self::BottomLeft => format!("Resize {n} Bottom Left"),
            Self::Top => format!("Resize {n} Top"),
        }
    }
}

/// The longest line the input takes.
const MAX_LINE: usize = 250;

/// An item's line typed at the caret over any selection, a space from the words either side and
/// cut to the room `text` has.
fn type_item(
    input: &mut pyreal_ui_kit::input::InputFrame,
    text: &str,
    line: &crate::ui::paste_item::Line,
) {
    let chars: Vec<char> = text.chars().collect();
    let sel = input.edit.selection();
    let (start, end) = (sel.start.min(chars.len()), sel.end.min(chars.len()));
    let lead = start > 0 && chars[start - 1] != ' ';
    let trail = chars.get(end).is_some_and(|c| *c != ' ');
    let kept = chars.len() - (end - start) + input.chars.len();
    let room = MAX_LINE.saturating_sub(kept + usize::from(lead) + usize::from(trail));
    let item = line.fit(room);
    if item.is_empty() {
        return;
    }
    let typed = format!(
        "{}{item}{}",
        if lead { " " } else { "" },
        if trail { " " } else { "" }
    );
    input.chars.splice(0..0, typed.chars());
}

/// The game's chat windows, in the order the log window's tabs list them.
pub const WINDOWS: [u32; 5] = [
    window::MAIN,
    window::FLOATY_1,
    window::FLOATY_2,
    window::FLOATY_3,
    window::FLOATY_4,
];

/// The chat type a talk-focus destination's lines take, for its colour.
#[must_use]
pub fn focus_chat_type(focus: u32) -> u8 {
    match focus {
        2 => 3,
        3 => 19,
        4..=6 => 10,
        7 => 18,
        8 => 27,
        9 => 28,
        10 => 29,
        11 => 30,
        12 | 13 => 32,
        _ => 2,
    }
}

/// The colour a talk-focus destination's label and typed line are drawn in: its chat type's.
#[must_use]
pub fn focus_colour(focus: u32) -> Argb {
    chat_colour(focus_chat_type(focus))
}

/// The destinations the talk-focus menu lists, in the game's menu order, with Olthoi's own
/// channel for an Olthoi player.
#[must_use]
pub fn menu_focuses(is_olthoi: bool) -> Vec<u32> {
    let mut out: Vec<u32> = pyreal_client_model::chat::TALK_FOCUS_MENU_ORDER
        .iter()
        .map(|f| *f as u32)
        .collect();
    if is_olthoi {
        out.push(pyreal_client_model::chat::TalkFocus::Olthoi as u32);
    }
    out
}

/// Whether a destination is one of the game's own chat rooms.
fn is_room_focus(focus: u32) -> bool {
    use pyreal_client_model::chat::TalkFocus as F;
    [
        F::General,
        F::Trade,
        F::Lfg,
        F::Roleplay,
        F::Society,
        F::Olthoi,
    ]
    .iter()
    .any(|f| *f as u32 == focus)
}

/// Whether destination `focus` can be picked now.
#[must_use]
pub fn focus_usable(
    view: &pyreal_client_contract::chat::mainchat::ChatFocusView,
    focus: u32,
) -> bool {
    let i = focus as usize;
    view.enabled.get(i).copied().unwrap_or(false)
        && view.selectable.get(i).copied().unwrap_or(false)
}

/// The destination after `current` that can be picked now, in menu order, wrapping; `None` when
/// there is no other.
#[must_use]
pub fn next_focus(view: &pyreal_client_contract::chat::mainchat::ChatFocusView) -> Option<u32> {
    let order = menu_focuses(view.is_olthoi);
    let at = order.iter().position(|f| *f == view.focus).unwrap_or(0);
    (1..=order.len())
        .map(|step| order[(at + step) % order.len()])
        .find(|f| *f != view.focus && focus_usable(view, *f))
}

/// The talk focus a line's opening command switches to, and the rest of the line: `/cg hello`
/// is General and `hello`. The commands are the game's own channel commands
/// ([`pyreal_client_model::cmd::table`]); a command that is not a channel's, or one with nothing
/// typed after its space yet, switches nothing.
#[must_use]
pub fn focus_command(text: &str) -> Option<(u32, &str)> {
    use pyreal_client_model::chat::TalkFocus as F;
    use pyreal_client_model::cmd::table::{
        CommandHandler as H, INITIALIZE_COMMANDS, TURBINE_CHAT_COMMANDS,
    };
    let rest = text.strip_prefix('/').or_else(|| text.strip_prefix('@'))?;
    let (word, after) = rest.split_once(' ')?;
    let entry = INITIALIZE_COMMANDS
        .iter()
        .chain(TURBINE_CHAT_COMMANDS)
        .find(|e| e.name.eq_ignore_ascii_case(word))?;
    let focus = match entry.handler? {
        H::Say => F::All,
        H::General => F::General,
        H::Trade => F::Trade,
        H::Lfg => F::Lfg,
        H::Roleplay => F::Roleplay,
        H::Society => F::Society,
        H::Olthoi => F::Olthoi,
        H::Allegiance => F::Allegiance,
        H::ChannelShortcut => match word.to_ascii_lowercase().as_str() {
            "f" => F::Fellowship,
            "a" => F::Allegiance,
            "m" => F::Monarch,
            "p" => F::Patron,
            "v" => F::Vassals,
            _ => return None,
        },
        _ => return None,
    };
    Some((focus as u32, after))
}

/// The names Tab offers in a tell: the selected player, players nearby (nearest first),
/// fellowship, allegiance and friends online.
#[must_use]
pub fn tell_names(state: &GameState) -> pyreal_client_contract::chat::entry::NameSources {
    let other = |id: pyreal_primitives::ObjectId| Some(id) != state.player_id;
    let mut nearby: Vec<_> = state
        .targets
        .iter()
        .filter(|b| matches!(b.kind, BlipKind::Player | BlipKind::Fellow) && other(b.id))
        .collect();
    nearby.sort_by(|a, b| (a.dx * a.dx + a.dy * a.dy).total_cmp(&(b.dx * b.dx + b.dy * b.dy)));
    pyreal_client_contract::chat::entry::NameSources {
        me: state.in_world.then(|| state.name.clone()),
        selected: state
            .target
            .as_ref()
            .filter(|t| t.relation == Relation::Player && other(t.id))
            .map(|t| t.name.clone()),
        nearby: nearby.into_iter().map(|b| b.name.clone()).collect(),
        fellowship: state.fellowship.iter().map(|f| f.0.clone()).collect(),
        allegiance: state.allegiance.iter().map(|a| a.1.clone()).collect(),
        friends: state
            .friends
            .iter()
            .filter(|f| f.1)
            .map(|f| f.0.clone())
            .collect(),
    }
}

/// Whether `text` is a tell's command alone (`/tell`, `/t`, `/w`, `/whisper` or `/send`, or with
/// `@`), naming no one yet: a destination chosen from the menu takes its place, so a tell begun
/// by typing and finished by choosing someone goes to them and not to a name "level".
#[must_use]
pub fn bare_tell_command(text: &str) -> bool {
    let text = text.trim();
    text.strip_prefix('/')
        .or_else(|| text.strip_prefix('@'))
        .is_some_and(|word| {
            ["t", "tell", "w", "whisper", "send"]
                .iter()
                .any(|c| c.eq_ignore_ascii_case(word))
        })
}

/// The channel a line being typed goes to, for its label: the one a command it starts with
/// names, else `focus` (the destination's label and colour).
#[must_use]
pub fn channel_label(text: &str, focus: (&str, Argb)) -> (String, Argb) {
    let lower = text.to_ascii_lowercase();
    let command = lower
        .strip_prefix('/')
        .or_else(|| lower.strip_prefix('@'))
        .map(|rest| rest.split_whitespace().next().unwrap_or(""));
    let (label, ty) = match command {
        Some("t" | "tell" | "w" | "whisper" | "send" | "r" | "reply" | "rt" | "retell") => {
            ("Tell", 3)
        }
        Some("f" | "fellowship" | "fellow" | "fellows") => ("Fellowship", 19),
        Some("a" | "allegiance") => ("Allegiance", 18),
        Some("p" | "patron" | "m" | "monarch" | "v" | "vassals" | "c" | "covassals") => {
            ("Allegiance", 10)
        }
        Some("cg" | "general") => ("General", 27),
        Some("ct" | "trade") => ("Trade", 28),
        Some("clfg" | "lfg") => ("LFG", 29),
        Some("e" | "em" | "emote" | "me") => ("Emote", 12),
        Some(_) => return ("Command".to_owned(), 0xFFCC_CCCC),
        None => return (focus.0.to_owned(), focus.1),
    };
    let colour = chat_colour(ty);
    (label.to_owned(), colour)
}

/// How the input line works: Modern holds a tell's person in a chip and keeps it after sending;
/// Classic is the original game's line, where a tell is only the text typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatStyle {
    #[default]
    Modern,
    Classic,
}

impl ChatStyle {
    /// Every style, in the order Settings lists them.
    pub const ALL: [Self; 2] = [Self::Modern, Self::Classic];

    /// Its name in Settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Modern => "Modern",
            Self::Classic => "Classic",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Modern => "modern",
            Self::Classic => "classic",
        }
    }

    /// The style a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.word() == word.trim())
    }
}

/// The person a tell line is with, either way: `Alba tells you, "hi"` and `You tell Alba, "hi"`
/// are both Alba's. A tell to a network channel (`name@channel`) is no one's.
#[must_use]
pub fn tell_partner(line: &ChatLine) -> Option<String> {
    if !matches!(line.chat_type, 3 | 4) {
        return None;
    }
    let text = chat_links(&line.text).0;
    let mut rest = text.as_str();
    if let Some((stamp, after)) = rest.split_once(' ') {
        if !stamp.is_empty() && stamp.chars().all(|c| c.is_ascii_digit() || c == ':') {
            rest = after;
        }
    }
    let name = match rest.strip_prefix("You tell ") {
        Some(after) => after.split_once(", \"")?.0,
        None => rest.split_once(" tells you, \"")?.0,
    };
    let name = pyreal_client_model::chat::bare_name(name);
    (!name.is_empty() && !name.contains('@')).then(|| name.to_owned())
}

/// A log line's text with its tags taken out and its links, as [`chat_links`] finds them; in a
/// tell, either way, the person's name is a link too.
fn line_links(line: &ChatLine) -> (String, Vec<Link>) {
    let (text, mut links) = chat_links(&line.text);
    if line.chat_type == 4 || line.chat_type == 3 {
        let span = if let Some(at) = text.find("You tell ") {
            let from = at + "You tell ".len();
            text[from..].find(", \"").map(|len| (from, from + len))
        } else {
            tell_partner(line).and_then(|name| {
                let end = text.find(" tells you, \"")?;
                text[..end]
                    .ends_with(name.as_str())
                    .then(|| (end - name.len(), end))
            })
        };
        if let Some((from, to)) = span {
            let name = &text[from..to];
            let s = text[..from].chars().count();
            let e = s + name.chars().count();
            if !name.contains('@') && !links.iter().any(|(ls, le, _)| *ls < e && s < *le) {
                links.push((s, e, LinkTarget::Name(name.to_owned())));
                links.sort_by_key(|(s, _, _)| *s);
            }
        }
    }
    (text, links)
}

/// Whether a line typed in a tell is a command, which is sent as it is rather than told.
fn is_command(text: &str) -> bool {
    text.starts_with(['/', '@'])
}

/// What a log tab shows: the chat types its channels let through and, in the docked window's
/// first tab, the lines the game addressed to one of its own windows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct View {
    tab: u32,
    channels: u64,
    addressed: bool,
}

impl View {
    fn shows(&self, line: &ChatLine) -> bool {
        pyreal_client_contract::chat::interface::type_is_active(self.channels, channel_type(line))
            || (self.addressed && line.window != 0)
    }
}

/// The chat type whose channel shows `line`: Combat for a kill or a death near the player, which
/// the game sends as its own messages, else the line's own type.
#[must_use]
pub fn channel_type(line: &ChatLine) -> u32 {
    use crate::ui::combat_numbers::{killed, nearby_death};
    if killed(line.chat_type, &line.text).is_some() || nearby_death(line.chat_type, &line.text) {
        pyreal_client_model::chat::text_type::COMBAT
    } else {
        u32::from(line.chat_type)
    }
}

/// How many of a tab's lines arrived since it was last shown, and whether a tell is among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Unread {
    count: usize,
    tell: bool,
    /// A line among them mentions the player.
    mention: bool,
}

/// An unread count as a tab shows it.
fn count_word(n: usize) -> String {
    if n > 99 {
        "99+".to_owned()
    } else {
        n.to_string()
    }
}

/// Whether `line` shows in `window`.
#[must_use]
pub fn shows_in(window: &ChatWindow, line: &ChatLine) -> bool {
    route(window.id, window.filter, channel_type(line), line.window) == Routed::Accepted
}

/// The mask of the filter group the pages caption `caption`.
fn group(caption: &str) -> u64 {
    pyreal_client_contract::options::sheet::FILTER_GROUPS
        .iter()
        .find(|(c, _)| *c == caption)
        .map_or(0, |(_, mask)| *mask)
}

/// The filter this interface gives a chat window the character keeps no filter for: the main
/// window shows talk on every channel (and the game's own messages) but not combat or magic,
/// the second shows combat and magic, the third allegiance, the fourth fellowship, and the fifth
/// the global channels and society.
#[must_use]
pub fn default_filter(id: u32) -> u64 {
    use pyreal_client_contract::options::sheet::MAIN_WINDOW_DEFAULT_FILTER;
    let society = group("Society");
    match id {
        window::MAIN => {
            (MAIN_WINDOW_DEFAULT_FILTER & !(group("Combat") | group("Magic"))) | society
        }
        window::FLOATY_1 => group("Combat") | group("Magic"),
        window::FLOATY_2 => group("Allegiance"),
        window::FLOATY_3 => group("Fellowship"),
        window::FLOATY_4 => {
            group("General") | group("Trade") | group("LFG") | group("Roleplay") | society
        }
        _ => 0,
    }
}

/// Chat window `id`'s filter: the one the game keeps for the character, else this interface's
/// [`default_filter`]. A kept filter that is the game's own starting filter for that window is
/// one the game wrote back for itself, not one the player chose, and counts as none. Read once,
/// for a tab of the first five whose channels were never set.
#[must_use]
pub fn window_filter(state: &GameState, id: u32) -> u64 {
    state
        .chat_filters
        .iter()
        .find(|(w, f)| {
            *w == id && *f != pyreal_client_contract::chat::interface::default_filter(id)
        })
        .map_or_else(|| default_filter(id), |(_, f)| *f)
}

/// The channels tab `id` takes while it has none of its own: one of the first five the filter
/// the character keeps for its game window, any other nothing.
#[must_use]
pub fn kept_channels(state: &GameState, id: u32) -> u64 {
    usize::try_from(id)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| WINDOWS.get(i))
        .map_or(0, |w| window_filter(state, *w))
}

/// The settings each tab's channels and the starting five's names come back to with Defaults:
/// the game's five windows, docked, with this interface's filters.
#[must_use]
pub fn default_tabs() -> ChatTabs {
    let mut tabs = ChatTabs::default();
    for (t, w) in tabs.tabs.iter_mut().zip(WINDOWS) {
        t.channels = Some(default_filter(w));
    }
    tabs
}

/// The character's options that choose which channels the world sends: Pyreal asks for all of
/// them and sorts the lines into its own tabs.
pub const LISTENING: [pyreal_client_contract::view::PlayerOption; 8] = {
    use pyreal_client_contract::view::PlayerOption as O;
    [
        O::HearAllegianceChat,
        O::HearGeneralChat,
        O::HearTradeChat,
        O::HearLFGChat,
        O::HearRoleplayChat,
        O::HearSocietyChat,
        O::HearPKDeaths,
        O::DisplayAllegianceLogonNotifications,
    ]
};

/// How long a listening option asked back on waits before it is asked again, in seconds: the
/// game's answer to the first ask takes a moment.
const LISTEN_AGAIN: f64 = 5.0;
/// How long a line in the upper half of a log that flows stays, seconds.
const RESTS: f64 = 30.0;

/// The listening options that are off and that the world's era has, each to be turned on.
#[must_use]
pub fn listening_off(state: &GameState) -> Vec<pyreal_client_contract::view::PlayerOption> {
    use pyreal_client_contract::options::sheet::{rows_for, PageId, Value};
    if state.wire_1999 {
        return Vec::new();
    }
    rows_for(PageId::Character)
        .filter(|r| r.needs.met(state.era.as_ref()))
        .filter_map(|r| match r.value {
            Value::Option(o) if LISTENING.contains(&o) && !state.option(o) => Some(o),
            _ => None,
        })
        .collect()
}

/// The menu open over the log window.
#[derive(Debug, Clone, PartialEq)]
enum Menu {
    /// The talk-focus destinations, and in Modern the recent tells.
    Focus,
    /// What can be done with line number `line` (counted from the first the log kept), and with
    /// `name` when it was opened on a name in it, opened at the pointer. `at` is where the window
    /// the line is in drew it: the docked one before the HUD layout placed it. `open` is the row
    /// whose list shows under it.
    Line {
        name: Option<String>,
        line: usize,
        at: (f32, f32),
        docked: bool,
        open: Option<u8>,
    },
    /// Tab `tab`'s menu, opened over `at` (its window's tab bar): its name, channels, unread count
    /// and window, and Remove Tab. A docked tab's bar is where the docked window drew it, before
    /// the HUD layout placed the window. `windows` is its list of windows, opened.
    Tab {
        tab: u32,
        at: Rect,
        docked: bool,
        windows: bool,
    },
    /// The tabs window `window`'s row has no room for, over `at` as [`Menu::Tab`]'s.
    More { window: u32, at: Rect, docked: bool },
}

/// A row of the menu over a line.
#[derive(Debug, Clone)]
enum LineItem {
    /// A row that does something: its caption, whether it can be chosen, its colour, and what.
    Act(String, bool, Argb, LineAct),
    /// Words that only say something.
    Caption(String),
    /// The text a rule made from the line would look for.
    Pattern(String),
    /// A rule between the rows.
    Gap,
}

/// What a row of the menu over a line does.
#[derive(Debug, Clone, PartialEq)]
enum LineAct {
    Tell,
    Select(Option<pyreal_primitives::ObjectId>),
    AddFriend,
    Squelch,
    CopyName,
    CopyLine,
    Waypoint(String),
    /// Shows or hides the list under row 1 (Move Them To), 2 (Also Show Them In) or 3 (Colour
    /// Them).
    Expand(u8),
    /// A rule for lines like it, moving them to a tab or also showing them in one; a new tab for
    /// `None`.
    MoveTo(Option<u32>),
    Also(Option<u32>),
    Hide,
    Colour(crate::chat_rules::Swatch),
}

/// A tab held by the pointer: dragged along its row, to another window's row or away from every
/// window, or, the only tab of a window of its own, moving that window.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TabDrag {
    tab: u32,
    /// The window it was in.
    from: u32,
    /// Where it was pressed, on the screen.
    press: (f32, f32),
    /// It has moved far enough from the press to be a drag.
    started: bool,
    /// It moves its window, as the window's only tab.
    moves_window: bool,
}

/// The id of the tab menu's name box.
const NAME_FIELD: u32 = 0x0C4A_7100;

/// A stretch of the log selected with the pointer, from where the press was to where the pointer
/// went: each end a line, counted from the first line the log ever kept, and a character in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LogSelection {
    /// The tab it is in.
    tab: u32,
    anchor: (usize, usize),
    end: (usize, usize),
    /// The press is still being dragged.
    dragging: bool,
}

impl LogSelection {
    /// Its two ends, the earlier first.
    fn ends(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.end {
            (self.anchor, self.end)
        } else {
            (self.end, self.anchor)
        }
    }
}

/// One wrapped row of a log window.
#[derive(Debug, Clone)]
struct Row {
    colour: Argb,
    text: String,
    links: Vec<Link>,
    /// The line it is from, counted from the first line the log ever kept, and where in that
    /// line's shown text it starts.
    at: usize,
    from: usize,
    /// Stretches drawn in a colour of their own: the timestamp and the words that mention the
    /// player.
    marks: Vec<(usize, usize, Argb)>,
    /// A band of this colour is drawn behind it.
    band: Option<Argb>,
    /// A quiet rule across the row in place of text, under a target's death line.
    rule: bool,
}

/// What a tab's rows are made from, besides the lines.
#[derive(Debug, Clone, PartialEq)]
struct MadeFrom {
    view: View,
    w: f32,
    /// The face's height, and a sample's width in it.
    line_height: f32,
    text_width: f32,
    body: TextStyle,
    reads: ChatSettings,
    me: String,
    left: std::collections::BTreeSet<crate::ui::channels::Channel>,
    judged: u64,
}

/// A tab's lines wrapped into rows, kept from frame to frame.
#[derive(Debug)]
struct Laid {
    made_from: MadeFrom,
    rows: Vec<Row>,
    /// The first line not laid out yet, counted from the first line the log ever kept.
    to: usize,
}

/// A line as the log shows it: its time before it, its links, and its marks.
struct Shown {
    text: String,
    links: Vec<Link>,
    marks: Vec<(usize, usize, Argb)>,
    /// A rule's colour for the whole line.
    colour: Option<Argb>,
    /// The band behind it: a rule's, or the highlight of a line that mentions the player.
    band: Option<Argb>,
}

/// What the rule under a target's death line is marked as among the controls.
pub const TARGET_DEATH_RULE: &str = "Target Death Line";

/// The colour a line's timestamp is drawn in.
const STAMP_COLOUR: Argb = 0xFF8A_9499;

/// Whether a line of chat type `ty` is a player speaking, whose words may mention the player:
/// a Dereth Network channel's (8) too.
const fn is_speech(ty: u8) -> bool {
    matches!(ty, 2 | 3 | 8 | 10 | 11 | 18 | 19 | 27..=32)
}

/// A window's tab bar as drawn, on the screen: its window, the bar, and each tab's number and
/// rect.
type Bar = (u32, Rect, Vec<(u32, Rect)>);

/// Where each window was moved and how large it was made this session, by window number.
type Places = (BTreeMap<u32, (f32, f32)>, BTreeMap<u32, (f32, f32)>);

/// The world the client's own commands are listed for: its features, and whether it speaks 1999's
/// protocol.
type OwnOn = (Option<pyreal_primitives::EraFeatures>, bool);

/// The log window's state across frames.
#[derive(Debug, Default)]
pub struct ChatLog {
    /// `/ra mobwhere` typed, with the monster's name (empty for the selection): answered from
    /// the Journal's Spawns record, which the interface keeps.
    pub mob_asked: Option<String>,
    /// `/ra find` typed, with its words: Find a Feature opens with them.
    pub find_asked: Option<String>,
    /// `/ra ginv` typed, with its words: Global Inventory answers it.
    pub ginv_asked: Option<String>,
    /// `/ra translate` typed, with its words: Chat Translate answers it.
    pub translate_asked: Option<String>,
    /// Lines typed for Chat Translate to say: taken while it translates what is typed, with the
    /// talk focus they were typed in.
    pub take_speech: bool,
    pub speech_taken: Vec<(String, u32)>,
    /// `/ra xp` or `/ub xp` typed, with the level asked about (empty for the next): answered from
    /// the Experience Tracker's session.
    pub xp_asked: Option<String>,
    /// `/ra why` typed: what the automation does now is said.
    pub why_asked: bool,
    /// The words that open or close a window (`/ra buttons`), typed.
    pub windows_asked: Vec<(&'static str, String)>,
    lines: Vec<ChatLine>,
    /// The tab each window shows, by window number.
    shown: BTreeMap<u32, u32>,
    /// Each tab's scroll, in lines from the newest.
    scroll: BTreeMap<u32, usize>,
    /// The newest line each tab has shown, counted from the first line the log kept.
    seen: BTreeMap<u32, usize>,
    /// How the input line works, from this interface's settings.
    pub style: ChatStyle,
    /// How the log reads, from this interface's settings.
    pub look: ChatSettings,
    /// How it reads this frame: as the settings say, or as before them where the world turns
    /// them off.
    reads: ChatSettings,
    /// When each line came, in seconds of local time, beside the lines.
    times: Vec<i64>,
    /// The settings folder, under which the chat is saved when the settings say so.
    pub settings_dir: Option<std::path::PathBuf>,
    /// The language filter last told to the game.
    language_told: Option<bool>,
    /// The chat rules, from this interface's settings.
    pub rules: ChatRules,
    /// The world lets the rules run.
    rules_on: bool,
    /// The rules made ready, and the rules, tabs and switch they were made from.
    compiled: Compiled,
    judged_from: Option<(ChatRules, ChatTabs, bool)>,
    /// How many times every line was judged again.
    judged: u64,
    /// Each tab's rows as last drawn, by its number.
    laid: BTreeMap<u32, Laid>,
    /// How many lines were wrapped into rows since the log began.
    pub laid_out: usize,
    /// What the rules did with each line, beside the lines.
    verdicts: Vec<Verdict>,
    /// How many of the lines kept each rule was the first to act on, by its number.
    pub rule_counts: BTreeMap<u32, usize>,
    /// In Modern, the person the input line tells, kept after sending until another channel is
    /// chosen.
    tell: Option<String>,
    /// A recalled line is on its way from the game, which takes its tell or leaves it.
    recalling: bool,
    /// A name filled by Tab is on its way from the game.
    completing: bool,
    /// The tell line Tab last filled, before it became the chip: Tab on the chip with nothing
    /// typed goes on through the same names.
    cycle_from: Option<String>,
    /// The windows other than the docked one, by number: where each stands and whether it is held.
    floating: BTreeMap<u32, kit::WindowState>,
    /// The input line, while it is open, and its text as last told to the game.
    typing: Option<String>,
    told: String,
    /// The player's name, for telling their own lines from other people's.
    me: String,
    /// The line was opened by the `/` key, whose own typed `/` is still to come and is dropped.
    slash_typed: bool,
    /// An item's line to type at the caret next frame (Paste to Chat).
    inserting: Option<crate::ui::paste_item::Line>,
    menu: Option<Menu>,
    /// The menu was opened by a press not yet let go.
    menu_fresh: bool,
    /// The tab menu's name box has the keys while this holds its id.
    name_focus: u32,
    /// Where the docked window is on screen, after the HUD layout has placed it.
    pub dock: Rect,
    /// Where the input line's text was drawn.
    text_area: Rect,
    /// How many lines the log has let go of since it began.
    dropped: usize,
    /// The text selected in a window's lines.
    selection: Option<LogSelection>,
    /// The tabs and the windows holding them, from this interface's settings, with what this
    /// session changed in them.
    pub tabs: ChatTabs,
    /// The world lets the tabs stand in windows of their own; without it every tab is docked.
    windows_on: bool,
    /// On a touch screen, with no line being typed: the lines flow over the game with nothing
    /// about them to touch, and a finger on them is the game's.
    flows: bool,
    /// The half moon is out beside it there, and it keeps under it.
    pub under_moon: bool,
    /// When each line kept came, and when the chat was last touched or typed in.
    came: BTreeMap<usize, f64>,
    woke: f64,
    /// The lines were tapped this frame while they flow.
    tapped: bool,
    /// Where each window other than the docked one stands while this session moved it, in layout
    /// units; the docked window's (0) is how far it stands from its own place.
    placed: BTreeMap<u32, (f32, f32)>,
    /// Where each window other than the docked one was drawn last.
    popped_rects: BTreeMap<u32, Rect>,
    /// Each window's tab bar and its tabs as drawn this frame, on the screen, and as drawn the
    /// frame before.
    bars: Vec<Bar>,
    last_bars: Vec<Bar>,
    /// Where the open menu was drawn last.
    menu_rect: Option<Rect>,
    /// The server's own commands, for the suggestions.
    pub server_commands: std::sync::Arc<Vec<Command>>,
    /// The client's own commands, with the world they were listed for.
    own_commands: Option<(OwnOn, Vec<Command>)>,
    /// The commands suggested this frame, over the input line; where the list was drawn last.
    suggested: Option<(Rect, Vec<Command>)>,
    suggested_rect: Option<Rect>,
    /// The names of the commands suggested, as drawn last.
    shown_commands: Vec<String>,
    /// The line Tab began to fill with suggestions, the line it made, and the one it is on.
    filling: Option<(String, String, usize)>,
    /// HUD Layout's Default put the windows back where they start: the places and sizes kept in
    /// the settings are not shown until the layout is saved or put back.
    forgotten: bool,
    /// The places and sizes as they stood when the HUD Layout window opened, to put back.
    layout_from: Option<Places>,
    /// HUD Layout moved, sized or reset a window since it was last saved.
    places_unsaved: bool,
    /// HUD Layout's Save: the places and sizes are to be kept in the settings.
    write_places: bool,
    /// How large each log window is made while this session resizes it, in layout units.
    sizes: BTreeMap<u32, (f32, f32)>,
    /// The log window being resized, the corner it is held by, and how far the pointer is from
    /// that corner.
    resizing: Option<(u32, Corner, (f32, f32))>,
    /// A tab held by the pointer.
    drag: Option<TabDrag>,
    /// The HUD Layout window is open: the other windows are moved and sized as its elements.
    pub editing: bool,
    /// Where the docked window would stand with no HUD layout: what the other windows' column
    /// stands over.
    home: Rect,
    /// Where the docked window's lines are, as it drew them before the HUD layout placed it.
    dock_drawn: Rect,
    /// Where the tabs, the open menu's controls and the web links were drawn this frame, by their
    /// captions (a link's is its address): what a scripted run or a test clicks.
    controls: Vec<(String, Rect)>,
    /// The first five tabs that had no channels took the character's kept filters.
    carried: bool,
    /// When each listening option was last asked back on, by its place in [`LISTENING`].
    asked_on: [Option<f64>; 8],
    /// The channels the player left, from this interface's settings: their lines are hidden.
    pub left: std::collections::BTreeSet<crate::ui::channels::Channel>,
    /// When the chat last called for an alert, in seconds of the interface's clock.
    alerted: Option<f64>,
    /// The lines a rule is drawn under, counted from the first line the log ever kept: the
    /// player's target's death lines.
    fight_ends: std::collections::BTreeSet<usize>,
    /// The custom server's own links in its lines, counted the same way.
    server_links: std::collections::BTreeMap<usize, Vec<Link>>,
    /// The name of what the player had selected last frame.
    last_target: Option<String>,
}

/// The least time between two chat alerts, in seconds.
pub const ALERT_GAP: f64 = 3.0;

/// Whether `line` is a tell another player sent the player, an admin's too. The game writes the
/// sender as a clickable `<Tell:IIDString:id:name>` name only when its id is in the players' range
/// ([`CLICKABLE_PLAYER_IDS`](pyreal_client_model::chat::composition::CLICKABLE_PLAYER_IDS)), as
/// retail does, so an NPC's tell, the player's own and a tell in a language they can't read are
/// not one.
#[must_use]
pub fn is_player_tell(line: &ChatLine) -> bool {
    use pyreal_client_model::chat::composition::CLICKABLE_PLAYER_IDS;
    use pyreal_client_model::chat::text_type::{ADMIN_TELL, SPEECH_DIRECT};
    let ty = u32::from(line.chat_type);
    (ty == SPEECH_DIRECT || ty == ADMIN_TELL)
        && line
            .text
            .trim_start()
            .strip_prefix("<Tell:IIDString:")
            .and_then(|rest| rest.split_once(':'))
            .and_then(|(id, _)| id.parse::<u32>().ok())
            .is_some_and(|id| CLICKABLE_PLAYER_IDS.contains(&id))
}

/// The words `/ra find` was typed with, empty for none.
fn ra_find(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix(['/', '@'])?;
    let mut words = rest.splitn(3, char::is_whitespace);
    let ra = words.next()?.eq_ignore_ascii_case("ra");
    let verb = words.next()?.eq_ignore_ascii_case("find");
    (ra && verb).then(|| words.next().unwrap_or("").trim().to_owned())
}

/// The words `/ra <verb>` was typed with, empty for none.
fn ra_word(text: &str, verb: &str) -> Option<String> {
    let rest = text.trim().strip_prefix(['/', '@'])?;
    let mut words = rest.splitn(3, char::is_whitespace);
    let ra = words.next()?.eq_ignore_ascii_case("ra");
    let said = words.next()?.eq_ignore_ascii_case(verb);
    (ra && said).then(|| words.next().unwrap_or("").trim().to_owned())
}

/// The level `/ra xp [level]` or `/ub xp [level]` asks about, empty for the next.
fn xp_word(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix(['/', '@'])?;
    let mut words = rest.splitn(3, char::is_whitespace);
    let verb = words.next()?;
    let bot = verb.eq_ignore_ascii_case("ra") || verb.eq_ignore_ascii_case("ub");
    let xp = words.next()?.eq_ignore_ascii_case("xp");
    (bot && xp).then(|| words.next().unwrap_or("").trim().to_owned())
}

/// The monster `/ra mobwhere <name>` asks about, empty for none named.
fn mob_where(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix(['/', '@'])?;
    let mut words = rest.splitn(3, char::is_whitespace);
    let ra = words.next()?.eq_ignore_ascii_case("ra");
    let verb = words.next()?.eq_ignore_ascii_case("mobwhere");
    (ra && verb).then(|| words.next().unwrap_or("").trim().to_owned())
}

impl ChatLog {
    /// A line for a window to answer (`/ra find`, `/ra xp`), typed here or sent from a button, a
    /// key or a meta. Whether it is one.
    pub fn window_word(&mut self, text: &str) -> bool {
        if let Some(name) = mob_where(text) {
            self.mob_asked = Some(name);
        } else if let Some(words) = ra_find(text) {
            self.find_asked = Some(words);
        } else if let Some(words) = ra_word(text, "ginv") {
            self.ginv_asked = Some(words);
        } else if let Some(words) = ra_word(text, "translate") {
            self.translate_asked = Some(words);
        } else if let Some(level) = xp_word(text) {
            self.xp_asked = Some(level);
        } else if ra_word(text, "why").is_some() {
            self.why_asked = true;
        } else if let Some(word) = crate::ui::panels::ra_windows::read(text) {
            self.windows_asked.push(word);
        } else {
            return false;
        }
        true
    }

    /// Take this frame's lines, the game's `@clear`, and what the game did to the entry; and the
    /// alert they call for at `time`, in seconds ([`Self::alert`]). `retell` gives the words a
    /// kept line shows in place of its own; the chat file keeps the line as it came. `links` finds
    /// the custom server's own links in a line's text: where each is, and the line it sends.
    pub fn take(
        &mut self,
        state: &GameState,
        time: f64,
        keep: impl Fn(&ChatLine) -> bool,
        retell: impl Fn(&ChatLine) -> Option<String>,
        links: impl Fn(&str) -> Vec<(usize, usize, String)>,
    ) -> Option<UiRequest> {
        if state.chat_cleared {
            self.dropped += self.lines.len();
            self.lines.clear();
            self.times.clear();
            self.verdicts.clear();
            self.rule_counts.clear();
            self.scroll.values_mut().for_each(|s| *s = 0);
            self.selection = None;
        }
        let now = i64::try_from(state.wall).unwrap_or(0) + i64::from(state.utc_offset);
        self.save_lines(state, now);
        let from = self.lines.len();
        self.lines.extend(
            state
                .new_chat
                .iter()
                .filter(|l| keep(l))
                .map(|l| match retell(l) {
                    Some(text) => ChatLine { text, ..l.clone() },
                    None => l.clone(),
                }),
        );
        self.times.resize(self.lines.len(), now);
        let added = self.lines.len() - from;
        for i in from..self.lines.len() {
            if self.ends_fight(&self.lines[i], state) {
                self.fight_ends.insert(self.dropped + i);
            }
            let (text, others) = line_links(&self.lines[i]);
            let len = text.chars().count();
            let mut own = links(&text);
            own.retain(|(s, e, _)| {
                s < e && *e <= len && !others.iter().any(|(a, b, _)| a < e && s < b)
            });
            if !own.is_empty() {
                let own = own.into_iter().map(|(s, e, t)| (s, e, LinkTarget::Say(t)));
                self.server_links.insert(self.dropped + i, own.collect());
            }
            let v = self.judge(&self.lines[i]);
            if let Some(by) = v.by {
                *self.rule_counts.entry(by).or_insert(0) += 1;
            }
            self.verdicts.push(v);
        }
        self.fit_slots();
        let kept = self.reads.lines_kept.max(1);
        if self.lines.len() > kept {
            let extra = self.lines.len() - kept;
            self.lines.drain(..extra);
            self.times.drain(..extra.min(self.times.len()));
            for v in self.verdicts.drain(..extra.min(self.verdicts.len())) {
                if let Some(n) = v.by.and_then(|by| self.rule_counts.get_mut(&by)) {
                    *n = n.saturating_sub(1);
                }
            }
            self.dropped += extra;
        }
        let first = self.dropped;
        self.fight_ends.retain(|n| *n >= first);
        self.server_links.retain(|n, _| *n >= first);
        self.last_target = state.target.as_ref().map(|t| t.name.clone());
        self.me.clone_from(&state.name);
        let alert = self.alert(self.lines.len().saturating_sub(added), time);
        for update in &state.chat_entry {
            if update.window != window::MAIN {
                continue;
            }
            if update.focus || self.typing.is_some() {
                let mut text = update.text.clone();
                // In Modern a tell line opens as its person's chip and the message; a recalled
                // line that is not a tell goes to the channel.
                if self.style == ChatStyle::Modern {
                    if let Some((name, body)) = split_tell(&text) {
                        self.tell = Some(name);
                        text = body;
                        self.cycle_from = self.completing.then(|| update.text.clone());
                    } else if self.recalling && !text.is_empty() {
                        self.tell = None;
                    }
                }
                self.recalling = false;
                self.completing = false;
                self.typing = Some(text);
                self.told.clone_from(&update.text);
                self.name_focus = 0;
            }
        }
        alert
    }

    /// Whether the lines from `from` call for the alert's chime, as the settings ask. A tell
    /// another player sends calls ([`is_player_tell`]), and a line
    /// that mentions the player; any other tell, or a line hidden by a channel left or a rule,
    /// does not. Never sooner than [`ALERT_GAP`] after the last.
    fn alert(&mut self, from: usize, now: f64) -> Option<UiRequest> {
        let words = self.reads.mention_words(&self.me);
        let (mut tell, mut mention) = (false, false);
        for (i, line) in self.lines.iter().enumerate().skip(from) {
            if crate::ui::channels::hidden(&self.left, line.chat_type)
                || self.verdicts.get(i).is_some_and(|v| v.hidden)
            {
                continue;
            }
            // An NPC's tell never calls, even one that names the player.
            let tell_type = matches!(u32::from(line.chat_type), 3 | 0x1F);
            if tell_type && !is_player_tell(line) {
                continue;
            }
            tell |= tell_type;
            mention |= self.mentions(line, &words);
        }
        if !self.look.alert_sound.calls(tell, mention)
            || self.alerted.is_some_and(|t| now - t < ALERT_GAP)
        {
            return None;
        }
        self.alerted = Some(now);
        Some(UiRequest::ChatAlert)
    }

    /// Whether `line` tells the player their blow killed what they had selected this frame or the
    /// last, or killed anything while nothing was selected.
    fn ends_fight(&self, line: &ChatLine, state: &GameState) -> bool {
        use crate::ui::monsters::plain_name;
        let Some(kill) = crate::ui::combat_numbers::killed(line.chat_type, &line.text) else {
            return false;
        };
        let now = state.target.as_ref().map(|t| t.name.as_str());
        let mut targets = now
            .into_iter()
            .chain(self.last_target.as_deref())
            .peekable();
        targets.peek().is_none()
            || targets.any(|t| plain_name(t).eq_ignore_ascii_case(plain_name(&kill.name)))
    }

    /// Gives every tab a scroll and a mark of the lines it has shown, a new tab having seen them
    /// all, and lets a removed tab's go.
    fn fit_slots(&mut self) {
        let end = self.dropped + self.lines.len();
        let ids: Vec<u32> = self.tabs.tabs.iter().map(|t| t.id).collect();
        self.scroll.retain(|id, _| ids.contains(id));
        self.seen.retain(|id, _| ids.contains(id));
        for id in ids {
            self.scroll.entry(id).or_insert(0);
            self.seen.entry(id).or_insert(end);
        }
    }

    /// This frame's lines written to the day's chat file, when the settings say to save them:
    /// every line, a hidden one too, but a website sign-in code, its time before it. Under the settings folder, in
    /// `logs/chat/<world>/<character>/<date>.txt`.
    fn save_lines(&self, state: &GameState, now: i64) {
        use std::io::Write as _;
        if !self.reads.save_log || state.new_chat.is_empty() || !state.in_world {
            return;
        }
        let Some(dir) = &self.settings_dir else {
            return;
        };
        let world = state.world.as_deref().unwrap_or(&state.address);
        let (y, m, d) = crate::chat_settings::civil_date(now.div_euclid(86_400));
        let dir = dir
            .join("logs")
            .join("chat")
            .join(crate::chat_settings::folder_name(world))
            .join(crate::chat_settings::folder_name(&state.name));
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(format!("{y:04}-{m:02}-{d:02}.txt")))
        else {
            return;
        };
        let stamp = crate::chat_settings::Timestamps::Seconds
            .write(now)
            .unwrap_or_default();
        // A website sign-in code is never kept.
        for line in state
            .new_chat
            .iter()
            .filter(|l| !crate::ui::panels::dreamweave::secret(state, l))
        {
            let _ = writeln!(file, "[{stamp}] {}", chat_links(&line.text).0);
        }
    }

    /// The folder the chat is saved in, under the settings folder `dir`.
    #[must_use]
    pub fn log_folder(dir: &std::path::Path) -> std::path::PathBuf {
        dir.join("logs").join("chat")
    }

    /// Line `i` of the log as it shows: its time before it when timestamps are on, its links,
    /// and the words of `words` that mention the player in `mention`'s colour.
    fn shown(&self, i: usize, line: &ChatLine, words: &[String], mention: Argb) -> Shown {
        let (mut text, mut links) = line_links(line);
        if let Some(own) = self.server_links.get(&(self.dropped + i)) {
            links.extend(own.iter().cloned());
            links.sort_by_key(|(s, _, _)| *s);
        }
        let mut marks: Vec<(usize, usize, Argb)> = Vec::new();
        if is_speech(line.chat_type)
            && !crate::ui::colours::is_own_line(line.chat_type, &line.text, &self.me)
        {
            for w in words {
                for (s, e) in crate::chat_settings::find_word(&text, w) {
                    marks.push((s, e, mention));
                }
            }
        }
        let is_mention = !marks.is_empty();
        let verdict = self.verdicts.get(i);
        if let Some(v) = verdict {
            for f in &v.found {
                if !marks.iter().any(|(a, b, _)| *a < f.1 && f.0 < *b) {
                    marks.push(*f);
                }
            }
        }
        if let Some(stamp) = self
            .times
            .get(i)
            .and_then(|t| self.reads.timestamps.write(*t))
        {
            let n = stamp.chars().count() + 1;
            text = format!("{stamp} {text}");
            for l in &mut links {
                l.0 += n;
                l.1 += n;
            }
            for m in &mut marks {
                m.0 += n;
                m.1 += n;
            }
            marks.insert(0, (0, n - 1, STAMP_COLOUR));
        }
        marks.sort_by_key(|m| m.0);
        let rule_band = verdict.and_then(|v| v.band);
        Shown {
            text,
            links,
            marks,
            colour: verdict.and_then(|v| v.line),
            band: rule_band.or_else(|| is_mention.then(|| crate::draw::with_alpha(mention, 0.2))),
        }
    }

    /// Whether `line` is another player's that mentions the player.
    fn mentions(&self, line: &ChatLine, words: &[String]) -> bool {
        is_speech(line.chat_type)
            && !crate::ui::colours::is_own_line(line.chat_type, &line.text, &self.me)
            && words
                .iter()
                .any(|w| !crate::chat_settings::find_word(&chat_links(&line.text).0, w).is_empty())
    }

    /// What the rules do with `line`, judged on its text without the game's tags.
    fn judge(&self, line: &ChatLine) -> Verdict {
        if self.compiled.is_empty() {
            return Verdict::default();
        }
        self.compiled
            .judge(line.chat_type, &chat_links(&line.text).0)
    }

    /// When the rules, the tabs or the world's word on rules changed, the rules are made ready
    /// again and every kept line is judged again: a new rule sorts what the log already holds.
    fn rejudge(&mut self) {
        let from = (self.rules.clone(), self.tabs.clone(), self.rules_on);
        if self.judged_from.as_ref() == Some(&from) {
            return;
        }
        self.compiled = if self.rules_on {
            Compiled::new(&self.rules, &self.tabs)
        } else {
            Compiled::default()
        };
        self.judged_from = Some(from);
        self.judged += 1;
        self.rule_counts.clear();
        let verdicts: Vec<Verdict> = self.lines.iter().map(|l| self.judge(l)).collect();
        for v in &verdicts {
            if let Some(by) = v.by {
                *self.rule_counts.entry(by).or_insert(0) += 1;
            }
        }
        self.verdicts = verdicts;
    }

    /// Whether line `i`, `line`, shows in the tab `view` is of: as the rules sent it, else as the
    /// tab's channels take it.
    fn shows(&self, view: View, i: usize, line: &ChatLine) -> bool {
        if crate::ui::channels::hidden(&self.left, line.chat_type) {
            return false;
        }
        let channels = view.shows(line);
        self.verdicts
            .get(i)
            .map_or(channels, |v| v.shows_in(view.tab, channels))
    }

    /// A `/join` or `/leave` typed: the channel's lines shown or hidden in every tab, kept in the
    /// settings, and said in the chat. Nothing is sent to the world.
    fn join_or_leave(&mut self, listen: crate::ui::channels::Listen, out: &mut Outcome) {
        use crate::ui::channels::Listen;
        match listen {
            Listen::Join(c) => self.left.remove(&c),
            Listen::Leave(c) => self.left.insert(c),
        };
        out.settings
            .push(("chat-left".into(), crate::ui::channels::word(&self.left)));
        out.requests.push(UiRequest::DisplayChatText {
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
            channel: pyreal_client_model::chat::text_type::DEFAULT,
            text: crate::ui::channels::said(listen),
        });
    }

    /// Add `rule` after the others and keep the rules.
    fn add_rule(&mut self, rule: crate::chat_rules::Rule, out: &mut Outcome) {
        self.rules.add(rule);
        out.settings.extend(self.rules.entries());
    }

    /// The line as the game keeps it: in a tell, the `@tell` line with the person in front.
    fn entry_text(&self, text: &str) -> String {
        match &self.tell {
            Some(name) if !is_command(text) => tell_line(name, text),
            _ => text.to_owned(),
        }
    }

    /// Open the input line with `text`.
    pub fn open(&mut self, text: String) {
        self.told.clone_from(&text);
        let mut text = text;
        if self.style == ChatStyle::Modern {
            if let Some((name, body)) = split_tell(&text) {
                self.tell = Some(name);
                text = body;
            }
        }
        self.typing = Some(text);
        self.name_focus = 0;
    }

    /// Put `text` on the input line after what is typed, opening the line on the game's `draft`
    /// if it is closed.
    pub fn paste(&mut self, text: &str, draft: &str) {
        let after = |typed: &mut String| {
            if !typed.is_empty() && !typed.ends_with(' ') {
                typed.push(' ');
            }
            typed.push_str(text);
        };
        match &mut self.typing {
            Some(typed) => after(typed),
            None => {
                let mut line = draft.to_owned();
                after(&mut line);
                self.open(line);
                // The game is told the new line as a draft next frame.
                self.told.clear();
            }
        }
    }

    /// Put an item's line on the input line at the caret, opening the line on the game's `draft`
    /// with the line after it if it is closed. Nothing is sent.
    pub fn paste_item(&mut self, line: crate::ui::paste_item::Line, draft: &str) {
        if self.typing.is_some() {
            self.inserting = Some(line);
            return;
        }
        let mut text = draft.to_owned();
        let space = !text.is_empty() && !text.ends_with(' ');
        let item = line.fit(MAX_LINE.saturating_sub(text.chars().count() + usize::from(space)));
        if space && !item.is_empty() {
            text.push(' ');
        }
        text.push_str(&item);
        self.open(text);
        // The game is told the new line as a draft next frame.
        self.told.clear();
    }

    /// Whether the input line is open.
    #[must_use]
    pub fn typing(&self) -> bool {
        self.typing.is_some()
    }

    /// Whether the keys are the log's: its input line is open or a tab's name is being typed.
    #[must_use]
    pub fn has_text_focus(&self) -> bool {
        self.typing.is_some() || self.name_focus != 0
    }

    /// Where the control captioned `label` was drawn this frame: a tab by its name, a check box
    /// or the button of the open tab menu, a web link in the lines by its address, or the first
    /// rule under a target's death line ([`TARGET_DEATH_RULE`]).
    #[must_use]
    pub fn control(&self, label: &str) -> Option<Rect> {
        self.controls
            .iter()
            .find(|(l, _)| l == label)
            .map(|(_, r)| *r)
    }

    /// Where the row captioned `label` of the open menu was drawn this frame: a tab of the same
    /// name is not it.
    #[must_use]
    pub fn menu_control(&self, label: &str) -> Option<Rect> {
        let menu = self.menu_rect()?;
        self.controls
            .iter()
            .rev()
            .find(|(l, r)| l == label && menu.contains(r.x + r.w / 2.0, r.y + r.h / 2.0))
            .map(|(_, r)| *r)
    }

    /// Where window `window` (not the docked one) is: its tab bar's top-left, once drawn.
    #[must_use]
    pub fn popped_at(&self, window: u32) -> Option<(f32, f32)> {
        self.floating.get(&window).and_then(|w| w.pos)
    }

    /// Put every window back in its own place in the column over the docked window, the docked
    /// window back in its own place, and every log window back to its first size, until HUD
    /// Layout is saved or put back.
    pub fn reset_places(&mut self) {
        self.placed.clear();
        self.sizes.clear();
        self.forgotten = true;
        self.places_unsaved = true;
    }

    /// The HUD Layout window opened: what it changes can be put back to this.
    pub fn begin_layout(&mut self) {
        self.layout_from = Some((self.placed.clone(), self.sizes.clone()));
        self.places_unsaved = false;
    }

    /// Whether HUD Layout moved, sized or reset a window since it was last saved.
    #[must_use]
    pub fn places_unsaved(&self) -> bool {
        self.places_unsaved
    }

    /// Keep the places and sizes as they stand: the next frame asks for them to be kept.
    pub fn save_places(&mut self) {
        self.write_places = true;
        self.places_unsaved = false;
        self.layout_from = Some((self.placed.clone(), self.sizes.clone()));
    }

    /// Put back the places and sizes as they stood when HUD Layout opened or last saved.
    pub fn revert_places(&mut self) {
        if let Some((placed, sizes)) = self.layout_from.take() {
            self.placed = placed;
            self.sizes = sizes;
        }
        self.forgotten = false;
        self.places_unsaved = false;
    }

    /// Where window `window` was last put, as the settings keep it, unless HUD Layout's Default is
    /// waiting to be saved.
    fn kept_place(&self, window: u32) -> Option<(f32, f32)> {
        self.tabs.place(window).at.filter(|_| !self.forgotten)
    }

    /// How large window `window` was last made, as the settings keep it, unless HUD Layout's
    /// Reset is waiting to be saved.
    fn kept_size(&self, window: u32) -> Option<(f32, f32)> {
        self.tabs.place(window).size.filter(|_| !self.forgotten)
    }

    /// How large log window `window` is now, in screen pixels at scale `k`, its tabs included.
    #[must_use]
    pub fn window_size(&self, window: u32, k: f32) -> (f32, f32) {
        self.sizes
            .get(&window)
            .copied()
            .or(self.kept_size(window))
            .map_or_else(|| self.default_size(window, k), |(w, h)| (w * k, h * k))
    }

    /// How large log window `window` starts: the docked window as it stands, another as the
    /// docked window's lines and a tab over them.
    fn default_size(&self, window: u32, k: f32) -> (f32, f32) {
        let h = if window == 0 { 230.0 } else { 24.0 + 180.0 };
        (self.home.w, h * k)
    }

    /// The smallest a log window may be made, in screen pixels at scale `k`.
    fn smallest(window: u32, k: f32) -> (f32, f32) {
        (200.0 * k, if window == 0 { 120.0 } else { 100.0 } * k)
    }

    /// A tell's command typed alone gives way to a destination chosen from the menu, so the line
    /// goes to that destination.
    fn drop_bare_tell(&mut self) {
        if let Some(typed) = self.typing.as_mut().filter(|t| bare_tell_command(t)) {
            typed.clear();
        }
    }

    /// The open menu, as it was last drawn: what is under it does not have the pointer.
    #[must_use]
    pub fn menu_rect(&self) -> Option<Rect> {
        self.menu.as_ref().and(self.menu_rect)
    }

    /// The commands suggested over the input line, as they were last drawn.
    #[must_use]
    pub fn suggested_rect(&self) -> Option<Rect> {
        self.suggested_rect
    }

    /// The names of the commands suggested this frame.
    #[must_use]
    pub fn suggested_names(&self) -> Vec<&str> {
        self.shown_commands.iter().map(String::as_str).collect()
    }

    /// The windows other than the docked one as they were last drawn: what is under them does
    /// not have the pointer.
    #[must_use]
    pub fn popped_rects(&self) -> Vec<Rect> {
        self.windows()
            .iter()
            .filter_map(|w| self.popped_rects.get(w).copied())
            .collect()
    }

    /// Where window `window` stands until it is put elsewhere: in a column over the docked
    /// window at its left edge, the first just above it and each next one above that, a window's
    /// height and a small gap apart; in screen pixels at scale `k`.
    #[must_use]
    pub fn popped_default(&self, window: u32, k: f32) -> (f32, f32) {
        let d = self.home;
        let whole = self.default_size(1, k).1;
        #[allow(clippy::cast_precision_loss)]
        let above = window.clamp(1, 8) as f32;
        (d.x, d.y - above * (whole + 8.0 * k))
    }

    /// The tab the docked window shows.
    #[must_use]
    pub fn shown_tab(&self) -> u32 {
        self.shown_in(0)
    }

    /// The window tab `tab` stands in as drawn: its own, or the docked one while the world keeps
    /// every tab docked.
    #[must_use]
    pub fn window_of(&self, tab: u32) -> Option<u32> {
        let t = self.tabs.tab(tab)?;
        Some(if self.windows_on { t.window } else { 0 })
    }

    /// The windows drawn, the docked one first.
    #[must_use]
    pub fn windows(&self) -> Vec<u32> {
        if self.windows_on {
            self.tabs.windows()
        } else {
            vec![0]
        }
    }

    /// The tabs window `window` holds as drawn, in order.
    fn tabs_in(&self, window: u32) -> Vec<u32> {
        self.tabs
            .tabs
            .iter()
            .filter(|t| self.window_of(t.id) == Some(window))
            .map(|t| t.id)
            .collect()
    }

    /// The tab window `window` shows: the one last chosen there, else its first.
    fn shown_in(&self, window: u32) -> u32 {
        let ids = self.tabs_in(window);
        self.shown
            .get(&window)
            .copied()
            .filter(|t| ids.contains(t))
            .or_else(|| ids.first().copied())
            .unwrap_or(0)
    }

    /// The tabs as they now stand, to be kept in the settings.
    fn save(&self, out: &mut Outcome) {
        out.settings.extend(self.tabs.entries());
    }

    /// Open `menu`, from a press not yet let go.
    fn open_menu(&mut self, menu: Menu) {
        self.menu = Some(menu);
        self.menu_fresh = true;
        self.name_focus = 0;
    }

    /// Whether a tab's menu is open.
    #[must_use]
    pub fn filters_open(&self) -> bool {
        matches!(self.menu, Some(Menu::Tab { .. }))
    }

    /// The kept lines a rule is drawn under, as the settings stand: the player's target's deaths.
    pub fn ruled_lines(&self) -> impl Iterator<Item = &ChatLine> + '_ {
        let on = self.reads.target_death_line;
        self.lines
            .iter()
            .enumerate()
            .filter(move |(i, _)| on && self.fight_ends.contains(&(self.dropped + i)))
            .map(|(_, l)| l)
    }

    /// Whether text is selected in the lines, for Control-C to copy.
    #[must_use]
    pub fn has_selection(&self) -> bool {
        self.selection.is_some_and(|s| s.anchor != s.end)
    }

    /// Whether Escape has something to close here.
    #[must_use]
    pub fn wants_escape(&self) -> bool {
        self.typing.is_some() || self.menu.is_some()
    }

    /// The lines kept, oldest first.
    #[must_use]
    pub fn lines(&self) -> &[ChatLine] {
        &self.lines
    }

    /// Put tab `tab` in window `to`, or a new window for `None`, as its menu's Window list does;
    /// the docked window's only tab stays. The window it went to.
    pub fn move_tab(&mut self, tab: u32, to: Option<u32>, out: &mut Outcome) -> Option<u32> {
        if to != Some(0) && !self.windows_on {
            return None;
        }
        let w = self.tabs.move_to(tab, to)?;
        self.shown.insert(w, tab);
        self.save(out);
        Some(w)
    }

    /// The windows that came or went since the last frame: a new one starts in its own place and
    /// size, and a window let go forgets where this session put it.
    fn follow_windows(&mut self, time: f64) {
        let now = self.windows();
        let gone: Vec<u32> = self
            .floating
            .keys()
            .copied()
            .filter(|w| !now.contains(w))
            .collect();
        for w in gone {
            self.floating.remove(&w);
            self.placed.remove(&w);
            self.sizes.remove(&w);
            self.popped_rects.remove(&w);
        }
        for w in now.into_iter().filter(|w| *w != 0) {
            self.floating.entry(w).or_insert_with(|| kit::WindowState {
                open: true,
                opened_at: time,
                ..kit::WindowState::default()
            });
        }
    }

    /// The first five tabs that never had channels of their own take the ones the character keeps
    /// for their game windows, once the character is in the world; kept from then on.
    fn carry_over(&mut self, state: &GameState, out: &mut Outcome) {
        if self.carried || !state.in_world {
            return;
        }
        self.carried = true;
        let unset: Vec<u32> = self
            .tabs
            .tabs
            .iter()
            .filter(|t| t.channels.is_none())
            .map(|t| t.id)
            .collect();
        if unset.is_empty() {
            return;
        }
        for id in unset {
            self.tabs.set_channels(id, kept_channels(state, id));
        }
        self.save(out);
    }

    /// While the character is in the world, every channel the world sends only to characters
    /// listening stays subscribed: an option found off (a `/leave` the game ran, another client
    /// on the account, the server's own options) is asked back on, each at most once in
    /// [`LISTEN_AGAIN`] seconds. The tabs, and the channels the player left here, choose what shows.
    /// What the log asks of the world each frame, drawn or not: the language filter as this
    /// interface's setting says, not the character's option, and every channel listened to.
    pub fn follow_world(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        if !state.in_world {
            self.language_told = None;
        } else if state.options_known && self.language_told != Some(self.look.hide_bad_language) {
            self.language_told = Some(self.look.hide_bad_language);
            out.requests
                .push(UiRequest::SetLanguageFilter(self.look.hide_bad_language));
        }
        self.listen(state, now, out);
    }

    fn listen(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        if !state.in_world {
            self.asked_on = [None; 8];
            return;
        }
        // Until the world sends the character's options, every one reads off.
        if !state.options_known {
            return;
        }
        for o in listening_off(state) {
            let Some(i) = LISTENING.iter().position(|l| *l == o) else {
                continue;
            };
            if self.asked_on[i].is_some_and(|at| now - at < LISTEN_AGAIN) {
                continue;
            }
            self.asked_on[i] = Some(now);
            out.requests.push(UiRequest::SetPlayerOption(o, true));
        }
    }

    /// One of the game's chat actions, its key pressed: replies, a tell to the selection, a
    /// command begun, the entry opened, and the recalled lines.
    pub fn action(&mut self, action: u32, state: &GameState, out: &mut Outcome) {
        use pyreal_client_contract::actions::{chat_entry as a, ActionId};
        let id = ActionId(action);
        let text = self.typing.clone().unwrap_or_default();
        let entry = |action| UiRequest::ChatEntry {
            window: window::MAIN,
            text: text.clone(),
            action,
        };
        if let Some(target) = ReplyTarget::from_action(id) {
            out.requests.push(entry(EntryAction::Reply {
                target,
                prefix: "@tell ".into(),
            }));
        } else if id == a::TELL_TO_SELECTED {
            if let Some(t) = state
                .target
                .as_ref()
                .filter(|t| Some(t.id) != state.player_id && !t.name.is_empty())
            {
                out.requests.push(entry(EntryAction::StartTell {
                    name: t.name.clone(),
                }));
            }
        } else if id == a::START_COMMAND {
            self.open("/".into());
            // The `/` key also types its own "/", this frame or the next: the line already has it.
            self.slash_typed = true;
            out.requests.push(UiRequest::ChatEntry {
                window: window::MAIN,
                text: "/".into(),
                action: EntryAction::Draft,
            });
        } else if id == a::BEGIN_CHAT_MODE || id == a::TOGGLE_CHAT_ENTRY {
            if self.typing.is_none() {
                self.open(state.chat_draft.clone());
            }
        } else if Some(id) == named("RecallLastMessage") {
            out.requests.push(entry(EntryAction::RecallLast));
        } else if Some(id) == named("PreviousMessage") {
            out.requests.push(entry(EntryAction::Previous));
        } else if Some(id) == named("NextMessage") {
            out.requests.push(entry(EntryAction::Next));
        }
    }

    /// The docked log window, in the HUD layout's default place.
    pub fn frame(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        self.controls.clear();
        self.last_bars = std::mem::take(&mut self.bars);
        // Beside a thumbstick a tab is dragged off by accident far more than on purpose, and hard
        // to put back: under a finger they all stay in the one window.
        self.windows_on = state.allows_feature("chat_windows") && !crate::scale::touch();
        // There it is one log, bare and in its place, whose filter alone can be changed.
        let bare = crate::scale::touch();
        self.flows = bare && self.typing.is_none();
        if bare {
            if let Some(first) = self.tabs_in(0).first().copied() {
                self.shown.insert(0, first);
                if self.flows {
                    self.scroll.insert(first, 0);
                }
            }
        }
        self.rules_on = state.allows_feature("chat_rules");
        self.rejudge();
        self.reads = if state.allows_feature("chat_settings") {
            self.look.clone()
        } else {
            self.look.before()
        };
        self.tabs.fix();
        self.follow_windows(ctx.time);
        self.carry_over(state, out);
        if std::mem::take(&mut self.write_places) {
            for w in self.tabs.windows() {
                let at = self.placed.get(&w).copied().or(self.kept_place(w));
                let size = self.sizes.get(&w).copied().or(self.kept_size(w));
                let place = self.tabs.place_mut(w);
                place.at = at;
                place.size = size;
                for (what, v) in [("at", at), ("size", size)] {
                    out.settings
                        .push((crate::chat_tabs::place_key(w, what), point_word(v)));
                }
            }
            self.forgotten = false;
        }
        let home_x = 20.0 * k;
        // As wide as it may be without reaching what is centred along the bottom, at its widest
        // (the spell bar's tab keys, or the cross hotbars), and no narrower than it may be made.
        let foot_left = sw / 2.0 - crate::ui::hud::FOOT_REACH * k;
        let home_h = 230.0 * k;
        self.home = Rect::new(
            home_x,
            sh - home_h - 24.0 * k,
            (480.0 * k)
                .min(
                    foot_left - home_x - 12.0 * k
                        + if crate::scale::touch() {
                            crate::ui::layout::TOUCH_FOOT * k
                        } else {
                            0.0
                        },
                )
                .max(Self::smallest(0, k).0),
            home_h,
        );
        if bare {
            // Up to the experience bar, and as high as the half moon lets it be.
            let high = if self.under_moon { 230.0 } else { 335.0 } * k;
            self.home = Rect::new(home_x, sh - high - 24.0 * k, 428.0 * k, high);
            // The bar at its foot is pressed for itself.
            let mut words = self.home;
            words.h -= (INPUT_H + 8.0) * k;
            // A tap on the lines is theirs, for a name, a place or a link in them.
            self.tapped = self.flows && ctx.input.pressed[0] && ctx.input.hover(&words);
            if !self.flows {
                self.woke = ctx.time;
            }
            let end = self.dropped + self.lines.len();
            let next = self
                .came
                .last_key_value()
                .map_or(self.dropped, |(at, _)| at + 1);
            for at in next.max(self.dropped)..end {
                self.came.insert(at, ctx.time);
            }
            self.came = self.came.split_off(&self.dropped);
        }
        // Where it starts, unless a top or left corner moved it, held on the screen.
        let least = Self::smallest(0, k);
        let (dx, dy) = self
            .placed
            .get(&0)
            .copied()
            .or(self.kept_place(0))
            .filter(|_| !bare)
            .map_or((0.0, 0.0), |(dx, dy)| (dx * k, dy * k));
        let x = (self.home.x + dx).clamp(0.0, (sw - least.0).max(0.0));
        let y = (self.home.y + dy).clamp(0.0, (sh - least.1).max(0.0));
        let (w, h) = if bare {
            (self.home.w, self.home.h)
        } else {
            self.window_size(0, k)
        };
        let (w, h) = (w.min(sw - x).max(least.0), h.min(sh - y).max(least.1));
        let r = Rect::new(x, y + TABS_H * k, w, h - TABS_H * k);
        // The docked log is a panel of its own for the pad's focus, which the Back button
        // brings to it.
        ctx.input.nav.layer(
            Rect::new(x, y, w, h),
            "Chat",
            crate::ui::nav::PanelKind::Chat,
        );
        let showing = Rect::new(x, y, w, h);
        if self.style == ChatStyle::Classic {
            self.tell = None;
        }
        self.fit_slots();
        let tab_bar = Rect::new(x, y, w, TABS_H * k);
        if !bare {
            self.resize_grip(p, ctx, 0, showing, out);
        }
        // Active while the pointer is over it or its line is being typed.
        let active = self.typing.is_some() || ctx.input.hover(&showing);
        let opacity = match (bare, self.flows) {
            (true, true) => 0.0,
            (true, false) => 0.7,
            _ => self.tabs.place(0).opacity(active),
        };
        if opacity > 0.05 {
            p.backdrop(r);
        }
        if !self.flows {
            let g = ground(p.art.scheme(), opacity);
            p.fill_as_is(r, g);
        }
        if !bare {
            self.tab_row(p, ctx, state, 0, tab_bar, true, out);
        }
        let body = self.body();
        let line_style = TextStyle::new(Family::Body, 12.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        // The lines end above the corner the window is sized by.
        let text_area = Rect::new(
            r.x + LINES_IN.0 * k,
            r.y + LINES_IN.1 * k,
            r.w - 2.0 * LINES_IN.0 * k,
            r.h - (INPUT_H + 14.0 + GRIP) * k + 4.0 * k,
        );
        let tab = self.shown_in(0);
        if let Some(view) = self.view(state, tab) {
            // The pointer is not on lines that flow.
            let mouse = ctx.input.mouse;
            if self.flows && !self.tapped {
                ctx.input.mouse = (-1.0e6, -1.0e6);
            }
            self.draw_lines(p, ctx, view, tab, text_area, &body, out);
            ctx.input.mouse = mouse;
            if self.tapped {
                // Shown again from now, whatever the tap was on; and it goes no further.
                self.woke = ctx.time;
                self.selection = None;
                ctx.input.pressed[0] = false;
                ctx.input.captured = true;
            }
        }
        // What each window shows now is seen.
        let end = self.dropped + self.lines.len();
        for w in self.windows() {
            let tab = self.shown_in(w);
            self.seen.insert(tab, end);
        }
        let mut line_in = r;
        if bare {
            let key_w = 76.0 * k;
            line_in.w -= key_w;
            let key = Rect::new(
                r.right() - key_w,
                r.bottom() - (INPUT_H + 4.0) * k,
                key_w - 4.0 * k,
                INPUT_H * k,
            );
            self.controls.push(("Filter".to_owned(), key));
            if kit::button(p, ctx, key, "Filter", true) {
                self.open_menu(Menu::Tab {
                    tab,
                    at: key,
                    docked: true,
                    windows: false,
                });
            }
        }
        self.input_line(p, ctx, state, line_in, &line_style, out);
        // The pad's focus rests on the input line, where CONFIRM opens it.
        {
            let bar = (INPUT_H + 2.0) * k;
            let line = Rect::new(x, y + h - bar, w, bar);
            let input = &mut *ctx.input;
            input
                .nav
                .note(line, crate::ui::nav::Kind::Text, &input.occluders);
            input.nav.home(line);
        }
        if !self.flows && ctx.over_quiet(&showing) && (ctx.input.pressed[0] || ctx.input.pressed[1])
        {
            ctx.input.captured = true;
        }
        if !bare {
            self.grip_mark(p, ctx, 0, showing);
        }
        ctx.input.nav.end_layer();
        self.dock = r;
        self.dock_drawn = r;
    }

    /// The style the lines are drawn in, at the text size the log reads at.
    fn body(&self) -> TextStyle {
        // Held in the hands, a screen wants it larger.
        let more = if crate::scale::touch() { 2.0 } else { 0.0 };
        TextStyle::new(Family::Body, self.reads.text_size + more, 0xFFFF_FFFF).edge(0xFF00_0000)
    }

    /// A rect the docked window drew, where the HUD layout placed it on the screen.
    fn docked_to_screen(&self, at: Rect) -> Rect {
        let (d, s) = (self.dock, self.dock_drawn);
        let f = if s.w > 0.0 { d.w / s.w } else { 1.0 };
        Rect::new(
            d.x + (at.x - s.x) * f,
            d.y + (at.y - s.y) * f,
            at.w * f,
            at.h * f,
        )
    }

    /// A point the docked window drew, where the HUD layout placed it on the screen.
    fn docked_point(&self, at: (f32, f32)) -> (f32, f32) {
        let r = self.docked_to_screen(Rect::new(at.0, at.1, 0.0, 0.0));
        (r.x, r.y)
    }

    /// Window `window`'s row of tabs over `bar`: as many as fit, the one shown among them, with
    /// `»` for the rest and `+` for a new tab. A click shows a tab, a right click opens its menu,
    /// and a press on one begins dragging it. `docked`: the docked window, drawn before the HUD
    /// layout placed it.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn tab_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        window: u32,
        bar: Rect,
        docked: bool,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let ids = self.tabs_in(window);
        if ids.is_empty() {
            return;
        }
        let shown_id = self.shown_in(window);
        let pal = *p.art.palette();
        let style = TextStyle::new(Family::Body, 12.0, pal.label).edge(pal.edge);
        let marks: Vec<Unread> = ids
            .iter()
            .map(|id| {
                if *id == shown_id || !self.tabs.tab(*id).is_some_and(|t| t.unread) {
                    return Unread::default();
                }
                self.view(state, *id)
                    .map(|v| self.unread(v, *id))
                    .unwrap_or_default()
            })
            .collect();
        let titles: Vec<String> = ids
            .iter()
            .map(|id| self.tabs.tab(*id).map(Tab::title).unwrap_or_default())
            .collect();
        // A tab with lines it has not shown carries their count after its name.
        let counted: Vec<String> = titles
            .iter()
            .zip(&marks)
            .map(|(t, m)| {
                if m.count > 0 {
                    format!("{t}  {}", count_word(m.count))
                } else {
                    t.clone()
                }
            })
            .collect();
        // Room for `+`, and for `»` when not every tab fits at its own width.
        let button = 30.0 * k;
        let natural = |label: &str| (p.measure(&style, label) + 34.0 * k).max(70.0 * k) - 4.0 * k;
        let mut room = bar.w - button - 4.0 * k;
        let whole: f32 = counted.iter().map(|l| natural(l)).sum();
        let overflow = whole > room;
        if overflow {
            room -= button;
        }
        let at = ids.iter().position(|i| *i == shown_id).unwrap_or(0);
        let mut fit: Vec<usize> = Vec::new();
        let mut used = natural(&counted[at]);
        fit.push(at);
        let first = fit.clone();
        for i in (0..ids.len()).filter(|i| !first.contains(i)) {
            let w = natural(&counted[i]);
            if used + w > room {
                break;
            }
            used += w;
            fit.push(i);
        }
        fit.sort_unstable();
        let labels: Vec<&str> = fit.iter().map(|i| counted[*i].as_str()).collect();
        let mut shown = fit.iter().position(|i| *i == at).unwrap_or(0);
        let row = Rect::new(bar.x, bar.y, used + 4.0 * k, bar.h);
        let rects = kit::tab_rects_for(p, row, &labels, shown);
        let mut on_screen = Vec::new();
        for (n, tr) in rects.iter().enumerate() {
            let id = ids[fit[n]];
            self.controls.push((titles[fit[n]].clone(), *tr));
            let screen_tr = if docked {
                self.docked_to_screen(*tr)
            } else {
                *tr
            };
            on_screen.push((id, screen_tr));
            // A right click shows the tab as well as opening its menu.
            if ctx.input.right_clicked(tr) {
                self.open_menu(Menu::Tab {
                    tab: id,
                    at: bar,
                    docked,
                    windows: false,
                });
                if shown != n {
                    shown = n;
                    self.scroll.insert(id, 0);
                }
            }
            // A press takes hold of the tab, a drag once it moves: the only tab of a window of
            // its own moves its window.
            let held = ctx.input.pressed[0] && !crate::scale::touch();
            if held && ctx.over_quiet(tr) && !self.editing {
                let press = if docked {
                    self.docked_point(ctx.input.mouse)
                } else {
                    ctx.input.mouse
                };
                let moves_window = window != 0 && ids.len() == 1;
                self.drag = Some(TabDrag {
                    tab: id,
                    from: window,
                    press,
                    started: moves_window,
                    moves_window,
                });
            }
        }
        if kit::tabs_on(p, ctx, row, bar, &labels, &mut shown) {
            self.scroll.insert(ids[fit[shown]], 0);
        }
        let shown_id = ids[fit[shown]];
        self.shown.insert(window, shown_id);
        let fit_marks: Vec<Unread> = fit.iter().map(|i| marks[*i]).collect();
        self.tab_marks(
            p,
            &rects,
            &labels,
            &fit_marks,
            &fit.iter().map(|i| ids[*i]).collect::<Vec<_>>(),
        );
        let screen_bar = if docked {
            self.docked_to_screen(bar)
        } else {
            bar
        };
        self.bars.push((window, screen_bar, on_screen));
        // `»` lists the tabs with no room, `+` adds a tab after them.
        let mut x = rects.last().map_or(bar.x, |r| r.right() + 2.0 * k);
        if overflow {
            let more = Rect::new(x, bar.y, button, bar.h);
            self.controls.push(("More Tabs".to_owned(), more));
            let mut pick = 1;
            if kit::tabs_filling(p, ctx, more, &["\u{bb}"], &mut pick) {
                self.open_menu(Menu::More {
                    window,
                    at: bar,
                    docked,
                });
            }
            x += button - 2.0 * k;
        }
        let add = Rect::new(x, bar.y, button, bar.h);
        self.controls.push(("Add Tab".to_owned(), add));
        let mut pick = 1;
        if kit::tabs_filling(p, ctx, add, &["+"], &mut pick) {
            let last = ids.last().copied();
            let id = self.tabs.add(last, window);
            self.shown.insert(window, id);
            self.save(out);
            self.open_menu(Menu::Tab {
                tab: id,
                at: bar,
                docked,
                windows: false,
            });
            self.name_focus = NAME_FIELD;
            self.typing = None;
        }
    }

    /// What tab `id` shows: its channels, or while it has none the character's kept filter;
    /// the docked window's first tab also takes the lines the game addressed to a window.
    fn view(&self, state: &GameState, id: u32) -> Option<View> {
        let t = self.tabs.tab(id)?;
        Some(View {
            tab: id,
            channels: t.channels.unwrap_or_else(|| kept_channels(state, id)),
            addressed: self.tabs_in(0).first() == Some(&id),
        })
    }

    /// The lines tab `id` shows that came since it was last shown, but the player's own.
    fn unread(&self, view: View, id: u32) -> Unread {
        let from = self.seen.get(&id).copied().unwrap_or(0);
        let words = self.reads.mention_words(&self.me);
        let mut unread = Unread::default();
        for (i, line) in self.lines.iter().enumerate() {
            if self.dropped + i < from
                || crate::ui::colours::is_own_line(line.chat_type, &line.text, &self.me)
                || !self.shows(view, i, line)
            {
                continue;
            }
            unread.count += 1;
            unread.tell |= line.chat_type == 3;
            unread.mention |= !words.is_empty() && self.mentions(line, &words);
        }
        unread
    }

    /// Over the tabs as `tabs` drew them in `rects`: each unread count in a badge, a line in tell
    /// colour under a tab with an unread tell.
    fn tab_marks(
        &mut self,
        p: &mut Painter<'_>,
        rects: &[Rect],
        labels: &[&str],
        marks: &[Unread],
        ids: &[u32],
    ) {
        let k = p.scale;
        let pal = *p.art.palette();
        let style = TextStyle::new(Family::Body, 12.0, pal.label).edge(pal.edge);
        for (n, ((tr, label), mark)) in rects.iter().zip(labels).zip(marks).enumerate() {
            // The count in a round badge over where the tab's name left room for it, in smaller
            // figures.
            if mark.count > 0 && p.fit(&style, label, tr.w - 16.0 * k) == *label {
                let count = count_word(mark.count);
                let small = TextStyle::new(Family::Body, 9.5, 0xFFFF_FFFF).edge(pal.edge);
                let (tw, cw) = (p.measure(&style, label), p.measure(&style, &count));
                let mid = tr.x + (tr.w - tw) / 2.0 + tw - cw / 2.0;
                let d = (15.0 * k).round();
                let w = d.max(p.measure(&small, &count) + 8.0 * k).round();
                let badge = Rect::new(
                    (mid - w / 2.0).round(),
                    (tr.y + (tr.h - d) / 2.0).round(),
                    w,
                    d,
                );
                let (ground, figures) = if mark.mention {
                    (self.reads.highlight.argb(), 0xFF1D_1606)
                } else if mark.tell {
                    (0xFF8A_3F8A, 0xFFFF_FFFF)
                } else {
                    (0xFF5A_5040, 0xFFFF_FFFF)
                };
                kit::pill(p, badge, ground);
                p.text_in(&small.colour(figures), badge, Align::Centre, &count);
                let title = ids
                    .get(n)
                    .and_then(|id| self.tabs.tab(*id))
                    .map(Tab::title)
                    .unwrap_or_default();
                self.controls.push((format!("Unread {title}"), badge));
            }
            if mark.tell {
                p.fill(
                    Rect::new(
                        tr.x + 4.0 * k,
                        tr.bottom() - 2.0 * k,
                        tr.w - 8.0 * k,
                        2.0 * k,
                    ),
                    chat_colour(3),
                );
            }
        }
    }

    /// A log window's corners it is made larger or smaller by: a press on one takes hold, a drag
    /// moves that corner while the opposite one stays put, held between the window's smallest and
    /// the screen, and letting go keeps the size and, from a top or left corner, the place.
    /// `shown` is the window, its tab included.
    fn resize_grip(
        &mut self,
        p: &Painter<'_>,
        ctx: &mut Ctx<'_>,
        window: u32,
        shown: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let grips = corners(shown, k);
        let (mx, my) = ctx.input.mouse;
        if self.resizing.is_none() && ctx.input.pressed[0] {
            if let Some((c, _)) = grips.iter().find(|(c, r)| on_grip(ctx, *c, r, k)) {
                ctx.input.pressed[0] = false;
                ctx.input.captured = true;
                self.menu = None;
                let cx = if c.left() { shown.x } else { shown.right() };
                let cy = if c.top() { shown.y } else { shown.bottom() };
                self.resizing = Some((window, *c, (cx - mx, cy - my)));
            }
        }
        if let Some((s, c, (ox, oy))) = self.resizing.filter(|(s, _, _)| *s == window) {
            let least = Self::smallest(s, k);
            let (sw, sh) = p.screen;
            // Where the held corner is to be; the opposite edges stay where they are.
            let (cx, cy) = (mx + ox, my + oy);
            let (right, bottom) = (shown.right(), shown.bottom());
            let (x, w) = if c == Corner::Top {
                (shown.x, shown.w)
            } else if c.left() {
                let w = (right - cx).clamp(least.0, right.max(least.0));
                (right - w, w)
            } else {
                let w = (cx - shown.x).clamp(least.0, (sw - shown.x).max(least.0));
                (shown.x, w)
            };
            let (y, h) = if c.top() {
                let h = (bottom - cy).clamp(least.1, bottom.max(least.1));
                (bottom - h, h)
            } else {
                let h = (cy - shown.y).clamp(least.1, (sh - shown.y).max(least.1));
                (shown.y, h)
            };
            self.sizes.insert(s, (w / k, h / k));
            // The docked window's place is kept as how far it stands from its own.
            let place = if s == 0 {
                ((x - self.home.x) / k, (y - self.home.y) / k)
            } else {
                (x / k, y / k)
            };
            let moves = c.left() || c.top();
            if moves {
                self.placed.insert(s, place);
            }
            ctx.input.captured = true;
            if !ctx.input.down[0] {
                self.resizing = None;
                let kept = self.tabs.place_mut(s);
                kept.size = Some((w / k, h / k));
                out.settings.push((
                    crate::chat_tabs::place_key(s, "size"),
                    point_word(Some((w / k, h / k))),
                ));
                if moves {
                    kept.at = Some(place);
                    out.settings.push((
                        crate::chat_tabs::place_key(s, "at"),
                        point_word(Some(place)),
                    ));
                }
            }
        }
        for (c, r) in &grips {
            self.controls.push((c.caption(window as usize), *r));
        }
    }

    /// The marks of a log window's corners it is sized by: each a fine bronze angle, lit under
    /// the pointer or while it is held. The top edge shows a line while lit. `shown` is the
    /// window as it shows.
    fn grip_mark(&self, p: &mut Painter<'_>, ctx: &Ctx<'_>, window: u32, shown: Rect) {
        for (c, grip) in &corners(shown, p.scale) {
            let lit = on_grip(ctx, *c, grip, p.scale)
                || self
                    .resizing
                    .is_some_and(|(s, held, _)| s == window && held == *c);
            if *c == Corner::Top {
                if lit {
                    p.fill(
                        Rect::new(grip.x, grip.y, grip.w, 2.0 * p.scale),
                        0xFFE8_D29A,
                    );
                }
                continue;
            }
            pyreal_ui_kit::resize::corner_mark(p, *grip, (c.left(), c.top()), lit);
        }
    }

    /// The window the open menu was opened in, or a tab is being dragged from.
    #[must_use]
    pub fn front_window(&self) -> Option<u32> {
        let popped = |(x, y): (f32, f32)| {
            let mut all = self.windows().into_iter().rev();
            all.find(|w| self.popped_rects.get(w).is_some_and(|r| r.contains(x, y)))
        };
        match &self.menu {
            Some(Menu::Focus) => Some(0),
            Some(Menu::Line { docked: true, .. }) => Some(0),
            Some(Menu::Line { at, .. }) => popped(*at),
            Some(Menu::Tab { tab, .. }) => self.window_of(*tab),
            Some(Menu::More { window, .. }) => Some(*window),
            None => self.drag.map(|d| d.from),
        }
    }

    /// The other windows, a tab being dragged, and the menus, over the HUD, with [`Self::dock`]
    /// placed; over the windows too with a log window `layout` keeps always on top.
    pub fn overlays(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        layout: &mut HudLayout,
        out: &mut Outcome,
    ) {
        let body = self.body();
        let r = self.dock;
        // The open menu is over the other windows: they do not have the pointer under it.
        let occluders = ctx.input.occluders.len();
        if let Some(r) = self.menu_rect() {
            ctx.input.occluders.push(r);
        }
        for w in self.windows().into_iter().filter(|w| *w != 0) {
            let name = crate::ui::layout::log_window(w);
            let on_top = layout.on_top(&name);
            let raised = on_top.then(|| layout.top.open(&name, p, ctx));
            self.popped(p, ctx, state, w, &body, layout, out);
            if let Some(raised) = raised {
                layout.top.close(raised, p, ctx);
            }
        }
        ctx.input.occluders.truncate(occluders);
        let on_top = layout.on_top("chat");
        let raised = on_top.then(|| layout.top.open(LOG_SUGGESTIONS, p, ctx));
        self.suggestions(p, ctx);
        if let Some(raised) = raised {
            layout.top.close(raised, p, ctx);
        }
        let front = self.front_window().map(crate::ui::layout::log_window);
        let on_top = front.is_some_and(|name| layout.on_top(&name));
        let raised = on_top.then(|| layout.top.open(LOG_MENUS, p, ctx));
        self.drag_tab(p, ctx, out);
        self.menus(p, ctx, state, r, out);
        if let Some(raised) = raised {
            layout.top.close(raised, p, ctx);
        }
        // Control-C (or Control-Insert) copies what is selected in the lines, when no text being
        // edited took the key for its own selection.
        if let Some(sel) = self.selection.filter(|s| s.anchor != s.end) {
            if ctx.input.ctrl && (ctx.input.take_key(0x43) || ctx.input.take_key(0x2D)) {
                if let Some(view) = self.view(state, sel.tab) {
                    ctx.input.copied = Some(self.selected_text(view, sel));
                }
            }
        }
    }

    /// A tab held by the pointer: once it moves it is a drag, drawn at the pointer; let go over
    /// a window's tab row it goes there before the tab under the pointer, and away from every
    /// window it takes a window of its own there. The only tab of a window of its own moves that
    /// window as it goes, and joins another window let go over its row.
    fn drag_tab(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, out: &mut Outcome) {
        let Some(mut d) = self.drag else {
            return;
        };
        let k = p.scale;
        let (mx, my) = ctx.input.mouse;
        if !ctx.input.down[0] {
            self.drag = None;
            if d.started {
                self.drop_tab(d, (mx, my), k, out);
            }
            return;
        }
        if !d.started {
            let (dx, dy) = (mx - d.press.0, my - d.press.1);
            if dx * dx + dy * dy < (8.0 * k) * (8.0 * k) {
                return;
            }
            d.started = true;
            self.menu = None;
        }
        self.drag = Some(d);
        ctx.input.captured = true;
        if d.moves_window {
            return;
        }
        // The tab's name at the pointer.
        let name = self.tabs.tab(d.tab).map(Tab::title).unwrap_or_default();
        let r = Rect::new(mx - 10.0 * k, my - 12.0 * k, 120.0 * k, 24.0 * k);
        let w = (p.measure(&TextStyle::new(Family::Body, 12.0, 0xFFFF_FFFF), &name) + 34.0 * k)
            .max(70.0 * k);
        kit::tabs(
            p,
            ctx,
            Rect::new(r.x, r.y, w, r.h),
            &[name.as_str()],
            &mut 0,
        );
    }

    /// Tab drag `d` let go at `at`, on the screen.
    fn drop_tab(&mut self, d: TabDrag, at: (f32, f32), k: f32, out: &mut Outcome) {
        let target = self
            .bars
            .iter()
            .find(|(_, bar, _)| bar.contains(at.0, at.1))
            .cloned();
        match target {
            Some((w, _, tabs)) if !(d.moves_window && w == d.from) => {
                if w != d.from && !self.windows_on {
                    return;
                }
                let before = tabs
                    .iter()
                    .find(|(_, r)| at.0 < r.x + r.w / 2.0)
                    .map(|(id, _)| *id);
                // Where the world keeps every tab docked, a tab keeps the window it has elsewhere.
                let into = if self.windows_on {
                    w
                } else {
                    self.tabs.tab(d.tab).map_or(w, |t| t.window)
                };
                self.tabs.place_before(d.tab, before, into);
                self.shown.insert(w, d.tab);
                self.save(out);
            }
            Some(_) => {}
            None if d.moves_window || !self.windows_on => {}
            None => {
                if let Some(w) = self.tabs.move_to(d.tab, None) {
                    let place = (at.0 / k - 20.0, at.1 / k - 12.0);
                    self.placed.insert(w, place);
                    self.tabs.place_mut(w).at = Some(place);
                    self.shown.insert(w, d.tab);
                    self.save(out);
                }
            }
        }
    }

    /// Window `window`, a window of its own: as the docked one looks without its input line, its
    /// tabs over its lines, moved by the empty part of its tab row or by its only tab.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    fn popped(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        window: u32,
        body: &TextStyle,
        layout: &mut HudLayout,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        let tab_h = TABS_H * k;
        let least = Self::smallest(window, k);
        let (w, whole_h) = self.window_size(window, k);
        let (w, whole_h) = (w.min(sw).max(least.0), whole_h.min(sh).max(least.1));
        let h = whole_h - tab_h;
        // Where it was moved to, else where it was last put, else its own place in the column
        // over the docked window; kept in layout units, so a new scale keeps it.
        let (mut x, mut y) = self
            .placed
            .get(&window)
            .copied()
            .or(self.kept_place(window))
            .map_or_else(|| self.popped_default(window, k), |(x, y)| (x * k, y * k));
        // Held on the screen.
        let hold = |x: f32, y: f32| {
            (
                x.clamp(0.0, (sw - w).max(0.0)),
                y.clamp(0.0, (sh - tab_h - h).max(0.0)),
            )
        };
        (x, y) = hold(x, y);
        let name = crate::chat_tabs::window_name(window);
        let (mx, my) = ctx.input.mouse;
        let editing = self.editing;
        // Its corners take a press before its tabs do.
        if !editing {
            self.resize_grip(p, ctx, window, Rect::new(x, y, w, whole_h), out);
        }
        let tab_bar = Rect::new(x, y, w, tab_h);
        // Moved by the part of its tab row no tab is on, by its only tab, and while the HUD
        // Layout window is open by anywhere on it, as the HUD's elements are.
        let ids = self.tabs_in(window);
        let on_tab = self
            .last_bars
            .iter()
            .find(|(b, _, _)| *b == window)
            .is_some_and(|(_, _, tabs)| tabs.iter().any(|(_, r)| r.contains(mx, my)));
        let handle = if editing {
            Rect::new(x, y, w, whole_h)
        } else {
            tab_bar
        };
        let float = self.floating.entry(window).or_default();
        let element = crate::ui::layout::log_window(window);
        if editing && float.grab.is_none() {
            let mark = crate::ui::layout::mark_rect(handle, p);
            layout.press_mark(ctx, &element, mark);
        }
        let only_tab = ids.len() == 1;
        if ctx.input.pressed[0] && ctx.input.hover(&handle) && (editing || only_tab || !on_tab) {
            float.grab = Some((mx - x, my - y));
            if editing || !on_tab {
                ctx.input.pressed[0] = false;
            }
            ctx.input.captured = true;
            // Taking hold of a window closes a tab's menu.
            self.menu = None;
        }
        let float = self.floating.entry(window).or_default();
        let mut let_go = false;
        if let Some((gx, gy)) = float.grab {
            if ctx.input.down[0] {
                (x, y) = (mx - gx, my - gy);
                ctx.input.captured = true;
            } else {
                float.grab = None;
                let_go = true;
            }
        }
        (x, y) = hold(x, y);
        float.pos = Some((x, y));
        let dragging = float.grab.is_some();
        if dragging || let_go {
            self.placed.insert(window, (x / k, y / k));
        }
        // Where it was let go is kept; while the HUD Layout window is open, once the layout is
        // saved.
        if let_go && editing {
            self.places_unsaved = true;
        } else if let_go {
            self.tabs.place_mut(window).at = Some((x / k, y / k));
            out.settings.push((
                crate::chat_tabs::place_key(window, "at"),
                point_word(Some((x / k, y / k))),
            ));
        }
        let whole = Rect::new(x, y, w, whole_h);
        // While the HUD Layout window is open the wheel over it makes it larger or smaller, a
        // tenth of its first size a notch, kept once the layout is saved.
        if editing && ctx.input.wheel != 0.0 && ctx.input.hover(&whole) {
            let first = self.default_size(window, k);
            let step = if ctx.input.wheel > 0.0 { 0.1 } else { -0.1 };
            let size = (
                (w + first.0 * step).clamp(least.0, sw.max(least.0)),
                (whole_h + first.1 * step).clamp(least.1, sh.max(least.1)),
            );
            self.sizes.insert(window, (size.0 / k, size.1 / k));
            self.places_unsaved = true;
            ctx.input.wheel = 0.0;
        }
        self.popped_rects.insert(window, whole);
        let tab_bar = Rect::new(x, y, w, tab_h);
        let lines = Rect::new(x, y + tab_h, w, h);
        let active = dragging || ctx.input.hover(&whole);
        let opacity = self.tabs.place(window).opacity(active);
        let first = (p.list.mark(), p.list.backdrops.len());
        if opacity > 0.05 {
            p.backdrop(lines);
        }
        let g = ground(p.art.scheme(), opacity);
        p.fill_as_is(lines, g);
        // While the HUD Layout window is open, what is in it has no pointer.
        let pointer = ctx.input.mouse;
        if editing {
            ctx.input.mouse = (-10_000.0, -10_000.0);
        }
        self.tab_row(p, ctx, state, window, tab_bar, false, out);
        // The lines end above the corner the window is sized by.
        let area = Rect::new(
            x + LINES_IN.0 * k,
            lines.y + LINES_IN.1 * k,
            w - 2.0 * LINES_IN.0 * k,
            h - (8.0 + GRIP) * k,
        );
        let tab = self.shown_in(window);
        if let Some(view) = self.view(state, tab) {
            self.draw_lines(p, ctx, view, tab, area, body, out);
        }
        // While the HUD Layout window is open, a blank box with its name stands in its place.
        if editing {
            ctx.input.mouse = pointer;
            p.list.quads.truncate(first.0);
            p.list.truncate_backdrops(first.1);
            let over = ctx.input.hover(&whole);
            let title = format!("Log Window: {name}");
            crate::ui::layout::edit_box(p, whole, &title, dragging, over);
            let mark = crate::ui::layout::mark_rect(whole, p);
            layout.draw_mark(p, &element, mark);
        }
        if !editing {
            self.grip_mark(p, ctx, window, whole);
        }
        if ctx.over_quiet(&whole) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
    }

    /// The text of `sel` among the lines `view` shows, its lines on lines of their own.
    fn selected_text(&self, view: View, sel: LogSelection) -> String {
        let (a, b) = sel.ends();
        let mut out: Vec<String> = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            let at = self.dropped + i;
            if at < a.0 || at > b.0 || !self.shows(view, i, line) {
                continue;
            }
            let chars: Vec<char> = self.shown(i, line, &[], 0).text.chars().collect();
            let from = if at == a.0 { a.1.min(chars.len()) } else { 0 };
            let to = if at == b.0 {
                b.1.min(chars.len())
            } else {
                chars.len()
            };
            out.push(chars[from..to.max(from)].iter().collect());
        }
        out.join("\n")
    }

    /// The rows of the lines `view` shows, wrapped to `w`: those kept from the last frame, with the
    /// lines that came since laid out. All are laid out again when anything they are made from
    /// changed.
    fn laid_rows(
        &mut self,
        p: &Painter<'_>,
        view: View,
        w: f32,
        line_height: f32,
        body: &TextStyle,
    ) -> Laid {
        let made_from = MadeFrom {
            view,
            w,
            line_height,
            text_width: p.measure(body, "The quick brown fox jumps over the lazy dog"),
            body: *body,
            reads: self.reads.clone(),
            me: self.me.clone(),
            left: self.left.clone(),
            judged: self.judged,
        };
        let mut laid = self
            .laid
            .remove(&view.tab)
            .filter(|l| l.made_from == made_from)
            .unwrap_or_else(|| Laid {
                made_from,
                rows: Vec::new(),
                to: 0,
            });
        let gone = laid.rows.partition_point(|r| r.at < self.dropped);
        laid.rows.drain(..gone);
        let words = self.reads.mention_words(&self.me);
        for i in laid.to.saturating_sub(self.dropped)..self.lines.len() {
            if self.shows(view, i, &self.lines[i]) {
                self.lay_line(p, i, &words, w, body, &mut laid.rows);
                self.laid_out += 1;
            }
        }
        laid.to = self.dropped + self.lines.len();
        laid
    }

    /// Line `i` wrapped to `w`, its rows added to `rows`.
    fn lay_line(
        &self,
        p: &Painter<'_>,
        i: usize,
        words: &[String],
        w: f32,
        body: &TextStyle,
        rows: &mut Vec<Row>,
    ) {
        let line = &self.lines[i];
        let at = self.dropped + i;
        let Shown {
            text,
            links,
            marks,
            colour,
            band,
        } = self.shown(i, line, words, self.reads.highlight.argb());
        let colour =
            colour.unwrap_or_else(|| line_colour(line.chat_type, &line_links(line).0, &self.me));
        // Wrapped a paragraph at a time, so a blank line keeps its place.
        let mut paragraph_at = 0;
        for paragraph in text.split('\n') {
            let chars: Vec<char> = paragraph.chars().collect();
            let mut from = 0;
            for wrapped in p.wrap(body, paragraph, w) {
                // Where this piece starts in the paragraph: the wrap drops only the spaces
                // between pieces.
                let piece: Vec<char> = wrapped.chars().collect();
                while from < chars.len() && !chars[from..].starts_with(&piece) {
                    from += 1;
                }
                let start = paragraph_at + from;
                let len = piece.len();
                let here: Vec<Link> = links
                    .iter()
                    .filter(|(s, e, _)| *s < start + len && *e > start)
                    .map(|(s, e, n)| (s.saturating_sub(start), (*e - start).min(len), n.clone()))
                    .collect();
                let marked: Vec<(usize, usize, Argb)> = marks
                    .iter()
                    .filter(|(s, e, _)| *s < start + len && *e > start)
                    .map(|(s, e, c)| (s.saturating_sub(start), (*e - start).min(len), *c))
                    .collect();
                rows.push(Row {
                    colour,
                    text: wrapped,
                    links: here,
                    at,
                    from: start,
                    marks: marked,
                    band,
                    rule: false,
                });
                from += len;
            }
            paragraph_at += chars.len() + 1;
        }
        if self.reads.target_death_line && self.fight_ends.contains(&at) {
            rows.push(Row {
                colour: 0,
                text: String::new(),
                links: Vec::new(),
                at,
                from: paragraph_at.saturating_sub(1),
                marks: Vec::new(),
                band: None,
                rule: true,
            });
        }
    }

    /// The lines `window` shows, wrapped into `area`, newest at the bottom; the wheel scrolls
    /// them; a name in a line is a link that begins a tell to it, and a web address one that asks
    /// to be opened in the browser.
    #[allow(clippy::too_many_arguments)]
    fn draw_lines(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: View,
        tab: u32,
        area: Rect,
        body: &TextStyle,
        out: &mut Outcome,
    ) {
        let lh = p.line_height(body);
        // The own scrollbar sits inside the window, at its right, and the lines wrap short of it.
        let k = p.scale;
        let area = match kit::scrollbar_width(p) {
            Some(w) => Rect::new(area.x, area.y, area.w - (w + 4.0) * k, area.h),
            None => area,
        };
        let lines = self.laid_rows(p, view, area.w, lh, body);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let visible = (area.h / lh).floor().max(1.0) as usize;
        self.fit_slots();
        let scroll = self.scroll.entry(tab).or_insert(0);
        if ctx.over_quiet(&area) && ctx.input.wheel != 0.0 {
            let max = lines.rows.len().saturating_sub(visible);
            if ctx.input.wheel > 0.0 {
                *scroll = (*scroll + 3).min(max);
            } else {
                *scroll = scroll.saturating_sub(3);
            }
            ctx.input.wheel = 0.0;
        }
        // The scrollbar: where the lines shown are among all of them; a press or a drag on it
        // moves there.
        let max = lines.rows.len().saturating_sub(visible);
        // The log is one stop for the pad, scrolled while it is entered.
        if !self.flows {
            let input = &mut *ctx.input;
            input
                .nav
                .list_whole(area, *scroll < max, *scroll > 0, &input.occluders);
        }
        let max = if self.flows { 0 } else { max };
        let own = max > 0 && kit::scrollbar_width(p).is_some();
        if own {
            let k = p.scale;
            let w = kit::scrollbar_width(p).unwrap_or(16.0) * k;
            let bar = Rect::new(area.right() + 4.0 * k, area.y, w, area.h);
            #[allow(clippy::cast_precision_loss)]
            let (shown, at) = (
                visible as f32 / lines.rows.len() as f32,
                (max - (*scroll).min(max)) as f32 / max as f32,
            );
            match kit::own_scrollbar(p, ctx, bar, shown, at).flatten() {
                // Up is back through the log: the scroll counts lines back from the newest.
                Some(kit::ScrollAct::Step(n)) => {
                    *scroll = if n < 0 {
                        (*scroll + 3).min(max)
                    } else {
                        scroll.saturating_sub(3)
                    };
                }
                Some(kit::ScrollAct::To(t)) => {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let from_top = (t * max as f32).round() as usize;
                    *scroll = max - from_top.min(max);
                }
                None => {}
            }
        } else if max > 0 {
            let k = p.scale;
            let track = Rect::new(area.right() + 2.0 * k, area.y, 4.0 * k, area.h);
            let grab = Rect::new(track.x - 4.0 * k, track.y, track.w + 8.0 * k, track.h);
            if ctx.over_quiet(&grab) && ctx.input.down[0] {
                ctx.input.pressed[0] = false;
                ctx.input.captured = true;
                let t = ((ctx.input.mouse.1 - track.y) / track.h).clamp(0.0, 1.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let from_top = (t * max as f32).round() as usize;
                *scroll = max - from_top.min(max);
            }
            p.fill(track, 0x6000_0000);
            #[allow(clippy::cast_precision_loss)]
            let (thumb_h, at) = (
                (track.h * visible as f32 / lines.rows.len() as f32).max(12.0 * k),
                (max - (*scroll).min(max)) as f32 / max as f32,
            );
            p.fill(
                Rect::new(
                    track.x,
                    track.y + (track.h - thumb_h) * at,
                    track.w,
                    thumb_h,
                ),
                0xC0C8_B27A,
            );
        }
        let end = lines.rows.len().saturating_sub(*scroll);
        let start = end.saturating_sub(visible);
        p.list.push_clip(area);
        #[allow(clippy::cast_precision_loss)]
        let mut ly = area.bottom() - lh * (end - start) as f32;
        // Where they flow, those in the upper half of what shows go, each a while after it came,
        // until the log is touched or typed in.
        #[allow(clippy::cast_precision_loss)] // a screen's lines
        let middle = area.bottom() - lh * (end - start) as f32 / 2.0;
        let (flows, now, woke) = (self.flows, ctx.time, self.woke);
        let left = |at: usize| {
            let since = self.came.get(&at).copied().unwrap_or(now).max(woke);
            #[allow(clippy::cast_possible_truncation)] // a second
            let gone = ((now - since - RESTS) / 1.5).clamp(0.0, 1.0) as f32;
            if flows {
                1.0 - gone
            } else {
                1.0
            }
        };
        let lefts: Vec<f32> = lines.rows[start..end].iter().map(|l| left(l.at)).collect();
        let whole = p.fade;
        let selected = self
            .selection
            .filter(|s| s.tab == tab && s.anchor != s.end)
            .map(|s| s.ends());
        for (row, left) in lines.rows[start..end].iter().zip(lefts) {
            let Row {
                colour,
                text,
                links,
                at,
                from,
                marks,
                band,
                rule,
            } = row;
            let high = ly + lh / 2.0 < middle;
            p.fade = if high { whole * left } else { whole };
            if *rule {
                let inset = 6.0 * k;
                let r = Rect::new(
                    area.x + inset,
                    (ly + lh / 2.0).round(),
                    area.w - 2.0 * inset,
                    k.max(1.0),
                );
                p.fill(r, (ctx.colours.dim() & 0x00FF_FFFF) | 0x8000_0000);
                self.controls.push((TARGET_DEATH_RULE.to_owned(), r));
                ly += lh;
                continue;
            }
            // A line that mentions the player has a band of the highlight colour behind it.
            if let Some(band) = band {
                p.fill(Rect::new(area.x - 4.0 * k, ly, area.w + 8.0 * k, lh), *band);
            }
            let line_at = *at;
            let mut on_name = false;
            // The selected part of the row, lit over its text.
            let lit = selected.and_then(|(a, b)| {
                let len = text.chars().count();
                let (s, e) = (a.max((*at, *from)), b.min((*at, from + len)));
                (s < e).then(|| {
                    let chars: Vec<char> = text.chars().collect();
                    let upto = |c: usize| -> String { chars[..c - from].iter().collect() };
                    let x0 = area.x + p.measure(body, &upto(s.1));
                    let x1 = area.x + p.measure(body, &upto(e.1));
                    Rect::new(x0, ly, x1 - x0, lh)
                })
            });
            {
                // The line in pieces: plain, a link, plain; a link is lit and can be clicked. A
                // name begins a tell; a web address, underlined, asks to be opened. The plain
                // pieces take their marks' colours.
                let chars: Vec<char> = text.chars().collect();
                let mut x = area.x;
                let mut at = 0;
                for (s, e, target) in links {
                    x += plain(p, body, *colour, x, ly, &chars, at, *s, marks);
                    let shown: String = chars[(*s).min(chars.len())..(*e).min(chars.len())]
                        .iter()
                        .collect();
                    let w = p.measure(body, &shown);
                    let r = Rect::new(x, ly, w, lh);
                    // One that has gone from sight is only brought back.
                    let seen = !high || left > 0.5;
                    let over = seen && ctx.over(&r);
                    let lit = if over { 0xFFFF_F0B0 } else { 0xFFB0_D8FF };
                    p.text(&body.colour(lit), x, ly, &shown);
                    if let LinkTarget::Web(url) = target {
                        p.fill(Rect::new(x, ly + lh - 2.0 * k, w, k.max(1.0)), lit);
                        self.controls.push((url.clone(), r));
                    }
                    if let LinkTarget::Place(place) = target {
                        p.fill(Rect::new(x, ly + lh - 2.0 * k, w, k.max(1.0)), lit);
                        self.controls.push((format!("Place: {place}"), r));
                    }
                    if let LinkTarget::QuestTimer(_) = target {
                        p.fill(Rect::new(x, ly + lh - 2.0 * k, w, k.max(1.0)), lit);
                        self.controls
                            .push((crate::ui::hud::TRACK_LINK.to_owned(), r));
                    }
                    if let LinkTarget::Say(line) = target {
                        p.fill(Rect::new(x, ly + lh - 2.0 * k, w, k.max(1.0)), lit);
                        self.controls.push((format!("Say: {line}"), r));
                    }
                    // A right click on a name opens what can be done with it.
                    if let LinkTarget::Name(name) = target {
                        self.controls.push((format!("Name: {name}"), r));
                        if over && ctx.input.right_clicked(&r) {
                            let docked = self.window_of(tab) == Some(0);
                            on_name = true;
                            self.open_menu(Menu::Line {
                                name: Some(name.clone()),
                                line: line_at,
                                at: ctx.input.mouse,
                                docked,
                                open: None,
                            });
                        }
                    }
                    if over && ctx.input.clicked(&r) {
                        out.requests.extend(match target {
                            LinkTarget::Name(name) => Some(UiRequest::ChatEntry {
                                window: window::MAIN,
                                text: self.typing.clone().unwrap_or_default(),
                                action: EntryAction::StartTell { name: name.clone() },
                            }),
                            LinkTarget::Web(url) => Some(UiRequest::ChatLinkClicked(url.clone())),
                            LinkTarget::QuestTimer(seconds) => Some(UiRequest::Journal(
                                pyreal_client_contract::journal::JournalAction::TrackTimer {
                                    title: String::new(),
                                    seconds: *seconds,
                                },
                            )),
                            LinkTarget::Say(line) => {
                                out.chat.push(line.clone());
                                None
                            }
                            // A place sets the waypoint there.
                            LinkTarget::Place(place) => {
                                out.waypoint_to =
                                    pyreal_client_model::cmd::waypoint::read_place(place)
                                        .map(|(to, _)| to);
                                None
                            }
                        });
                    }
                    x += w;
                    at = *e;
                }
                plain(p, body, *colour, x, ly, &chars, at, chars.len(), marks);
            }
            if let Some(lit) = lit {
                p.fill(lit, crate::ui::edit::SELECTION);
            }
            // A right click on the line, not on a name, opens what can be done with lines like it.
            let whole = Rect::new(area.x, ly, area.w, lh);
            if !on_name && ctx.over(&whole) && ctx.input.right_clicked(&whole) {
                self.open_menu(Menu::Line {
                    name: None,
                    line: line_at,
                    at: ctx.input.mouse,
                    docked: self.window_of(tab) == Some(0),
                    open: None,
                });
            }
            ly += lh;
        }
        p.fade = whole;
        p.list.pop_clip();
        self.select(p, ctx, tab, &lines.rows, start..end, area, body);
        self.laid.insert(tab, lines);
    }

    /// The pointer selecting in a window's lines: a press on them (not on a name) starts a
    /// selection, a drag carries it, the lines scrolling when the pointer goes above or below
    /// them, and a press let go where it began selects nothing.
    #[allow(clippy::too_many_arguments)]
    fn select(
        &mut self,
        p: &Painter<'_>,
        ctx: &mut Ctx<'_>,
        tab: u32,
        lines: &[Row],
        shown: std::ops::Range<usize>,
        area: Rect,
        body: &TextStyle,
    ) {
        if shown.is_empty() {
            return;
        }
        let lh = p.line_height(body);
        #[allow(clippy::cast_precision_loss)]
        let top = area.bottom() - lh * shown.len() as f32;
        let (mx, my) = ctx.input.mouse;
        let hit = |mx: f32, my: f32| -> (usize, usize) {
            if my < top {
                return (lines[shown.start].at, lines[shown.start].from);
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let row = (shown.start + ((my - top) / lh) as usize).min(shown.end - 1);
            let Row { text, at, from, .. } = &lines[row];
            let chars: Vec<char> = text.chars().collect();
            let col = if my > area.bottom() {
                chars.len()
            } else {
                crate::ui::edit::char_at(p, body, &chars, mx - area.x)
            };
            (*at, from + col)
        };
        if ctx.input.pressed[0] && ctx.over_quiet(&area) {
            ctx.input.pressed[0] = false;
            ctx.input.captured = true;
            let here = hit(mx, my);
            self.selection = Some(LogSelection {
                tab,
                anchor: here,
                end: here,
                dragging: true,
            });
            return;
        }
        let Some(sel) = self
            .selection
            .as_mut()
            .filter(|s| s.tab == tab && s.dragging)
        else {
            return;
        };
        if ctx.input.down[0] {
            sel.end = hit(mx, my);
            let max = lines.len().saturating_sub(shown.len());
            let scroll = self.scroll.entry(tab).or_insert(0);
            if my < area.y {
                *scroll = (*scroll + 1).min(max);
            } else if my > area.bottom() {
                *scroll = scroll.saturating_sub(1);
            }
        } else {
            sel.dragging = false;
            if sel.anchor == sel.end {
                self.selection = None;
            }
        }
    }

    /// The input line: Enter opens it with the game's draft, Enter sends to the destination,
    /// Escape closes it and the game keeps the draft, Up and Down walk the lines sent, Tab steps
    /// to the next destination, and a click on the destination's label lists them. In Modern a
    /// tell's person stands in a chip before the message and stays after sending; Tab steps
    /// through recent tell partners, and Backspace on an empty message turns the chip back into
    /// the `/t` line.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn input_line(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        body: &TextStyle,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let input = Rect::new(
            r.x + 4.0 * k,
            r.bottom() - (INPUT_H + 4.0) * k,
            r.w - 8.0 * k,
            INPUT_H * k,
        );
        // Under the bar's top line, where the chip stands with as much room above as below and
        // the label and the typed text share one line, their letters centred.
        let inner = Rect::new(input.x, input.y + k, input.w, input.h - k);
        let chip_box = Rect::new(
            inner.x,
            inner.y + CHIP_PAD * k,
            inner.w,
            inner.h - 2.0 * CHIP_PAD * k,
        );
        let modern = self.style == ChatStyle::Modern;
        let Some(mut text) = self.typing.take() else {
            self.closed_line(p, ctx, state, input, chip_box, body);
            return;
        };
        let other_keys = std::mem::replace(&mut ctx.input.text_focus, true);
        if self.slash_typed {
            if let Some(i) = ctx.input.chars.iter().position(|c| *c == '/') {
                ctx.input.chars.remove(i);
                self.slash_typed = false;
            } else if !ctx.input.chars.is_empty() {
                self.slash_typed = false;
            }
        }
        let line_key = crate::ui::edit::line_key(input, 0x0C4A_7000);
        crate::ui::edit::begin(ctx.input, line_key, &text);
        let pressed_in = ctx.input.pressed[0] && ctx.input.hover(&self.text_area);
        if pressed_in {
            ctx.input.pressed[0] = false;
            ctx.input.captured = true;
        }
        let double = pressed_in && ctx.input.double;
        // The pointer on the text as it was drawn last frame, after the label.
        crate::ui::edit::pointer(
            p,
            ctx.input,
            body,
            &text,
            self.text_area,
            pressed_in,
            double,
        );
        // Backspace on an empty tell turns its chip back into the line that made it.
        if modern && text.is_empty() && ctx.input.chars.is_empty() {
            if let Some(name) = self.tell.clone() {
                if ctx.input.take_key(vk::BACK) {
                    self.tell = None;
                    text = format!("/t {name}");
                    // The caret goes to the end of it.
                    crate::ui::edit::begin(ctx.input, line_key, &text);
                }
            }
        }
        if let Some(line) = self.inserting.take() {
            type_item(ctx.input, &text, &line);
        }
        if !ctx.input.chars.is_empty() {
            self.recalling = false;
            self.completing = false;
        }
        crate::ui::edit::keys(ctx.input, &mut text, MAX_LINE);
        if !text.is_empty() {
            self.cycle_from = None;
        }
        let entry = |text: &str, action| UiRequest::ChatEntry {
            window: window::MAIN,
            text: text.to_owned(),
            action,
        };
        // A channel's command at the start of the line switches the talk focus to it and is
        // taken off the line: the focus stays until another is chosen, as the line is retyped.
        let mut focus_now = state.chat_focus.focus;
        if let Some((focus, rest)) = focus_command(&text) {
            if focus_usable(&state.chat_focus, focus) {
                out.requests.push(UiRequest::SetTalkFocus { focus });
                focus_now = focus;
                text = rest.to_owned();
                self.tell = None;
            }
        }
        // In Modern a tell's name ended by its comma, or a reply command's space, becomes the
        // chip, and the line keeps only the message.
        if modern {
            if let Some((name, message)) = split_tell(&text) {
                self.tell = Some(name);
                text = message;
            } else if let Some((seed, rest)) = reply_command(&text) {
                if let Some(name) = seed_name(seed, &state.reply_targets) {
                    self.tell = Some(name.to_owned());
                    text = rest.to_owned();
                }
            }
        }
        let listed = self.suggest(state, &text);
        if !listed.is_empty() && ctx.input.take_key(vk::TAB) {
            // Tab fills in the first command suggested, then each next one.
            let n = listed.len();
            let (from, at) = match self.filling.take() {
                Some((from, _, at)) if ctx.input.shift => (from, (at + n - 1) % n),
                Some((from, _, at)) => (from, (at + 1) % n),
                None => (text.clone(), 0),
            };
            text = filled(&from, &listed[at]);
            self.filling = Some((from, text.clone(), at));
        } else if ctx.input.take_key(vk::TAB) {
            let back = ctx.input.shift;
            let names = || EntryAction::Complete {
                names: tell_names(state),
                back,
            };
            // In a tell's name Tab fills and cycles names, and goes on cycling them once the name
            // became the chip; on the chip it steps through recent tell partners; elsewhere it
            // changes the channel.
            if let (Some(line), true) = (self.cycle_from.clone(), text.is_empty()) {
                self.completing = true;
                out.requests.push(entry(&line, names()));
            } else if name_slot(&text).is_some() {
                self.completing = true;
                out.requests.push(entry(&text, names()));
            } else if let (true, Some(name)) = (modern, self.tell.as_deref()) {
                if let Some(next) = next_partner(&state.reply_targets.recent, name, back) {
                    self.tell = Some(next);
                }
            } else if let Some(focus) = next_focus(&state.chat_focus) {
                out.requests.push(UiRequest::SetTalkFocus { focus });
            }
        }
        if ctx.input.take_key(vk::UP) {
            self.recalling = true;
            out.requests
                .push(entry(&self.entry_text(&text), EntryAction::Previous));
        }
        if ctx.input.take_key(vk::DOWN) {
            self.recalling = true;
            out.requests
                .push(entry(&self.entry_text(&text), EntryAction::Next));
        }
        let send = ctx.input.take_key(vk::ENTER);
        // Escape, or a press anywhere off the log window and its open menu, lets the keyboard go
        // back to the game; the line is kept for the next opening, and in Modern so is the tell.
        // The menu can stand above a short window, and a row chosen there keeps the line open to
        // type to it. An Alt-click (Paste to Chat) leaves the line open.
        let (mx, my) = ctx.input.mouse;
        let on_menu = [self.menu_rect(), self.suggested_rect]
            .into_iter()
            .flatten()
            .any(|m| m.contains(mx, my));
        let pressed_away = (ctx.input.pressed[0] || ctx.input.pressed[1])
            && !r.contains(mx, my)
            && !on_menu
            && !ctx.input.alt;
        // An open menu takes Escape first.
        let cancel = (self.menu.is_none() && ctx.input.take_key(vk::ESCAPE)) || pressed_away;
        p.fill(input, 0xE020_1C14);
        p.fill(Rect::new(input.x, input.y, input.w, 1.0 * k), 0xFFC8_B27A);
        let (label_rect, colour) = self.destination(p, ctx, state, &text, input, chip_box, 1.0);
        let tx = label_rect.right() + 4.0 * k;
        self.text_area = Rect::new(
            tx,
            input.y,
            (input.right() - 6.0 * k - tx).max(0.0),
            input.h,
        );
        crate::ui::edit::begin(ctx.input, line_key, &text);
        let blink = (ctx.time * 2.0).fract() < 0.5;
        // The typed text takes the colour of the channel it goes to, as the label does.
        let typed = body.colour(colour);
        let top = p.text_top(&typed, chip_box.y, chip_box.h);
        crate::ui::edit::draw(
            p,
            &mut ctx.input.edit,
            &typed,
            &text,
            self.text_area,
            top,
            top,
            blink,
        );
        if send {
            // The space a suggestion leaves after a command's name is not sent.
            if text.starts_with(['/', '@']) && !text.trim_end().contains(' ') {
                text.truncate(text.trim_end().len());
            }
            // A channel's command sent alone (`/cg`) chooses that channel and sends nothing.
            let alone = focus_command(&format!("{} ", text.trim()))
                .filter(|(_, rest)| rest.is_empty())
                .map(|(focus, _)| focus);
            if let Some(focus) = alone {
                if focus_usable(&state.chat_focus, focus) {
                    out.requests.push(UiRequest::SetTalkFocus { focus });
                    self.tell = None;
                }
                // Nothing was said, so the game keeps no draft of the command.
                out.requests.push(entry("", EntryAction::Draft));
            } else if let Some(name) = bare_tell(&text).filter(|_| modern) {
                // A tell sent with only its name turns the line to that person and keeps it open.
                self.tell = Some(name.to_owned());
                let told = self.entry_text("");
                out.requests.push(entry(&told, EntryAction::Draft));
                self.told = told;
                self.typing = Some(String::new());
                return;
            } else if let Some(listen) = crate::ui::channels::command(&text) {
                // Joining and leaving act here: the client stays subscribed to every channel.
                self.join_or_leave(listen, out);
            } else if self.window_word(&text) {
            } else if let Some(channel) = crate::ui::channels::Channel::of_focus(focus_now)
                .filter(|c| self.tell.is_none() && !is_command(&text) && self.left.contains(c))
                .filter(|_| !text.trim().is_empty())
            {
                // Talk on a channel left is refused, as the original game refused talk on a
                // channel not listened to.
                out.requests.push(UiRequest::DisplayChatText {
                    feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                    channel: pyreal_client_model::chat::text_type::DEFAULT,
                    text: crate::ui::channels::not_listening(channel),
                });
            } else if self.take_speech && !text.trim().is_empty() {
                // Chat Translate says it, translated or as it was typed.
                self.speech_taken.push((self.entry_text(&text), focus_now));
            } else if !text.trim().is_empty() {
                out.requests.push(UiRequest::ChatLine {
                    text: self.entry_text(&text),
                    window: window::MAIN,
                });
            }
            self.told.clear();
            let shown = self.shown_in(0);
            self.scroll.insert(shown, 0);
            // Shut, the line gives the keyboard back this frame: the next Enter opens it again.
            ctx.input.text_focus = other_keys;
            return;
        }
        let told = self.entry_text(&text);
        if told != self.told {
            out.requests.push(entry(&told, EntryAction::Draft));
            self.told = told;
        }
        if cancel {
            // The game keeps the line, and the next opening begins with it.
            ctx.input.text_focus = other_keys;
            return;
        }
        if !listed.is_empty() {
            self.suggested = Some((input, listed));
        }
        self.typing = Some(text);
    }

    /// The commands to suggest for `text`, or for the line Tab began with while `text` is what it
    /// made of it. None while a line sent before is recalled or a menu is open.
    fn suggest(&mut self, state: &GameState, text: &str) -> Vec<Command> {
        if self.filling.as_ref().is_some_and(|f| f.1 != text) {
            self.filling = None;
        }
        let on = self.look.command_suggestions && !self.recalling && self.menu.is_none();
        if !on || !text.starts_with(['/', '@']) || name_slot(text).is_some() {
            return Vec::new();
        }
        let on = (state.era, state.wire_1999);
        if self.own_commands.as_ref().is_none_or(|o| o.0 != on) {
            self.own_commands = Some((on, own(on.0.as_ref(), on.1)));
        }
        let own = self.own_commands.as_ref().map_or(&[][..], |o| &o.1);
        let line = self.filling.as_ref().map_or(text, |f| &f.0);
        suggest(line, &self.server_commands, own)
            .into_iter()
            .cloned()
            .collect()
    }

    /// The commands suggested, over the input line; a click fills one in.
    fn suggestions(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>) {
        self.suggested_rect = None;
        self.shown_commands.clear();
        let Some((input, listed)) = self.suggested.take() else {
            return;
        };
        let marked = self.filling.as_ref().map(|f| f.2);
        let (r, clicked) = command_suggestions::draw(p, ctx, input, &listed, marked);
        self.suggested_rect = Some(r);
        if let Some(i) = clicked {
            if let Some(line) = &mut self.typing {
                *line = filled(line, &listed[i]);
                self.filling = None;
            }
        }
        self.shown_commands = listed.into_iter().map(|c| c.name).collect();
    }

    /// Where the line goes, at the left of the bar `input`: the tell's person, or the channel,
    /// in a chip on `row` in Modern; a command being typed is named plainly. A click on it opens
    /// the list of destinations. Drawn at `alpha`; where it was drawn, and its colour.
    #[allow(clippy::too_many_arguments)]
    fn destination(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        text: &str,
        input: Rect,
        row: Rect,
        alpha: f32,
    ) -> (Rect, Argb) {
        let k = p.scale;
        let modern = self.style == ChatStyle::Modern;
        let focus_label = destination_label(state, state.chat_focus.focus, modern);
        let (label, colour) = match &self.tell {
            Some(name) if modern && !is_command(text) => (format!("Tell: {name}"), chat_colour(3)),
            _ => channel_label(text, (&focus_label, focus_colour(state.chat_focus.focus))),
        };
        let shade = crate::draw::with_alpha(colour, alpha);
        let channel = TextStyle::new(Family::Body, 12.0, shade).edge(0xFF00_0000);
        let label_rect = if modern && !is_command(text) {
            draw_chip(p, &channel, row, &label, shade)
        } else {
            let top = p.text_top(&channel, row.y, row.h);
            let cw = p.text(&channel, input.x + 6.0 * k, top, &label);
            Rect::new(input.x, input.y, cw + 12.0 * k, input.h)
        };
        self.controls
            .push(("Chat Destination".to_owned(), label_rect));
        if ctx.over(&label_rect) && ctx.input.clicked(&label_rect) {
            self.open_menu(Menu::Focus);
        }
        (label_rect, colour)
    }

    /// The input line while it is closed: its bar, dimmed, with where the line will go and the
    /// draft the game keeps. A click on the bar opens the line, and on the destination its list.
    fn closed_line(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        input: Rect,
        row: Rect,
        body: &TextStyle,
    ) {
        let k = p.scale;
        p.fill(input, if self.flows { 0x7020_1C14 } else { 0xE020_1C14 });
        p.fill(Rect::new(input.x, input.y, input.w, k), 0x80C8_B27A);
        // In Modern a tell's draft shows as its message, its person in the chip.
        let draft = match split_tell(&state.chat_draft) {
            Some((_, message)) if self.style == ChatStyle::Modern => message,
            _ => state.chat_draft.clone(),
        };
        let (label_rect, colour) = self.destination(p, ctx, state, &draft, input, row, 0.6);
        let tx = label_rect.right() + 4.0 * k;
        let area = Rect::new(
            tx,
            input.y,
            (input.right() - 6.0 * k - tx).max(0.0),
            input.h,
        );
        let typed = body.colour(crate::draw::with_alpha(colour, 0.6));
        let shown = p.fit(&typed, &draft, area.w);
        let top = p.text_top(&typed, row.y, row.h);
        p.text(&typed, area.x.round(), top, &shown);
        self.controls.push(("Chat Line".to_owned(), input));
        if ctx.over(&input) && ctx.input.clicked(&input) {
            self.open(state.chat_draft.clone());
        }
    }

    /// What the menu over a line lists: a name's own rows when it was opened on a name, the
    /// line's place and Copy Line, then, where the world lets rules run, a rule for lines like it.
    /// `open` is the row whose list is shown under it: 1 Move Them To, 2 Also Show Them In,
    /// 3 Colour Them.
    fn line_items(
        &self,
        state: &GameState,
        name: Option<&str>,
        line: &ChatLine,
        open: Option<u8>,
    ) -> Vec<LineItem> {
        let white = 0xFFFF_FFFF;
        let act = |label: &str, act: LineAct| LineItem::Act(label.to_owned(), true, white, act);
        let mut items = Vec::new();
        if let Some(name) = name {
            let in_view = state
                .targets
                .iter()
                .find(|b| pyreal_client_model::chat::bare_name(&b.name).eq_ignore_ascii_case(name))
                .map(|b| b.id);
            items.push(LineItem::Act(
                "Tell".to_owned(),
                true,
                chat_colour(3),
                LineAct::Tell,
            ));
            items.push(LineItem::Act(
                "Select".to_owned(),
                in_view.is_some(),
                white,
                LineAct::Select(in_view),
            ));
            items.push(act("Add Friend", LineAct::AddFriend));
            items.push(act("Squelch", LineAct::Squelch));
            items.push(act("Copy Name", LineAct::CopyName));
            items.push(LineItem::Gap);
        }
        let (plain, links) = chat_links(&line.text);
        for (_, _, target) in &links {
            if let LinkTarget::Place(place) = target {
                items.push(act(
                    &format!("Set Waypoint at {place}"),
                    LineAct::Waypoint(place.clone()),
                ));
            }
        }
        items.push(act("Copy Line", LineAct::CopyLine));
        if !self.rules_on {
            return items;
        }
        let like = crate::chat_rules::like(line.chat_type, &plain);
        items.push(LineItem::Gap);
        items.push(LineItem::Caption("Lines like this:".to_owned()));
        items.push(LineItem::Pattern(like.text));
        let tabs: Vec<(u32, String)> = self.tabs.tabs.iter().map(|t| (t.id, t.title())).collect();
        let list = |items: &mut Vec<LineItem>, to: fn(Option<u32>) -> LineAct| {
            for (id, title) in &tabs {
                items.push(LineItem::Act(
                    format!("    {title}"),
                    true,
                    white,
                    to(Some(*id)),
                ));
            }
            items.push(LineItem::Act(
                "    New Tab".to_owned(),
                true,
                0xFFCC_CCCC,
                to(None),
            ));
        };
        items.push(act("Move Them To", LineAct::Expand(1)));
        if open == Some(1) {
            list(&mut items, LineAct::MoveTo);
        }
        items.push(act("Also Show Them In", LineAct::Expand(2)));
        if open == Some(2) {
            list(&mut items, LineAct::Also);
        }
        items.push(act("Hide Them", LineAct::Hide));
        items.push(act("Color Them", LineAct::Expand(3)));
        if open == Some(3) {
            for s in crate::chat_rules::Swatch::ALL {
                items.push(LineItem::Act(
                    format!("    {}", s.name()),
                    true,
                    s.argb(),
                    LineAct::Colour(*s),
                ));
            }
        }
        items
    }

    /// Row `act` of the menu over line number `at_line` chosen: whether the menu is done with.
    #[allow(clippy::too_many_arguments)]
    fn line_act(
        &mut self,
        ctx: &mut Ctx<'_>,
        _state: &GameState,
        act: LineAct,
        name: Option<String>,
        at_line: usize,
        line: &ChatLine,
        at: (f32, f32),
        docked: bool,
        open: Option<u8>,
        out: &mut Outcome,
    ) -> bool {
        use crate::chat_rules::{Colouring, Then};
        let name = name.unwrap_or_default();
        let plain = chat_links(&line.text).0;
        let like = || crate::chat_rules::like(line.chat_type, &plain);
        match act {
            LineAct::Tell => out.requests.push(UiRequest::ChatEntry {
                window: window::MAIN,
                text: self.typing.clone().unwrap_or_default(),
                action: EntryAction::StartTell { name },
            }),
            LineAct::Select(id) => {
                if let Some(id) = id {
                    out.requests.push(UiRequest::Select(id));
                }
            }
            LineAct::AddFriend => out.requests.push(UiRequest::AddFriend { name }),
            LineAct::Squelch => out.requests.push(UiRequest::ChatLine {
                text: format!("@squelch {name}"),
                window: window::MAIN,
            }),
            LineAct::CopyName => ctx.input.copied = Some(name),
            LineAct::CopyLine => ctx.input.copied = Some(plain.clone()),
            LineAct::Waypoint(place) => {
                out.waypoint_to =
                    pyreal_client_model::cmd::waypoint::read_place(&place).map(|(to, _)| to);
            }
            LineAct::Expand(n) => {
                self.menu = Some(Menu::Line {
                    name: Some(name).filter(|n| !n.is_empty()),
                    line: at_line,
                    at,
                    docked,
                    open: (open != Some(n)).then_some(n),
                });
                return false;
            }
            LineAct::MoveTo(tab) | LineAct::Also(tab) => {
                let then = if matches!(act, LineAct::MoveTo(_)) {
                    Then::MoveTo
                } else {
                    Then::AlsoShowIn
                };
                let tab = tab.unwrap_or_else(|| {
                    let last = self.tabs.in_window(0).last().copied();
                    let id = self.tabs.add(last, 0);
                    self.save(out);
                    id
                });
                self.add_rule(
                    crate::chat_rules::Rule {
                        then,
                        tab: Some(tab),
                        ..like()
                    },
                    out,
                );
            }
            LineAct::Hide => self.add_rule(
                crate::chat_rules::Rule {
                    then: Then::Hide,
                    ..like()
                },
                out,
            ),
            LineAct::Colour(swatch) => self.add_rule(
                crate::chat_rules::Rule {
                    then: Then::ColourOnly,
                    colouring: Colouring::WholeLine,
                    swatch,
                    ..like()
                },
                out,
            ),
        }
        true
    }

    /// Tab `id`'s menu: its name in a box beside Remove Tab, its channels in columns of check
    /// boxes (two, or three when two would not fit above `at`), then Unread Count and, where the
    /// world lets tabs stand in windows of their own, the window it is in, a click on which lists
    /// the windows. It opens above `at`, its left edge on `at`'s, or below it where there is no
    /// room above. The menu's rect, and whether it is done with.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn tab_menu(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        id: u32,
        at: Rect,
        listing: bool,
        era: Option<pyreal_primitives::EraFeatures>,
        out: &mut Outcome,
    ) -> (Rect, bool) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        // On a touch screen it is the one log's filter: what it shows, in rows a finger can hit.
        let bare = crate::scale::touch();
        let size = if bare { 16.0 } else { 12.0 };
        let text = TextStyle::new(Family::Body, size, 0xFFFF_FFFF).edge(0xFF00_0000);
        let dim = text.colour(0xFF80_8080);
        let heading =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let Some(tab) = self.tabs.tab(id).cloned() else {
            return (Rect::default(), true);
        };
        // Every tab offers the groups a floating game window had, Spell Words split off Magic.
        let groups = filter_groups(window::FLOATY_1, era.as_ref());
        let channels = tab.channels.unwrap_or(0);
        let (left, top, right, bottom) = kit::panel_inset(p);
        let row = if bare { 36.0 } else { 24.0 } * k;
        let title_h = kit::TITLE_BAR * k;
        let button_w = 110.0 * k;
        let gap = 8.0 * k;
        let windows: Vec<Option<u32>> = if self.windows_on {
            self.tabs
                .windows()
                .into_iter()
                .map(Some)
                .chain(std::iter::once(None))
                .collect()
        } else {
            Vec::new()
        };
        let list_rows =
            if listing { windows.len() } else { 0 } + usize::from(self.rules_on && !bare);
        // A column as wide as its longest caption beside its box, and a gap.
        let column = groups
            .iter()
            .map(|(caption, _)| p.measure(&text, caption))
            .fold(0.0_f32, f32::max)
            + 28.0 * k
            + 16.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let size = |columns: usize| {
            let rows = groups.len().div_ceil(columns) + usize::from(!bare) + list_rows;
            (
                (left + right + 2.0 * gap + column * columns as f32).max(380.0 * k),
                top + title_h + row * rows as f32 + gap + bottom,
            )
        };
        let columns = if size(2).1 + 2.0 * k > at.y { 3 } else { 2 };
        let rows = groups.len().div_ceil(columns);
        let size = size(columns);
        let x = at.x.clamp(0.0, (sw - size.0).max(0.0));
        let above = at.y - size.1 - 2.0 * k;
        let y = if above >= 0.0 {
            above
        } else {
            (at.bottom() + 2.0 * k).min(sh - size.1).max(0.0)
        };
        let area = Rect::new(x, y, size.0, size.1);
        kit::panel(p, area, 0.95);
        let inner = Rect::new(
            area.x + left + gap,
            area.y + top,
            area.w - left - right - 2.0 * gap,
            area.h - top - bottom,
        );
        let mut done = false;
        // The name, typed in place.
        let label_w = p.measure(&heading, "Tab") + 10.0 * k;
        p.text_in(
            &heading,
            Rect::new(
                inner.x,
                inner.y,
                if bare { inner.w } else { label_w },
                title_h,
            ),
            Align::Left,
            if bare { "Show in Chat" } else { "Tab" },
        );
        let field = Rect::new(
            inner.x + label_w,
            inner.y + 4.0 * k,
            (inner.w - label_w - button_w - gap).max(60.0 * k),
            title_h - 8.0 * k,
        );
        if !bare {
            self.controls.push(("Tab Name".to_owned(), field));
            let before = tab.name.clone();
            let mut name = before.clone();
            let had = self.name_focus;
            let entered = kit::text_box(p, ctx, field, &mut name, &mut self.name_focus, NAME_FIELD);
            if self.name_focus == NAME_FIELD && had != NAME_FIELD {
                // The keys are the box's: the input line closes and the game keeps its draft.
                self.typing = None;
            }
            if entered {
                self.name_focus = 0;
            }
            if name != before {
                self.tabs.rename(id, &name);
                self.save(out);
            }
        }
        let remove = Rect::new(
            inner.right() - button_w,
            inner.y + 2.0 * k,
            button_w,
            title_h - 4.0 * k,
        );
        if bare {
            self.controls.push(("Done".to_owned(), remove));
            done = kit::button(p, ctx, remove, "Done", true);
        } else {
            self.controls.push(("Remove Tab".to_owned(), remove));
            if kit::button(p, ctx, remove, "Remove Tab", self.tabs.can_leave(id))
                && self.tabs.remove(id)
            {
                self.save(out);
                done = true;
            }
        }
        // Down the first column, then the next.
        for (n, (caption, mask)) in groups.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let rr = Rect::new(
                inner.x + column * (n / rows) as f32,
                inner.y + title_h + row * (n % rows) as f32,
                column,
                row,
            );
            let on = channels & mask == *mask;
            self.controls
                .push(((*caption).to_owned(), Rect::new(rr.x, rr.y, 20.0 * k, rr.h)));
            if let Some(now) = kit::check_row(p, ctx, rr, on, &text, caption) {
                let channels = if now {
                    channels | mask
                } else {
                    channels & !mask
                };
                self.tabs.set_channels(id, channels);
                self.save(out);
            }
        }
        // Its unread count, and the window it is in.
        #[allow(clippy::cast_precision_loss)]
        let foot = inner.y + title_h + row * rows as f32;
        if !bare {
            let check = Rect::new(inner.x, foot, column, row);
            self.controls.push((
                "Unread Count".to_owned(),
                Rect::new(check.x, check.y, 20.0 * k, row),
            ));
            if let Some(on) = kit::check_row(p, ctx, check, tab.unread, &text, "Unread Count") {
                self.tabs.set_unread(id, on);
                self.save(out);
            }
        }
        if !windows.is_empty() {
            let shown = crate::chat_tabs::window_name(tab.window);
            let caption_w = p.measure(&text, "Window") + 10.0 * k;
            let pick = Rect::new(
                inner.right() - button_w,
                foot + 2.0 * k,
                button_w,
                row - 4.0 * k,
            );
            p.text_in(
                &dim,
                Rect::new(pick.x - caption_w, foot, caption_w, row),
                Align::Left,
                "Window",
            );
            self.controls.push(("Window".to_owned(), pick));
            if kit::button(p, ctx, pick, &shown, true) {
                self.menu = Some(Menu::Tab {
                    tab: id,
                    at,
                    docked: matches!(self.menu, Some(Menu::Tab { docked: true, .. })),
                    windows: !listing,
                });
            }
            if listing {
                for (n, w) in windows.iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let rr = Rect::new(pick.x, foot + row * (n + 1) as f32, button_w, row);
                    let label =
                        w.map_or_else(|| "New Window".to_owned(), crate::chat_tabs::window_name);
                    let usable = *w == Some(tab.window) || *w == Some(0) || self.tabs.can_leave(id);
                    if usable && ctx.over(&rr) {
                        p.fill(rr, 0x40FF_FFFF);
                    }
                    p.text(
                        if usable { &text } else { &dim },
                        rr.x + 8.0 * k,
                        rr.y + 3.0 * k,
                        &label,
                    );
                    self.controls.push((label, rr));
                    if usable && ctx.input.clicked(&rr) {
                        if *w != Some(tab.window) {
                            self.move_tab(id, *w, out);
                        }
                        done = true;
                    }
                }
            }
        }
        // The rules that send lines here, and Settings on the rules.
        if self.rules_on && !bare {
            let feeding = self.rules.feeding(id);
            let words = match feeding {
                0 => "No rule moves lines here.".to_owned(),
                1 => "1 rule moves lines here.".to_owned(),
                n => format!("{n} rules move lines here."),
            };
            #[allow(clippy::cast_precision_loss)]
            let y = area.bottom() - bottom - gap - row;
            p.text_in(
                &dim,
                Rect::new(inner.x, y, inner.w - button_w, row),
                Align::Left,
                &words,
            );
            let open = Rect::new(
                inner.right() - button_w,
                y + 2.0 * k,
                button_w,
                row - 4.0 * k,
            );
            self.controls.push(("Rules".to_owned(), open));
            if kit::button(p, ctx, open, "Rules", true) {
                out.open_chat_rules = true;
                done = true;
            }
        }
        (area, done)
    }

    /// The menus over the log window: the destinations, a name's, a tab's, or the tabs a row has
    /// no room for.
    fn menus(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) {
        let Some(menu) = self.menu.clone() else {
            return;
        };
        let k = p.scale;
        let row = 22.0 * k;
        let text = TextStyle::new(Family::Body, 12.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let dim = text.colour(0xFF80_8080);
        let mut chosen = false;
        let area = match menu {
            Menu::Focus => {
                let modern = self.style == ChatStyle::Modern;
                let rooms = state.era.is_none_or(|e| e.global_chat_rooms);
                let mut focuses = menu_focuses(state.chat_focus.is_olthoi);
                // A world without the game's own rooms lists only one the server named.
                focuses.retain(|f| {
                    rooms
                        || !is_room_focus(*f)
                        || state.chat_focus.enabled.get(*f as usize).copied() == Some(true)
                });
                let mut items: Vec<Item> = focuses.into_iter().map(Item::Focus).collect();
                // In Modern the recent tells follow the channels, then a row that starts a tell.
                if modern {
                    let recent: Vec<String> = state
                        .reply_targets
                        .recent
                        .iter()
                        .map(|n| pyreal_client_model::chat::bare_name(n).to_owned())
                        .filter(|n| !n.is_empty())
                        .take(8)
                        .collect();
                    if !recent.is_empty() {
                        items.push(Item::Heading("Recent Tells"));
                        items.extend(recent.into_iter().map(Item::Person));
                    }
                    items.push(Item::Someone);
                }
                let rows: Vec<(String, bool, Argb, bool)> = items
                    .iter()
                    .map(|item| match item {
                        Item::Focus(focus) => {
                            let label = if modern {
                                destination_label(state, *focus, true)
                            } else {
                                let mut label = focus_label(state, *focus);
                                if *focus == 2 {
                                    if let Some(t) = &state.chat_focus.target {
                                        label = format!("{label}: {}", t.name);
                                    }
                                }
                                label
                            };
                            let current = self.tell.is_none() && *focus == state.chat_focus.focus;
                            (
                                label,
                                focus_usable(&state.chat_focus, *focus),
                                focus_colour(*focus),
                                current,
                            )
                        }
                        Item::Heading(h) => ((*h).to_owned(), false, 0xFF80_8080, false),
                        Item::Person(name) => {
                            let current = self
                                .tell
                                .as_deref()
                                .is_some_and(|t| t.eq_ignore_ascii_case(name));
                            (name.clone(), true, chat_colour(3), current)
                        }
                        Item::Someone => ("Tell Someone...".to_owned(), true, 0xFFCC_CCCC, false),
                    })
                    .collect();
                // As wide as its widest row, within the screen; a longer one is cut short.
                let x = r.x + 4.0 * k;
                let widest = rows
                    .iter()
                    .map(|(label, ..)| p.measure(&text, label))
                    .fold(0.0, f32::max);
                let (narrowest, widest_allowed) = (FOCUS_MENU_W.0 * k, FOCUS_MENU_W.1 * k);
                // Its text starts 10 in, and ends 4 short of the rows' right end.
                let pad = 10.0 * k + menu_insets(p).1 + 4.0 * k;
                let w = (widest + pad)
                    .min(widest_allowed.min(p.screen.0 - x))
                    .max(narrowest);
                #[allow(clippy::cast_precision_loss)]
                let area = Rect::new(
                    x,
                    r.bottom() - 30.0 * k - row * items.len() as f32 - 20.0 * k,
                    w,
                    row * items.len() as f32 + 20.0 * k,
                );
                kit::panel(p, area, 0.95);
                let mut tip = None;
                for (n, (item, (label, usable, colour, current))) in
                    items.iter().zip(rows).enumerate()
                {
                    #[allow(clippy::cast_precision_loss)]
                    let rr = menu_row(p, area, area.y + 10.0 * k + row * n as f32, row);
                    if current {
                        p.fill(rr, crate::draw::with_alpha(colour, 0.14));
                    }
                    if usable && ctx.over(&rr) {
                        p.fill(rr, 0x40FF_FFFF);
                    }
                    let style = if usable || matches!(item, Item::Heading(_)) {
                        text.colour(colour)
                    } else {
                        dim
                    };
                    let shown = p.fit(&style, &label, area.w - pad);
                    p.text(&style, area.x + 10.0 * k, rr.y + 3.0 * k, &shown);
                    if shown != label && ctx.over(&rr) {
                        tip = Some(label.clone());
                    }
                    self.controls.push((label.clone(), rr));
                    if usable && ctx.input.clicked(&rr) {
                        match item {
                            Item::Focus(focus) => {
                                out.requests.push(UiRequest::SetTalkFocus { focus: *focus });
                                self.tell = None;
                                self.drop_bare_tell();
                            }
                            Item::Person(name) => {
                                self.tell = Some(name.clone());
                                self.drop_bare_tell();
                            }
                            Item::Someone => {
                                self.tell = None;
                                self.typing = Some("/t ".to_owned());
                            }
                            Item::Heading(_) => {}
                        }
                        chosen = true;
                    }
                }
                if let Some(tip) = tip {
                    ctx.tip(tip, Vec::new());
                }
                area
            }
            Menu::Line {
                name,
                line,
                at,
                docked,
                open,
            } => {
                // Where the press was, as the HUD layout placed the docked window.
                let (x, y) = if docked { self.docked_point(at) } else { at };
                let Some(the_line) = line
                    .checked_sub(self.dropped)
                    .and_then(|i| self.lines.get(i))
                    .cloned()
                else {
                    self.menu = None;
                    return;
                };
                let items = self.line_items(state, name.as_deref(), &the_line, open);
                let (sw, sh) = p.screen;
                let w = items
                    .iter()
                    .map(|i| match i {
                        LineItem::Act(label, ..) | LineItem::Caption(label) => {
                            p.measure(&text, label)
                        }
                        LineItem::Pattern(pattern) => {
                            p.measure(&text, &pattern.chars().take(48).collect::<String>())
                        }
                        LineItem::Gap => 0.0,
                    })
                    .fold(140.0 * k, f32::max)
                    + 34.0 * k;
                let height = |i: &LineItem| match i {
                    LineItem::Gap => 8.0 * k,
                    _ => row,
                };
                let h: f32 = items.iter().map(height).sum::<f32>() + 20.0 * k;
                let area = Rect::new(
                    x.min(sw - w).max(0.0),
                    (y - h).clamp(0.0, (sh - h).max(0.0)),
                    w,
                    h,
                );
                kit::panel(p, area, 0.95);
                let mut ry = area.y + 10.0 * k;
                let mut picked = None;
                for item in &items {
                    let rr = menu_row(p, area, ry, height(item));
                    ry += rr.h;
                    match item {
                        LineItem::Gap => {
                            p.fill(
                                Rect::new(
                                    area.x + 8.0 * k,
                                    rr.y + rr.h / 2.0,
                                    area.w - 16.0 * k,
                                    k,
                                ),
                                0x60C8_B27A,
                            );
                        }
                        LineItem::Caption(c) => {
                            p.text(&dim, area.x + 10.0 * k, rr.y + 3.0 * k, c);
                        }
                        LineItem::Pattern(pattern) => {
                            let shown = p.fit(&text, pattern, area.w - 20.0 * k);
                            p.text(
                                &text.colour(0xFFE6_D3A6),
                                area.x + 10.0 * k,
                                rr.y + 3.0 * k,
                                &shown,
                            );
                        }
                        LineItem::Act(label, usable, colour, act) => {
                            if *usable && ctx.over(&rr) {
                                p.fill(rr, 0x40FF_FFFF);
                            }
                            let style = if *usable { text.colour(*colour) } else { dim };
                            p.text(&style, area.x + 10.0 * k, rr.y + 3.0 * k, label);
                            self.controls.push((label.trim().to_owned(), rr));
                            if *usable && ctx.input.clicked(&rr) {
                                picked = Some(act.clone());
                            }
                        }
                    }
                }
                if let Some(act) = picked {
                    chosen = self.line_act(
                        ctx, state, act, name, line, &the_line, at, docked, open, out,
                    );
                }
                area
            }
            Menu::Tab {
                tab,
                at,
                docked,
                windows,
            } => {
                // A docked tab's bar, where the HUD layout placed the docked window.
                let at = if docked {
                    self.docked_to_screen(at)
                } else {
                    at
                };
                let (area, done) = self.tab_menu(p, ctx, tab, at, windows, state.era, out);
                chosen = done;
                area
            }
            Menu::More { window, at, docked } => {
                let at = if docked {
                    self.docked_to_screen(at)
                } else {
                    at
                };
                let ids = self.tabs_in(window);
                #[allow(clippy::cast_precision_loss)]
                let h = row * ids.len() as f32 + 20.0 * k;
                let (sw, sh) = p.screen;
                let w = 180.0 * k;
                let x = (at.right() - w).clamp(0.0, (sw - w).max(0.0));
                let y = if at.y - h >= 0.0 {
                    at.y - h
                } else {
                    at.bottom().min(sh - h).max(0.0)
                };
                let area = Rect::new(x, y, w, h);
                kit::panel(p, area, 0.95);
                let shown = self.shown_in(window);
                for (n, id) in ids.iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let rr = menu_row(p, area, area.y + 10.0 * k + row * n as f32, row);
                    let label = self.tabs.tab(*id).map(Tab::title).unwrap_or_default();
                    if *id == shown {
                        p.fill(rr, 0x24FF_FFFF);
                    }
                    if ctx.over(&rr) {
                        p.fill(rr, 0x40FF_FFFF);
                    }
                    p.text(&text, area.x + 10.0 * k, rr.y + 3.0 * k, &label);
                    self.controls.push((format!("More: {label}"), rr));
                    if ctx.input.clicked(&rr) {
                        self.shown.insert(window, *id);
                        self.scroll.insert(*id, 0);
                        chosen = true;
                    }
                }
                area
            }
        };
        self.menu_rect = Some(area);
        if ctx.over(&area) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        // Any other use of the pointer or the keys closes it: a press or a release off it (a
        // press something under it already took still lets go), the wheel off it, a key, a
        // character typed or one of the game's actions. The release of the press that opened it
        // does not.
        let escape = ctx.input.take_key(vk::ESCAPE);
        let input = &ctx.input;
        let off = !area.contains(input.mouse.0, input.mouse.1);
        let released = input.released.iter().any(|r| *r);
        let fresh = self.menu_fresh;
        self.menu_fresh = fresh && !released;
        let elsewhere = off
            && ((input.pressed.iter().any(|b| *b) && !fresh)
                || (released && !fresh)
                || input.wheel != 0.0);
        let keyed = self.name_focus == 0
            && (!input.keys.is_empty() || !input.chars.is_empty() || !input.actions.is_empty());
        if chosen || elsewhere || escape || keyed {
            self.menu = None;
            self.name_focus = 0;
        }
    }
}

/// How far a menu's rows stand in from its left and right: clear of the frame's bar, which
/// reaches past the edge of the fill.
fn menu_insets(p: &Painter<'_>) -> (f32, f32) {
    let (left, _, right, _) = kit::panel_rim(p);
    (left + 3.0 * p.scale, right + 3.0 * p.scale)
}

/// A menu's row across `area` at `y`, `h` tall, inside its frame.
fn menu_row(p: &Painter<'_>, area: Rect, y: f32, h: f32) -> Rect {
    let (left, right) = menu_insets(p);
    Rect::new(area.x + left, y, area.w - left - right, h)
}

/// Where each corner and the top edge of a log window showing as `shown`, its tabs included, are
/// held to size it: the top ones at the top of the box its lines are in, under the tabs.
fn corners(shown: Rect, k: f32) -> [(Corner, Rect); 5] {
    Corner::ALL.map(|c| {
        // A finger takes the right-hand corners by more than their marks, and no top edge.
        let g = match c {
            Corner::Top if crate::scale::touch() => 0.0,
            Corner::Top => LINES_IN.1,
            Corner::TopRight | Corner::BottomRight if crate::scale::touch() => TOUCH_GRIP,
            _ => GRIP,
        } * k;
        let w = if c == Corner::Top { shown.w } else { g };
        let x = if c.left() || c == Corner::Top {
            shown.x
        } else {
            shown.right() - g
        };
        let y = if c.top() {
            shown.y + TABS_H * k
        } else {
            shown.bottom() - g
        };
        (c, Rect::new(x, y, w, g))
    })
}

/// Whether the pointer is on `grip`, where `c` is held: a top corner leaves the lines and their
/// scroll bar inside it to themselves.
fn on_grip(ctx: &Ctx<'_>, c: Corner, grip: &Rect, k: f32) -> bool {
    let (mx, my) = ctx.input.mouse;
    let side = if c.left() {
        mx < grip.x + LINES_IN.0 * k
    } else {
        mx >= grip.right() - LINES_IN.0 * k
    };
    ctx.input.hover(grip) && (!c.top() || c == Corner::Top || side || my < grip.y + LINES_IN.1 * k)
}

/// The characters `from..to` of a row drawn at `(x, y)` in `colour`, each stretch of `marks`
/// in its own colour: how wide they were drawn.
#[allow(clippy::too_many_arguments)]
fn plain(
    p: &mut Painter<'_>,
    body: &TextStyle,
    colour: Argb,
    x: f32,
    y: f32,
    chars: &[char],
    from: usize,
    to: usize,
    marks: &[(usize, usize, Argb)],
) -> f32 {
    let to = to.min(chars.len());
    let mut at = from.min(to);
    let mut w = 0.0;
    let mut piece = |p: &mut Painter<'_>, a: usize, b: usize, c: Argb| {
        if a < b {
            let s: String = chars[a..b].iter().collect();
            w += p.text(&body.colour(c), x + w, y, &s);
        }
    };
    for (s, e, c) in marks {
        let (s, e) = ((*s).clamp(at, to), (*e).clamp(at, to));
        if s >= e {
            continue;
        }
        piece(p, at, s, colour);
        piece(p, s, e, *c);
        at = e;
    }
    piece(p, at, to, colour);
    w
}

/// A place or a size as the settings file writes it, `x,y`; nothing for none.
fn point_word(v: Option<(f32, f32)>) -> String {
    v.map_or_else(String::new, |(x, y)| format!("{x},{y}"))
}

/// A log window's ground at `opacity`, in the colour scheme's log colour.
fn ground(scheme: Option<&pyreal_ui_kit::scheme::Scheme>, opacity: f32) -> Argb {
    crate::ui::scheme::ColourScheme::log_ground(scheme, opacity)
}

/// A row of the destinations' list.
enum Item {
    Focus(u32),
    Heading(&'static str),
    Person(String),
    Someone,
}

/// The chip the Modern input line names its destination in, at the left of `row` and as tall as
/// it, with the small arrow that says it opens a list. Where it was drawn.
fn draw_chip(p: &mut Painter<'_>, style: &TextStyle, row: Rect, label: &str, colour: Argb) -> Rect {
    let k = p.scale;
    let lw = p.measure(style, label);
    let chip = Rect::new(row.x + 3.0 * k, row.y, lw + 26.0 * k, row.h);
    p.fill(chip, crate::draw::with_alpha(colour, 0.16));
    p.outline(chip, k.max(1.0), crate::draw::with_alpha(colour, 0.55));
    p.text_in(
        style,
        Rect::new(chip.x + 7.0 * k, chip.y, lw, chip.h),
        Align::Left,
        label,
    );
    let (ax, ay) = (chip.x + 11.0 * k + lw, chip.y + chip.h / 2.0 - 1.5 * k);
    for row in 0..3u8 {
        let row = f32::from(row);
        p.fill(
            Rect::new(ax + row * k, ay + row * k, (5.0 - 2.0 * row) * k, k),
            colour,
        );
    }
    chip
}

/// The name a destination goes by on the input line and in its list. In Modern the game's tell
/// to the selected object reads "Selected", with its name, so it is not taken for a tell by name.
fn destination_label(state: &GameState, focus: u32, modern: bool) -> String {
    if modern && focus == 2 {
        return state.chat_focus.target.as_ref().map_or_else(
            || "Selected".to_owned(),
            |t| format!("Selected: {}", t.name),
        );
    }
    line_label(state, focus)
}

/// The tell partner after `current` among `recent` (newest first), or before it when `back`,
/// wrapping; the newest when `current` is not among them.
#[must_use]
pub fn next_partner(recent: &[String], current: &str, back: bool) -> Option<String> {
    let names: Vec<&str> = recent
        .iter()
        .map(|n| pyreal_client_model::chat::bare_name(n))
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return None;
    }
    let n = names.len();
    let at = names.iter().position(|x| x.eq_ignore_ascii_case(current));
    let next = match at {
        Some(i) if back => (i + n - 1) % n,
        Some(i) => (i + 1) % n,
        None => 0,
    };
    Some(names[next].to_owned())
}

/// A destination's label: the game's own word for it, else a plain one.
/// The destination's name on the input line, in full (General, where the game's menu says Gen),
/// so the channel the player is talking in reads plainly while they type.
fn line_label(state: &GameState, focus: u32) -> String {
    FOCUS_WORDS
        .get(focus as usize)
        .filter(|w| !w.is_empty())
        .map_or_else(|| focus_label(state, focus), |w| (*w).to_owned())
}

fn focus_label(state: &GameState, focus: u32) -> String {
    state
        .chat_focus_labels
        .get(focus as usize)
        .filter(|l| !l.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            FOCUS_WORDS
                .get(focus as usize)
                .copied()
                .unwrap_or("Chat")
                .to_owned()
        })
}

/// The destinations' plain names, by focus.
pub const FOCUS_WORDS: [&str; 14] = [
    "",
    "Chat",
    "Tell",
    "Fellowship",
    "Patron",
    "Monarch",
    "Vassals",
    "Allegiance",
    "General",
    "Trade",
    "LFG",
    "Roleplay",
    "Society",
    "Olthoi",
];

/// The channel group of the words casters speak, which this interface splits off the game's Magic.
pub const SPELL_WORDS: (&str, u64) = ("Spell Words", 1 << 17);
/// The rest of the game's Magic group: what spells do.
pub const MAGIC_EFFECTS: (&str, u64) = ("Magic Effects", 1 << 7);
/// The game's Magic group, both of those, which rules saved before the split still name.
pub const MAGIC: (&str, u64) = ("Magic", 1 << 7 | 1 << 17);

/// The filter groups the options offer for window `id`, as the shared options sheet lists them
/// for this interface, with Magic split into [`MAGIC_EFFECTS`] and [`SPELL_WORDS`]: caption and
/// mask.
#[must_use]
pub fn filter_groups(
    id: u32,
    features: Option<&pyreal_primitives::EraFeatures>,
) -> Vec<(&'static str, u64)> {
    use pyreal_client_contract::options::sheet::{rows_for, PageId, Value};
    rows_for(PageId::Chat)
        .filter(|r| r.needs.met(features))
        .filter_map(|r| match r.value {
            Value::Filter { window, mask } if window == id => Some((r.caption, mask)),
            _ => None,
        })
        .flat_map(|(caption, mask)| {
            if caption == MAGIC.0 {
                vec![MAGIC_EFFECTS, SPELL_WORDS]
            } else {
                vec![(caption, mask)]
            }
        })
        .collect()
}

/// The action an action name stands for.
fn named(name: &str) -> Option<pyreal_client_contract::actions::ActionId> {
    pyreal_client_contract::actions::names::action_for_enum_name(name)
}

/// Whether `action` is one of the chat entry's, which the log window answers.
#[must_use]
pub fn is_chat_action(action: u32) -> bool {
    use pyreal_client_contract::actions::{chat_entry as a, ActionId};
    let id = ActionId(action);
    [
        a::REPLY,
        a::MONARCH_REPLY,
        a::PATRON_REPLY,
        a::TELL_TO_SELECTED,
        a::START_COMMAND,
        a::BEGIN_CHAT_MODE,
        a::TOGGLE_CHAT_ENTRY,
    ]
    .contains(&id)
        || ["RecallLastMessage", "PreviousMessage", "NextMessage"]
            .iter()
            .any(|n| named(n) == Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::chat::mainchat::ChatFocusView;

    #[test]
    fn a_tab_put_in_order_where_every_tab_is_docked_keeps_its_window() {
        let mut log = ChatLog::default();
        assert!(log.tabs.move_to(2, Some(1)).is_some());
        log.windows_on = false;
        let r = |x: f32| Rect::new(x, 0.0, 40.0, 20.0);
        log.bars = vec![(
            0,
            Rect::new(0.0, 0.0, 400.0, 20.0),
            vec![(1, r(0.0)), (2, r(40.0))],
        )];
        let drag = TabDrag {
            tab: 2,
            from: 0,
            press: (60.0, 10.0),
            started: true,
            moves_window: false,
        };
        log.drop_tab(drag, (5.0, 10.0), 1.0, &mut Outcome::default());
        assert_eq!(log.tabs.tab(2).map(|t| t.window), Some(1));
    }

    fn view(focus: u32, usable: &[u32]) -> ChatFocusView {
        let mut v = ChatFocusView {
            focus,
            ..ChatFocusView::default()
        };
        for f in usable {
            v.enabled[*f as usize] = true;
            v.selectable[*f as usize] = true;
        }
        v
    }

    #[test]
    fn a_tell_s_command_alone_is_bare_and_one_naming_someone_or_another_command_is_not() {
        for bare in ["/tell", "/tell ", "@t", "/W", " /whisper ", "/send"] {
            assert!(bare_tell_command(bare), "{bare:?}");
        }
        for not in ["", "tell", "/tell Bob, hi", "/r", "/f", "/tells", "level 1"] {
            assert!(!bare_tell_command(not), "{not:?}");
        }
    }

    #[test]
    fn tab_steps_to_the_next_destination_the_game_lets_the_player_use_in_its_menu_order() {
        // The menu's order begins Monarch, Selected, Patron, All, Vassals, Fellowship.
        let v = view(1, &[1, 3, 8]);
        assert_eq!(next_focus(&v), Some(3));
        let v = view(3, &[1, 3, 8]);
        assert_eq!(next_focus(&v), Some(8));
        let v = view(8, &[1, 3, 8]);
        assert_eq!(next_focus(&v), Some(1), "it wraps round");
        assert_eq!(next_focus(&view(1, &[1])), None);
    }

    #[test]
    fn a_destination_switched_off_or_not_selectable_cannot_be_picked() {
        let mut v = view(1, &[1, 4]);
        assert!(focus_usable(&v, 4));
        v.selectable[4] = false;
        assert!(!focus_usable(&v, 4));
        assert!(!focus_usable(&v, 13));
        assert!(!menu_focuses(false).contains(&13));
        assert!(menu_focuses(true).contains(&13));
    }

    #[test]
    fn the_input_line_names_the_saved_channel_in_full_where_the_game_s_menu_shortens_it() {
        let mut labels = vec![String::new(); 14];
        labels[8] = "Gen".into();
        let state = GameState {
            chat_focus_labels: labels,
            ..GameState::default()
        };
        assert_eq!(line_label(&state, 8), "General");
        assert_eq!(
            focus_label(&state, 8),
            "Gen",
            "the menu keeps the game's word"
        );
    }

    #[test]
    fn a_typed_command_names_its_channel_and_plain_text_takes_the_destination() {
        let focus = ("Monarch", 0xFFAB_DBE5);
        assert_eq!(channel_label("/t Borin, hi", focus).0, "Tell");
        assert_eq!(channel_label("@f ready", focus).0, "Fellowship");
        assert_eq!(channel_label("/cg anyone?", focus).0, "General");
        assert_eq!(
            channel_label("hello", focus),
            ("Monarch".to_owned(), 0xFFAB_DBE5)
        );
    }

    #[test]
    fn a_window_shows_lines_addressed_to_it_and_the_broadcasts_its_filter_lets_through() {
        let w = ChatWindow {
            id: window::FLOATY_1,
            filter: 1 << 2,
            title: None,
        };
        let line = |chat_type, window| ChatLine {
            chat_type,
            text: String::new(),
            window,
        };
        assert!(shows_in(&w, &line(2, 0)));
        assert!(!shows_in(&w, &line(3, 0)));
        assert!(shows_in(&w, &line(3, window::FLOATY_1)));
        assert!(!shows_in(&w, &line(2, window::MAIN)));
    }

    #[test]
    fn a_tab_shows_its_channels_and_the_docked_first_tab_the_lines_addressed_to_a_window() {
        let line = |chat_type, window| ChatLine {
            chat_type,
            text: String::new(),
            window,
        };
        let say = View {
            tab: 1,
            channels: 1 << 2,
            addressed: false,
        };
        assert!(say.shows(&line(2, 0)));
        assert!(!say.shows(&line(3, 0)));
        assert!(!say.shows(&line(3, window::FLOATY_1)));
        let first = View {
            tab: 1,
            channels: 0,
            addressed: true,
        };
        assert!(first.shows(&line(3, window::FLOATY_1)));
        assert!(!first.shows(&line(3, 0)));
    }

    #[test]
    fn a_tab_with_no_channels_of_its_own_takes_its_game_window_s_once_and_a_new_one_none() {
        let state = GameState {
            chat_filters: vec![(window::FLOATY_2, 0x40)],
            ..GameState::default()
        };
        assert_eq!(kept_channels(&state, 3), 0x40);
        assert_eq!(kept_channels(&state, 2), default_filter(window::FLOATY_1));
        assert_eq!(kept_channels(&state, 6), 0);
        let defaults = default_tabs();
        assert_eq!(
            defaults.tabs[1].channels,
            Some(default_filter(window::FLOATY_1))
        );
        assert!(defaults.tabs.iter().all(|t| t.window == 0));
    }

    #[test]
    fn the_main_window_offers_thirteen_filter_groups_and_a_floating_one_fourteen() {
        assert_eq!(filter_groups(window::MAIN, None).len(), 13);
        assert_eq!(filter_groups(window::FLOATY_2, None).len(), 14);
        assert_eq!(filter_groups(window::FLOATY_2, None)[0].0, "Gameplay");
    }

    #[test]
    fn spell_words_are_a_group_of_their_own_beside_magic() {
        let groups = filter_groups(window::FLOATY_1, None);
        let at = groups
            .iter()
            .position(|(c, _)| *c == "Magic Effects")
            .expect("Magic Effects");
        assert_eq!(groups[at], ("Magic Effects", 1 << 7));
        assert_eq!(groups[at + 1], ("Spell Words", 1 << 17));
        // A tab that showed Magic before the split shows both.
        let before = group("Magic");
        assert!(groups[at..=at + 1].iter().all(|(_, m)| before & m == *m));
    }

    #[test]
    fn a_tab_with_magic_and_not_spell_words_hides_spoken_words_and_keeps_magic_lines() {
        use pyreal_client_contract::chat::interface::ChatMessage;
        let line = |ty: u8, spell_words: bool, body: &str| {
            ChatLine::from_message(ChatMessage {
                ty,
                body: body.to_owned(),
                spell_words,
                ..ChatMessage::default()
            })
        };
        let magic = View {
            tab: 2,
            channels: 1 << 7,
            addressed: false,
        };
        let words = View {
            channels: 1 << 17,
            ..magic
        };
        let speech = View {
            channels: 1 << 2,
            ..magic
        };
        let spoken = line(17, true, "Alba says, \"Zojak Quazel\"");
        let spoken_1999 = line(2, true, "Alba says, \"Zojak Quazel\"");
        let cloak = line(
            17,
            false,
            "The cloak of Alba weaves the magic of Flame Bolt I!",
        );
        let cast = line(7, false, "You cast Flame Bolt I on the drudge.");
        let said = line(2, false, "Alba says, \"Zojak Quazel\"");
        for l in [&spoken, &spoken_1999] {
            assert!(
                !magic.shows(l) && words.shows(l) && !speech.shows(l),
                "{l:?}"
            );
        }
        for l in [&cloak, &cast] {
            assert!(magic.shows(l) && !words.shows(l), "{l:?}");
        }
        assert!(speech.shows(&said) && !words.shows(&said) && !magic.shows(&said));
    }

    #[test]
    fn each_window_s_own_default_shows_its_channels_until_the_character_keeps_a_filter() {
        let shows = |id: u32, caption: &str| default_filter(id) & group(caption) == group(caption);
        for c in [
            "Area Speech",
            "Tells",
            "Allegiance",
            "Fellowship",
            "General",
            "Trade",
            "LFG",
            "Roleplay",
            "Society",
        ] {
            assert!(shows(window::MAIN, c), "main shows {c}");
        }
        assert!(!shows(window::MAIN, "Combat") && !shows(window::MAIN, "Magic"));
        assert!(!shows(window::MAIN, "Errors"));
        assert!(
            shows(window::MAIN, "Gameplay"),
            "the main window keeps the game's own messages"
        );
        assert_eq!(
            default_filter(window::FLOATY_1),
            group("Combat") | group("Magic")
        );
        assert_eq!(default_filter(window::FLOATY_2), group("Allegiance"));
        assert_eq!(default_filter(window::FLOATY_3), group("Fellowship"));
        assert!(shows(window::FLOATY_4, "Society") && shows(window::FLOATY_4, "LFG"));
        let mut state = GameState::default();
        assert_eq!(
            window_filter(&state, window::FLOATY_1),
            default_filter(window::FLOATY_1)
        );
        state.chat_filters = vec![(
            window::FLOATY_1,
            pyreal_client_contract::chat::interface::default_filter(window::FLOATY_1),
        )];
        assert_eq!(
            window_filter(&state, window::FLOATY_1),
            default_filter(window::FLOATY_1),
            "the game's own starting filter kept for the window is not the player's choice"
        );
        state.chat_filters = vec![(window::FLOATY_1, 0)];
        assert_eq!(
            window_filter(&state, window::FLOATY_1),
            0,
            "a filter the character keeps is the player's, even one showing nothing"
        );
    }

    #[test]
    fn a_channel_command_at_the_start_of_the_line_names_its_talk_focus_and_leaves_the_rest() {
        use pyreal_client_model::chat::TalkFocus as F;
        assert_eq!(
            focus_command("/cg hello"),
            Some((F::General as u32, "hello"))
        );
        assert_eq!(focus_command("@CT "), Some((F::Trade as u32, "")));
        assert_eq!(
            focus_command("/f we go"),
            Some((F::Fellowship as u32, "we go"))
        );
        assert_eq!(focus_command("/clfg x"), Some((F::Lfg as u32, "x")));
        assert_eq!(focus_command("/cg"), None, "no space typed yet");
        assert_eq!(
            focus_command("/tell Bob, hi"),
            None,
            "a tell is not a channel"
        );
        assert_eq!(focus_command("hello"), None);
    }

    fn line(chat_type: u8, text: &str) -> ChatLine {
        ChatLine {
            chat_type,
            text: text.into(),
            window: 0,
        }
    }

    #[test]
    fn a_tell_line_is_with_the_person_either_way() {
        for (ty, text, who) in [
            (3, "Alba tells you, \"hi\"", Some("Alba")),
            (
                3,
                "<Tell:IIDString:1342177281:+Sir Fenn>+Sir Fenn<\\Tell> tells you, \"x\"",
                Some("Sir Fenn"),
            ),
            (4, "You tell Alba, \"see you\"", Some("Alba")),
            (4, "12:30 You tell Bex, \"a, b\"", Some("Bex")),
            (4, "You tell group@channel, \"bro\"", None),
            (2, "Alba says, \"hi\"", None),
            (3, "You hear nothing.", None),
        ] {
            assert_eq!(tell_partner(&line(ty, text)).as_deref(), who, "{text}");
        }
    }

    #[test]
    fn tab_on_the_chip_steps_through_recent_partners_wrapping() {
        let recent: Vec<String> = ["Alba", "+Bex", "Cato"].map(String::from).to_vec();
        assert_eq!(next_partner(&recent, "alba", false).as_deref(), Some("Bex"));
        assert_eq!(
            next_partner(&recent, "Cato", false).as_deref(),
            Some("Alba")
        );
        assert_eq!(next_partner(&recent, "Alba", true).as_deref(), Some("Cato"));
        assert_eq!(
            next_partner(&recent, "Dain", false).as_deref(),
            Some("Alba")
        );
        assert_eq!(next_partner(&[], "Alba", false), None);
    }

    #[test]
    fn the_name_in_a_tell_the_player_sent_is_a_link() {
        let (text, links) = line_links(&line(4, "You tell Sir Fenn, \"hi\""));
        assert_eq!(text, "You tell Sir Fenn, \"hi\"");
        assert_eq!(links, [(9, 17, LinkTarget::Name("Sir Fenn".into()))]);
        assert!(line_links(&line(4, "You tell a@b, \"x\"")).1.is_empty());
        assert!(line_links(&line(2, "You tell no one, \"x\"")).1.is_empty());
    }

    #[test]
    fn the_chat_input_styles_read_back_from_their_words() {
        for s in ChatStyle::ALL {
            assert_eq!(ChatStyle::from_word(s.word()), Some(s));
        }
        assert_eq!(ChatStyle::default(), ChatStyle::Modern);
    }
}
