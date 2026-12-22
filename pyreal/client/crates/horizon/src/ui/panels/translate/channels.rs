//! The chat channels Chat Translate listens to and sends on (RynthAi's `TranslateChannels`), how a
//! typed line splits into its channel and its words, and AC's escapes for letters past Latin-1.

/// A channel; its number is its bit in the settings' masks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Channel {
    Local = 0,
    Tell,
    Fellowship,
    Allegiance,
    Patron,
    Vassals,
    Covassals,
    Monarch,
    General,
    Trade,
    Lfg,
    Roleplay,
    Society,
    Olthoi,
}

/// A typed line split: its channel, the part kept as typed ("/t Bob, "), its words, and a
/// tell's person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outbound {
    pub channel: Channel,
    pub prefix: String,
    pub body: String,
    pub tell: String,
}

impl Channel {
    pub const ALL: [Self; 14] = [
        Self::Local,
        Self::Tell,
        Self::Fellowship,
        Self::Allegiance,
        Self::Patron,
        Self::Vassals,
        Self::Covassals,
        Self::Monarch,
        Self::General,
        Self::Trade,
        Self::Lfg,
        Self::Roleplay,
        Self::Society,
        Self::Olthoi,
    ];

    #[must_use]
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Tell => "Tell",
            Self::Fellowship => "Fellowship",
            Self::Allegiance => "Allegiance",
            Self::Patron => "Patron",
            Self::Vassals => "Vassals",
            Self::Covassals => "Covassals",
            Self::Monarch => "Monarch",
            Self::General => "General",
            Self::Trade => "Trade",
            Self::Lfg => "LFG",
            Self::Roleplay => "Roleplay",
            Self::Society => "Society",
            Self::Olthoi => "Olthoi",
        }
    }

    /// A channel's name or its short forms, ignoring case.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text.trim().to_lowercase().as_str() {
            "local" | "say" | "area" => Self::Local,
            "tell" | "tells" | "t" => Self::Tell,
            "fellowship" | "fellow" | "f" => Self::Fellowship,
            "allegiance" | "alleg" | "a" => Self::Allegiance,
            "patron" | "p" => Self::Patron,
            "vassals" | "vassal" | "v" => Self::Vassals,
            "covassals" | "covassal" | "c" => Self::Covassals,
            "monarch" | "m" => Self::Monarch,
            "general" | "cg" | "g" => Self::General,
            "trade" | "ct" => Self::Trade,
            "lfg" | "looking for group" | "clfg" => Self::Lfg,
            "roleplay" | "rp" | "crp" => Self::Roleplay,
            "society" | "cs" => Self::Society,
            "olthoi" | "co" => Self::Olthoi,
            _ => return None,
        })
    }

    /// The chat type a translation is shown in, so it lands in the same tab as the line.
    #[must_use]
    pub const fn chat_type(self) -> u32 {
        match self {
            Self::Local => 0x02,
            Self::Tell => 0x03,
            Self::Fellowship => 0x13,
            Self::Allegiance | Self::Patron | Self::Vassals | Self::Covassals | Self::Monarch => {
                0x12
            }
            Self::General => 0x1B,
            Self::Trade => 0x1C,
            Self::Lfg => 0x1D,
            Self::Roleplay => 0x1E,
            Self::Olthoi => 0x20,
            Self::Society => 0x21,
        }
    }

    /// The channel a line of chat type `ty` is on; `None` for the ones that don't say.
    #[must_use]
    pub const fn of_chat_type(ty: u32) -> Option<Self> {
        Some(match ty {
            0x02 => Self::Local,
            0x03 => Self::Tell,
            0x12 => Self::Allegiance,
            0x13 => Self::Fellowship,
            0x1B => Self::General,
            0x1C => Self::Trade,
            0x1D => Self::Lfg,
            0x1E => Self::Roleplay,
            0x20 => Self::Olthoi,
            0x21 => Self::Society,
            _ => return None,
        })
    }

    /// The channel the chat box's talk focus says to.
    #[must_use]
    pub const fn of_focus(focus: u32) -> Option<Self> {
        Some(match focus {
            1 => Self::Local,
            3 => Self::Fellowship,
            4 => Self::Patron,
            5 => Self::Monarch,
            6 => Self::Vassals,
            7 => Self::Allegiance,
            8 => Self::General,
            9 => Self::Trade,
            10 => Self::Lfg,
            11 => Self::Roleplay,
            12 => Self::Society,
            13 => Self::Olthoi,
            _ => return None,
        })
    }

    /// The command a line composed in the window goes out with; a tell to nobody replies.
    #[must_use]
    pub fn send_prefix(self, tell: &str) -> String {
        match self {
            Self::Local => String::new(),
            Self::Tell if tell.trim().is_empty() => "/r ".into(),
            Self::Tell => format!("/t {}, ", tell.trim()),
            Self::Fellowship => "/f ".into(),
            Self::Allegiance => "/a ".into(),
            Self::Patron => "/p ".into(),
            Self::Vassals => "/v ".into(),
            Self::Covassals => "/c ".into(),
            Self::Monarch => "/m ".into(),
            Self::General => "/cg ".into(),
            Self::Trade => "/ct ".into(),
            Self::Lfg => "/clfg ".into(),
            Self::Roleplay => "/crp ".into(),
            Self::Society => "/cs ".into(),
            Self::Olthoi => "/co ".into(),
        }
    }
}

