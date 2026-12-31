//! Chat Translate's rows: its own settings, kept in its file for the PC, the buttons beside them
//! and the line that says how the service stands.

use super::Val;
use crate::ui::panels::translate::channels::Channel;
use crate::ui::panels::translate::languages::LANGUAGES;
use crate::ui::panels::translate::provider::Provider;
use crate::ui::panels::translate::{settings, Translate};

/// The languages an incoming message can be in, Auto-detect first.
pub(super) const SOURCES: [&str; LANGUAGES.len()] = {
    let mut names = [""; LANGUAGES.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = LANGUAGES[i].1;
        i += 1;
    }
    names
};

/// The languages to translate into: [`SOURCES`] without Auto-detect.
pub(super) const TARGETS: [&str; LANGUAGES.len() - 1] = {
    let mut names = [""; LANGUAGES.len() - 1];
    let mut i = 0;
    while i < names.len() {
        names[i] = LANGUAGES[i + 1].1;
        i += 1;
    }
    names
};

pub(super) const SERVICES: [&str; Provider::ALL.len()] = {
    let mut names = [""; Provider::ALL.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = Provider::ALL[i].name();
        i += 1;
    }
    names
};

pub(super) const CHANNELS: [&str; Channel::ALL.len()] = {
    let mut names = [""; Channel::ALL.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = Channel::ALL[i].name();
        i += 1;
    }
    names
};

/// The longest bypass prefix, in characters.
const PREFIX_MAX: usize = 4;

/// Which of Chat Translate's settings a row sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslateField {
    On,
    Incoming,
    Outgoing,
    SkipOwn,
    EchoIncoming,
    EchoOutgoing,
    OriginalOnError,
    Prefix,
    Receive,
    Source,
    DefaultSend,
    Listen,
    Send,
    Service,
    /// The API key, in the computer's secret store: never read back into the row.
    Key,
    Address,
    Interval,
    /// The message Test translates, for this session.
    TestMessage,
}

/// The names of the channels in `mask`, with commas between.
fn channel_words(mask: u32) -> String {
    let on = Channel::ALL.iter().filter(|c| mask & c.bit() != 0);
    on.map(|c| c.name()).collect::<Vec<_>>().join(",")
}

fn channel_mask(words: &str) -> u32 {
    let named = words.split(',').filter_map(Channel::parse);
    named.fold(0, |m, c| m | c.bit())
}

/// The place in [`SOURCES`] of the language `code`.
fn place(code: &str) -> usize {
    LANGUAGES.iter().position(|(c, _)| *c == code).unwrap_or(0)
}

