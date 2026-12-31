//! Chat Translate's settings (RynthAi's `TranslateSettings`), shared by every character in
//! `horizon-translate.json` in the settings folder. Off, and with no key, until the player turns
//! it on and gives their own. The key is the host's to keep, in the system's secret store
//! ([`super::KeyAsk`]); the file only says that there is one.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::channels::Channel;
use super::languages::{self, AUTO};
use super::provider::{self, Provider};

pub const FILE: &str = "horizon-translate.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Nothing is translated or sent while it is off.
    pub enabled: bool,
    pub provider: Provider,
    /// The player's own key, never written to the file.
    #[serde(skip)]
    pub key: String,
    /// The secret store holds a key, read once it is needed.
    pub key_kept: bool,
    /// Why the kept key could not be read, in a sentence.
    #[serde(skip)]
    pub key_problem: String,
    /// The key an earlier version wrote to the file, until the secret store has it.
    #[serde(rename = "key", skip_serializing_if = "String::is_empty")]
    pub key_in_file: String,
    /// The service's address; empty for its own.
    pub url: String,
    /// Chat received is translated into this.
    pub receive: String,
    /// What chat received is in; `auto` lets the service tell.
    pub inbound_source: String,
    /// The language a session starts sending in.
    pub default_send: String,
    pub inbound: bool,
    pub outbound: bool,
    /// The channels listened to and sent on, as masks of [`Channel::bit`].
    pub listen: u32,
    pub send: u32,
    pub skip_own: bool,
    pub echo_inbound: bool,
    pub echo_outbound: bool,
    pub original_on_error: bool,
    /// A typed line starting with this goes out untranslated, without it.
    pub raw_prefix: String,
    /// The least time between two requests, in milliseconds.
    pub min_interval_ms: u32,
}

/// The channels listened to at first: the public ones. What is said to the player alone, in the
/// fellowship or in the allegiance goes to no service until the player ticks it.
#[must_use]
pub fn default_listen() -> u32 {
    use Channel as C;
    [
        C::General,
        C::Trade,
        C::Lfg,
        C::Roleplay,
        C::Society,
        C::Olthoi,
    ]
    .iter()
    .fold(0, |m, c| m | c.bit())
}

/// The channels sent on at first: public ones, as [`default_listen`].
#[must_use]
pub fn default_send() -> u32 {
    use Channel as C;
    [C::General, C::Roleplay].iter().fold(0, |m, c| m | c.bit())
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: Provider::Google,
            key: String::new(),
            key_kept: false,
            key_problem: String::new(),
            key_in_file: String::new(),
            url: String::new(),
            receive: "en".into(),
            inbound_source: AUTO.into(),
            default_send: "es".into(),
            inbound: true,
            outbound: false,
            listen: default_listen(),
            send: default_send(),
            skip_own: true,
            echo_inbound: true,
            echo_outbound: true,
            original_on_error: true,
            raw_prefix: "\\".into(),
            min_interval_ms: 750,
        }
    }
}

impl Settings {
    /// Read from `dir`, with what doesn't read put right.
    #[must_use]
    pub fn load(dir: &Path) -> Self {
        let mut s: Self = std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        s.key.clone_from(&s.key_in_file);
        s.normalize();
        s
    }

    /// Write to `dir`.
    pub fn save(&self, dir: &Path) {
        let written = serde_json::to_string_pretty(self)
            .map_err(|e| e.to_string())
            .and_then(|t| {
                let tmp = dir.join(format!("{FILE}.tmp"));
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                std::fs::write(&tmp, t).map_err(|e| e.to_string())?;
                std::fs::rename(&tmp, dir.join(FILE)).map_err(|e| e.to_string())
            });
        if let Err(e) = written {
            tracing::warn!("Chat Translate settings could not be saved ({e}).");
        }
    }

    pub fn normalize(&mut self) {
        self.receive = languages::normalize(&self.receive)
            .filter(|c| *c != AUTO)
            .unwrap_or("en")
            .to_owned();
        self.inbound_source = languages::normalize(&self.inbound_source)
            .unwrap_or(AUTO)
            .to_owned();
        self.default_send = languages::normalize(&self.default_send)
            .filter(|c| *c != AUTO)
            .unwrap_or("es")
            .to_owned();
        self.min_interval_ms = self.min_interval_ms.clamp(250, 10_000);
    }