/// A typed line split into its channel and words. A line with no command goes to `focus`'s
/// channel; a command that isn't chat (an emote, `/loc`) is `None`.
#[must_use]
pub fn outbound(text: &str, focus: u32) -> Option<Outbound> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if !t.starts_with(['/', '@']) {
        return Some(Outbound {
            channel: Channel::of_focus(focus)?,
            prefix: Channel::of_focus(focus)?.send_prefix(""),
            body: t.to_owned(),
            tell: String::new(),
        });
    }
    let end = t.find(char::is_whitespace)?;
    let (cmd, rest) = (&t[1..end], t[end..].trim_start());
    let head = &t[..t.len() - rest.len()];
    if rest.is_empty() {
        return None;
    }
    let channel = match cmd.to_lowercase().as_str() {
        "s" | "say" => Channel::Local,
        "f" | "fellowship" => Channel::Fellowship,
        "a" | "allegiance" => Channel::Allegiance,
        "p" | "patron" => Channel::Patron,
        "v" | "vassals" => Channel::Vassals,
        "c" | "covassals" => Channel::Covassals,
        "m" | "monarch" => Channel::Monarch,
        "cg" => Channel::General,
        "ct" => Channel::Trade,
        "clfg" => Channel::Lfg,
        "crp" | "rp" => Channel::Roleplay,
        "cs" => Channel::Society,
        "co" => Channel::Olthoi,
        "r" | "reply" => {
            return Some(Outbound {
                channel: Channel::Tell,
                prefix: head.to_owned(),
                body: rest.to_owned(),
                tell: String::new(),
            })
        }
        "t" | "tell" => {
            let (name, msg) = rest.split_once(',')?;
            let msg = msg.trim_start();
            if name.trim().is_empty() || msg.is_empty() {
                return None;
            }
            return Some(Outbound {
                channel: Channel::Tell,
                prefix: t[..t.len() - msg.len()].to_owned(),
                body: msg.to_owned(),
                tell: name.trim().to_owned(),
            });
        }
        _ => return None,
    };
    Some(Outbound {
        channel,
        prefix: head.to_owned(),
        body: rest.to_owned(),
        tell: String::new(),
    })
}

/// `<hhhh>` escapes, which AC carries letters past Latin-1 in, as the letters.
#[must_use]
pub fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let hex = tail
            .get(1..5)
            .filter(|h| h.chars().all(|c| c.is_ascii_hexdigit()));
        let ch = hex
            .filter(|_| tail.as_bytes().get(5) == Some(&b'>'))
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .filter(|cp| *cp > 0)
            .and_then(char::from_u32);
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[6..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Letters past Latin-1 as `<hhhh>` escapes, for the chat to carry; breaks as spaces, other
/// control characters dropped.
#[must_use]
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        match c {
            '\r' | '\n' | '\t' => out.push(' '),
            c if (c as u32) < 0x20 => {}
            c if (c as u32) <= 0xFF => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("<{u:04x}>"));
                }
            }
        }
    }
    out.trim().to_owned()
}

/// A tell link's markup as the plain name it wraps.
#[must_use]
pub fn strip_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("<Tell:") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(open_end) = tail.find('>') else {
            out.push_str(tail);
            return out;
        };
        let inner = &tail[open_end + 1..];
        match inner.find("<\\Tell>") {
            Some(close) => {
                out.push_str(&inner[..close]);
                rest = &inner[close + "<\\Tell>".len()..];
            }
            None => {
                out.push_str(tail);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_lines_split_into_their_channel_and_words() {
        let o = outbound("/t Bob Smith, hola amigo", 1).unwrap();
        assert_eq!(
            (
                o.channel,
                o.prefix.as_str(),
                o.body.as_str(),
                o.tell.as_str()
            ),
            (Channel::Tell, "/t Bob Smith, ", "hola amigo", "Bob Smith")
        );
        let o = outbound("/f  hi there", 1).unwrap();
        assert_eq!(
            (o.channel, o.prefix.as_str(), o.body.as_str()),
            (Channel::Fellowship, "/f  ", "hi there")
        );
        let o = outbound("hello", 8).unwrap();
        assert_eq!((o.channel, o.prefix.as_str()), (Channel::General, "/cg "));
        assert!(outbound("/e waves", 1).is_none());
        assert!(outbound("/loc", 1).is_none());
        assert_eq!(Channel::parse("CG"), Some(Channel::General));
        assert_eq!(Channel::of_chat_type(0x1B), Some(Channel::General));
    }

    #[test]
    fn letters_past_latin_one_travel_as_escapes() {
        assert_eq!(decode("<c548><b155> ok"), "안녕 ok");
        assert_eq!(encode("안녕 ä"), "<c548><b155> ä");
        assert_eq!(decode("a <b> <zzzz> c"), "a <b> <zzzz> c");
        assert_eq!(
            strip_links("<Tell:IIDString:123:Bob>Bob<\\Tell> says, \"hi\""),
            "Bob says, \"hi\""
        );
    }
}
