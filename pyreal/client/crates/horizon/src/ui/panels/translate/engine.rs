//! The translator (RynthAi's `ChatTranslator`). Chat received on the channels listened to is
//! translated into the receive language and shown as `[Translate] [Channel] Name (es): words`;
//! lines typed on the channels sent on are held, translated into the send language and said
//! with their command ("/f ", "/t Bob, "). One request at a time, spaced by the settings' least
//! interval; nothing at all while [`Settings::ready`] is false.

use std::collections::{BTreeMap, VecDeque};

use pyreal_client_contract::chat::interface::window;
use pyreal_client_contract::UiRequest;

use super::channels::{self, Channel};
use super::languages::{self, AUTO};
use super::provider;
use super::settings::Settings;

/// What starts every line the translator writes, so its own lines are never translated again.
pub const ECHO: &str = "[Translate]";

const MAX_INBOUND: usize = 40;
const DEDUP_SECONDS: f64 = 5.0;
const ERROR_CHAT_EVERY: f64 = 30.0;
const MAX_LOG: usize = 200;
const SPELLCASTING: u32 = 0x11;
const SYSTEM: u32 = 0x01;

/// A request for the client to send, and its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub id: u64,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub id: u64,
    /// The status and the body, or why no answer came.
    pub result: Result<(u16, String), String>,
}

/// Which way a log line went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    In,
    Out,
    Test,
}

/// One line of the window's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// When, in seconds since 1970.
    pub at: u64,
    pub direction: Direction,
    pub channel: Option<Channel>,
    pub speaker: String,
    pub original: String,
    pub translated: String,
    pub from: String,
    pub to: String,
    pub error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Inbound,
    Outbound,
    Test,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Job {
    kind: Kind,
    channel: Option<Channel>,
    speaker: String,
    text: String,
    source: String,
    target: String,
    prefix: String,
}

/// The translator's queues, its request out and its log.
#[derive(Debug, Default)]
pub struct Engine {
    inbound: VecDeque<Job>,
    outbound: VecDeque<Job>,
    recent: BTreeMap<String, f64>,
    flying: Option<(u64, Job)>,
    next_id: u64,
    last_start: Option<f64>,
    last_error_chat: Option<f64>,
    /// The requests for the client to send.
    pub outbox: Vec<Call>,
    /// The lines to show and to say this frame.
    pub said: Vec<UiRequest>,
    pub log: Vec<Entry>,
    pub last_error: String,
    pub translated: u32,
    /// Characters sent to the service this session, which most plans bill by.
    pub chars_sent: u64,
    /// The send language for this session.
    pub send_language: String,
}

/// A chat line split into its channel, speaker and words, and whether it is the player's own.
#[must_use]
pub fn parse_inbound(raw: &str, chat_type: u32) -> Option<(Channel, String, String, bool)> {
    let mut t = channels::strip_links(raw).trim().to_owned();
    if t.len() < 6 || !t.contains('"') {
        return None;
    }
    let mut hint = None;
    if let Some(rest) = t.strip_prefix('[') {
        if let Some((name, after)) = rest.split_once(']') {
            if let Some(c) = Channel::parse(name) {
                hint = Some(c);
                t = after.trim_start().to_owned();
            }
        }
    }
    let quote = t.find('"')?;
    let end = t.rfind('"').filter(|e| *e > quote)?;
    if !t[end + 1..].trim().is_empty() {
        return None;
    }
    let (head, message) = (&t[..quote], t[quote + 1..end].to_owned());
    let words: Vec<&str> = head.split_whitespace().collect();
    let verb = words.iter().position(|w| {
        matches!(
            w.trim_end_matches(',').to_lowercase().as_str(),
            "says" | "tells" | "say" | "tell"
        )
    })?;
    let own = verb == 1 && words[0] == "You";
    let speaker = if own {
        "You".to_owned()
    } else {
        words[..verb].join(" ").trim_start_matches('+').to_owned()
    };
    if speaker.is_empty() || speaker.len() > 40 {
        return None;
    }
    let mid = words[verb + 1..].join(" ").to_lowercase();
    let tells_you = words[verb].starts_with("tell") && mid.starts_with("you");
    let named = mid
        .split_once("on the ")
        .and_then(|(_, r)| r.split_once(" channel"))
        .and_then(|(c, _)| Channel::parse(c));
    let from_words = || {
        [
            ("covassal", Channel::Covassals),
            ("vassal", Channel::Vassals),
            ("patron", Channel::Patron),
            ("monarch", Channel::Monarch),
            ("fellowship", Channel::Fellowship),
            ("allegiance", Channel::Allegiance),
        ]
        .iter()
        .find(|(w, _)| mid.contains(w))
        .map(|(_, c)| *c)
    };
    let channel = hint
        .or(named)
        .or(tells_you.then_some(Channel::Tell))
        .or_else(|| Channel::of_chat_type(chat_type))
        .or_else(from_words)?;
    (!message.trim().is_empty()).then_some((channel, speaker, message, own))
}

