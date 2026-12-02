//! The Messages API's JSON: the request a conversation makes, and what its response says.
//!
//! A request is the tools, then one `system` block (the instructions and the owner's setup,
//! cached an hour), then the conversation as it was sent, oldest first, with an hour's automatic
//! breakpoint so its tail is read from the cache as it grows. Thinking is left to the model,
//! effort is low, and `max_tokens` is 1024. The key is never here: the client's transport adds it.

use serde_json::{json, Map, Value};

use super::meter::{Model, Usage};

/// The API version the requests are written for.
pub const API_VERSION: &str = "2026-10-21";
/// Output tokens one answer may take, its thinking included.
pub const MAX_TOKENS: u32 = 1024;

/// A tool's definition as the API takes it: its text parameters all required, strict so its input
/// always fits the schema.
#[must_use]
pub fn tool_definition(name: &str, description: &str, params: &[(&str, &str)]) -> Value {
    let mut props = Map::new();
    for (n, d) in params {
        props.insert((*n).to_owned(), json!({"type": "string", "description": d}));
    }
    let required: Vec<&str> = params.iter().map(|(n, _)| *n).collect();
    json!({
        "name": name,
        "description": description,
        "strict": true,
        "input_schema": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false
        }
    })
}

/// The request's body for `model` with `tools`, the cached `system` text and `messages`.
#[must_use]
pub fn body(model: Model, tools: &[Value], system: &str, messages: &[Value]) -> String {
    json!({
        "model": model.id(),
        "max_tokens": MAX_TOKENS,
        "cache_control": {"type": "ephemeral", "ttl": "1h"},
        "output_config": {"effort": "low"},
        "tools": tools,
        "system": [{
            "type": "text",
            "text": system,
            "cache_control": {"type": "ephemeral", "ttl": "1h"}
        }],
        "messages": messages
    })
    .to_string()
}

/// A user turn: the results owed to the last answer's tool calls, then the player's words.
#[must_use]
pub fn user_turn(results: Vec<Value>, said: Option<&str>) -> Value {
    let mut content = results;
    if let Some(s) = said {
        content.push(json!({"type": "text", "text": s}));
    }
    json!({"role": "user", "content": content})
}

/// The engine's facts after a user turn, with the operator's say.
#[must_use]
pub fn facts_turn(text: &str) -> Value {
    json!({"role": "system", "content": text})
}

/// A tool's result for the call `id`.
#[must_use]
pub fn tool_result(id: &str, text: &str, error: bool) -> Value {
    let mut v = json!({"type": "tool_result", "tool_use_id": id, "content": text});
    if error {
        v["is_error"] = Value::Bool(true);
    }
    v
}

/// One tool call in an answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub input: Value,
}

/// What a response said.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// An answer: its content verbatim (to be sent back as it was), its tool calls in order, and
    /// whether it stopped to have them carried out.
    Said {
        content: Value,
        calls: Vec<Call>,
        tool_use: bool,
        usage: Usage,
    },
    /// The model declined to answer (a refusal stop).
    Refused { usage: Usage },
    /// The answer ran past `max_tokens`.
    TooLong { usage: Usage },
    /// The API said no, or the response could not be read.
    Failed(Failure),
}

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The HTTP status, 0 when the API was not reached.
    pub status: u16,
    /// The API's error type ("rate_limit_error"), when it said.
    pub kind: String,
    /// What the API said, or what went wrong on the way.
    pub why: String,
    /// Seconds the API asked to wait, when it said.
    pub retry_after: Option<u64>,
    /// A 429 for the account's spend limit, which no wait cures.
    pub spend_limit: bool,
}

impl Failure {
    #[must_use]
    pub fn unreached(why: &str) -> Self {
        Self {
            status: 0,
            kind: String::new(),
            why: why.to_owned(),
            retry_after: None,
            spend_limit: false,
        }
    }

