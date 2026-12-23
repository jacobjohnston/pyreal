//! DreamWeave's market website read off the frame thread: the Market page asks for its public
//! Browse and Listing pages ([`pyreal_horizon::ui::panels::dreamweave::market::Call`]), and each
//! answer comes back the frame after it arrives. Nothing is asked until the page is shown on
//! DreamWeave, and nothing is ever sent but the page's address.

use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use pyreal_horizon::ui::panels::dreamweave::market::{Answer, Call};

/// How long a request may take, in seconds.
const TIMEOUT_SECS: u64 = 15;
/// The largest page read, in bytes.
const MAX_PAGE: u64 = 2 * 1024 * 1024;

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
            .name("dreamweave-market".into())
            .spawn(move || {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .user_agent(format!("Pyreal/{}", env!("CARGO_PKG_VERSION")))
                    .timeout_global(Some(Duration::from_secs(TIMEOUT_SECS)))
                    .http_status_as_error(false)
                    .https_only(true)
                    .build()
                    .into();
                for call in inbox {
                    let id = call.id;
                    let _ = outbox.send(Answer {
                        id,
                        result: get(&agent, &call.url),
                    });
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("DreamWeave market data is unavailable ({e})");
        }
        Mutex::new(Worker { calls, answers })
    })
}

/// One page: its status and body, or why none came.
fn get(agent: &ureq::Agent, url: &str) -> Result<(u16, String), String> {
    let mut resp = agent
        .get(url)
        .header("Accept", "text/html")
        .call()
        .map_err(|e| match e {
            ureq::Error::Timeout(_) => "the request timed out".to_owned(),
            other => format!("network error: {other}"),
        })?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_PAGE)
        .read_to_string()
        .map_err(|e| format!("network error: {e}"))?;
    Ok((status, body))
}

/// One frame's part: the page's requests sent, and the answers that came given back.
pub fn step(app: &mut crate::app::App) {
    let Some(h) = app.shell_mut().horizon_mut() else {
        return;
    };
    let time = h.ui.time;
    let market = &mut h.ui.windows.dreamweave.market;
    let calls = std::mem::take(&mut market.outbox);
    // Nothing is asked of the worker, or even started, until the page asks for something.
    if calls.is_empty() && market.pending() == 0 {
        return;
    }
    let Ok(w) = worker().lock() else {
        return;
    };
    for c in calls {
        let _ = w.calls.send(c);
    }
    while let Ok(a) = w.answers.try_recv() {
        market.answer(a, time);
    }
}
