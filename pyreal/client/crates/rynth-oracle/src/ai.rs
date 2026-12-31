//! The Ask tab's AI answer: the request and the reply. Off by default. A question and the notes
//! found for it go to the provider the player set, with the player's own key.

use serde_json::{json, Value};

use crate::ask::{cut, Hit};

pub const DEFAULT_URL: &str = "https://openrouter.ai/api/v1";
pub const DEFAULT_MODEL: &str = "openrouter/auto";
/// How long an answer may take.
pub const TIMEOUT_SECS: u64 = 45;
/// Characters of one note that are sent.
const NOTE_MAX: usize = 1500;
const MAX_TOKENS: u32 = 500;
const PATH: &str = "/chat/completions";

const SYSTEM_PROMPT: &str = "You answer questions about the game Asheron's Call for a player, \
    using only the numbered notes supplied with the question (from the player's quest helper). \
    Answer briefly and plainly, and name the note(s) you used. If the notes do not cover the \
    question, say that the notes don't cover it instead of guessing.";

/// The address a base URL's questions go to: https, or http to this computer. `None` otherwise.
pub fn endpoint(base: &str) -> Option<String> {
    let base = base.trim().trim_end_matches('/');
    let base = base.strip_suffix(PATH).unwrap_or(base);
    let (scheme, rest) = base.split_once("://")?;
    let host = host_in(rest)?;
    let local = matches!(host, "localhost" | "[::1]") || is_loopback(host);
    let fits = scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") && local;
    let plain = !base.contains(|c: char| c.is_whitespace() || c.is_control());
    (fits && plain).then(|| format!("{base}{PATH}"))
}

fn is_loopback(host: &str) -> bool {
    host.parse::<std::net::Ipv4Addr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// The host at the start of an address, without its port. A name and password in front of it are
/// refused, since they hide where it goes.
fn host_in(rest: &str) -> Option<&str> {
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    if authority.contains('@') {
        return None;
    }
    let host = if authority.starts_with('[') {
        &authority[..=authority.find(']')?]
    } else {
        authority.split(':').next()?
    };
    (!host.is_empty()).then_some(host)
}

/// The host a base URL sends to; empty when it isn't usable.
pub fn host_of(base: &str) -> String {
    endpoint(base)
        .as_deref()
        .and_then(|u| host_in(u.split_once("://")?.1).map(str::to_owned))
        .unwrap_or_default()
}

/// The notes, numbered, then the question.
fn user_message(question: &str, hits: &[Hit]) -> String {
    let mut out = String::from("Notes:\n");
    for (i, Hit { note, .. }) in hits.iter().enumerate() {
        out += &format!(
            "[{}] {} ({})\n{}\n\n",
            i + 1,
            note.title,
            note.section,
            cut(&note.text, NOTE_MAX)
        );
    }
    out + "Question: " + question.trim()
}

/// The request's body.
pub fn body(model: &str, question: &str, hits: &[Hit]) -> String {
    let model = match model.trim() {
        "" => DEFAULT_MODEL,
        m => m,
    };
    json!({
        "model": model,
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": user_message(question, hits) },
        ],
        "temperature": 0.2,
        "max_tokens": MAX_TOKENS,
    })
    .to_string()
}

/// The answer in a reply.
///
/// # Errors
/// The provider sent none: what to say of it.
pub fn parse_reply(status: u16, reply: &str) -> Result<String, String> {
    let r: Value = serde_json::from_str(reply).unwrap_or_default();
    let content = &r["choices"][0]["message"]["content"];
    if content.is_string() || content.is_array() {
        let text = content_text(content);
        return match text.trim() {
            "" => Err("The provider sent an empty answer.".into()),
            text => Ok(text.into()),
        };
    }
    let error = &r["error"];
    if !error.is_null() {
        let said = error.as_str().or(error["message"].as_str()).unwrap_or("");
        return Err(format!("The provider said ({status}): {}", cut(said, 300)));
    }
    Err(if status >= 400 {
        format!("The provider answered {status}.")
    } else {
        "The provider's reply couldn't be read.".into()
    })
}

/// An answer's text: some providers send it as parts, and a part that thinks is not the answer.
fn content_text(content: &Value) -> String {
    let Some(parts) = content.as_array() else {
        return content.as_str().unwrap_or("").into();
    };
    parts
        .iter()
        .filter(|p| !matches!(p["type"].as_str(), Some("thinking" | "reasoning")))
        .filter_map(|p| p.as_str().or(p["text"].as_str()).or(p["content"].as_str()))
        .collect()
}
