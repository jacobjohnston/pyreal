//! Chat Translate's requests, sent off the frame thread: the window's translator asks for one at
//! a time ([`pyreal_horizon::ui::panels::translate::engine::Call`]), and its answer comes back the
//! frame after it arrives. The translator sends nothing until the player turns it on and gives
//! their own key; this only carries what it asks. The key itself is kept in the system's secret
//! store, read and written here off the frame thread too ([`KeyAsk`]).

use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use pyreal_horizon::ui::panels::translate::engine::{Answer, Call};
use pyreal_horizon::ui::panels::translate::{KeyAnswer, KeyAsk};
use pyreal_launch::vault::Vault;

/// How long a request may take, in seconds.
const TIMEOUT_SECS: u64 = 15;
/// The largest answer read, in bytes.
const MAX_ANSWER: u64 = 256 * 1024;

/// The entry the player's key is kept under in the secret store.
const KEY_TARGET: &str = "pyreal:chat-translate/api-key";

struct Worker {
    calls: mpsc::Sender<Call>,
    answers: mpsc::Receiver<Answer>,
    keys: mpsc::Sender<KeyAsk>,
    key_answers: mpsc::Receiver<KeyAnswer>,
}

/// `ask` carried out in `vault`, on the key kept under `target`.
pub(crate) fn keep_key(vault: &mut dyn Vault, target: &str, ask: KeyAsk) -> KeyAnswer {
    let said = |e: pyreal_launch::vault::VaultError, what: &str| {
        tracing::warn!("{target}: {e}");
        what.to_owned()
    };
    match ask {
        KeyAsk::Read => KeyAnswer::Read(
            vault
                .get(target)
                .map_err(|e| said(e, "Your saved API key could not be read.")),
        ),
        KeyAsk::Keep(key) => {
            let kept = if key.is_empty() {
                vault.delete(target)
            } else {
                vault.set(target, "api-key", &key)
            };
            let kept = kept.map_err(|e| said(e, "Your API key could not be saved."));
            KeyAnswer::Kept(key, kept)
        }
    }
}

fn worker() -> &'static Mutex<Worker> {
    static WORKER: OnceLock<Mutex<Worker>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (calls, inbox) = mpsc::channel::<Call>();
        let (outbox, answers) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("translate".into())
            .spawn(move || {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .user_agent(format!("Pyreal/{}", env!("CARGO_PKG_VERSION")))
                    .timeout_global(Some(Duration::from_secs(TIMEOUT_SECS)))
                    .http_status_as_error(false)
                    // The key and the chat go nowhere but the address the player gave.
                    .max_redirects(0)
                    .build()
                    .into();
                for call in inbox {
                    let id = call.id;
                    let _ = outbox.send(Answer {
                        id,
                        result: send(&agent, call),
                    });
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("Chat Translate cannot send requests: {e}");
        }
        // Its own thread: the system may ask the player before it gives the key.
        let (keys, key_inbox) = mpsc::channel::<KeyAsk>();
        let (key_outbox, key_answers) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("translate-key".into())
            .spawn(move || {
                for ask in key_inbox {
                    let _ = key_outbox.send(keep_key(
                        &mut crate::front_door::SystemVault,
                        KEY_TARGET,
                        ask,
                    ));
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("Chat Translate cannot keep its API key: {e}");
        }
        Mutex::new(Worker {
            calls,
            answers,
            keys,
            key_answers,
        })
    })
}

/// One request: its status and body, or why none came.
fn send(agent: &ureq::Agent, call: Call) -> Result<(u16, String), String> {
    let mut req = agent.post(&call.url);
    for (k, v) in &call.headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let mut resp = req.send(call.body.as_str()).map_err(|e| match e {
        ureq::Error::Timeout(_) => "the request timed out".to_owned(),
        other => format!("network error: {other}"),
    })?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_ANSWER)
        .read_to_string()
        .map_err(|e| format!("network error: {e}"))?;
    Ok((status, body))
}

/// One frame's part: the translator's requests sent, and the answers that came given back.
pub fn step(app: &mut crate::app::App) {
    let Some(h) = app.shell_mut().horizon_mut() else {
        return;
    };
    let time = h.ui.time;
    let tr = &mut h.ui.windows.translate;
    let calls = std::mem::take(&mut tr.engine.outbox);
    let asks = std::mem::take(&mut tr.key_asks);
    // Nothing is asked of the worker, or even started, until the translator sends something.
    if calls.is_empty() && tr.engine.pending() == 0 && asks.is_empty() && !tr.key_waiting() {
        return;
    }
    let Ok(w) = worker().lock() else {
        return;
    };
    for c in calls {
        let _ = w.calls.send(c);
    }
    while let Ok(a) = w.answers.try_recv() {
        tr.answer(a, time);
    }
    for ask in asks {
        let _ = w.keys.send(ask);
    }
    while let Ok(a) = w.key_answers.try_recv() {
        tr.key_answer(a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_launch::vault::MemoryVault;

    #[test]
    fn the_key_is_kept_read_back_and_forgotten() {
        let mut v = MemoryVault::default();
        assert_eq!(
            keep_key(&mut v, KEY_TARGET, KeyAsk::Read),
            KeyAnswer::Read(Ok(None))
        );
        assert_eq!(
            keep_key(&mut v, KEY_TARGET, KeyAsk::Keep("mine".into())),
            KeyAnswer::Kept("mine".into(), Ok(()))
        );
        assert_eq!(
            keep_key(&mut v, KEY_TARGET, KeyAsk::Read),
            KeyAnswer::Read(Ok(Some("mine".into())))
        );
        keep_key(&mut v, KEY_TARGET, KeyAsk::Keep(String::new()));
        assert_eq!(
            keep_key(&mut v, KEY_TARGET, KeyAsk::Read),
            KeyAnswer::Read(Ok(None))
        );
    }
}