    /// The player gave what the service needs: their key, or for LibreTranslate their own
    /// server's address.
    #[must_use]
    pub fn has_credentials(&self) -> bool {
        !self.key.trim().is_empty()
            || self.key_kept
            || (self.provider == Provider::Libre && !self.url.trim().is_empty())
    }

    /// The kept key is still to be read.
    #[must_use]
    pub fn key_unread(&self) -> bool {
        self.key_kept && self.key.is_empty()
    }

    /// Anything may be sent: on, the player's key given and at hand, and an address it may be
    /// sent to.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.enabled
            && self.has_credentials()
            && !self.key_unread()
            && provider::address_ok(&self.url)
    }

    #[must_use]
    pub const fn listens(&self, c: Channel) -> bool {
        self.listen & c.bit() != 0
    }

    #[must_use]
    pub const fn sends(&self, c: Channel) -> bool {
        self.send & c.bit() != 0
    }

    /// Why nothing is sent, in a sentence; `None` when it is ready.
    #[must_use]
    pub fn why_not(&self) -> Option<String> {
        if !self.has_credentials() {
            Some(match self.provider {
                Provider::Libre => {
                    "Enter your LibreTranslate server address or API key on the Service tab of RynthSuite Settings.".into()
                }
                p => format!(
                    "Enter your {} API key on the Service tab of RynthSuite Settings.",
                    p.name()
                ),
            })
        } else if !provider::address_ok(&self.url) {
            Some(provider::NOT_SECURE.into())
        } else if !self.enabled {
            Some("Chat Translate is disabled.".into())
        } else if self.key_unread() {
            Some(if self.key_problem.is_empty() {
                "Retrieving the saved API key.".into()
            } else {
                self.key_problem.clone()
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_off_with_no_key_and_sends_nothing_until_both_are_given() {
        let mut s = Settings::default();
        assert!(!s.enabled && s.key.is_empty() && !s.ready());
        s.enabled = true;
        assert!(!s.ready(), "no key");
        s.key = "mine".into();
        assert!(s.ready());
        s.enabled = false;
        assert!(!s.ready());
        let libre = Settings {
            enabled: true,
            provider: Provider::Libre,
            ..Settings::default()
        };
        assert!(!libre.ready(), "libretranslate.com wants a key too");
        assert!(Settings {
            url: "http://localhost:5000".into(),
            ..libre
        }
        .ready());
        let elsewhere = Settings {
            enabled: true,
            key: "mine".into(),
            url: "http://translate.example.org".into(),
            ..Settings::default()
        };
        assert!(!elsewhere.ready(), "the key would go in the clear");
        assert!(elsewhere.why_not().unwrap().contains("https://"));
    }

    #[test]
    fn private_channels_are_off_until_ticked() {
        use Channel as C;
        let s = Settings::default();
        for c in [
            C::Local,
            C::Tell,
            C::Fellowship,
            C::Allegiance,
            C::Patron,
            C::Vassals,
            C::Covassals,
            C::Monarch,
        ] {
            assert!(!s.listens(c) && !s.sends(c), "{c:?}");
        }
        assert!(s.listens(C::General) && s.sends(C::General));
    }

    #[test]
    fn the_file_reads_back_with_bad_codes_put_right() {
        let dir = std::env::temp_dir().join(format!("pyreal-translate-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Settings {
            receive: "xx".into(),
            key: "secret-key".into(),
            key_kept: true,
            ..Settings::default()
        };
        s.save(&dir);
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(!text.contains("secret-key"), "{text}");
        let back = Settings::load(&dir);
        assert_eq!((back.receive.as_str(), back.key.as_str()), ("en", ""));
        assert!(back.key_unread() && back.has_credentials() && !back.ready());
        // An earlier version's file, its key in plain text: kept there until the store has it.
        std::fs::write(dir.join(FILE), r#"{"enabled":true,"key":"old-key"}"#).unwrap();
        let old = Settings::load(&dir);
        assert!(old.key == "old-key" && old.ready() && !old.key_kept);
        old.save(&dir);
        assert_eq!(Settings::load(&dir).key, "old-key");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
