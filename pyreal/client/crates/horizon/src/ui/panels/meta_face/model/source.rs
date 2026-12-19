//! The Meta panel's Source view without drawing. It is how the .af source is coloured, as
//! RynthCore's MetaFace colours it through its code editor's Meta tokenizer, and the completion list
//! MetaFace opens with Ctrl+Space or after ": ".
//!
//! The tokenizer goes along each line. "~~" starts a comment to the end of the line, and braces,
//! numbers (hex and signed ones too), STATE, IF, DO and NAV with their colon, the condition keywords
//! and the action keywords each get their tone. Everything else is plain text. Words are matched in
//! any case and only ASCII letters, digits and underscores make a word.

use super::after_ignoring_case;
use super::vocab::MetaVocabulary;

/// What a piece of source text is, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceTone {
    /// STATE, IF, DO or NAV with the colon after it.
    Struct,
    /// A condition keyword.
    Condition,
    /// An action keyword.
    Action,
    /// A number, a hex one or one with a minus sign too.
    Number,
    /// A brace.
    Brace,
    /// A "~~" comment to the end of the line.
    Comment,
}

/// A coloured piece of source text, as byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SourceToken {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) tone: SourceTone,
}

/// What a completion item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SuggestionKind {
    Struct,
    Cond,
    Action,
    State,
    Nav,
}

impl SuggestionKind {
    /// The words the list shows at an item's right.
    #[must_use]
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Struct => "structural keyword",
            Self::Cond => "condition",
            Self::Action => "action",
            Self::State => "meta state",
            Self::Nav => "nav route",
        }
    }
}

/// One item of the completion list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Suggestion {
    pub(crate) text: String,
    pub(crate) kind: SuggestionKind,
}

impl Suggestion {
    fn new(text: &str, kind: SuggestionKind) -> Self {
        Self {
            text: text.to_owned(),
            kind,
        }
    }
}

/// The Source view's colours and completion.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MetaSourceEditor;

impl MetaSourceEditor {
    /// How many items the completion list shows at once.
    pub(crate) const COMPLETION_ROWS: usize = 10;

    /// The coloured pieces of the whole source, as byte offsets into it, in order.
    #[must_use]
    pub(crate) fn tokens(text: &str) -> Vec<SourceToken> {
        let mut out = Vec::new();
        let mut at = 0;
        for line in text.split('\n') {
            out.extend(Self::line_tokens(line).into_iter().map(|t| SourceToken {
                start: t.start + at,
                end: t.end + at,
                tone: t.tone,
            }));
            at += line.len() + 1;
        }
        out
    }

    /// The coloured pieces of one line, as byte offsets into it, in order.
    #[must_use]
    pub(crate) fn line_tokens(line: &str) -> Vec<SourceToken> {
        let b = line.as_bytes();
        let end = b.len();
        let mut out = Vec::new();
        let mut push =
            |start: usize, end: usize, tone: SourceTone| out.push(SourceToken { start, end, tone });
        let mut i = 0;
        while i < end {
            let c = b[i];
            if c == b' ' || c == b'\t' {
                i += 1;
                continue;
            }
            if c == b'~' && i + 1 < end && b[i + 1] == b'~' {
                push(i, end, SourceTone::Comment);
                break;
            }
            if c == b'{' || c == b'}' {
                push(i, i + 1, SourceTone::Brace);
                i += 1;
                continue;
            }
            if c.is_ascii_digit() || (c == b'-' && i + 1 < end && b[i + 1].is_ascii_digit()) {
                let mut j = i + 1;
                while j < end && (is_word_char(b[j]) || b[j] == b'.') {
                    j += 1;
                }
                push(i, j, SourceTone::Number);
                i = j;
                continue;
            }
            if is_word_start(c) {
                let mut j = i + 1;
                while j < end && is_word_char(b[j]) {
                    j += 1;
                }
                let word = &line[i..j];
                let tone =
                    if j < end && b[j] == b':' && is_one_of(word, &MetaVocabulary::STRUCT_KEYWORDS)
                    {
                        j += 1;
                        Some(SourceTone::Struct)
                    } else if is_one_of(word, &MetaVocabulary::CONDITION_KEYWORDS) {
                        Some(SourceTone::Condition)
                    } else if is_one_of(word, &MetaVocabulary::ACTION_KEYWORDS) {
                        Some(SourceTone::Action)
                    } else {
                        None
                    };
                if let Some(tone) = tone {
                    push(i, j, tone);
                }
                i = j;
                continue;
            }
            // Anything else is one byte of plain text.
            i += 1;
        }
        out
    }

