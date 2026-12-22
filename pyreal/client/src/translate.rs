//! Chat Translate's requests, sent off the frame thread: the window's translator asks for one at
//! a time ([`pyreal_horizon::ui::panels::translate::engine::Call`]), and its answer comes back the
//! frame after it arrives. The translator sends nothing until the player turns it on and gives
//! their own key; this only carries what it asks.

use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use pyreal_horizon::ui::panels::translate::engine::{Answer, Call};

/// How long a request may take, in seconds.
const TIMEOUT_SECS: u64 = 15;
/// The largest answer read, in bytes.
const MAX_ANSWER: u64 = 256 * 1024;

struct Worker {
    calls: mpsc::Sender<Call>,
    answers: mpsc::Receiver<Answer>,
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
        Mutex::new(Worker { calls, answers })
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
    // Nothing is asked of the worker, or even started, until the translator sends something.
    if calls.is_empty() && tr.engine.pending() == 0 {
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
}
