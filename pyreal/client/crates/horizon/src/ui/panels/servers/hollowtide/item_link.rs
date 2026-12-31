//! Item links: a player names an item in chat as `[Atlan Sword #1234567]`. `@itemlink make 0x...`
//! answers `ITEMLINK 1234567 Atlan Sword`, the number to write, and `@itemlink show 1234567`
//! answers what the item is, in the chat.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::re;

/// Hollowtide's numbers have seven digits today; its own client reads up to ten.
static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"\[([^\[\]#]+) #(\d{7,10})\]"));
static MADE: LazyLock<Regex> = LazyLock::new(|| re(r"^ITEMLINK (\d+) (.+)$"));

const NOT_CARRIED: &str = "You can only link an item you are carrying.";

/// An item named in a chat line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Its first and last-plus-one byte in the line, brackets and all.
    pub at: Range<usize>,
    pub name: String,
    pub id: u32,
}

/// The item links in `text`.
#[must_use]
pub fn links(text: &str) -> Vec<Link> {
    TAG.captures_iter(text)
        .filter_map(|c| {
            Some(Link {
                at: c.get(0)?.range(),
                name: c[1].to_owned(),
                id: c[2].parse().ok()?,
            })
        })
        .collect()
}

/// The answer to `@itemlink make`: what to write in chat, or that the item isn't carried.
#[must_use]
pub fn made(text: &str) -> Option<Result<String, &'static str>> {
    if text == NOT_CARRIED {
        return Some(Err(NOT_CARRIED));
    }
    let c = MADE.captures(text)?;
    Some(Ok(format!("[{} #{}]", &c[2], &c[1])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_found_in_a_chat_line_and_other_brackets_are_not() {
        let text = "Borin says, \"é [Atlan Sword #1234567] or [Iron Helm (Old) #7654321]?\"";
        let found = links(text);
        assert_eq!(found.len(), 2);
        assert_eq!(&text[found[0].at.clone()], "[Atlan Sword #1234567]");
        assert_eq!(
            (found[0].name.as_str(), found[0].id),
            ("Atlan Sword", 1_234_567)
        );
        assert_eq!(found[1].name, "Iron Helm (Old)");
        for none in [
            "[General] Borin says, \"hi\"",
            "[Atlan Sword #12]",
            "[Atlan Sword 1234567]",
            "[#1234567]",
            "[Atlan Sword #9999999999]",
        ] {
            assert!(links(none).is_empty(), "{none}");
        }
    }

    #[test]
    fn make_answers_the_words_to_write_and_they_read_back() {
        let tag = made("ITEMLINK 1234567 Atlan Sword")
            .expect("an answer")
            .expect("a link");
        assert_eq!(tag, "[Atlan Sword #1234567]");
        assert_eq!(links(&tag).len(), 1);
        assert!(made("You can only link an item you are carrying.").is_some_and(|m| m.is_err()));
        assert_eq!(made("ITEMLINK"), None);
    }
}
