//! The Clients list's word between the player's clients on this machine, on the host's local
//! peers under the name [`NATIVE`], which no plugin hears: each client says what it is and does
//! once a second ([`ClientRecord`] on [`CLIENT`]), and asks one client, or every one, for
//! something ([`ClientAsk`] on [`ASK`]). A client silent for [`GONE_SECS`] is off the list.
//!
//! A world's `peers_local` caps how many clients a plugin coordinates; it does not cap this, which
//! moves nothing in the world.

use std::collections::BTreeMap;

use pyreal_plugin_api::Value;

use crate::automation::NATIVE;
use crate::peers::PeerMessage;

/// The channel a client says what it is on.
pub const CLIENT: &str = "client";
/// The channel a request to a client goes on.
pub const ASK: &str = "client.ask";
/// How often a client says what it is, in seconds.
pub const SAY_EVERY: f64 = 1.0;
/// Seconds a client may be silent before it is off the list.
pub const GONE_SECS: f64 = 10.0;

/// Where a client is, from its front door to the world.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    /// At the world list, with no session.
    #[default]
    FrontDoor,
    /// Connecting, or waiting for the world's check.
    SigningIn,
    /// At character select, or entering the world.
    CharacterSelect,
    InWorld,
    /// Its last sign-in was refused, or it could not sign in.
    Refused,
}

impl Phase {
    const fn key(self) -> &'static str {
        match self {
            Self::FrontDoor => "front-door",
            Self::SigningIn => "signing-in",
            Self::CharacterSelect => "character-select",
            Self::InWorld => "in-world",
            Self::Refused => "refused",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "signing-in" => Self::SigningIn,
            "character-select" => Self::CharacterSelect,
            "in-world" => Self::InWorld,
            "refused" => Self::Refused,
            _ => Self::FrontDoor,
        }
    }
}

/// What one client says of itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClientRecord {
    /// The client's process id: what a request names it by.
    pub pid: u32,
    /// The character in the world, or the one it is signing in as.
    pub character: String,
    /// The world's name, its id on the player's list, and its server's address (`host:port`).
    pub world: String,
    pub world_slug: String,
    pub address: String,
    pub account: String,
    pub phase: Phase,
    /// What it is doing, in words.
    pub doing: String,
    /// Why its sign-in was refused or could not be made, in words.
    pub refused: Option<String>,
    /// Its CPU now, as a share of one core (1.0 is a whole core).
    pub cpu: Option<f64>,
    /// Memory in use, in bytes.
    pub memory: Option<u64>,
    /// Its power, in watts, and whether that is an estimate.
    pub power: Option<f64>,
    pub power_estimated: bool,
    /// Whether Low-Power Mode shows now.
    pub low_power: bool,
    /// Whether it goes Low-Power while its window isn't the active one.
    pub background_low_power: bool,
    /// Started by Play Several for this character alone.
    pub play_several: bool,
}

impl ClientRecord {
    /// The record as the message's data.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut v = Value::map()
            .with("pid", i64::from(self.pid))
            .with("character", self.character.as_str())
            .with("world", self.world.as_str())
            .with("world_slug", self.world_slug.as_str())
            .with("address", self.address.as_str())
            .with("account", self.account.as_str())
            .with("phase", self.phase.key())
            .with("doing", self.doing.as_str())
            .with("power_estimated", self.power_estimated)
            .with("low_power", self.low_power)
            .with("background_low_power", self.background_low_power)
            .with("play_several", self.play_several);
        if let Some(r) = &self.refused {
            v = v.with("refused", r.as_str());
        }
        if let Some(c) = self.cpu {
            v = v.with("cpu", c);
        }
        if let Some(m) = self.memory {
            v = v.with("memory", i64::try_from(m).unwrap_or(i64::MAX));
        }
        if let Some(p) = self.power {
            v = v.with("power", p);
        }
        v
    }

    /// A record from a message's data: `None` without a process id.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let s = |k: &str| v.get(k).as_str().unwrap_or_default().to_owned();
        let b = |k: &str| v.get(k).as_bool().unwrap_or(false);
        let pid = u32::try_from(v.get("pid").as_i64()?)
            .ok()
            .filter(|p| *p > 0)?;
        Some(Self {
            pid,
            character: s("character"),
            world: s("world"),
            world_slug: s("world_slug"),
            address: s("address"),
            account: s("account"),
            phase: Phase::parse(&s("phase")),
            doing: s("doing"),
            refused: v.get("refused").as_str().map(str::to_owned),
            cpu: v.get("cpu").as_f64().filter(|c| c.is_finite() && *c >= 0.0),
            memory: v.get("memory").as_i64().and_then(|m| u64::try_from(m).ok()),
            power: v
                .get("power")
                .as_f64()
                .filter(|p| p.is_finite() && *p >= 0.0),
            power_estimated: b("power_estimated"),
            low_power: b("low_power"),
            background_low_power: b("background_low_power"),
            play_several: b("play_several"),
        })
    }

    /// The record as a message on the local peers.
    #[must_use]
    pub fn message(&self) -> PeerMessage {
        PeerMessage {
            from: self.character.clone(),
            client: String::new(),
            plugin: NATIVE.to_owned(),
            channel: CLIENT.to_owned(),
            data: self.to_value().to_json(),
        }
    }
}

