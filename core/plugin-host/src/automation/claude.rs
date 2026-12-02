//! The owner's Claude key and the requests that use it. The engine's AI bridge hands out request
//! bodies with no key; the [`Courier`] adds the key kept in the system keychain and sends each to
//! the Messages API on a thread of its own, so a frame never waits on it, and hands the answers
//! back. The Connect Claude window pastes, tests, keeps and removes the key through it.
//!
//! The key lives only in the [`KeyStore`] (the keychain, in the client) and in the courier's
//! memory as a [`Secret`], whose `Debug` names no character of it. It is never in the settings,
//! the log, the engine, a bug report or anything a plugin can read, and the client's
//! [`Transport`] sends it only to `api.anthropic.com`. Both are traits, so tests use a key store
//! in memory and recorded responses.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use pyreal_automation::ai::{Delivery, HttpReply, KeyState, Model, Outgoing};

/// The host the key is sent to, and nowhere else.
pub const API_HOST: &str = "api.anthropic.com";
/// The Messages API.
pub const MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";
/// A model's page in the Models API, which a key that works may read at no cost.
pub const MODELS_URL: &str = "https://api.anthropic.com/v1/models/";
/// The API version every request names.
pub const API_VERSION: &str = pyreal_automation::ai::wire::API_VERSION;
/// Seconds a request may take before it is given up.
pub const WAIT_SECS: u64 = 60;

/// A key in memory: its `Debug` hides it, and its bytes are cleared when it is dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Vec<u8>);

impl Secret {
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self(text.as_bytes().to_vec())
    }

    /// The key itself, for the transport's header and the key store only.
    #[must_use]
    pub fn expose(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }

    /// How the window shows it: its kind and its last four characters.
    #[must_use]
    pub fn hint(&self) -> String {
        let k = self.expose();
        let tail: String = k
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("sk-ant-{}{tail}", "\u{2022}".repeat(16))
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(hidden)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// Whether `text` reads as a Claude API key: `sk-ant-` then letters, digits, `-` and `_`.
#[must_use]
pub fn looks_like_key(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("sk-ant-")
        && (40..=256).contains(&t.len())
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Where the key is kept between sessions: the system keychain in the client, memory in tests.
pub trait KeyStore: Send {
    /// # Errors
    /// Why the keychain could not be read.
    fn get(&self) -> Result<Option<Secret>, String>;
    /// # Errors
    /// Why the keychain could not keep it.
    fn set(&mut self, key: &Secret) -> Result<(), String>;
    /// # Errors
    /// Why the keychain could not delete it.
    fn delete(&mut self) -> Result<(), String>;
}

/// HTTPS to the Claude API, with the key in its header; the client's sends to [`API_HOST`] only.
pub trait Transport: Send + Sync {
    /// A Messages API request.
    ///
    /// # Errors
    /// Why the API was not reached.
    fn post_messages(&self, key: &Secret, body: &str) -> Result<HttpReply, String>;
    /// The Models API's page for `model`, to test a key.
    ///
    /// # Errors
    /// Why the API was not reached.
    fn get_model(&self, key: &Secret, model: &str) -> Result<HttpReply, String>;
}

/// A key store in memory, for tests.
#[derive(Debug, Default)]
pub struct MemoryKeyStore {
    pub key: Option<Secret>,
    /// Every call, for tests: `get`, `set`, `delete`.
    pub calls: Vec<&'static str>,
}

impl KeyStore for MemoryKeyStore {
    fn get(&self) -> Result<Option<Secret>, String> {
        Ok(self.key.clone())
    }

    fn set(&mut self, key: &Secret) -> Result<(), String> {
        self.calls.push("set");
        self.key = Some(key.clone());
        Ok(())
    }

    fn delete(&mut self) -> Result<(), String> {
        self.calls.push("delete");
        self.key = None;
        Ok(())
    }
}

/// How the last test of a key went.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Tested {
    #[default]
    Untested,
    Testing,
    Works,
    /// Anthropic refused it, and the window's sentence.
    Refused(String),
    /// The test could not tell, and why.
    Failed(String),
}

/// What the Connect Claude window shows of the key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyView {
    /// The key pasted or kept, as dots and its last four characters.
    pub shown: Option<String>,
    /// A key was pasted and not saved yet.
    pub pasted: bool,
    /// A key is kept in the keychain.
    pub kept: bool,
    pub tested: Tested,
    /// What went wrong with the keychain or the paste, when something did.
    pub problem: Option<String>,
}