    /// Whether the line up to the cursor asks for the list by itself after a key was typed. That is
    /// a space right after a colon, as in "IF: ".
    #[must_use]
    pub(crate) fn opens_by_itself(line_prefix: &str) -> bool {
        line_prefix.ends_with(": ")
    }

    /// Where the word being completed starts in the line up to the cursor, as a byte offset. The
    /// text before it stays and the word is replaced.
    #[must_use]
    pub(crate) fn word_start(line_prefix: &str) -> usize {
        line_prefix
            .char_indices()
            .rev()
            .take_while(|&(_, c)| c.is_alphanumeric() || c == '_')
            .last()
            .map_or(line_prefix.len(), |(at, _)| at)
    }

    /// What the list offers for the line up to the cursor. After IF: it is the conditions, after DO:
    /// the actions, or the states after SetState and CallState and the routes after EmbedNav. After
    /// STATE: it is the states and after NAV: the routes. Anywhere else it is the structural
    /// keywords.
    #[must_use]
    pub(crate) fn suggestions(
        line_prefix: &str,
        states: &[String],
        navs: &[String],
    ) -> Vec<Suggestion> {
        let listed = |names: &[String], kind: SuggestionKind| -> Vec<Suggestion> {
            names.iter().map(|s| Suggestion::new(s, kind)).collect()
        };
        let t = line_prefix.trim();
        if after_ignoring_case(t, "IF:").is_some() {
            return MetaVocabulary::CONDITION_KEYWORDS
                .iter()
                .map(|s| Suggestion::new(s, SuggestionKind::Cond))
                .collect();
        }
        if let Some(rest) = after_ignoring_case(t, "DO:") {
            let rest = rest.trim_start();
            if after_ignoring_case(rest, "SetState").is_some()
                || after_ignoring_case(rest, "CallState").is_some()
            {
                return listed(states, SuggestionKind::State);
            }
            if after_ignoring_case(rest, "EmbedNav").is_some() {
                return listed(navs, SuggestionKind::Nav);
            }
            return MetaVocabulary::ACTION_KEYWORDS
                .iter()
                .map(|s| Suggestion::new(s, SuggestionKind::Action))
                .collect();
        }
        if after_ignoring_case(t, "STATE:").is_some() {
            return listed(states, SuggestionKind::State);
        }
        if after_ignoring_case(t, "NAV:").is_some() {
            return listed(navs, SuggestionKind::Nav);
        }
        ["STATE:", "IF:", "DO:", "NAV:"]
            .iter()
            .map(|s| Suggestion::new(s, SuggestionKind::Struct))
            .collect()
    }

    /// The items to show for the word typed so far, as indexes into `items`. Those that start with
    /// the word come first, then those that hold it anywhere, in any case.
    #[must_use]
    pub(crate) fn filter(items: &[Suggestion], word: &str) -> Vec<usize> {
        let word = super::upper_invariant(word);
        let mut prefix = Vec::new();
        let mut inside = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let text = super::upper_invariant(&item.text);
            if text.starts_with(&word) {
                prefix.push(i);
            } else if text.contains(&word) {
                inside.push(i);
            }
        }
        prefix.extend(inside);
        prefix
    }
}

fn is_word_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_word_char(c: u8) -> bool {
    is_word_start(c) || c.is_ascii_digit()
}

