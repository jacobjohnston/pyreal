//! The languages Chat Translate offers (RynthAi's `TranslateLanguages`), by their codes as Google
//! has them; the other services' codes are mapped where the call is made.

/// Let the service tell the language.
pub const AUTO: &str = "auto";

/// The codes in the order they are offered, with their names.
pub const LANGUAGES: [(&str, &str); 30] = [
    (AUTO, "Auto-detect"),
    ("en", "English"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("sv", "Swedish"),
    ("no", "Norwegian"),
    ("da", "Danish"),
    ("fi", "Finnish"),
    ("pl", "Polish"),
    ("cs", "Czech"),
    ("hu", "Hungarian"),
    ("ro", "Romanian"),
    ("el", "Greek"),
    ("tr", "Turkish"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("ar", "Arabic"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("th", "Thai"),
    ("vi", "Vietnamese"),
    ("id", "Indonesian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh-CN", "Chinese (Simplified)"),
    ("zh-TW", "Chinese (Traditional)"),
];

/// A code as the list spells it ("ZH-cn" is "zh-CN"); `None` for one not in it.
#[must_use]
pub fn normalize(code: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code.trim()))
        .map(|(c, _)| *c)
}

/// A code's name, "Spanish"; the code itself when it isn't in the list.
#[must_use]
pub fn name(code: &str) -> String {
    LANGUAGES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .map_or_else(|| code.to_owned(), |(_, n)| (*n).to_owned())
}

/// A code's language without its region ("zh-CN" is "zh"), lower case.
#[must_use]
pub fn base(code: &str) -> String {
    let c = code.trim().to_lowercase();
    match c.split_once('-') {
        Some((b, _)) if !b.is_empty() => b.to_owned(),
        _ => c,
    }
}

/// The codes, the automatic one left out, for a line saying which there are.
#[must_use]
pub fn codes() -> String {
    LANGUAGES[1..]
        .iter()
        .map(|(c, _)| *c)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_spelt_as_the_list_has_them() {
        assert_eq!(normalize("ZH-cn"), Some("zh-CN"));
        assert_eq!(normalize("xx"), None);
        assert_eq!(base("zh-TW"), "zh");
        assert_eq!(name("es"), "Spanish");
    }
}