enum Job {
    Ask(Outgoing, Secret),
    Test(u64, Secret, Model),
}

enum Back {
    /// An answer, and whether it was a request sent (not one refused for want of a key).
    Answer(Delivery, bool),
    Tested(u64, Tested),
}

/// What a test's answer says.
fn tested(model: Model, r: Result<HttpReply, String>) -> Tested {
    match r {
        Ok(r) if r.status == 200 => Tested::Works,
        Ok(r) if r.status == 401 => Tested::Refused("Anthropic refused this key.".into()),
        Ok(r) if r.status == 403 => {
            Tested::Refused("This key isn't allowed to use the Claude API.".into())
        }
        Ok(r) if r.status == 404 => Tested::Refused(format!(
            "This key's organization can't use {}.",
            model.name()
        )),
        Ok(r) if r.status == 429 || r.status == 529 => {
            Tested::Failed("Anthropic is busy. Try again in a moment.".into())
        }
        Ok(r) => Tested::Failed(format!("Anthropic answered {} to the test.", r.status)),
        Err(e) => Tested::Failed(format!("The test could not reach Anthropic: {e}")),
    }
}

fn run(transport: &dyn Transport, job: Job) -> Back {
    match job {
        Job::Ask(out, key) => Back::Answer(
            Delivery {
                feature: out.feature,
                id: out.id,
                reply: transport.post_messages(&key, &out.body),
            },
            true,
        ),
        Job::Test(n, key, model) => {
            Back::Tested(n, tested(model, transport.get_model(&key, model.id())))
        }
    }
}

/// The key and the requests that use it.
pub struct Courier {
    store: Box<dyn KeyStore>,
    transport: Arc<dyn Transport>,
    kept: Option<Secret>,
    pasted: Option<Secret>,
    tested: Tested,
    /// The test whose answer counts.
    test_no: u64,
    /// Moves on each time the kept key changes.
    version: u64,
    problem: Option<String>,
    /// Requests and tests run here at once, for tests; else on the courier's thread.
    direct: bool,
    jobs: Option<Sender<Job>>,
    back: Option<Receiver<Back>>,
    ready: Vec<Back>,
    /// Requests out, for the window.
    pub out: usize,
}

impl std::fmt::Debug for Courier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Courier")
            .field("kept", &self.kept.is_some())
            .field("pasted", &self.pasted.is_some())
            .field("tested", &self.tested)
            .finish_non_exhaustive()
    }
}

impl Courier {
    /// The courier over `store` and `transport`, sending on a thread of its own.
    #[must_use]
    pub fn new(store: Box<dyn KeyStore>, transport: Arc<dyn Transport>) -> Self {
        let mut c = Self {
            kept: None,
            pasted: None,
            tested: Tested::Untested,
            test_no: 0,
            version: 1,
            problem: None,
            direct: false,
            jobs: None,
            back: None,
            ready: Vec::new(),
            out: 0,
            store,
            transport,
        };
        match c.store.get() {
            Ok(k) => c.kept = k,
            Err(e) => c.problem = Some(e),
        }
        c
    }

    /// The courier sending on the caller's thread, each answer ready at the next poll.
    #[must_use]
    pub fn direct(store: Box<dyn KeyStore>, transport: Arc<dyn Transport>) -> Self {
        let mut c = Self::new(store, transport);
        c.direct = true;
        c
    }

