//! DreamWeave's website, opened signed in to the player's account: `/weblogin` answers with a
//! single-use code that expires in a minute (`[WEB] Launch code: <43 letters> (single use, expires
//! in 60 seconds)`), and the site's `/launch` page takes it. The code goes into the address that
//! opens and nowhere else: its line never shows in the chat or goes to the chat file. Any other
//! `[WEB]` line is a refusal worded for the player.

/// The command that asks for a code.
pub const COMMAND: &str = "/weblogin";
const LEAD: &str = "[WEB] ";
const SUCCESS: &str = "[WEB] Launch code";
const SUCCESS_LEAD: &str = "[WEB] Launch code: ";
const CODE_LEN: usize = 43;

/// The live site, and the stage world's.
pub const SITE: &str = "https://www.acdreamweave.com";
pub const STAGE_SITE: &str = "https://www-stage.acdreamweave.com";
/// The stage server's world name: its codes are good only on its own site.
pub const STAGE_WORLD: &str = "DreamWeave-Stage";

/// A page of the site a button opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub id: &'static str,
    pub label: &'static str,
    pub path: &'static str,
    pub tip: &'static str,
}

/// The pages, in the order of their buttons.
pub const PAGES: [Page; 3] = [
    Page {
        id: "abilities",
        label: "Class Abilities",
        path: "/play/abilities",
        tip: "Opens the website's Class Abilities page, signed in, to raise and lower this character's class abilities.",
    },
    Page {
        id: "market",
        label: "Market",
        path: "/market",
        tip: "Opens the player market on the website, signed in as this account.",
    },
    Page {
        id: "suit",
        label: "Suit Builder",
        path: "/tools/suit",
        tip: "Opens the website's Suit Builder, signed in, to plan a suit from this account's characters.",
    },
];

/// Whether `text` is a server line shaped like a code's, well formed or not: never shown.
#[must_use]
pub fn is_code_line(text: &str) -> bool {
    text.trim_start().starts_with(SUCCESS)
}

/// What a `[WEB]` line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Code(String),
    /// A line shaped like a code's whose code is not well formed.
    Malformed,
    Refused(String),
}

/// The `[WEB]` line `text`, when it is one.
#[must_use]
pub fn reply(text: &str) -> Option<Reply> {
    let line = text.trim_start();
    if !line.starts_with(LEAD) {
        return None;
    }
    if !line.starts_with(SUCCESS) {
        return Some(Reply::Refused(line[LEAD.len()..].trim().to_owned()));
    }
    let code = line
        .strip_prefix(SUCCESS_LEAD)
        .and_then(|rest| rest.get(..=CODE_LEN).filter(|c| c.ends_with(' ')))
        .map(|c| &c[..CODE_LEN])
        .filter(|c| {
            c.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    Some(code.map_or(Reply::Malformed, |c| Reply::Code(c.to_owned())))
}

/// The address that signs in with `code` and goes on to `page`, on the world's own site.
#[must_use]
pub fn launch_url(code: &str, page: &Page, world: Option<&str>) -> String {
    let stage = world.is_some_and(|w| w.trim().eq_ignore_ascii_case(STAGE_WORLD));
    let site = if stage { STAGE_SITE } else { SITE };
    format!(
        "{site}/launch?code={code}&to={}",
        page.path.replace('/', "%2F")
    )
}

#[cfg(test)]
mod tests {
    use super::{is_code_line, launch_url, reply, Reply, PAGES};

    const CODE: &str = "Abc-_0123456789abcdefghijklmnopqrstuvwxyzAB";

    #[test]
    fn a_launch_code_reads_and_goes_only_into_the_site_s_address() {
        assert_eq!(CODE.len(), 43);
        let line = format!("[WEB] Launch code: {CODE} (single use, expires in 60 seconds)");
        assert_eq!(reply(&line), Some(Reply::Code(CODE.into())));
        assert!(is_code_line(&line));
        assert_eq!(
            launch_url(CODE, &PAGES[1], Some("DreamWeave")),
            format!("https://www.acdreamweave.com/launch?code={CODE}&to=%2Fmarket")
        );
        assert_eq!(
            launch_url(CODE, &PAGES[0], Some("DreamWeave-Stage")),
            format!("https://www-stage.acdreamweave.com/launch?code={CODE}&to=%2Fplay%2Fabilities")
        );
    }

    #[test]
    fn a_malformed_code_is_never_shown_and_refusals_are_worded_for_the_player() {
        for bad in [
            "[WEB] Launch code: short (single use)",
            "[WEB] Launch code: Abc!_0123456789abcdefghijklmnopqrstuvwxyzAB (x)",
            "[WEB] Launch codes are off",
        ] {
            assert_eq!(reply(bad), Some(Reply::Malformed), "{bad}");
            assert!(is_code_line(bad));
        }
        assert_eq!(
            reply("[WEB] Please wait a moment before asking again."),
            Some(Reply::Refused(
                "Please wait a moment before asking again.".into()
            ))
        );
        assert_eq!(reply("Borin says, \"[WEB] Launch code: x\""), None);
        assert!(!is_code_line("Borin says, \"[WEB] Launch code: x\""));
    }
}