/// What the player asks of a client from the Clients list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// Bring its window to the front.
    Show,
    /// Go Low-Power now, until the player comes back to it.
    LowPower,
    /// Log its character out.
    LogOut,
    /// Sign in again after a refusal.
    Retry,
    /// Go Low-Power while the window isn't the active one, or stop.
    BackgroundLowPower(bool),
}

impl Wish {
    fn to_value(self) -> Value {
        match self {
            Self::Show => Value::from("show"),
            Self::LowPower => Value::from("low-power"),
            Self::LogOut => Value::from("log-out"),
            Self::Retry => Value::from("retry"),
            Self::BackgroundLowPower(true) => Value::from("background-low-power-on"),
            Self::BackgroundLowPower(false) => Value::from("background-low-power-off"),
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "show" => Self::Show,
            "low-power" => Self::LowPower,
            "log-out" => Self::LogOut,
            "retry" => Self::Retry,
            "background-low-power-on" => Self::BackgroundLowPower(true),
            "background-low-power-off" => Self::BackgroundLowPower(false),
            _ => return None,
        })
    }
}

/// A request to one client by its process id, or to every client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAsk {
    pub to: Option<u32>,
    pub wish: Wish,
}

impl ClientAsk {
    /// The request as a message on the local peers.
    #[must_use]
    pub fn message(&self) -> PeerMessage {
        PeerMessage {
            from: String::new(),
            client: String::new(),
            plugin: NATIVE.to_owned(),
            channel: ASK.to_owned(),
            data: Value::map()
                .with("to", self.to.map_or(0, i64::from))
                .with("wish", self.wish.to_value())
                .to_json(),
        }
    }

    /// A request from a message's data.
    #[must_use]
    pub fn from_data(data: &str) -> Option<Self> {
        let v = Value::from_json(data).ok()?;
        let to = u32::try_from(v.get("to").as_i64()?).ok()?;
        Some(Self {
            to: (to != 0).then_some(to),
            wish: Wish::parse(v.get("wish").as_str()?)?,
        })
    }
}

/// This client's side of the Clients list: the others it heard and the requests meant for it.
#[derive(Debug, Clone, Default)]
pub struct Clients {
    me: u32,
    heard: BTreeMap<u32, (ClientRecord, f64)>,
    asks: Vec<Wish>,
    said_at: Option<f64>,
}

impl Clients {
    /// The list for the client whose process id is `me`.
    #[must_use]
    pub fn new(me: u32) -> Self {
        Self {
            me,
            ..Self::default()
        }
    }

    /// This client's process id.
    #[must_use]
    pub const fn me(&self) -> u32 {
        self.me
    }