fn is_one_of(word: &str, words: &[&str]) -> bool {
    words.iter().any(|w| w.eq_ignore_ascii_case(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(line: &str) -> Vec<(&str, SourceTone)> {
        MetaSourceEditor::line_tokens(line)
            .into_iter()
            .map(|t| (&line[t.start..t.end], t.tone))
            .collect()
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_tokenizer_colours_keywords_numbers_braces_and_comments() {
        use SourceTone::{Action, Brace, Comment, Condition, Number, Struct};
        assert_eq!(
            pieces("STATE: {Hunt}"),
            [("STATE:", Struct), ("{", Brace), ("}", Brace)]
        );
        assert_eq!(
            pieces("\tIF: MainSlotsLE {3}"),
            [
                ("IF:", Struct),
                ("MainSlotsLE", Condition),
                ("{", Brace),
                ("3", Number),
                ("}", Brace)
            ]
        );
        assert_eq!(
            pieces("  DO: setstate {Sell} ~~ @name Go sell"),
            [
                ("DO:", Struct),
                ("setstate", Action),
                ("{", Brace),
                ("}", Brace),
                ("~~ @name Go sell", Comment),
            ]
        );
        assert_eq!(
            pieces("BlockE {12AB0000} -12 3.5x A9B4"),
            [
                ("BlockE", Condition),
                ("{", Brace),
                ("12AB0000", Number),
                ("}", Brace),
                ("-12", Number),
                ("3.5x", Number),
            ]
        );
    }

    #[test]
    fn a_structural_word_needs_its_colon_and_plain_words_are_left_plain() {
        use SourceTone::{Action, Condition};
        assert!(pieces("STATE IF").is_empty());
        assert_eq!(pieces("Not None"), [("Not", Condition), ("None", Action)]);
        assert!(pieces("Hunting - é~ ~").is_empty());
        assert_eq!(pieces("Chat:"), [("Chat", Action)]);
    }

    #[test]
    fn whole_source_tokens_count_from_the_start_of_the_text() {
        let text = "STATE: {A}\r\nIF: Always";
        let tokens = MetaSourceEditor::tokens(text);
        let found: Vec<(&str, SourceTone)> = tokens
            .iter()
            .map(|t| (&text[t.start..t.end], t.tone))
            .collect();
        assert_eq!(
            found,
            [
                ("STATE:", SourceTone::Struct),
                ("{", SourceTone::Brace),
                ("}", SourceTone::Brace),
                ("IF:", SourceTone::Struct),
                ("Always", SourceTone::Condition),
            ]
        );
    }

    #[test]
    fn completion_offers_what_can_follow_on_the_line() {
        let states = strings(&["Hunt", "Sell"]);
        let navs = strings(&["Patrol", "Loop"]);
        let kinds = |prefix: &str| -> Vec<(String, SuggestionKind)> {
            MetaSourceEditor::suggestions(prefix, &states, &navs)
                .into_iter()
                .map(|s| (s.text, s.kind))
                .collect()
        };
        let c = kinds("  if: ");
        assert_eq!(c.len(), 36);
        assert_eq!(c[5], ("MainSlotsLE".to_owned(), SuggestionKind::Cond));
        let a = kinds("DO: ");
        assert_eq!(a.len(), 16);
        assert!(a.iter().all(|(_, k)| *k == SuggestionKind::Action));
        assert_eq!(
            kinds("\tDO: SetState "),
            [
                ("Hunt".to_owned(), SuggestionKind::State),
                ("Sell".to_owned(), SuggestionKind::State)
            ]
        );
        assert_eq!(kinds("DO: callstate")[0].1, SuggestionKind::State);
        assert_eq!(
            kinds("DO: EmbedNav ")[1],
            ("Loop".to_owned(), SuggestionKind::Nav)
        );
        assert_eq!(kinds("STATE: ")[0].1, SuggestionKind::State);
        assert_eq!(kinds("NAV: ")[0].1, SuggestionKind::Nav);
        let s = kinds("  ");
        assert_eq!(
            s.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(),
            ["STATE:", "IF:", "DO:", "NAV:"]
        );
        assert_eq!(SuggestionKind::Cond.label(), "condition");
        assert_eq!(SuggestionKind::Nav.label(), "nav route");
    }

    #[test]
    fn the_list_opens_by_itself_after_a_colon_and_a_space() {
        assert!(MetaSourceEditor::opens_by_itself("IF: "));
        assert!(!MetaSourceEditor::opens_by_itself("IF:"));
        assert!(!MetaSourceEditor::opens_by_itself("IF: Al"));
    }

    #[test]
    fn the_typed_word_is_found_and_filters_the_list() {
        assert_eq!(MetaSourceEditor::word_start("IF: Main_Sl"), 4);
        assert_eq!(MetaSourceEditor::word_start("IF: "), 4);
        assert_eq!(MetaSourceEditor::word_start("Never"), 0);
        let items: Vec<Suggestion> = ["MainManaLE", "ItemCountLE", "Never", "NoMobsInDist"]
            .iter()
            .map(|s| Suggestion::new(s, SuggestionKind::Cond))
            .collect();
        assert_eq!(MetaSourceEditor::filter(&items, "n"), [2, 3, 0, 1]);
        assert_eq!(MetaSourceEditor::filter(&items, "le"), [0, 1]);
        assert_eq!(MetaSourceEditor::filter(&items, "MAIN"), [0]);
        assert_eq!(MetaSourceEditor::filter(&items, ""), [0, 1, 2, 3]);
        assert!(MetaSourceEditor::filter(&items, "zz").is_empty());
    }
}