    /// The API is busy: every request waits.
    #[must_use]
    pub const fn busy(&self) -> bool {
        self.status == 429 || self.status == 529
    }

    /// The key itself was refused.
    #[must_use]
    pub const fn key_refused(&self) -> bool {
        self.status == 401 || self.status == 403
    }
}

/// `retry-after` in whole seconds; an HTTP date or nonsense is not read.
#[must_use]
pub fn retry_after(header: Option<&str>) -> Option<u64> {
    let h = header?.trim();
    if let Ok(n) = h.parse::<u64>() {
        return Some(n);
    }
    // A fraction rounds up.
    let (whole, frac) = h.split_once('.')?;
    let w: u64 = whole.parse().ok()?;
    let up = frac.chars().all(|c| c.is_ascii_digit()) && frac.chars().any(|c| c != '0');
    (!frac.is_empty() && frac.chars().all(|c| c.is_ascii_digit())).then_some(w + u64::from(up))
}

fn usage_of(v: &Value) -> Usage {
    let u = &v["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let c = &u["cache_creation"];
    Usage {
        input: n("input_tokens"),
        output: n("output_tokens"),
        cache_read: n("cache_read_input_tokens"),
        cache_write: n("cache_creation_input_tokens"),
        write_5m: c["ephemeral_5m_input_tokens"].as_u64().unwrap_or(0),
        write_1h: c["ephemeral_1h_input_tokens"].as_u64().unwrap_or(0),
    }
}

/// What a response with HTTP `status`, `retry-after` header and `body` says.
#[must_use]
pub fn read(status: u16, retry: Option<&str>, body: &str) -> Answer {
    let v: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) if status != 200 => {
            return Answer::Failed(Failure {
                status,
                kind: String::new(),
                why: format!("the Claude API answered {status}"),
                retry_after: retry_after(retry),
                spend_limit: false,
            });
        }
        Err(e) => {
            return Answer::Failed(Failure::unreached(&format!(
                "the Claude API's answer could not be read: {e}"
            )))
        }
    };
    if status != 200 {
        let e = &v["error"];
        let kind = e["type"].as_str().unwrap_or_default().to_owned();
        let message = e["message"].as_str().unwrap_or("no message");
        let spend_limit =
            e["details"]["error_code"].as_str() == Some("enforced_spend_limit_reached");
        return Answer::Failed(Failure {
            status,
            kind,
            why: format!("the Claude API answered {status}: {message}"),
            retry_after: retry_after(retry),
            spend_limit,
        });
    }
    let usage = usage_of(&v);
    match v["stop_reason"].as_str() {
        Some("refusal") => return Answer::Refused { usage },
        Some("max_tokens") => return Answer::TooLong { usage },
        Some("end_turn" | "tool_use" | "stop_sequence") => {}
        other => {
            return Answer::Failed(Failure::unreached(&format!(
                "the answer stopped for a reason the bot does not know: {}",
                other.unwrap_or("none")
            )))
        }
    }
    let Some(blocks) = v["content"].as_array() else {
        return Answer::Failed(Failure::unreached("the answer had no content"));
    };
    let calls = blocks
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .map(|b| Call {
            id: b["id"].as_str().unwrap_or_default().to_owned(),
            name: b["name"].as_str().unwrap_or_default().to_owned(),
            input: b["input"].clone(),
        })
        .collect();
    Answer::Said {
        content: v["content"].clone(),
        calls,
        tool_use: v["stop_reason"] == "tool_use",
        usage,
    }
}

/// The content of an earlier answer with every thinking block taken out, so a history whose
/// oldest exchanges were dropped replays no reasoning that was made with them present.
#[must_use]
pub fn without_thinking(content: &Value) -> Value {
    match content.as_array() {
        Some(blocks) => Value::Array(
            blocks
                .iter()
                .filter(|b| b["type"] != "thinking" && b["type"] != "redacted_thinking")
                .cloned()
                .collect(),
        ),
        None => content.clone(),
    }
}
