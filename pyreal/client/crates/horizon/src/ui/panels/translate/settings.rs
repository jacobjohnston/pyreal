//! Chat Translate's settings (RynthAi's `TranslateSettings`), shared by every character in
//! `horizon-translate.json` in the settings folder. Off, and with no key, until the player turns
//! it on and gives their own.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::channels::Channel;
use super::languages::{self, AUTO};
use super::provider::Provider;

pub const FILE: &str = "horizon-translate.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Nothing is translated or sent while it is off.
    pub enabled: bool,
    pub provider: Provider,
    /// The player's own key, kept in plain text in the file.
    pub key: String,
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

/// The channels listened to at first.
#[must_use]
pub fn default_listen() -> u32 {
    use Channel as C;
    [
        C::Tell,
        C::Fellowship,
        C::Allegiance,
        C::Patron,
        C::Vassals,
        C::Covassals,
        C::Monarch,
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

/// The channels sent on at first.
#[must_use]
pub fn default_send() -> u32 {
    use Channel as C;
    [
        C::Tell,
        C::Fellowship,
        C::Allegiance,
        C::General,
        C::Roleplay,
    ]
    .iter()
    .fold(0, |m, c| m | c.bit())
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: Provider::Google,
            key: String::new(),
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
            || (self.provider == Provider::Libre && !self.url.trim().is_empty())
    }

    /// Anything may be sent: on, and the player's key given.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.enabled && self.has_credentials()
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
                    "Enter your LibreTranslate server address or API key under Settings.".into()
                }
                p => format!("Enter your {} API key under Settings.", p.name()),
            })
        } else if !self.enabled {
            Some("Chat Translate is disabled.".into())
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
    }

    #[test]
    fn the_file_reads_back_with_bad_codes_put_right() {
        let dir = std::env::temp_dir().join(format!("pyreal-translate-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Settings {
            receive: "xx".into(),
            key: "k".into(),
            ..Settings::default()
        };
        s.save(&dir);
        let back = Settings::load(&dir);
        assert_eq!((back.receive.as_str(), back.key.as_str()), ("en", "k"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