impl Engine {
    /// A new session: the send language back to the default, the queues empty.
    pub fn reset(&mut self, s: &Settings) {
        let log = std::mem::take(&mut self.log);
        *self = Self {
            send_language: s.default_send.clone(),
            log,
            ..Self::default()
        };
    }

    /// The send language, the default where none is set this session.
    #[must_use]
    pub fn send_language<'a>(&'a self, s: &'a Settings) -> &'a str {
        if self.send_language.is_empty() {
            &s.default_send
        } else {
            &self.send_language
        }
    }

    /// Requests waiting or out.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.inbound.len() + self.outbound.len() + usize::from(self.flying.is_some())
    }

    /// A chat line received.
    pub fn hear(&mut self, s: &Settings, raw: &str, chat_type: u32, me: &str, now: f64) {
        if !s.ready() || !s.inbound || chat_type == SPELLCASTING || raw.starts_with(ECHO) {
            return;
        }
        let Some((channel, speaker, msg, own)) = parse_inbound(raw, chat_type) else {
            return;
        };
        let mine = own || speaker.eq_ignore_ascii_case(me.trim_start_matches('+'));
        if !s.listens(channel) || (mine && s.skip_own) {
            return;
        }
        let msg = channels::decode(&msg).trim().to_owned();
        if msg.is_empty() {
            return;
        }
        let key = format!("{channel:?}|{speaker}|{msg}");
        if self
            .recent
            .get(&key)
            .is_some_and(|t| now - t < DEDUP_SECONDS)
        {
            return;
        }
        self.recent.insert(key, now);
        if self.recent.len() > 256 {
            self.recent.retain(|_, t| now - *t < DEDUP_SECONDS);
        }
        while self.inbound.len() >= MAX_INBOUND {
            self.inbound.pop_front();
        }
        self.inbound.push_back(Job {
            kind: Kind::Inbound,
            channel: Some(channel),
            speaker,
            text: msg,
            source: s.inbound_source.clone(),
            target: s.receive.clone(),
            prefix: String::new(),
        });
    }

    /// Whether a typed line is held for translating ([`Self::typed`]).
    #[must_use]
    pub fn takes_typed(s: &Settings) -> bool {
        s.ready() && s.outbound
    }

    /// A line the player typed, held: translated and said, or said as it was.
    pub fn typed(&mut self, s: &Settings, line: &str, focus: u32, wall: u64) {
        let say_as_typed = |e: &mut Self| {
            e.said.push(UiRequest::ChatLine {
                text: line.to_owned(),
                window: window::MAIN,
            });
        };
        let Some(o) = channels::outbound(line, focus).filter(|_| Self::takes_typed(s)) else {
            say_as_typed(self);
            return;
        };
        let body = o.body.trim();
        if !s.sends(o.channel) || body.is_empty() {
            say_as_typed(self);
            return;
        }
        if !s.raw_prefix.is_empty() {
            if let Some(raw) = body.strip_prefix(s.raw_prefix.as_str()) {
                let raw = raw.trim_start();
                if !raw.is_empty() {
                    self.send(&o.prefix, raw);
                    self.add_log(Entry {
                        at: wall,
                        direction: Direction::Out,
                        channel: Some(o.channel),
                        speaker: String::new(),
                        original: raw.to_owned(),
                        translated: raw.to_owned(),
                        from: String::new(),
                        to: String::new(),
                        error: "original sent without translation".into(),
                    });
                }
                return;
            }
        }
        let target = self.send_language(s).to_owned();
        if languages::base(&target) == languages::base(&s.receive) {
            say_as_typed(self);
            return;
        }
        self.outbound.push_back(Job {
            kind: Kind::Outbound,
            channel: Some(o.channel),
            speaker: String::new(),
            text: body.to_owned(),
            source: AUTO.into(),
            target,
            prefix: o.prefix,
        });
    }

    /// The window's Compose box: translated into the send language and said on `channel`.
    pub fn compose(&mut self, s: &Settings, channel: Channel, tell: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() || !s.ready() {
            return;
        }
        let prefix = channel.send_prefix(tell);
        let target = self.send_language(s).to_owned();
        if languages::base(&target) == languages::base(&s.receive) {
            self.send(&prefix, text);
            return;
        }
        self.outbound.push_back(Job {
            kind: Kind::Outbound,
            channel: Some(channel),
            speaker: String::new(),
            text: text.to_owned(),
            source: AUTO.into(),
            target,
            prefix,
        });
    }

    /// Translate `text` into `target` (the send language when `None`) without saying it.
    pub fn test(&mut self, s: &Settings, text: &str, target: Option<&str>) {
        let text = text.trim();
        if text.is_empty() || !s.ready() {
            return;
        }
        let target = target.map_or_else(|| self.send_language(s).to_owned(), str::to_owned);
        self.outbound.push_back(Job {
            kind: Kind::Test,
            channel: None,
            speaker: String::new(),
            text: text.to_owned(),
            source: AUTO.into(),
            target,
            prefix: String::new(),
        });
    }

    /// Start the next request, when none is out and the least interval has passed.
    pub fn step(&mut self, s: &Settings, now: f64, wall: u64) {
        if !s.ready() {
            // Turned off: what waits is dropped, and a line typed meanwhile said as it was.
            self.inbound.clear();
            for j in std::mem::take(&mut self.outbound) {
                if j.kind == Kind::Outbound {
                    self.send(&j.prefix, &j.text);
                }
            }
            return;
        }
        if self.flying.is_some()
            || self
                .last_start
                .is_some_and(|t| now - t < f64::from(s.min_interval_ms) / 1000.0)
        {
            return;
        }
        let Some(job) = self
            .outbound
            .pop_front()
            .or_else(|| self.inbound.pop_front())
        else {
            return;
        };
        match provider::request(
            s.provider,
            &s.key,
            &s.url,
            &job.text,
            &job.source,
            &job.target,
        ) {
            Ok(r) => {
                self.last_start = Some(now);
                self.next_id += 1;
                self.chars_sent += job.text.chars().count() as u64;
                self.outbox.push(Call {
                    id: self.next_id,
                    url: r.url,
                    headers: r.headers,
                    body: r.body,
                });
                self.flying = Some((self.next_id, job));
            }
            Err(e) => self.apply(s, &job, Err(e), wall, now),
        }
    }

    /// The client's answer to a request.
    pub fn answer(&mut self, s: &Settings, a: Answer, wall: u64, now: f64) {
        let Some((id, job)) = self.flying.take() else {
            return;
        };
        if id != a.id {
            self.flying = Some((id, job));
            return;
        }
        let got = a
            .result
            .and_then(|(status, body)| provider::answer(s.provider, status, &body, &job.source));
        self.apply(s, &job, got, wall, now);
    }

    fn apply(
        &mut self,
        s: &Settings,
        job: &Job,
        got: Result<provider::Translated, String>,
        wall: u64,
        now: f64,
    ) {
        match &got {
            Ok(_) => self.last_error.clear(),
            Err(e) => {
                tracing::info!("Chat Translate: {:?} failed: {e}", job.kind);
                self.last_error.clone_from(e);
            }
        }
        let entry = |translated: &str, from: &str, error: &str| Entry {
            at: wall,
            direction: match job.kind {
                Kind::Inbound => Direction::In,
                Kind::Outbound => Direction::Out,
                Kind::Test => Direction::Test,
            },
            channel: job.channel,
            speaker: job.speaker.clone(),
            original: job.text.clone(),
            translated: translated.to_owned(),
            from: from.to_owned(),
            to: job.target.clone(),
            error: error.to_owned(),
        };
        match job.kind {
            Kind::Inbound => match got {
                Err(e) => {
                    self.add_log(entry("", &job.source, &e));
                    if self
                        .last_error_chat
                        .is_none_or(|t| now - t >= ERROR_CHAT_EVERY)
                    {
                        self.last_error_chat = Some(now);
                        self.echo(&format!("{ECHO} Translation failed: {e}"), SYSTEM);
                    }
                }
                Ok(t) => {
                    let text = t.text.trim();
                    // Already in the receive language, or nothing changed: nothing to show.
                    if languages::base(&t.detected) == languages::base(&job.target)
                        || text.is_empty()
                        || text.eq_ignore_ascii_case(&job.text)
                    {
                        return;
                    }
                    self.translated += 1;
                    self.add_log(entry(text, &t.detected, ""));
                    if let (true, Some(c)) = (s.echo_inbound, job.channel) {
                        let from = if t.detected.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", t.detected)
                        };
                        let line = format!("{ECHO} [{}] {}{from}: {text}", c.name(), job.speaker);
                        self.echo(&line, c.chat_type());
                    }
                }
            },
            Kind::Outbound => {
                let (body, error) = match &got {
                    Ok(t) if !t.text.trim().is_empty() => (t.text.trim().to_owned(), String::new()),
                    other => {
                        let why = other
                            .as_ref()
                            .err()
                            .cloned()
                            .unwrap_or_else(|| "the translation was empty".into());
                        if !s.original_on_error {
                            self.echo(
                                &format!(
                                    "{ECHO} Translation failed ({}). The message was not sent.",
                                    why.trim_end_matches('.')
                                ),
                                SYSTEM,
                            );
                            self.add_log(entry("", "", &why));
                            return;
                        }
                        self.echo(
                            &format!(
                                "{ECHO} Translation failed ({}). The original message was sent.",
                                why.trim_end_matches('.')
                            ),
                            SYSTEM,
                        );
                        (job.text.clone(), why)
                    }
                };
                let sent = self.send(&job.prefix, &body);
                let detected = got.as_ref().map(|t| t.detected.clone()).unwrap_or_default();
                self.add_log(entry(&sent, &detected, &error));
                if error.is_empty() {
                    self.translated += 1;
                    if let (true, Some(c)) = (s.echo_outbound, job.channel) {
                        let line = format!(
                            "{ECHO} [{} to {}] Original message: {}",
                            c.name(),
                            job.target,
                            job.text
                        );
                        self.echo(&line, c.chat_type());
                    }
                }
            }
            Kind::Test => match &got {
                Ok(t) => {
                    self.add_log(entry(&t.text, &t.detected, ""));
                    let from = if t.detected.is_empty() {
                        "?"
                    } else {
                        t.detected.as_str()
                    };
                    self.echo(
                        &format!(
                            "{ECHO} Translation test ({from} to {}): {}",
                            job.target, t.text
                        ),
                        SYSTEM,
                    );
                }
                Err(e) => {
                    self.add_log(entry("", "", e));
                    self.echo(
                        &format!(
                            "{ECHO} Translation test failed ({}).",
                            e.trim_end_matches('.')
                        ),
                        SYSTEM,
                    );
                }
            },
        }
    }

    /// Say `prefix` and `body`, past Latin-1 as escapes; the words as said.
    fn send(&mut self, prefix: &str, body: &str) -> String {
        let encoded = channels::encode(body);
        if !encoded.is_empty() {
            self.said.push(UiRequest::ChatLineOnBehalf {
                text: format!("{prefix}{encoded}"),
                window: window::MAIN,
            });
        }
        encoded
    }

    fn echo(&mut self, text: &str, chat_type: u32) {
        self.said.push(UiRequest::DisplayChatText {
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
            channel: chat_type,
            text: text.to_owned(),
        });
    }

    fn add_log(&mut self, e: Entry) {
        self.log.push(e);
        if self.log.len() > MAX_LOG {
            let extra = self.log.len() - MAX_LOG;
            self.log.drain(..extra);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings at first, with tells heard and the fellowship's lines sent on.
    fn private_too() -> Settings {
        let mut s = Settings::default();
        s.listen |= Channel::Tell.bit();
        s.send |= Channel::Fellowship.bit();
        s
    }

    fn ready() -> Settings {
        Settings {
            enabled: true,
            key: "mine".into(),
            outbound: true,
            ..private_too()
        }
    }

    fn google(text: &str, from: &str) -> Result<(u16, String), String> {
        Ok((
            200,
            serde_json::json!({"data":{"translations":[{"translatedText":text,"detectedSourceLanguage":from}]}})
                .to_string(),
        ))
    }

    #[test]
    fn chat_lines_are_read_for_their_channel_speaker_and_words() {
        let p = |s: &str, ty| parse_inbound(s, ty);
        assert_eq!(
            p("<Tell:IIDString:5:Bob>Bob<\\Tell> tells you, \"hola\"", 3),
            Some((Channel::Tell, "Bob".into(), "hola".into(), false))
        );
        assert_eq!(
            p("+Ann says on the General channel, \"bonjour\"", 0),
            Some((Channel::General, "Ann".into(), "bonjour".into(), false))
        );
        assert_eq!(p("Cy says, \"hi\"", 2).unwrap().0, Channel::Local);
        assert_eq!(
            p("Dee says to your fellowship, \"hi\"", 0).unwrap().0,
            Channel::Fellowship
        );
        assert!(p("You say, \"hi\"", 2).unwrap().3);
        assert!(p("You have killed a drudge", 0).is_none());
    }

    #[test]
    fn nothing_is_sent_until_it_is_on_with_a_key() {
        let mut e = Engine::default();
        let off = private_too();
        e.hear(&off, "Bob tells you, \"hola\"", 3, "Me", 0.0);
        e.step(&off, 10.0, 0);
        assert!(e.outbox.is_empty() && e.pending() == 0);
        e.typed(&off, "/f hola", 1, 0);
        assert!(matches!(&e.said[..], [UiRequest::ChatLine { text, .. }] if text == "/f hola"));
        let no_key = Settings {
            enabled: true,
            ..private_too()
        };
        e.hear(&no_key, "Bob tells you, \"hola\"", 3, "Me", 0.0);
        e.step(&no_key, 10.0, 0);
        assert!(e.outbox.is_empty());
    }

    #[test]
    fn a_line_heard_is_translated_once_and_shown_in_its_channel() {
        let s = ready();
        let mut e = Engine::default();
        e.reset(&s);
        e.hear(&s, "Bob tells you, \"hola\"", 3, "Me", 0.0);
        e.hear(&s, "Bob tells you, \"hola\"", 3, "Me", 1.0);
        e.hear(&s, "Me tells you, \"mine\"", 3, "Me", 1.0);
        assert_eq!(e.pending(), 1, "the same line twice, and my own, are left");
        e.step(&s, 1.0, 0);
        let call = e.outbox.pop().unwrap();
        assert!(!call.url.contains("mine") && call.body.contains("hola"));
        e.answer(
            &s,
            Answer {
                id: call.id,
                result: google("hello", "es"),
            },
            7,
            1.2,
        );
        assert!(matches!(
            &e.said[..],
            [UiRequest::DisplayChatText { channel: 3, text, .. }] if text == "[Translate] [Tell] Bob (es): hello"
        ));
        assert_eq!(e.log[0].translated, "hello");
        // A line already in the receive language shows nothing.
        e.said.clear();
        e.hear(&s, "Bob tells you, \"hi there\"", 3, "Me", 5.0);
        e.step(&s, 5.0, 0);
        let call = e.outbox.pop().unwrap();
        e.answer(
            &s,
            Answer {
                id: call.id,
                result: google("hi there", "en"),
            },
            7,
            5.1,
        );
        assert!(e.said.is_empty());
    }

    #[test]
    fn a_typed_line_is_held_translated_and_said_with_its_command() {
        let s = ready();
        let mut e = Engine::default();
        e.reset(&s);
        e.typed(&s, "/f good morning", 1, 0);
        assert!(e.said.is_empty(), "held");
        e.step(&s, 1.0, 0);
        let call = e.outbox.pop().unwrap();
        assert!(call.body.contains("\"es\""));
        e.answer(
            &s,
            Answer {
                id: call.id,
                result: google("buenos días", "en"),
            },
            0,
            1.1,
        );
        assert!(
            matches!(&e.said[0], UiRequest::ChatLineOnBehalf { text, .. } if text == "/f buenos días")
        );
        e.said.clear();
        // The untranslated prefix, and a channel not sent on, go out as typed.
        e.typed(&s, "/f \\gg", 1, 0);
        assert!(matches!(&e.said[0], UiRequest::ChatLineOnBehalf { text, .. } if text == "/f gg"));
        e.said.clear();
        e.typed(&s, "/ct wts sword", 1, 0);
        assert!(matches!(&e.said[0], UiRequest::ChatLine { text, .. } if text == "/ct wts sword"));
        // A failed request sends the original.
        e.said.clear();
        e.typed(&s, "/f hi", 1, 0);
        e.step(&s, 5.0, 0);
        let call = e.outbox.pop().unwrap();
        e.answer(
            &s,
            Answer {
                id: call.id,
                result: Err("no network".into()),
            },
            0,
            5.1,
        );
        assert!(e
            .said
            .iter()
            .any(|r| matches!(r, UiRequest::ChatLineOnBehalf { text, .. } if text == "/f hi")));
        assert_eq!(e.last_error, "no network");
    }

    #[test]
    fn requests_are_spaced_by_the_least_interval() {
        let s = ready();
        let mut e = Engine::default();
        e.reset(&s);
        e.hear(&s, "A tells you, \"uno\"", 3, "Me", 0.0);
        e.hear(&s, "B tells you, \"dos\"", 3, "Me", 0.0);
        e.step(&s, 1.0, 0);
        let first = e.outbox.pop().unwrap();
        e.answer(
            &s,
            Answer {
                id: first.id,
                result: google("one", "es"),
            },
            0,
            1.1,
        );
        e.step(&s, 1.2, 0);
        assert!(e.outbox.is_empty(), "too soon");
        e.step(&s, 1.8, 0);
        assert_eq!(e.outbox.len(), 1);
    }
}