    fn submit(&mut self, job: Job) {
        if self.direct {
            let b = run(&*self.transport, job);
            self.ready.push(b);
            return;
        }
        if self.jobs.is_none() {
            let (tx, rx) = channel::<Job>();
            let (btx, brx) = channel::<Back>();
            let transport = Arc::clone(&self.transport);
            let spawned = std::thread::Builder::new()
                .name("claude".into())
                .spawn(move || {
                    for job in rx {
                        if btx.send(run(&*transport, job)).is_err() {
                            break;
                        }
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!("the Claude requests' thread did not start: {e}");
                return;
            }
            self.jobs = Some(tx);
            self.back = Some(brx);
        }
        if let Some(tx) = &self.jobs {
            let _ = tx.send(job);
        }
    }

    /// Send `out` with the kept key; with none, its answer says so.
    pub fn send(&mut self, out: Outgoing) {
        let Some(key) = self.kept.clone() else {
            self.ready.push(Back::Answer(
                Delivery {
                    feature: out.feature,
                    id: out.id,
                    reply: Err("No Claude key is connected.".into()),
                },
                false,
            ));
            return;
        };
        self.out += 1;
        self.submit(Job::Ask(out, key));
    }

    /// The answers since the last poll.
    pub fn poll(&mut self) -> Vec<Delivery> {
        let mut got = std::mem::take(&mut self.ready);
        if let Some(rx) = &self.back {
            got.extend(rx.try_iter());
        }
        let mut out = Vec::new();
        for b in got {
            match b {
                Back::Answer(d, sent) => {
                    if sent {
                        self.out = self.out.saturating_sub(1);
                    }
                    out.push(d);
                }
                Back::Tested(n, t) if n == self.test_no => self.tested = t,
                Back::Tested(..) => {}
            }
        }
        out
    }

    /// The key as the bridge knows it.
    #[must_use]
    pub const fn key_state(&self) -> KeyState {
        if self.kept.is_some() {
            KeyState::Kept
        } else {
            KeyState::Missing
        }
    }

    /// Moves on each time the kept key changes.
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// `text` pasted as the key to test and save.
    ///
    /// # Errors
    /// The window's sentence when it doesn't read as a key.
    pub fn paste(&mut self, text: &str) -> Result<(), String> {
        if !looks_like_key(text) {
            let why =
                "That doesn't look like a Claude API key. Keys start with sk-ant-.".to_owned();
            self.problem = Some(why.clone());
            return Err(why);
        }
        self.pasted = Some(Secret::new(text.trim()));
        self.tested = Tested::Untested;
        self.problem = None;
        self.test_no += 1;
        Ok(())
    }

    /// Test the pasted key, else the kept one, on `model`.
    pub fn test(&mut self, model: Model) {
        let Some(key) = self.pasted.clone().or_else(|| self.kept.clone()) else {
            self.tested = Tested::Failed("Paste a key first.".into());
            return;
        };
        self.test_no += 1;
        self.tested = Tested::Testing;
        let n = self.test_no;
        self.submit(Job::Test(n, key, model));
    }

    /// Keep the pasted key in the keychain in place of any kept before.
    ///
    /// # Errors
    /// The keychain's refusal, or that nothing was pasted.
    pub fn save(&mut self) -> Result<(), String> {
        let Some(key) = self.pasted.take() else {
            return Ok(());
        };
        if let Err(e) = self.store.set(&key) {
            self.problem = Some(e.clone());
            self.pasted = Some(key);
            return Err(e);
        }
        self.kept = Some(key);
        self.version += 1;
        self.problem = None;
        Ok(())
    }

    /// Forget the pasted key and delete the kept one from the keychain.
    ///
    /// # Errors
    /// The keychain's refusal.
    pub fn remove(&mut self) -> Result<(), String> {
        self.pasted = None;
        self.tested = Tested::Untested;
        self.test_no += 1;
        if let Err(e) = self.store.delete() {
            self.problem = Some(e.clone());
            return Err(e);
        }
        if self.kept.take().is_some() {
            self.version += 1;
        }
        self.problem = None;
        Ok(())
    }

    /// Forget a pasted key not saved (the window closed).
    pub fn forget_pasted(&mut self) {
        if self.pasted.take().is_some() {
            self.tested = Tested::Untested;
            self.test_no += 1;
        }
    }

    #[must_use]
    pub fn view(&self) -> KeyView {
        let shown = self
            .pasted
            .as_ref()
            .or(self.kept.as_ref())
            .map(Secret::hint);
        KeyView {
            shown,
            pasted: self.pasted.is_some(),
            kept: self.kept.is_some(),
            tested: self.tested.clone(),
            problem: self.problem.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use pyreal_plugin_api::BotFeature;

    use super::*;

    const KEY: &str = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789Q7fA";

    /// Every call made, as `(what, key, body or model)`, and the answer to give.
    #[derive(Default)]
    struct Recorder {
        calls: Mutex<Vec<(String, String, String)>>,
        status: u16,
        wait_ms: u64,
    }

    impl Transport for Recorder {
        fn post_messages(&self, key: &Secret, body: &str) -> Result<HttpReply, String> {
            std::thread::sleep(std::time::Duration::from_millis(self.wait_ms));
            self.calls
                .lock()
                .unwrap()
                .push(("messages".into(), key.expose().into(), body.into()));
            Ok(HttpReply {
                status: self.status,
                retry_after: None,
                body: "{}".into(),
            })
        }

        fn get_model(&self, key: &Secret, model: &str) -> Result<HttpReply, String> {
            self.calls
                .lock()
                .unwrap()
                .push(("model".into(), key.expose().into(), model.into()));
            Ok(HttpReply {
                status: self.status,
                retry_after: None,
                body: "{}".into(),
            })
        }
    }

    fn out(id: u64) -> Outgoing {
        Outgoing {
            feature: BotFeature::BuffBotAi,
            id,
            body: "{\"model\":\"claude-haiku-5-5\"}".into(),
        }
    }

    #[test]
    fn a_secret_never_shows_itself_in_debug_or_in_the_window() {
        let s = Secret::new(KEY);
        assert_eq!(format!("{s:?}"), "Secret(hidden)");
        assert_eq!(format!("{:?}", Some(s.clone())), "Some(Secret(hidden))");
        let hint = s.hint();
        assert_eq!(hint, format!("sk-ant-{}Q7fA", "\u{2022}".repeat(16)));
        assert!(!hint.contains("api03"));
        let c = Courier::direct(
            Box::new(MemoryKeyStore {
                key: Some(s),
                calls: Vec::new(),
            }),
            Arc::new(Recorder::default()),
        );
        let shown = format!("{c:?} {:?}", c.view());
        assert!(
            !shown.contains("api03") && !shown.contains("AbCd"),
            "{shown}"
        );
    }

    #[test]
    fn only_text_that_reads_as_a_claude_key_is_pasted() {
        assert!(looks_like_key(KEY));
        assert!(looks_like_key(&format!("  {KEY}\n")));
        for bad in [
            "",
            "hello",
            "sk-ant-short",
            "sk-proj-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789AbCdEfGh",
            &format!("{KEY} extra"),
            &format!("{KEY}\u{200B}"),
            &format!("sk-ant-{}", "a".repeat(300)),
            "https://evil.example/sk-ant-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
        ] {
            assert!(!looks_like_key(bad), "{bad:?}");
        }
        let mut c = Courier::direct(
            Box::new(MemoryKeyStore::default()),
            Arc::new(Recorder::default()),
        );
        assert!(c.paste("my password").is_err());
        assert!(c
            .view()
            .problem
            .is_some_and(|p| p.contains("doesn't look like a Claude API key")));
        assert!(c.view().shown.is_none());
    }

    #[test]
    fn a_key_is_pasted_tested_kept_and_removed_through_the_store_and_sent_only_with_requests() {
        let t = Arc::new(Recorder {
            status: 200,
            ..Recorder::default()
        });
        let mut c = Courier::direct(Box::new(MemoryKeyStore::default()), t.clone());
        assert_eq!(c.key_state(), KeyState::Missing);
        let v0 = c.version();
        // No key: the request is answered so, and nothing is sent.
        c.send(out(1));
        let d = c.poll();
        assert_eq!(d[0].reply, Err("No Claude key is connected.".into()));
        assert!(t.calls.lock().unwrap().is_empty());
        c.paste(KEY).expect("a key");
        assert!(c.view().pasted && !c.view().kept);
        assert_eq!(c.key_state(), KeyState::Missing, "pasted is not kept");
        c.test(Model::Haiku);
        let _ = c.poll();
        assert_eq!(c.view().tested, Tested::Works);
        assert_eq!(
            t.calls.lock().unwrap()[0],
            ("model".into(), KEY.into(), "claude-haiku-5-5".into())
        );
        c.save().expect("kept");
        assert_eq!(c.key_state(), KeyState::Kept);
        assert!(c.version() > v0);
        c.send(out(2));
        let d = c.poll();
        assert_eq!(d[0].id, 2);
        assert_eq!(d[0].reply.as_ref().map(|r| r.status), Ok(200));
        assert_eq!(t.calls.lock().unwrap()[1].1, KEY);
        let v1 = c.version();
        c.remove().expect("removed");
        assert_eq!(c.key_state(), KeyState::Missing);
        assert!(c.version() > v1);
        assert!(c.view().shown.is_none());
    }

    #[test]
    fn a_test_says_why_a_key_is_refused_and_an_older_tests_answer_is_not_shown() {
        for (status, want) in [
            (401, Tested::Refused("Anthropic refused this key.".into())),
            (
                403,
                Tested::Refused("This key isn't allowed to use the Claude API.".into()),
            ),
            (
                404,
                Tested::Refused("This key's organization can't use Claude Sonnet 5.5.".into()),
            ),
            (
                529,
                Tested::Failed("Anthropic is busy. Try again in a moment.".into()),
            ),
            (
                500,
                Tested::Failed("Anthropic answered 500 to the test.".into()),
            ),
        ] {
            let mut c = Courier::direct(
                Box::new(MemoryKeyStore::default()),
                Arc::new(Recorder {
                    status,
                    ..Recorder::default()
                }),
            );
            c.paste(KEY).expect("a key");
            c.test(Model::Sonnet);
            let _ = c.poll();
            assert_eq!(c.view().tested, want, "{status}");
        }
        // A test then a new paste: the first test's answer is not this key's.
        let mut c = Courier::direct(
            Box::new(MemoryKeyStore::default()),
            Arc::new(Recorder {
                status: 200,
                ..Recorder::default()
            }),
        );
        c.paste(KEY).expect("a key");
        c.test(Model::Haiku);
        c.paste(&KEY.replace("Q7fA", "ZZZZ")).expect("another");
        let _ = c.poll();
        assert_eq!(c.view().tested, Tested::Untested);
    }

    #[test]
    fn the_courier_sends_on_its_own_thread_and_the_answers_come_back_at_a_poll() {
        let t = Arc::new(Recorder {
            status: 200,
            wait_ms: 30,
            ..Recorder::default()
        });
        let mut c = Courier::new(
            Box::new(MemoryKeyStore {
                key: Some(Secret::new(KEY)),
                calls: Vec::new(),
            }),
            t.clone(),
        );
        let start = std::time::Instant::now();
        c.send(out(1));
        c.send(out(2));
        assert!(
            start.elapsed() < std::time::Duration::from_millis(25),
            "send never waits"
        );
        assert_eq!(c.out, 2);
        let mut got = Vec::new();
        for _ in 0..200 {
            got.extend(c.poll());
            if got.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(got.iter().map(|d| d.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(c.out, 0);
    }

    #[test]
    fn the_api_is_only_ever_api_anthropic_com() {
        for url in [MESSAGES_URL, MODELS_URL] {
            assert!(url.starts_with(&format!("https://{API_HOST}/")), "{url}");
        }
        assert_eq!(API_VERSION, "2026-10-21");
    }
}
