//! A scripted Claude for the AI answers: no network, each request answered by keywords in the
//! newest words of the player who spoke, with the AI bridge's own tool calls.

use std::sync::{Arc, Mutex};

use pyreal_automation::ai::{fake, HttpReply};
use pyreal_plugin_host::automation::claude::{Courier, MemoryKeyStore, Secret, Transport};
use serde_json::{json, Value};

/// A key in the form the courier checks, for tests only.
pub const KEY: &str =
    "sk-ant-api03-SimulatedOwnersKeyForTestsOnly0123456789-_SimulatedOwnersKeyForTestsOnlyZz9Q";

/// What the scripted Claude answers each kind of question with.
#[derive(Debug, Default)]
pub struct Scripted {
    /// Each request's body.
    pub seen: Mutex<Vec<String>>,
}

/// The player's newest words in a request's body.
fn last_words(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    v["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .filter(|m| m["role"] == "user")
        .find_map(|m| {
            m["content"]
                .as_array()?
                .iter()
                .find(|c| c["type"] == "text")?["text"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

impl Transport for Scripted {
    fn post_messages(&self, _key: &Secret, body: &str) -> Result<HttpReply, String> {
        self.seen
            .lock()
            .map_err(|_| "poisoned".to_owned())?
            .push(body.to_owned());
        let words = last_words(body).to_ascii_lowercase();
        Ok(if words.contains("archer") || words.contains("bow") {
            fake::calls(&[
                ("queue_buffs", json!({"profile": "Buffs"})),
                (
                    "reply",
                    json!({"text": "Buffs has Strength and Endurance for a bow hunter."}),
                ),
            ])
        } else if words.contains("key") {
            fake::reply("I sell Sturdy Iron Keys for 120 pyreals each. Tell me buy and how many.")
        } else if words.contains("bot") {
            fake::reply("Yes, I am automated.")
        } else {
            fake::calls(&[("decline", json!({"reason": "off topic"}))])
        })
    }

    fn get_model(&self, _: &Secret, _: &str) -> Result<HttpReply, String> {
        Ok(HttpReply {
            status: 200,
            retry_after: None,
            body: "{}".into(),
        })
    }
}

/// A courier with the test key kept, over `claude`, answering at once.
#[must_use]
pub fn courier(claude: &Arc<Scripted>) -> Courier {
    Courier::direct(
        Box::new(MemoryKeyStore {
            key: Some(Secret::new(KEY)),
            calls: Vec::new(),
        }),
        claude.clone(),
    )
}
