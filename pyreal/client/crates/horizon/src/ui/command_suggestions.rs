//! Command Suggestions: the commands that begin with what is typed on the chat line, each with
//! what it does, in a list over the line. They are the game's and Pyreal's own, from their help
//! texts, and on DreamWeave the server's too, which it lists when asked (`0x44570007` and
//! `0x44570008`).

use pyreal_client_model::cmd::help::{help_text, HelpType};
use pyreal_client_model::cmd::table::{INITIALIZE_COMMANDS, PYREAL_COMMANDS};
use pyreal_client_model::cmd::world_commands::HelpScope;
use pyreal_primitives::EraFeatures;

use crate::art::Family;
use crate::draw::Rect;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Painter, TextStyle};
use crate::ui::panels::dreamweave::server::COMMANDS;

/// Asks DreamWeave for its commands, and its list.
pub const ASK: u32 = 0x4457_0007;
pub const REPLY: u32 = 0x4457_0008;
const VERSION: u32 = 1;
/// The most commands kept, and the longest name, usage and description, in letters.
const MOST: usize = 2000;
const LONGEST: (usize, usize, usize) = (64, 120, 240);
/// The most rows the list shows.
pub const ROWS: usize = 8;
const ROW_H: f32 = 19.0;

/// A command, its name with no `/` before it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    /// What follows the name; empty when nothing does or it is not known.
    pub usage: String,
    pub does: String,
}

/// The message that asks for the server's commands.
#[must_use]
pub fn ask() -> Vec<u8> {
    [ASK, VERSION]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect()
}

/// DreamWeave's player commands from its public pages, for until it answers.
#[must_use]
pub fn known() -> Vec<Command> {
    let mut list: Vec<Command> = COMMANDS
        .iter()
        .map(|(name, does)| Command {
            name: name.trim_start_matches('/').to_owned(),
            usage: String::new(),
            does: (*does).to_owned(),
        })
        .collect();
    list.sort_by_key(|c| c.name.to_ascii_lowercase());
    list
}

/// The commands another custom server's module lists, each its name with a `/`, what follows it
/// and what it does; for the chat line one word is a command, and its first row tells of it.
#[must_use]
pub fn of_server(commands: &[(&str, &str, &str)]) -> Vec<Command> {
    let mut list: Vec<Command> = Vec::new();
    for (name, usage, does) in commands {
        let name = name.trim_start_matches('/');
        let (word, rest) = name.split_once(' ').unwrap_or((name, ""));
        if !list.iter().any(|c| c.name.eq_ignore_ascii_case(word)) {
            list.push(Command {
                name: word.to_owned(),
                usage: format!("{rest} {usage}").trim().to_owned(),
                does: (*does).to_owned(),
            });
        }
    }
    list.sort_by_key(|c| c.name.to_ascii_lowercase());
    list
}