    /// A message from another client at `now`: its record, or a request, kept when it is meant
    /// for this client. Whether the message was the Clients list's.
    pub fn hear(&mut self, m: &PeerMessage, now: f64) -> bool {
        if m.plugin != NATIVE {
            return false;
        }
        match m.channel.as_str() {
            CLIENT => {
                let record = Value::from_json(&m.data)
                    .ok()
                    .and_then(|v| ClientRecord::from_value(&v));
                if let Some(r) = record.filter(|r| r.pid != self.me) {
                    self.heard.insert(r.pid, (r, now));
                }
                true
            }
            ASK => {
                if let Some(a) = ClientAsk::from_data(&m.data) {
                    if a.to.is_none_or(|to| to == self.me) {
                        self.asks.push(a.wish);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The other clients heard and not yet forgotten ([`Self::forget_gone`]), by process id.
    #[must_use]
    pub fn others(&self) -> Vec<ClientRecord> {
        self.heard.values().map(|(r, _)| r.clone()).collect()
    }

    /// Forget the clients silent past [`GONE_SECS`] at `now`.
    pub fn forget_gone(&mut self, now: f64) {
        self.heard.retain(|_, (_, at)| now - *at < GONE_SECS);
    }

    /// The requests meant for this client since the last call.
    pub fn take_asks(&mut self) -> Vec<Wish> {
        std::mem::take(&mut self.asks)
    }

    /// Whether this client's record is due at `now`: once a second.
    pub fn due(&mut self, now: f64) -> bool {
        if self
            .said_at
            .is_some_and(|t| now - t < SAY_EVERY && now >= t)
        {
            return false;
        }
        self.said_at = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(pid: u32, name: &str) -> ClientRecord {
        ClientRecord {
            pid,
            character: name.into(),
            world: "Leafcull".into(),
            world_slug: "custom-1".into(),
            address: "127.0.0.1:9000".into(),
            account: "acct".into(),
            phase: Phase::InWorld,
            doing: "Playing".into(),
            cpu: Some(0.31),
            memory: Some(1_400_000_000),
            power: Some(4.2),
            ..ClientRecord::default()
        }
    }

    /// Behaviour: none (Pyreal's own: the Clients list's word on the local peers)
    #[test]
    fn a_record_and_a_request_read_back_as_they_were_sent() {
        let mut r = record(4242, "Aldric Thistledown");
        r.refused = Some("too many".into());
        r.phase = Phase::Refused;
        r.low_power = true;
        r.power_estimated = true;
        let m = r.message();
        assert_eq!((m.plugin.as_str(), m.channel.as_str()), (NATIVE, CLIENT));
        let back = ClientRecord::from_value(&Value::from_json(&m.data).unwrap()).unwrap();
        assert_eq!(back, r);
        for wish in [
            Wish::Show,
            Wish::LowPower,
            Wish::LogOut,
            Wish::Retry,
            Wish::BackgroundLowPower(true),
            Wish::BackgroundLowPower(false),
        ] {
            for to in [Some(7), None] {
                let a = ClientAsk { to, wish };
                assert_eq!(ClientAsk::from_data(&a.message().data), Some(a));
            }
        }
        // A record without a process id, or a request to nothing known, is not taken.
        assert!(ClientRecord::from_value(&Value::map().with("character", "x")).is_none());
        assert!(ClientAsk::from_data(r#"{"to":3,"wish":"dance"}"#).is_none());
    }

    /// Behaviour: none (Pyreal's own: the Clients list's word on the local peers)
    #[test]
    fn a_client_keeps_others_records_and_only_the_requests_meant_for_it() {
        let mut c = Clients::new(10);
        assert!(c.hear(&record(11, "Mira").message(), 0.0));
        // Its own record coming back is not another client.
        assert!(c.hear(&record(10, "Me").message(), 0.0));
        let ask = |to, wish| ClientAsk { to, wish }.message();
        assert!(c.hear(&ask(Some(11), Wish::LogOut), 0.0));
        assert!(c.hear(&ask(Some(10), Wish::Show), 0.0));
        assert!(c.hear(&ask(None, Wish::BackgroundLowPower(true)), 0.0));
        assert_eq!(c.others().len(), 1);
        assert_eq!(c.take_asks(), [Wish::Show, Wish::BackgroundLowPower(true)]);
        assert!(c.take_asks().is_empty());
        // Follow and Assist's word and a plugin's are not the list's.
        let mut other = record(12, "X").message();
        other.channel = crate::automation::WHERE.into();
        assert!(!c.hear(&other, 0.0));
        let mut plugin = record(12, "X").message();
        plugin.plugin = "network.dereth.follow".into();
        assert!(!c.hear(&plugin, 0.0));
        assert_eq!(c.others().len(), 1);
    }

    /// Behaviour: none (Pyreal's own: the Clients list's word on the local peers)
    #[test]
    fn a_record_is_due_once_a_second() {
        let mut c = Clients::new(1);
        let due: Vec<f64> = (0..35)
            .map(|i| f64::from(i) * 0.1)
            .filter(|t| c.due(*t))
            .collect();
        assert_eq!(due.len(), 4, "{due:?}");
        assert!(due[0].abs() < 1e-9);
    }
}
