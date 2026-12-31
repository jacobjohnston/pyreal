//! RynthOracle's reads of the web, off the frame thread: the AC Community Wiki, the quest list on
//! GitHub and the player's own AI provider. It asks for none of them until the player turns them
//! on ([`WebAsk`]); each answer is given back the frame after it comes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;

use pyreal_horizon::ui::panels::rynth_oracle::state::{WebAnswer, WebAsk};
use pyreal_rynth_oracle::{ai, feed, files, guide::Guide};

/// How long a page may take, in seconds.
const TIMEOUT_SECS: u64 = 30;
/// The largest answers read, in bytes: a page of the wiki or the list, and the AI's.
const MAX_PAGE: u64 = 16 * 1024 * 1024;
const MAX_REPLY: u64 = 1024 * 1024;
/// How often a page is asked for before the read gives up, and the wait after a failure.
const TRIES: u32 = 3;
const RETRY_WAIT: Duration = Duration::from_secs(2);

/// The entry the player's AI key is kept under in the secret store.
const KEY_TARGET: &str = "pyreal:rynth-oracle/api-key";

const STOPPED: &str = "stopped";

/// An answer, and which wiki read it is of: a stopped one's are dropped.
type Sent = (u32, WebAnswer);

struct Web {
    outbox: mpsc::Sender<Sent>,
    answers: mpsc::Receiver<Sent>,
    /// The wiki read under way stops once this is set.
    stop: Arc<AtomicBool>,
    read: u32,
}

fn web() -> &'static Mutex<Web> {
    static WEB: OnceLock<Mutex<Web>> = OnceLock::new();
    WEB.get_or_init(|| {
        let (outbox, answers) = mpsc::channel();
        Mutex::new(Web {
            outbox,
            answers,
            stop: Arc::default(),
            read: 0,
        })
    })
}

fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(format!("Pyreal/{}", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(Duration::from_secs(secs)))
        .http_status_as_error(false)
        // Nothing goes anywhere but the address asked for.
        .max_redirects(0)
        .build()
        .into()
}

fn why(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "the request timed out".into(),
        other => format!("network error: {other}"),
    }
}

/// Fetches pages one after another, a gap between them.
struct Pages {
    agent: ureq::Agent,
    outbox: mpsc::Sender<Sent>,
    read: u32,
    stop: Arc<AtomicBool>,
    asked: bool,
}

impl Pages {
    fn new(outbox: mpsc::Sender<Sent>, read: u32, stop: Arc<AtomicBool>) -> Self {
        Self {
            agent: agent(TIMEOUT_SECS),
            outbox,
            read,
            stop,
            asked: false,
        }
    }

    /// One try: the page, or why not and whether another try may help.
    fn page(&self, url: &str) -> Result<String, (String, bool)> {
        let mut resp = self.agent.get(url).call().map_err(|e| (why(&e), true))?;
        let status = resp.status().as_u16();
        if status != 200 {
            let again = status == 429 || status >= 500;
            return Err((format!("the server answered {status}"), again));
        }
        let body = resp.body_mut().with_config().limit(MAX_PAGE);
        body.read_to_string().map_err(|e| (why(&e), true))
    }
}

impl feed::Fetch for Pages {
    fn get(&mut self, url: &str) -> Result<String, String> {
        if std::mem::replace(&mut self.asked, true) {
            std::thread::sleep(feed::REQUEST_GAP);
        }
        let mut tries = 1;
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Err(STOPPED.into());
            }
            match self.page(url) {
                Ok(page) => return Ok(page),
                Err((_, true)) if tries < TRIES => std::thread::sleep(RETRY_WAIT * tries),
                Err((why, _)) => return Err(why),
            }
            tries += 1;
        }
    }

    fn status(&mut self, text: String) {
        let _ = self.outbox.send((self.read, WebAnswer::WikiStatus(text)));
    }
}

fn read_wiki(old: &Guide, now: i64, save: &std::path::Path, pages: &mut Pages) -> WebAnswer {
    let read = feed::read_wiki(old, now, pages);
    if let Ok((guide, _)) = &read {
        if let Err(e) = files::write(save, &guide.to_json()) {
            tracing::warn!("RynthOracle's guide was not saved: {e}");
        }
    }
    WebAnswer::Wiki(read)
}

fn ask_ai(url: &str, key: &str, body: &str) -> Result<(u16, String), String> {
    let mut resp = agent(ai::TIMEOUT_SECS)
        .post(url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {key}"))
        .send(body)
        .map_err(|e| why(&e))?;
    let status = resp.status().as_u16();
    let reply = resp.body_mut().with_config().limit(MAX_REPLY);
    let reply = reply.read_to_string().map_err(|e| why(&e))?;
    Ok((status, reply))
}

impl Web {
    fn carry_out(&mut self, ask: WebAsk) {
        if matches!(ask, WebAsk::StopWiki | WebAsk::Wiki { .. }) {
            // A read stopped keeps its own flag.
            self.stop.store(true, Ordering::Relaxed);
            self.stop = Arc::default();
            self.read += 1;
        }
        if ask == WebAsk::StopWiki {
            return;
        }
        let read = self.read;
        let mut pages = Pages::new(self.outbox.clone(), read, Arc::clone(&self.stop));
        if matches!(ask, WebAsk::QuestList(_)) {
            pages.stop = Arc::default();
        }
        let outbox = self.outbox.clone();
        let spawned = std::thread::Builder::new()
            .name("rynth-oracle".into())
            .spawn(move || {
                let answer = match ask {
                    WebAsk::Wiki { old, now, save } => read_wiki(&old, now, &save, &mut pages),
                    WebAsk::QuestList(have) => {
                        let (list, says) = feed::check_quest_list(have.as_deref(), &mut pages);
                        WebAnswer::QuestList(list, says)
                    }
                    WebAsk::Ai { id, url, key, body } => WebAnswer::Ai {
                        id,
                        result: ask_ai(&url, &key, &body),
                    },
                    WebAsk::Key(ask) => WebAnswer::Key(crate::translate::keep_key(
                        &mut crate::front_door::SystemVault,
                        KEY_TARGET,
                        ask,
                    )),
                    WebAsk::StopWiki => return,
                };
                let _ = outbox.send((read, answer));
            });
        if let Err(e) = spawned {
            tracing::warn!("RynthOracle cannot read the web: {e}");
        }
    }
}

/// One frame's part: what the windows asked carried out, and the answers that came given back.
pub fn step(app: &mut crate::app::App) {
    let Some(h) = app.shell_mut().horizon_mut() else {
        return;
    };
    let oracle = &mut h.ui.windows.rynth_oracle.state;
    let asks = std::mem::take(&mut oracle.outbox);
    if asks.is_empty() && !oracle.waits_on_web() {
        return;
    }
    let Ok(mut w) = web().lock() else {
        return;
    };
    for ask in asks {
        w.carry_out(ask);
    }
    while let Ok((read, answer)) = w.answers.try_recv() {
        let wiki = matches!(answer, WebAnswer::Wiki(_) | WebAnswer::WikiStatus(_));
        if !wiki || read == w.read {
            oracle.answered(answer);
        }
    }
}
