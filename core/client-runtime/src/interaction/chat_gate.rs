//! Chat on a server that takes only so many lines ([`ChatPace`]): lines from automation and
//! plugins wait here for room. A line the player types or clicks is counted and never waits.
//!
//! Automation gets half the server's lines, so the player has the other half at any moment.
//! Someone who types more than their half within one window, right after automation used its own,
//! can still pass the server's limit.

use crate::known_servers::ChatPace;
use pyreal_client_model::Request;
use std::collections::VecDeque;

/// Seconds added to the server's windows: lines may reach it closer together than they were sent.
const MARGIN: f64 = 1.0;

/// The most lines that wait.
const MOST_WAITING: usize = 20;

/// The lines sent lately and those waiting.
#[derive(Debug, Default)]
pub(crate) struct ChatGate {
    pace: Option<ChatPace>,
    /// When each counted line went, and its words where the server compares them.
    sent: VecDeque<(f64, Option<String>)>,
    waiting: VecDeque<Request>,
    /// Whether the player was told that lines are being left out.
    told: bool,
}

/// The words of a chat line the server compares, with the channel's number for a channel;
/// `None` inside for a line it counts without comparing. `None` for anything else.
fn counted(pace: &ChatPace, request: &Request) -> Option<Option<String>> {
    match request {
        Request::Talk(t) => {
            let own = |c: &&str| t.message.trim().eq_ignore_ascii_case(c);
            (!pace.apart.iter().any(own)).then(|| Some(t.message.to_lowercase()))
        }
        Request::TalkDirectByName(t) => Some(Some(t.message.to_lowercase())),
        Request::Emote(e) => Some(Some(e.message.to_lowercase())),
        Request::ChannelBroadcast(c) => {
            Some(Some(format!("{} {}", c.channel, c.message.to_lowercase())))
        }
        Request::TalkDirect(_) => Some(None),
        _ => None,
    }
}

impl ChatGate {
    /// The server's limits; `None` on a server without any, where every line goes at once.
    pub(crate) fn follow(&mut self, pace: Option<ChatPace>) {
        if self.pace != pace {
            *self = Self {
                pace,
                ..Self::default()
            };
        }
    }

    /// Whether lines from automation are to be [offered](Self::offer) rather than sent.
    pub(crate) const fn on(&self) -> bool {
        self.pace.is_some()
    }

    /// The character left: nothing waits for the next one, and the server still counts what went.
    pub(crate) fn end_character(&mut self) {
        self.waiting.clear();
        self.told = false;
    }

    /// Whether `request` is a chat line the server counts.
    pub(crate) fn counts(&self, request: &Request) -> bool {
        self.pace.is_some_and(|p| counted(&p, request).is_some())
    }

    /// Take a line of automation's to send when there is room. One already waiting is not taken
    /// twice. `false` the first time a line is left out because too many wait.
    pub(crate) fn offer(&mut self, request: Request) -> bool {
        if self.waiting.contains(&request) {
            return true;
        }
        if self.waiting.len() < MOST_WAITING {
            self.waiting.push_back(request);
            return true;
        }
        std::mem::replace(&mut self.told, true)
    }

    /// Count the chat lines among `requests`, sent at `now`.
    pub(crate) fn note(&mut self, requests: &[Request], now: f64) {
        let Some(pace) = self.pace else {
            return;
        };
        for words in requests.iter().filter_map(|r| counted(&pace, r)) {
            self.sent.push_back((now, words));
        }
    }