impl TranslateField {
    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::On => "Chat Translate: its switch",
            Self::Incoming => "Chat Translate: incoming messages",
            Self::Outgoing => "Chat Translate: outgoing messages",
            Self::SkipOwn => "Chat Translate: the player's own messages",
            Self::EchoIncoming => "Chat Translate: translations in chat",
            Self::EchoOutgoing => "Chat Translate: the original of what was sent",
            Self::OriginalOnError => "Chat Translate: what is sent after a failure",
            Self::Prefix => "Chat Translate: the bypass prefix",
            Self::Receive => "Chat Translate: the receive language",
            Self::Source => "Chat Translate: the incoming language",
            Self::DefaultSend => "Chat Translate: the send language at login",
            Self::Listen => "Chat Translate: the channels listened to",
            Self::Send => "Chat Translate: the channels sent on",
            Self::Service => "Chat Translate: the service",
            Self::Key => "Chat Translate: the API key, in the computer's secret store",
            Self::Address => "Chat Translate: the service's address",
            Self::Interval => "Chat Translate: the least time between requests",
            Self::TestMessage => "Chat Translate: the test message, for this session",
        }
    }

    pub(super) fn read(self, t: &Translate) -> Val {
        let s = &t.settings;
        match self {
            Self::On => Val::Bool(s.enabled),
            Self::Incoming => Val::Bool(s.inbound),
            Self::Outgoing => Val::Bool(s.outbound),
            Self::SkipOwn => Val::Bool(s.skip_own),
            Self::EchoIncoming => Val::Bool(s.echo_inbound),
            Self::EchoOutgoing => Val::Bool(s.echo_outbound),
            Self::OriginalOnError => Val::Bool(s.original_on_error),
            Self::Prefix => Val::Text(s.raw_prefix.clone()),
            Self::Receive => Val::Pick(place(&s.receive).saturating_sub(1)),
            Self::Source => Val::Pick(place(&s.inbound_source)),
            Self::DefaultSend => Val::Pick(place(&s.default_send).saturating_sub(1)),
            Self::Listen => Val::Text(channel_words(s.listen)),
            Self::Send => Val::Text(channel_words(s.send)),
            Self::Service => {
                let at = Provider::ALL.iter().position(|p| *p == s.provider);
                Val::Pick(at.unwrap_or(0))
            }
            Self::Key => Val::Text(String::new()),
            Self::Address => Val::Text(s.url.clone()),
            Self::Interval => Val::Num(f64::from(s.min_interval_ms)),
            Self::TestMessage => Val::Text(t.test.clone()),
        }
    }

    pub(super) fn write(self, t: &mut Translate, val: &Val) {
        let on = matches!(val, Val::Bool(true));
        let text = match val {
            Val::Text(t) => t.trim(),
            _ => "",
        };
        let pick = match val {
            Val::Pick(i) => *i,
            _ => 0,
        };
        let language = |i: usize| LANGUAGES.get(i).map(|(code, _)| (*code).to_owned());
        match self {
            Self::TestMessage => {
                text.clone_into(&mut t.test);
                return;
            }
            Self::Key if text.is_empty() => return,
            _ => {}
        }
        t.change(|s| match self {
            Self::On => {
                s.enabled = on;
                // Turning it on reads a key that could not be read before again.
                s.key_problem.clear();
            }
            Self::Incoming => s.inbound = on,
            Self::Outgoing => s.outbound = on,
            Self::SkipOwn => s.skip_own = on,
            Self::EchoIncoming => s.echo_inbound = on,
            Self::EchoOutgoing => s.echo_outbound = on,
            Self::OriginalOnError => s.original_on_error = on,
            Self::Prefix => s.raw_prefix = text.chars().take(PREFIX_MAX).collect(),
            Self::Receive => s.receive = language(pick + 1).unwrap_or_default(),
            Self::Source => s.inbound_source = language(pick).unwrap_or_default(),
            Self::DefaultSend => s.default_send = language(pick + 1).unwrap_or_default(),
            Self::Listen => s.listen = channel_mask(text),
            Self::Send => s.send = channel_mask(text),
            Self::Service => s.provider = Provider::ALL.get(pick).copied().unwrap_or_default(),
            Self::Key => text.clone_into(&mut s.key),
            Self::Address => text.clone_into(&mut s.url),
            Self::Interval => {
                if let Val::Num(n) = val {
                    s.min_interval_ms = super::bind::whole(*n);
                }
            }
            Self::TestMessage => {}
        });
    }
}

/// What a button of Chat Translate's does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslatePress {
    DefaultChannels,
    ClearKey,
    Test,
}

impl TranslatePress {
    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::DefaultChannels => "sets Chat Translate's channels to the public ones",
            Self::ClearKey => "removes Chat Translate's saved API key",
            Self::Test => "translates the test message",
        }
    }

    /// Why it can't be pressed now.
    pub(super) fn held(self, t: &Translate) -> Option<String> {
        let s = &t.settings;
        match self {
            Self::ClearKey if s.key.is_empty() && !s.key_kept => {
                Some("No API key is saved.".to_owned())
            }
            Self::Test => s.why_not().or_else(|| {
                t.test
                    .is_empty()
                    .then(|| "Enter a test message first.".to_owned())
            }),
            _ => None,
        }
    }

    pub(super) fn run(self, t: &mut Translate) {
        match self {
            Self::DefaultChannels => t.change(|s| {
                s.listen = settings::default_listen();
                s.send = settings::default_send();
            }),
            Self::ClearKey => t.clear_key(),
            Self::Test => t.run_test(),
        }
    }
}

/// What the live line `id` says now; a new line starts a paragraph.
pub(super) fn line(t: &Translate, id: &str) -> String {
    let s = &t.settings;
    match id {
        "translation/chat-translate/status" => s.why_not().unwrap_or_default(),
        "service/translation-service/status" => {
            let key = if s.key_kept || !s.key.is_empty() {
                "Your API key is saved in this computer's password store."
            } else {
                "No API key is saved."
            };
            let to = s.provider.name();
            let mut says = format!("{key} While Translate Chat is on, messages go to {to}.");
            if !s.key_problem.is_empty() {
                says.push_str(&format!("\n{}", s.key_problem));
            } else if !t.engine.last_error.is_empty() {
                says.push_str(&format!("\nLast error: {}", t.engine.last_error));
            }
            says
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_list_reads_back_as_its_mask() {
        for mask in [0, settings::default_listen(), settings::default_send()] {
            assert_eq!(channel_mask(&channel_words(mask)), mask);
        }
        let all = Channel::ALL.iter().fold(0, |m, c| m | c.bit());
        assert_eq!(channel_mask(&CHANNELS.join(",")), all);
        assert_eq!((SOURCES[0], TARGETS[0]), ("Auto-detect", "English"));
    }
}
