//! Claude as tests script it: responses in the Messages API's own shapes, answered in order, with
//! every request body kept. No network. Only with `test-support`.

use std::collections::VecDeque;

use serde_json::{json, Value};

use super::meter::Usage;
use super::{Delivery, HttpReply, Outgoing};

/// Answers each request with the next scripted response.
#[derive(Debug, Default)]
pub struct FakeClaude {
    /// Responses in order, or why the API was not reached.
    pub script: VecDeque<Result<HttpReply, String>>,
    /// Answers are held back for the test to deliver, as a slow API would.
    pub hold: bool,
    pub held: Vec<Delivery>,
    /// Every request body, in order.
    pub bodies: Vec<String>,
}

impl FakeClaude {
    /// The next request is answered with `r`.
    pub fn then(&mut self, r: HttpReply) -> &mut Self {
        self.script.push_back(Ok(r));
        self
    }

    /// The next request never reaches the API: `why`.
    pub fn unreached(&mut self, why: &str) -> &mut Self {
        self.script.push_back(Err(why.to_owned()));
        self
    }

    /// The answer to `out`; none while answers are held or nothing is scripted.
    pub fn answer(&mut self, out: &Outgoing) -> Option<Delivery> {
        self.bodies.push(out.body.clone());
        let reply = self.script.pop_front()?;
        let d = Delivery {
            feature: out.feature,
            id: out.id,
            reply,
        };
        if self.hold {
            self.held.push(d);
            return None;
        }
        Some(d)
    }
}

/// A usual request's usage: 2,500 tokens read from the cache, 400 new, 250 out.
#[must_use]
pub const fn usual() -> Usage {
    Usage {
        input: 400,
        output: 250,
        cache_read: 2500,
        cache_write: 0,
        write_5m: 0,
        write_1h: 0,
    }
}

fn usage_json(u: &Usage) -> Value {
    json!({
        "input_tokens": u.input,
        "cache_creation_input_tokens": u.cache_write,
        "cache_read_input_tokens": u.cache_read,
        "cache_creation": {
            "ephemeral_5m_input_tokens": u.write_5m,
            "ephemeral_1h_input_tokens": u.write_1h
        },
        "output_tokens": u.output,
        "service_tier": "standard"
    })
}

fn message(content: &Value, stop: &str, u: &Usage) -> HttpReply {
    HttpReply {
        status: 200,
        retry_after: None,
        body: json!({
            "id": "msg_01FakeRecorded",
            "type": "message",
            "role": "assistant",
            "model": "claude-haiku-5-5",
            "content": content,
            "stop_reason": stop,
            "stop_sequence": null,
            "stop_details": null,
            "usage": usage_json(u)
        })
        .to_string(),
    }
}

/// An answer that calls `calls` (each a tool's name and input) after its thinking.
#[must_use]
pub fn calls(calls: &[(&str, Value)]) -> HttpReply {
    calls_using(calls, &usual())
}

/// [`calls`] with the usage `u`.
#[must_use]
pub fn calls_using(calls: &[(&str, Value)], u: &Usage) -> HttpReply {
    let mut content = vec![json!({
        "type": "thinking",
        "thinking": "",
        "signature": "EqQBCkgIBRABGAIiQFakeSignatureOfTheThinkingBlock"
    })];
    for (i, (name, input)) in calls.iter().enumerate() {
        content.push(json!({
            "type": "tool_use",
            "id": format!("toolu_01Fake{i:04}"),
            "name": name,
            "input": input
        }));
    }
    message(&Value::Array(content), "tool_use", u)
}

/// A `reply` call telling `text`.
#[must_use]
pub fn reply(text: &str) -> HttpReply {
    calls(&[("reply", json!({ "text": text }))])
}

/// An answer of text alone, calling no tool.
#[must_use]
pub fn text_only(text: &str) -> HttpReply {
    message(
        &json!([{"type": "text", "text": text}]),
        "end_turn",
        &usual(),
    )
}

/// A refusal stop.
#[must_use]
pub fn refusal() -> HttpReply {
    let mut r = message(&json!([]), "refusal", &usual());
    let mut v: Value = serde_json::from_str(&r.body).unwrap_or_default();
    v["stop_details"] = json!({"type": "refusal", "category": null, "explanation": null});
    r.body = v.to_string();
    r
}

/// An answer cut off at `max_tokens`.
#[must_use]
pub fn too_long() -> HttpReply {
    message(
        &json!([{"type": "thinking", "thinking": "", "signature": "x"}]),
        "max_tokens",
        &Usage {
            output: 1024,
            ..usual()
        },
    )
}

/// The API's error `kind` with HTTP `status`, `message` and a `retry-after` header.
#[must_use]
pub fn error(status: u16, kind: &str, msg: &str, retry_after: Option<&str>) -> HttpReply {
    HttpReply {
        status,
        retry_after: retry_after.map(str::to_owned),
        body: json!({
            "type": "error",
            "error": {"type": kind, "message": msg},
            "request_id": "req_011FakeRecorded"
        })
        .to_string(),
    }
}

/// The 429 for an account whose spend limit is reached, with no `retry-after`.
#[must_use]
pub fn spend_limit() -> HttpReply {
    HttpReply {
        status: 429,
        retry_after: None,
        body: json!({
            "type": "error",
            "error": {
                "type": "rate_limit_error",
                "message": "You have reached your specified API usage limits.",
                "details": {"error_code": "enforced_spend_limit_reached"}
            },
            "request_id": "req_011FakeRecorded"
        })
        .to_string(),
    }
}