    /// The waiting lines that may go at `now`, in order. One that waits only because its words
    /// were just said holds none of the others up.
    pub(crate) fn release(&mut self, now: f64) -> Vec<Request> {
        let Some(pace) = self.pace else {
            return Vec::new();
        };
        let kept = pace.window.max(pace.repeat_window) + MARGIN;
        self.sent.retain(|(at, _)| now - at <= kept);
        let mut go = Vec::new();
        let mut later = VecDeque::new();
        for request in std::mem::take(&mut self.waiting) {
            let words = counted(&pace, &request).flatten();
            let within = |window: f64| {
                let sent = self.sent.iter();
                sent.filter(move |(at, _)| now - at <= window + MARGIN)
            };
            let room = within(pace.window).count() < pace.lines / 2;
            let said = within(pace.repeat_window)
                .filter(|(_, w)| w.is_some() && *w == words)
                .count();
            if room && said < pace.repeats {
                self.sent.push_back((now, words));
                go.push(request);
            } else {
                later.push_back(request);
            }
        }
        self.waiting = later;
        go
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_protocol::comms::{CommunicationTalk, CommunicationTalkDirectByName};

    fn talk(text: &str) -> Request {
        Request::Talk(CommunicationTalk {
            message: text.into(),
        })
    }

    fn gate() -> ChatGate {
        let mut g = ChatGate::default();
        g.follow(crate::known_servers::facts(Some("hollowtide")).chat);
        assert!(g.on());
        g
    }

    fn said(go: &[Request]) -> Vec<String> {
        go.iter()
            .map(|r| match r {
                Request::Talk(t) => t.message.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    /// The server's own count: the most lines in any of its windows.
    fn most_in_a_window(times: &[f64]) -> usize {
        let in_window = |from: f64| {
            times
                .iter()
                .filter(|t| (from..=from + 10.0).contains(t))
                .count()
        };
        times.iter().map(|t| in_window(*t)).max().unwrap_or(0)
    }

    #[test]
    fn a_flood_of_automation_with_the_player_s_typing_stays_inside_the_limit() {
        let mut g = gate();
        let mut times = Vec::new();
        let mut typed = 0;
        for tick in 0..1200 {
            let now = f64::from(tick) * 0.1;
            // Automation has a new line every half second, the player one every four seconds.
            if tick % 5 == 0 {
                g.offer(talk(&format!("line {tick}")));
            }
            if tick % 40 == 0 {
                g.note(&[talk(&format!("typed {tick}"))], now);
                typed += 1;
                times.push(now);
            }
            times.extend(g.release(now).iter().map(|_| now));
        }
        assert!(most_in_a_window(&times) <= 6);
        assert!(times.len() > typed, "automation still speaks");
    }

    #[test]
    fn automation_leaves_the_player_half_the_lines() {
        let mut g = gate();
        for i in 0..6 {
            g.offer(talk(&format!("line {i}")));
        }
        assert_eq!(said(&g.release(0.0)), ["line 0", "line 1", "line 2"]);
        // Three typed right after make six, and nothing of automation's joins them.
        g.note(&[talk("a"), talk("b"), talk("c")], 0.5);
        assert!(g.release(9.0).is_empty());
        assert!(g.release(11.2).is_empty(), "the typed ones still count");
        assert_eq!(said(&g.release(11.6)), ["line 3", "line 4", "line 5"]);
    }

    #[test]
    fn the_same_words_go_twice_in_the_server_s_window_and_hold_nothing_else_up() {
        let mut g = gate();
        g.offer(talk("Selling"));
        assert_eq!(g.release(0.0).len(), 1);
        g.offer(talk("selling"));
        assert_eq!(g.release(12.0).len(), 1);
        g.offer(talk("SELLING"));
        g.offer(talk("other"));
        assert_eq!(said(&g.release(24.0)), ["other"]);
        assert_eq!(said(&g.release(31.5)), ["SELLING"]);
        // The same words in a tell are the same words to the server.
        let tell = Request::TalkDirectByName(CommunicationTalkDirectByName {
            message: "selling".into(),
            target_name: "Someone".into(),
        });
        g.offer(tell);
        assert!(g.release(40.0).is_empty());
    }

    #[test]
    fn a_line_waits_once_and_too_many_leave_the_newest_out() {
        let mut g = gate();
        for _ in 0..3 {
            assert!(g.offer(talk("again")));
        }
        assert_eq!(g.waiting.len(), 1);
        for i in 0..19 {
            assert!(g.offer(talk(&format!("{i}"))));
        }
        assert!(!g.offer(talk("one too many")), "said once");
        assert!(g.offer(talk("and another")));
        assert_eq!(g.waiting.len(), 20);
        g.release(0.0);
        g.end_character();
        g.offer(talk("the next character's"));
        assert!(g.release(1.0).is_empty(), "what went still counts");
        assert_eq!(g.release(11.5).len(), 1);
    }

    #[test]
    fn a_command_the_server_counts_apart_and_other_requests_are_not_chat() {
        let mut g = gate();
        assert!(!g.counts(&talk("@QuestLog")));
        assert!(!g.counts(&talk("@myquests")));
        assert!(g.counts(&talk("/myquests")), "only as the server spells it");
        assert!(!g.counts(&Request::SoulEmote(
            pyreal_protocol::comms::CommunicationSoulEmote {
                message: "waves".into(),
            }
        )));
        g.follow(None);
        assert!(!g.on() && !g.counts(&talk("hello")));
        g.note(&[talk("hello")], 0.0);
        assert!(g.sent.is_empty());
    }
}