/// The commands of a `0x44570008` body: the version, the length in bytes and the JSON. One whose
/// name could not be typed, or is listed already, is left out. `None` when the body is broken.
#[must_use]
pub fn read(body: &[u8]) -> Option<Vec<Command>> {
    let (version, rest) = body.split_first_chunk()?;
    let (length, rest) = rest.split_first_chunk()?;
    let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
    if u32::from_le_bytes(*version) != VERSION {
        return None;
    }
    let sent: serde_json::Value = serde_json::from_slice(rest.get(..length)?).ok()?;
    let mut list: Vec<Command> = Vec::new();
    for c in sent.get("commands")?.as_array()? {
        let word = |key: &str, most: usize| -> String {
            let text = c.get(key).and_then(serde_json::Value::as_str);
            let text = text.unwrap_or_default().split_whitespace();
            text.collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(most)
                .collect()
        };
        let name = word("name", LONGEST.0);
        let typed = !name.is_empty() && !name.contains(' ') && !name.starts_with(['/', '@']);
        if !typed || list.iter().any(|o| o.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        // The usage may name the command again before what follows it.
        let usage = word("usage", LONGEST.1);
        let bare = usage.trim_start_matches(['/', '@']);
        let after = bare
            .strip_prefix(name.as_str())
            .filter(|r| r.is_empty() || r.starts_with(' '));
        list.push(Command {
            usage: after.unwrap_or(&usage).trim().to_owned(),
            does: word("description", LONGEST.2),
            name,
        });
        if list.len() == MOST {
            break;
        }
    }
    list.sort_by_key(|c| c.name.to_ascii_lowercase());
    Some(list)
}

/// The game's and Pyreal's own commands on a world playing `era`, on the 1999 wire or not, as their
/// help describes them.
#[must_use]
pub fn own(era: Option<&EraFeatures>, wire_1999: bool) -> Vec<Command> {
    let table: Vec<_> = INITIALIZE_COMMANDS
        .iter()
        .chain(PYREAL_COMMANDS)
        .copied()
        .collect();
    let mut scope = era.map(|e| HelpScope::of(e, &table)).unwrap_or_default();
    if wire_1999 {
        scope = scope.on_1999_wire(&table);
    }
    let mut list: Vec<Command> = table
        .iter()
        .filter(|e| e.handler.is_some() && !scope.hides(e.name))
        .filter_map(|e| {
            // "@join <channel tag> - Allows you to hear and speak on the given channel."
            let line = help_text(e.help?, HelpType::List)?.first()?;
            let (form, does) = line.lines().next()?.split_once(" - ")?;
            let form = form.trim().strip_prefix('@')?;
            let (name, usage) = form.split_once(' ').unwrap_or((form, ""));
            name.eq_ignore_ascii_case(e.name).then(|| Command {
                name: e.name.to_owned(),
                usage: usage.trim().to_owned(),
                does: does.trim().to_owned(),
            })
        })
        .collect();
    list.sort_by_key(|c| c.name.to_ascii_lowercase());
    list.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    list
}

/// The commands to suggest while `line` is typed: those of `own`, then of `server`, whose names
/// begin with its word, and once a space follows the word that one alone, for its usage. A name in
/// both is the client's, which acts on it before the server hears of it.
#[must_use]
pub fn suggest<'a>(line: &str, server: &'a [Command], own: &'a [Command]) -> Vec<&'a Command> {
    let Some(rest) = line.strip_prefix(['/', '@']) else {
        return Vec::new();
    };
    let (word, after) = rest
        .split_once(' ')
        .map_or((rest, false), |(w, _)| (w, true));
    if word.is_empty() {
        return Vec::new();
    }
    let begins = |c: &&Command| {
        c.name
            .get(..word.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(word))
    };
    let taken = |c: &&Command| own.iter().any(|s| s.name.eq_ignore_ascii_case(&c.name));
    let all = own.iter().chain(server.iter().filter(|c| !taken(c)));
    let mut found: Vec<&Command> = all.filter(begins).collect();
    if after {
        found.retain(|c| c.name.len() == word.len() && !c.usage.is_empty());
    }
    // The one typed whole comes first.
    found.sort_by_key(|c| c.name.len() != word.len());
    found.truncate(ROWS);
    found
}

/// `command` as the line it begins.
#[must_use]
pub fn filled(line: &str, command: &Command) -> String {
    let sign = if line.starts_with('@') { '@' } else { '/' };
    format!("{sign}{} ", command.name)
}

/// The list over the chat line `input`, first at the top; where it is, and the row clicked.
pub fn draw(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    input: Rect,
    list: &[Command],
    marked: Option<usize>,
) -> (Rect, Option<usize>) {
    let k = p.scale;
    let name = TextStyle::new(Family::Body, 13.0, ctx.colours.heading()).edge(ctx.colours.edge());
    let usage = name.colour(ctx.colours.text());
    let does = name.colour(ctx.colours.dim());
    let row_h = ROW_H * k;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: at most ROWS.
    let h = row_h * list.len() as f32 + 6.0 * k;
    // Under the line where there is no room over it.
    let over = input.y - h - 2.0 * k;
    let y = if over < 0.0 {
        input.bottom() + 2.0 * k
    } else {
        over
    };
    let r = Rect::new(input.x, y, input.w, h);
    p.fill(r, 0xF014_110C);
    p.outline(r, k.max(1.0), 0xFF8A_7A52);
    let mut clicked = None;
    let mut y = r.y + 3.0 * k;
    for (i, c) in list.iter().enumerate() {
        let row = Rect::new(r.x + 2.0 * k, y, r.w - 4.0 * k, row_h);
        if marked == Some(i) {
            p.fill(row, 0x30C8_B27A);
        }
        if ctx.over(&row) {
            p.fill(row, 0x40FF_FFFF);
            if ctx.input.clicked(&row) {
                clicked = Some(i);
            }
        }
        let top = p.text_top(&name, row.y, row.h);
        let right = row.right() - 4.0 * k;
        let mut x = row.x + 4.0 * k;
        for (style, text) in [
            (&name, format!("/{}", c.name)),
            (&usage, c.usage.clone()),
            (&does, c.does.clone()),
        ] {
            let text = p.fit(style, &text, (right - x).max(0.0));
            if !text.is_empty() {
                x += p.text(style, x, top, &text) + 8.0 * k;
            }
        }
        y += row_h;
    }
    if ctx.over(&r) && ctx.input.pressed[0] {
        ctx.input.captured = true;
    }
    (r, clicked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(json: &str) -> Vec<u8> {
        let mut b = VERSION.to_le_bytes().to_vec();
        b.extend(u32::try_from(json.len()).unwrap().to_le_bytes());
        b.extend(json.as_bytes());
        b
    }

    fn names(list: &[&Command]) -> Vec<String> {
        list.iter().map(|c| c.name.clone()).collect()
    }

    #[test]
    fn the_server_s_commands_are_read_without_those_that_cannot_be_typed() {
        assert_eq!(ask(), [7, 0, 0x57, 0x44, 1, 0, 0, 0]);
        let whole = body(
            r#"{"v":1,"commands":[
            {"name":"market","usage":"/market <page>","description":"Browses\nthe market.","access":"Player"},
            {"name":"bank","usage":"d|w|t","description":"Your bank."},
            {"name":"Bank"},{"name":"two words"},{"name":"/slash"},{"name":""},{"usage":"x"}]}"#,
        );
        let list = read(&whole).unwrap();
        let c = |name: &str, usage: &str, does: &str| Command {
            name: name.into(),
            usage: usage.into(),
            does: does.into(),
        };
        assert_eq!(
            list,
            [
                c("bank", "d|w|t", "Your bank."),
                c("market", "<page>", "Browses the market.")
            ]
        );
        for cut in 0..whole.len() {
            assert!(read(&whole[..cut]).is_none(), "{cut} bytes");
        }
    }

    #[test]
    fn the_game_s_own_commands_come_from_their_help() {
        let all = own(None, false);
        let join = all.iter().find(|c| c.name == "join").expect("join");
        assert_eq!(join.usage, "<channel tag>");
        assert!(join.does.starts_with("Allows you to hear"), "{join:?}");
        assert!(all.iter().any(|c| c.name == "weather"), "Pyreal's own");
        let sense = all.iter().find(|c| c.name == "sense").expect("sense");
        assert_eq!(sense.usage, "<name>");
        assert!(all
            .iter()
            .all(|c| !c.does.is_empty() && !c.name.contains(' ')));
        let launch = own(Some(&pyreal_primitives::EraId::Launch.features()), false);
        assert!(launch.len() < all.len(), "a world's missing commands");
    }

    #[test]
    fn the_typed_word_picks_commands_and_a_space_leaves_the_one() {
        let c = |name: &str, usage: &str| Command {
            name: name.into(),
            usage: usage.into(),
            does: "Something.".into(),
        };
        let server = [c("bank", "d|w|t"), c("bonus", ""), c("day", "")];
        let own = [c("b", ""), c("birth", ""), c("day", "own")];
        let on = |line: &str| names(&suggest(line, &server, &own));
        assert_eq!(on("/b"), ["b", "birth", "bank", "bonus"]);
        assert_eq!(on("@BO"), ["bonus"]);
        assert_eq!(
            suggest("/day", &server, &own),
            [&own[2]],
            "the client's, once"
        );
        assert_eq!(on("/bank d"), ["bank"]);
        for none in ["", "/", "hello", "/bonus 1", "/b d", "/zz", "/é"] {
            assert!(on(none).is_empty(), "{none}");
        }
        assert_eq!(filled("@ba", &server[0]), "@bank ");
    }
}
