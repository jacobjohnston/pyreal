//! `/rsort` and the lines it answers with.

use super::plan::Scope;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verb {
    /// Opens or closes the window.
    Window,
    On,
    Off,
    /// Sort now or Clean.
    Sort(Scope),
    /// Side pack n emptied, or each of them.
    Unpack(Option<usize>),
    Back,
    /// The item selected in the game put into pack n's rules.
    Add(Option<usize>),
    Status,
    Help,
    Unknown(String),
}

/// A parsed `/rsort ...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortCommand {
    pub verb: Verb,
    /// `on quiet` and `off quiet` say nothing when they work.
    pub quiet: bool,
}

pub const USAGE: &str =
    "/rsort [on | off | now | tidy | clean | unpack [pack] | back | add <pack> | status]";
pub const ADD_USAGE: &str = "/rsort add <pack>: puts the item selected in the game into that pack's rules (pack numbers as the window shows them).";

impl SortCommand {
    #[must_use]
    pub fn parse(words: &str) -> Self {
        let mut words = words.split_whitespace();
        let word = words.next().unwrap_or_default().to_lowercase();
        let next = words.next().unwrap_or_default();
        let number = next.parse::<usize>().ok().filter(|n| *n > 0);
        let quiet = next.eq_ignore_ascii_case("quiet");
        let verb = match word.as_str() {
            "" => Verb::Window,
            "on" => Verb::On,
            "off" => Verb::Off,
            "now" | "tidy" => Verb::Sort(Scope::All),
            "clean" => Verb::Sort(Scope::Clean),
            "unpack" => Verb::Unpack(number),
            "back" | "undo" => Verb::Back,
            "add" => Verb::Add(number),
            "status" => Verb::Status,
            "help" | "?" => Verb::Help,
            _ => Verb::Unknown(word),
        };
        Self {
            quiet: quiet && matches!(verb, Verb::On | Verb::Off),
            verb,
        }
    }
}

/// What a sort that starts says.
#[must_use]
pub const fn started(scope: Scope) -> &'static str {
    match scope {
        Scope::Clean => "Cleaning: all packs sorted, items no rule wants back to the main pack.",
        _ => "Sorting all packs now.",
    }
}

#[must_use]
pub fn unpacking(pack: Option<usize>) -> String {
    let what = pack.map_or_else(
        || "Emptying your side packs".to_owned(),
        |p| format!("Emptying pack {p}"),
    );
    format!("{what} into the main pack; Auto-sort is off (/rsort on when done).")
}

/// `count` is how many items there are to put back.
#[must_use]
pub fn putting_back(count: usize) -> String {
    match count {
        0 => "Nothing to put back: RynthSort hasn't moved anything to another pack lately."
            .to_owned(),
        1 => "Putting back the 1 item the last sort moved; Auto-sort is off (/rsort on when done)."
            .to_owned(),
        n => format!(
            "Putting back the {n} items the last sort moved; Auto-sort is off (/rsort on when done)."
        ),
    }
}

#[must_use]
pub fn unknown(word: &str) -> String {
    format!("Unknown '/rsort {word}'. Usage: {USAGE}")
}
