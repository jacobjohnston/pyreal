//! The chat lines DreamWeave tells a run's progress in, read by their stable parts: a World
//! Event's `[World Event]` lines and its pay, a Thread's entry, kill count, clear and collapse, the
//! survey count and a Gambler's Cache wave. A line of another shape reads as nothing.

use pyreal_client_model::cmd::waypoint::find_places;

/// What opens a World Event line every player hears, and one an allegiance's own event sends.
const WORLD_EVENT: &str = "[World Event] ";
const ALLEGIANCE_EVENT: &str = "[Allegiance Event] ";

/// Where a World Event is, by the town it names.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// The town's name; empty when the line gave only the coordinates.
    pub town: String,
    /// How many clicks from the town the event is, when the line says.
    pub clicks: Option<u32>,
    /// The event's coordinates, when the line gives them.
    pub at: Option<(f64, f64)>,
}

/// Where a champion comes in a Champion Rush.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Champion {
    Of(u32, u32),
    /// The last one, whose line gives no number.
    Last,
}

/// One of a World Event's lines.
#[derive(Debug, Clone, PartialEq)]
pub enum EventLine {
    /// The event is `lead` seconds away, as near as the line says.
    Warning {
        place: Option<Place>,
        lead: f64,
    },
    /// The event's scene opens, half a minute before its monsters.
    Opening {
        place: Place,
    },
    /// The monsters pour in.
    Started {
        goal: String,
        place: Option<Place>,
    },
    /// Where the event stands: what the server says of it, the wave and the seconds left.
    Progress {
        goal: String,
        place: Option<Place>,
        said: String,
        wave: Option<u32>,
        left: Option<f64>,
    },
    /// The seconds left, said alone near the end.
    SecondsLeft(f64),
    /// A boss stands; in a Champion Rush, which of how many.
    BossArrived {
        name: String,
        champion: Option<Champion>,
    },
    /// A Champion Rush's champion died with another to come.
    BossFallen,
    BossHealth {
        name: String,
        percent: u8,
    },
    /// The event is over: whether the defenders won, and whether a cache is left to claim from.
    Ended {
        won: bool,
        cache: bool,
    },
}

/// One of a Thread's lines.
#[derive(Debug, Clone, PartialEq)]
pub enum ThreadLine {
    /// A fresh gem opened the Thread: the entries left on it.
    Opened {
        dungeon: String,
        entries: u32,
    },
    /// The gem brought the character back; `None` when the Thread is cleared and it cost nothing.
    SteppedBack {
        dungeon: String,
        entries: Option<u32>,
    },
    Kills {
        killed: u32,
        needed: u32,
        boss_left: bool,
    },
    Cleared {
        dungeon: String,
    },
    CacheFormed,
    /// The cache found no room: `/spawncache` on open ground forms it.
    CacheBlocked,
    /// The empty Thread collapses in `seconds`.
    Collapses {
        dungeon: String,
        seconds: f64,
    },
    /// At sign-in: the Thread still stands.
    StillOpen {
        dungeon: String,
    },
    /// A World Event starts: the Thread's clock stops and it stays open.
    Sheltered,
    /// The World Event is over: the Thread's clock starts again in `seconds`.
    ShelterEnds {
        seconds: f64,
    },
    /// The Thread is gone: its gem crumbled or it collapsed.
    Closed,
    /// `/dd status`: the run as the server holds it, `minutes` to its close.
    Status {
        dungeon: String,
        cleared: bool,
        killed: u32,
        needed: u32,
        boss_left: Option<bool>,
        minutes: u32,
    },
    /// `/dd status` with no Thread open.
    NoneOpen,
    /// A survey was filed: the count for the survey day.
    Survey(u32),
    /// The quest list's survey count, and when it was last raised in Unix seconds.
    SurveyCount {
        count: u32,
        stamp: u64,
    },
}

/// One of a Gambler's Cache's lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WaveLine {
    /// A wave to clear within `seconds`.
    Started {
        wave: u32,
        of: u32,
        seconds: f64,
    },
    SecondsLeft(f64),
    /// The wave is cleared, lost, or the prize taken.
    Over,
}

/// A line the activity card follows.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// A World Event's line; `private` for an allegiance's own event.
    Event {
        private: bool,
        line: EventLine,
    },
    /// The claim's pay: the share of the event the character was present for, and the crate's
    /// reward as the server writes it ("2x").
    Pay {
        percent: u32,
        reward: String,
    },
    /// The claim is settled with nothing more to show: claimed already, or no share earned.
    Claimed,
    /// How many allegiance event rewards were taken today, and the day's most.
    Rewards {
        taken: u32,
        most: u32,
    },
    /// The day's allegiance event rewards are all taken: the time to the next, as the server
    /// writes it. `settled` once the claim was refused for it.
    NoReward {
        next: String,
        settled: bool,
    },
    Thread(ThreadLine),
    Wave(WaveLine),
}

/// The line `text`, when it is one of these.
#[must_use]
pub fn read(text: &str) -> Option<Line> {
    let text = text.trim();
    for (prefix, private) in [(WORLD_EVENT, false), (ALLEGIANCE_EVENT, true)] {
        if let Some(rest) = text.strip_prefix(prefix) {
            if let Some(line) = sheltered(rest) {
                return Some(Line::Thread(line));
            }
            if let Some(line) = no_reward(rest) {
                return Some(line);
            }
            return event(rest.trim()).map(|line| Line::Event { private, line });
        }
    }
    pay(text)
        .or_else(|| no_reward(text))
        .or_else(|| thread(text).map(Line::Thread))
        .or_else(|| wave(text).map(Line::Wave))
}

/// Whether `text` opens as one of a World Event's lines, which come as more than one chat type.
#[must_use]
pub fn is_event(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with(WORLD_EVENT) || text.starts_with(ALLEGIANCE_EVENT)
}

/// The whole number `text` opens with, and what follows it.
fn number(text: &str) -> Option<(u32, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    Some((text[..end].parse().ok()?, &text[end..]))
}

/// The whole number `text` ends with, and what stands before it.
fn number_at_end(text: &str) -> Option<(&str, u32)> {
    let start = text.rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| {
        i + text[i..].chars().next().map_or(1, char::len_utf8)
    });
    Some((&text[..start], text[start..].parse().ok()?))
}

/// How far from its town an event is, where `before` ends "a spot 18 clicks from": what stands
/// before that, and the clicks.
fn distance(before: &str) -> (&str, Option<u32>) {
    let head = before.trim_end();
    let far = head
        .strip_suffix(" clicks from")
        .or_else(|| head.strip_suffix(" click from"))
        .and_then(number_at_end);
    match far {
        Some((head, n)) => {
            let head = head.trim_end();
            (head.strip_suffix("a spot").unwrap_or(head), Some(n))
        }
        None => (before, None),
    }
}

/// The place in `text`, `Shoushi (33.4S, 72.6E)` or `a spot 18 clicks from Shoushi (33.9S, 74.1E)`,
/// with what stands before it and after the closing bracket. The town is the capitalized words
/// that end at the bracket.
fn place(text: &str) -> Option<(&str, Place, &str)> {
    let Some((span, at)) = find_places(text).into_iter().next() else {
        return far_place(text);
    };
    let byte = |chars: usize| {
        text.char_indices()
            .nth(chars)
            .map_or(text.len(), |(i, _)| i)
    };
    let (from, to) = (byte(span.start), byte(span.end));
    let before = text[..from].strip_suffix('(')?;
    let after = text[to..].strip_prefix(')')?;
    let named = before.trim_end();
    let mut start = named.len();
    for word in named.rsplit(' ') {
        if !word.chars().next().is_some_and(char::is_uppercase) {
            break;
        }
        start -= word.len();
        if start == 0 {
            break;
        }
        // The space before the word.
        start -= 1;
    }
    let town = named[start..].trim();
    let (before, clicks) = distance(&named[..start]);
    let place = Place {
        town: town.to_owned(),
        clicks,
        at: Some(at),
    };
    Some((before, place, after))
}

/// A place told by its distance alone, `a spot 18 clicks from Shoushi`: as [`place`], the town
/// being the capitalized words that follow.
fn far_place(text: &str) -> Option<(&str, Place, &str)> {
    const FROM: [&str; 2] = [" clicks from ", " click from "];
    let from = FROM.iter().find_map(|f| Some(text.find(f)? + f.len()))?;
    let (before, clicks) = distance(&text[..from]);
    let rest = &text[from..];
    let (mut end, mut next) = (0, 0);
    for word in rest.split_inclusive(' ') {
        if !word.chars().next().is_some_and(char::is_uppercase) {
            break;
        }
        let bare = word.trim_end_matches(|c: char| !c.is_alphanumeric());
        end = next + bare.len();
        next += word.len();
        // A comma or a full stop ends the town.
        if bare.len() < word.trim_end().len() {
            break;
        }
    }
    let place = Place {
        town: rest[..end].to_owned(),
        clicks: Some(clicks?),
        at: None,
    };
    (end > 0).then_some((before, place, &rest[end..]))
}

/// "`goal` at `town` (coordinates)" at the head of a line: the goal, the place when the line
/// gives one, and what follows it.
fn goal_and_place<'a>(text: &'a str, then: &str) -> Option<(String, Option<Place>, &'a str)> {
    if let Some((before, mut place, after)) = place(text) {
        let rest = after.strip_prefix(then)?;
        let head = before.trim_end();
        let goal = match head.strip_suffix(" at") {
            Some(goal) => goal,
            None => {
                // A place named in more words than its capitalized ones.
                let (goal, town) = head.rsplit_once(" at ")?;
                place.town = format!("{town} {}", place.town);
                goal
            }
        };
        return Some((goal.trim().to_owned(), Some(place), rest));
    }
    // An event somewhere with no coordinates: the goal is the words before "at".
    let (head, rest) = text.split_once(then)?;
    let (goal, _) = head.rsplit_once(" at ")?;
    Some((goal.trim().to_owned(), None, rest))
}

/// A World Event line, its prefix taken off.
fn event(text: &str) -> Option<EventLine> {
    let lead = if text.ends_with("Roughly a minute out.") {
        Some(60.0)
    } else if text.ends_with("Moments away.") {
        Some(20.0)
    } else {
        text.strip_suffix(" minutes out.")
            .and_then(|t| number_at_end(t).filter(|(head, _)| head.ends_with("Roughly ")))
            .map(|(_, minutes)| f64::from(minutes) * 60.0)
    };
    if let Some(lead) = lead {
        return Some(EventLine::Warning {
            place: place(text).map(|(_, place, _)| place),
            lead,
        });
    }
    if text.ends_with("defenders took part.") {
        return Some(EventLine::Ended {
            won: true,
            cache: true,
        });
    }
    if text.contains("A consolation cache remains") {
        return Some(EventLine::Ended {
            won: false,
            cache: true,
        });
    }
    if text.starts_with("The event at ")
        && (text.ends_with(" was cancelled.") || text.ends_with(" ended."))
    {
        return Some(EventLine::Ended {
            won: false,
            cache: false,
        });
    }
    if let Some(head) = text.strip_suffix(" seconds remain!") {
        return head
            .parse::<u32>()
            .ok()
            .map(|s| EventLine::SecondsLeft(f64::from(s)));
    }
    if let Some(head) = text.strip_suffix("% health!") {
        let (name, percent) = head.rsplit_once(" is at ")?;
        return Some(EventLine::BossHealth {
            name: name.to_owned(),
            percent: percent.parse::<u8>().ok()?.min(100),
        });
    }
    if text.ends_with('!') {
        if let Some((name, _)) = text.split_once(" has arrived at ") {
            let last = name
                .strip_prefix("The final champion, ")
                .and_then(|n| n.strip_suffix(','));
            return Some(EventLine::BossArrived {
                name: last.unwrap_or(name).to_owned(),
                champion: last.map(|_| Champion::Last),
            });
        }
    }
    if let Some(rest) = text.strip_prefix("Champion ") {
        if let Some(line) = champion(rest) {
            return Some(line);
        }
    }
    if text.contains(" has fallen. The next champion comes ")
        || text.contains(" has fallen. The final champion comes ")
    {
        return Some(EventLine::BossFallen);
    }
    if text.ends_with(" pour in!") {
        let (goal, place, _) = goal_and_place(text, " - ")?;
        return Some(EventLine::Started { goal, place });
    }
    if let Some((goal, place, rest)) = goal_and_place(text, ": ") {
        return Some(progress(goal, place, rest));
    }
    // The scene opening: a place, then the monsters' families in brackets.
    let (_, place, after) = place(text)?;
    (after.contains('(') && text.ends_with(')')).then_some(EventLine::Opening { place })
}

/// A progress line's tail: what the server says, then "Wave 9." and "9m57s remain." when given.
fn progress(goal: String, place: Option<Place>, rest: &str) -> EventLine {
    let mut said = rest.trim();
    let mut left = None;
    if let Some(head) = said.strip_suffix("s remain.") {
        let clock = head.rsplit(' ').next().unwrap_or("");
        if let Some((m, s)) = clock.split_once('m') {
            if let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.parse::<u32>()) {
                left = Some(f64::from(m * 60 + s));
                said = head[..head.len() - clock.len()].trim_end();
            }
        }
    }
    let mut wave = None;
    if let Some((head, n)) = said.strip_suffix('.').and_then(number_at_end) {
        if let Some(head) = head.strip_suffix("Wave ") {
            wave = Some(n);
            said = head.trim_end();
        }
    }
    EventLine::Progress {
        goal,
        place,
        said: said.to_owned(),
        wave,
        left,
    }
}

/// "2 of 6: The Red Reaping has come.": a Champion Rush's next champion.
fn champion(text: &str) -> Option<EventLine> {
    let (number_, rest) = number(text)?;
    let (of, rest) = number(rest.strip_prefix(" of ")?)?;
    let name = rest.strip_prefix(": ")?.strip_suffix(" has come.")?;
    Some(EventLine::BossArrived {
        name: name.to_owned(),
        champion: Some(Champion::Of(number_, of)),
    })
}

/// The day's allegiance event rewards: how many are taken, or that none is left.
fn no_reward(text: &str) -> Option<Line> {
    if let Some(rest) = text.strip_prefix("Allegiance event rewards today: ") {
        let (taken, rest) = number(rest)?;
        let (most, _) = number(rest.strip_prefix(" of ")?)?;
        return Some(Line::Rewards { taken, most });
    }
    let rest = text
        .strip_prefix("You have already taken ")
        .or_else(|| text.strip_prefix("Your household has already taken "))?;
    let (_, rest) = number(rest)?;
    let rest = rest.strip_prefix(" allegiance event reward")?;
    let (said, next) = rest.split_once(" You can take another in ")?;
    Some(Line::NoReward {
        next: next.trim_end_matches('.').to_owned(),
        settled: !said.contains("so this event will not give you one"),
    })
}

/// The claim's lines, which come to the character alone.
fn pay(text: &str) -> Option<Line> {
    if let Some(rest) = text.strip_prefix("You were present for ") {
        let (percent, rest) = number(rest)?;
        let rest = rest.strip_prefix("% of the event.")?;
        let reward = rest
            .split_once(" carries a ")
            .and_then(|(_, r)| r.strip_suffix(" reward."))
            .unwrap_or("");
        return Some(Line::Pay {
            percent,
            reward: reward.to_owned(),
        });
    }
    let settled = text == "You have already claimed your reward from this event."
        || text == "Another character on your account has already claimed this event's reward."
        || text == "A reward for this event has already been claimed from your connection."
        || text.ends_with("so you receive a Non Participation Award.")
        || text.ends_with("the event's claim window is closed.")
        || text.ends_with("holds nothing for an event that ended this way.");
    settled.then_some(Line::Claimed)
}

/// "5 minutes", "1 minute" or "30 seconds" as seconds.
fn span(text: &str) -> Option<f64> {
    let (n, unit) = number(text)?;
    match unit.trim() {
        "minute" | "minutes" => Some(f64::from(n) * 60.0),
        "second" | "seconds" => Some(f64::from(n)),
        _ => None,
    }
}

/// What a World Event line says of the character's own Thread.
fn sheltered(text: &str) -> Option<ThreadLine> {
    let (_, yours) = text.split_once(". Your Thread is ")?;
    if yours.starts_with("safe") {
        return Some(ThreadLine::Sheltered);
    }
    let (minutes, rest) = number(yours.strip_prefix("held for ")?)?;
    rest.starts_with(" more minute")
        .then(|| ThreadLine::ShelterEnds {
            seconds: f64::from(minutes) * 60.0,
        })
}

fn thread(text: &str) -> Option<ThreadLine> {
    // At sign-in, in place of the line that it still stands.
    if text.starts_with("Your Thread is being held during the World Event.") {
        return Some(ThreadLine::Sheltered);
    }
    if let Some(rest) = text.strip_prefix("Monsters killed ") {
        let (killed, rest) = number(rest)?;
        let (needed, rest) = number(rest.strip_prefix('/')?)?;
        let rest = rest.strip_prefix('.')?;
        return Some(ThreadLine::Kills {
            killed,
            needed,
            boss_left: rest.contains("Boss still remaining"),
        });
    }
    if let Some((_, rest)) = text.split_once(" opens a way into ") {
        let (dungeon, rest) = rest.split_once(". It will bring you back ")?;
        return Some(ThreadLine::Opened {
            dungeon: dungeon.to_owned(),
            entries: number(rest)?.0,
        });
    }
    if let Some(rest) = text.strip_prefix("You step back into ") {
        if let Some((dungeon, rest)) = rest.split_once(". Entries left: ") {
            return Some(ThreadLine::SteppedBack {
                dungeon: dungeon.to_owned(),
                entries: Some(number(rest)?.0),
            });
        }
        let (dungeon, _) = rest.split_once(". It is cleared")?;
        return Some(ThreadLine::SteppedBack {
            dungeon: dungeon.to_owned(),
            entries: None,
        });
    }
    if let Some(rest) = text.strip_prefix("Your Thread in ") {
        if let Some(dungeon) = rest
            .split_once(" is still open.")
            .map(|(dungeon, _)| dungeon)
        {
            return Some(ThreadLine::StillOpen {
                dungeon: dungeon.to_owned(),
            });
        }
        let (dungeon, rest) = rest.split_once(" collapses in ")?;
        let time = rest.split_once('.').map_or(rest, |(time, _)| time);
        return Some(ThreadLine::Collapses {
            dungeon: dungeon.to_owned(),
            seconds: span(time)?,
        });
    }
    if let Some((dungeon, rest)) = text.split_once(" is cleared. Your ") {
        return (rest.starts_with("gem ") || rest.starts_with("key ")).then(|| {
            ThreadLine::Cleared {
                dungeon: dungeon.to_owned(),
            }
        });
    }
    if text.contains("Thread Cache has formed") {
        return Some(ThreadLine::CacheFormed);
    }
    if text.starts_with("Your Thread Cache could not find room") {
        return Some(ThreadLine::CacheBlocked);
    }
    let crumbled = text
        .strip_prefix("Your ")
        .and_then(|t| t.strip_suffix(" crumbles to dust."))
        .is_some_and(|gem| gem.contains("Thread"));
    if crumbled
        || text == "The dungeon collapses around you."
        || text.starts_with("The Thread unravels")
        || text.starts_with("Your guide thread closed before it was cleared.")
    {
        return Some(ThreadLine::Closed);
    }
    if let Some(rest) = text.strip_prefix("Your survey is filed. The ledger counts ") {
        return Some(ThreadLine::Survey(number(rest)?.0));
    }
    if let Some(rest) = text.strip_prefix("dyndungeonsurveycount - ") {
        let (count, rest) = number(rest)?;
        let (stamp, _) = rest.strip_prefix(" solves (")?.split_once(')')?;
        return Some(ThreadLine::SurveyCount {
            count,
            stamp: stamp.parse().ok()?,
        });
    }
    if text == "You have no dungeon open." {
        return Some(ThreadLine::NoneOpen);
    }
    status(text)
}

/// `/dd status`: "`dungeon`: `state`, trash=12/60 (need 35), boss alive, progress=..., closes in
/// 104 min."
fn status(text: &str) -> Option<ThreadLine> {
    let (head, rest) = text.split_once(", trash=")?;
    let (dungeon, state) = head.rsplit_once(": ")?;
    let (killed, rest) = number(rest)?;
    let (_, rest) = rest.split_once(" (need ")?;
    let (needed, rest) = number(rest)?;
    let (_, rest) = rest.split_once(", boss ")?;
    let boss_left = match rest.split(',').next()? {
        "alive" => Some(true),
        "slain" => Some(false),
        _ => None,
    };
    let (_, rest) = rest.split_once("closes in ")?;
    let (minutes, rest) = number(rest)?;
    rest.starts_with(" min").then(|| ThreadLine::Status {
        dungeon: dungeon.to_owned(),
        cleared: state.eq_ignore_ascii_case("cleared"),
        killed,
        needed,
        boss_left,
        minutes,
    })
}

fn wave(text: &str) -> Option<WaveLine> {
    if let Some((_, rest)) = text.split_once(" the Gambler's Cache. Wave ") {
        let (wave, rest) = number(rest)?;
        let (of, rest) = number(rest.strip_prefix(" of ")?)?;
        let (_, rest) = rest.split_once(" within ")?;
        let (seconds, rest) = number(rest)?;
        return rest.starts_with(" second").then_some(WaveLine::Started {
            wave,
            of,
            seconds: f64::from(seconds),
        });
    }
    if let Some(head) = text.strip_suffix(" seconds remain to clear the wave!") {
        return head
            .parse::<u32>()
            .ok()
            .map(|s| WaveLine::SecondsLeft(f64::from(s)));
    }
    let cleared = text
        .strip_prefix("Wave ")
        .and_then(number)
        .is_some_and(|(_, rest)| rest.starts_with(" of ") && rest.contains(" cleared."));
    let over = cleared
        || text.starts_with("The wave outlasted you.")
        || text.starts_with("No one is left to claim it.")
        || text.ends_with(" takes the Gambler's Cache's prize.")
        || text.starts_with("Encounter prize: ");
    over.then_some(WaveLine::Over)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(text: &str) -> Option<EventLine> {
        match read(text)? {
            Line::Event {
                private: false,
                line,
            } => Some(line),
            _ => None,
        }
    }

    fn thread(text: &str) -> Option<ThreadLine> {
        match read(text)? {
            Line::Thread(line) => Some(line),
            _ => None,
        }
    }

    fn at(town: &str, ns: f64, ew: f64) -> Place {
        Place {
            town: town.to_owned(),
            clicks: None,
            at: Some((ns, ew)),
        }
    }

    #[test]
    fn an_event_told_by_its_distance_names_one_town_in_all_its_lines() {
        let coordinates = Some((-60.1, 88.0));
        for (words, at) in [
            ("Ayan Baqur (60.1S, 88.0E)", coordinates),
            ("Ayan Baqur", None),
        ] {
            let place = |clicks| {
                Some(Place {
                    town: "Ayan Baqur".into(),
                    clicks: Some(clicks),
                    at,
                })
            };
            let far = format!("a spot 18 clicks from {words}");
            for warning in [
                format!("[World Event] A low rumble can be felt coming from {far}. Roughly a minute out."),
                format!("[World Event] Something is stirring at {far}, and it is not the wind. Roughly a minute out."),
                format!("[World Event] Birds have scattered from {far} and will not return. Roughly a minute out."),
            ] {
                assert_eq!(
                    event(&warning),
                    Some(EventLine::Warning {
                        place: place(18),
                        lead: 60.0
                    }),
                    "{warning}"
                );
            }
            assert_eq!(
                event(&format!("[World Event] The weave knots itself into a spiral near {far}. (the Bonehides and the Ghosts)")),
                place(18).map(|place| EventLine::Opening { place })
            );
            assert_eq!(
                event(&format!("[World Event] Slay the Champion at {far} - the Bonehides and the Ghosts pour in!")),
                Some(EventLine::Started {
                    goal: "Slay the Champion".into(),
                    place: place(18)
                })
            );
            assert_eq!(
                event(&format!("[World Event] The Battle at a spot 1 click from {words}: The wards hold. Wave 9. 9m57s remain.")),
                Some(EventLine::Progress {
                    goal: "The Battle".into(),
                    place: place(1),
                    said: "The wards hold.".into(),
                    wave: Some(9),
                    left: Some(597.0)
                })
            );
        }
    }

    #[test]
    fn a_world_event_s_warnings_name_the_town_and_how_long() {
        assert_eq!(
            event("[World Event] The stones underfoot are humming near Qalaba'r (74.6S, 19.4E). Roughly a minute out."),
            Some(EventLine::Warning {
                place: Some(at("Qalaba'r", -74.6, 19.4)),
                lead: 60.0
            })
        );
        assert_eq!(
            event("[World Event] Something is stirring at Lin (54.2S, 73.5E), and it is not the wind. Roughly a minute out."),
            Some(EventLine::Warning {
                place: Some(at("Lin", -54.2, 73.5)),
                lead: 60.0
            })
        );
        // The other two hints, and a town of two words.
        assert_eq!(
            event("[World Event] Smoke is rising over Fort Tethana (1.4N, 71.5W), and no fire is lit. Roughly 5 minutes out."),
            Some(EventLine::Warning {
                place: Some(at("Fort Tethana", 1.4, -71.5)),
                lead: 300.0
            })
        );
        assert_eq!(
            event("[World Event] Something stirs out of sight. Moments away."),
            Some(EventLine::Warning {
                place: None,
                lead: 20.0
            })
        );
        assert_eq!(
            read("[Allegiance Event] The stones underfoot are humming near Plateau (44.0N, 42.9W). Roughly a minute out."),
            Some(Line::Event {
                private: true,
                line: EventLine::Warning {
                    place: Some(at("Plateau", 44.0, -42.9)),
                    lead: 60.0
                }
            })
        );
    }

    #[test]
    fn a_world_event_s_start_and_progress_give_the_goal_wave_and_time_left() {
        assert_eq!(
            event("[World Event] A rift yawns open in the sky above Qalaba'r (74.6S, 19.4E). (the Winter Snowmen and the Snow Tuskers)"),
            Some(EventLine::Opening {
                place: at("Qalaba'r", -74.6, 19.4)
            })
        );
        assert_eq!(
            event("[World Event] A fire portal tears open near Tou-Tou (30.4S, 94.6E), framed by pillars of living flame! (the Fiuns and the Mattekars)"),
            Some(EventLine::Opening {
                place: at("Tou-Tou", -30.4, 94.6)
            })
        );
        assert_eq!(
            event("[World Event] Slay the Champion at Qalaba'r (74.6S, 19.4E) - the Winter Snowmen and the Snow Tuskers pour in!"),
            Some(EventLine::Started {
                goal: "Slay the Champion".into(),
                place: Some(at("Qalaba'r", -74.6, 19.4))
            })
        );
        assert_eq!(
            event("[World Event] Slay the Champion at Shoushi (33.4S, 72.6E): Marrow the Tall has not yet appeared Wave 3. 13m59s remain."),
            Some(EventLine::Progress {
                goal: "Slay the Champion".into(),
                place: Some(at("Shoushi", -33.4, 72.6)),
                said: "Marrow the Tall has not yet appeared".into(),
                wave: Some(3),
                left: Some(839.0)
            })
        );
        assert_eq!(
            event("[World Event] The Battle at Yaraq (21.6S, 1.8W): 2 of 2 warlords stand. 4:58 to bring them down. Wave 15. 4m55s remain."),
            Some(EventLine::Progress {
                goal: "The Battle".into(),
                place: Some(at("Yaraq", -21.6, -1.8)),
                said: "2 of 2 warlords stand. 4:58 to bring them down.".into(),
                wave: Some(15),
                left: Some(295.0)
            })
        );
        // No wave and no clock, and a place with no coordinates.
        assert_eq!(
            event("[World Event] Shatter the Pillars at the old ford: The wards hold."),
            Some(EventLine::Progress {
                goal: "Shatter the Pillars".into(),
                place: None,
                said: "The wards hold.".into(),
                wave: None,
                left: None
            })
        );
        assert_eq!(
            event("[World Event] 30 seconds remain!"),
            Some(EventLine::SecondsLeft(30.0))
        );
    }

    #[test]
    fn a_world_event_s_boss_and_ending_are_read() {
        assert_eq!(
            event("[World Event] Marrow the Tall has arrived at Shoushi (33.4S, 72.6E)!"),
            Some(EventLine::BossArrived {
                name: "Marrow the Tall".into(),
                champion: None
            })
        );
        assert_eq!(
            event("[World Event] Marrow the Tall is at 75% health!"),
            Some(EventLine::BossHealth {
                name: "Marrow the Tall".into(),
                percent: 75
            })
        );
        let won = Some(EventLine::Ended {
            won: true,
            cache: true,
        });
        assert_eq!(
            event("[World Event] Marrow the Tall has been slain at Shoushi (33.4S, 72.6E)! Ardent struck the final blow. Most kills: Ardent (56). 27 defenders took part."),
            won
        );
        assert_eq!(
            event("[World Event] Both warlords have fallen near Yaraq (21.6S, 1.8W). Ardent secured the most kills. Most kills: Ardent (134). 28 defenders took part."),
            won
        );
        assert_eq!(
            event("[World Event] The defenders at Shoushi (33.4S, 72.6E) were too few. A consolation cache remains for a short while."),
            Some(EventLine::Ended {
                won: false,
                cache: true
            })
        );
        assert_eq!(
            event("[World Event] The event at Shoushi (33.4S, 72.6E) was cancelled."),
            Some(EventLine::Ended {
                won: false,
                cache: false
            })
        );
        // Lines of the event's telling, and another system's under the same prefix.
        for told in [
            "[World Event] The warlords turn on everyone else.",
            "[World Event] The warlords step through. They settle their own feud first.",
            "[World Event] The Drift tears open over Patriarch's Valley! Captain Tulmada has gone down to the valley floor to hold the rift closed - defend him!",
        ] {
            assert_eq!(read(told), None, "{told}");
        }
    }

    #[test]
    fn a_champion_rush_names_each_champion_and_which_it_is() {
        assert_eq!(
            event("[World Event] Champion 2 of 6: The Red Reaping has come."),
            Some(EventLine::BossArrived {
                name: "The Red Reaping".into(),
                champion: Some(Champion::Of(2, 6))
            })
        );
        for fallen in [
            "[World Event] The Red Reaping has fallen. The next champion comes now.",
            "[World Event] The Violet Wake has fallen. The final champion comes now.",
        ] {
            assert_eq!(event(fallen), Some(EventLine::BossFallen), "{fallen}");
        }
        assert_eq!(
            event("[World Event] The final champion, Vhaleth, Matron of the Black Clutch, has arrived at Shoushi (33.4S, 72.6E)!"),
            Some(EventLine::BossArrived {
                name: "Vhaleth, Matron of the Black Clutch".into(),
                champion: Some(Champion::Last)
            })
        );
    }

    #[test]
    fn the_day_s_allegiance_event_rewards_are_counted_and_run_out() {
        assert_eq!(
            read("Allegiance event rewards today: 1 of 3."),
            Some(Line::Rewards { taken: 1, most: 3 })
        );
        let none = |settled| {
            Some(Line::NoReward {
                next: "3h 5m".into(),
                settled,
            })
        };
        for prefix in ["[World Event] ", "[Allegiance Event] ", ""] {
            assert_eq!(
                read(&format!("{prefix}You have already taken 3 allegiance event rewards today, so this event will not give you one. You can take another in 3h 5m.")),
                none(false)
            );
        }
        assert_eq!(
            read("Your household has already taken 1 allegiance event reward today. You can take another in 3h 5m."),
            none(true)
        );
        assert_eq!(read("You have already taken 3 steps."), None);
    }

    #[test]
    fn the_claim_s_lines_give_the_pay() {
        assert_eq!(
            read("You were present for 100% of the event. Your Event Crate carries a 2x reward."),
            Some(Line::Pay {
                percent: 100,
                reward: "2x".into()
            })
        );
        assert_eq!(
            read("You were present for 23% of the event. Your Event Crate carries a 0.47x reward."),
            Some(Line::Pay {
                percent: 23,
                reward: "0.47x".into()
            })
        );
        for settled in [
            "You have already claimed your reward from this event.",
            "You came too late, so you receive a Non Participation Award.",
            "The cache is shut: the event's claim window is closed.",
        ] {
            assert_eq!(read(settled), Some(Line::Claimed), "{settled}");
        }
        assert_eq!(
            read("You participated for 100% of the event: 474,723,360 experience, 94,945 luminance and 20 legendary key uses."),
            None
        );
    }

    #[test]
    fn a_thread_s_lines_give_its_dungeon_entries_kills_and_end() {
        assert_eq!(
            thread("The Thread Gem opens a way into Daiklos Dungeon. It will bring you back 3 more time(s) while the dungeon stands."),
            Some(ThreadLine::Opened {
                dungeon: "Daiklos Dungeon".into(),
                entries: 3
            })
        );
        assert_eq!(
            thread("You step back into Crystal Mine. Entries left: 3."),
            Some(ThreadLine::SteppedBack {
                dungeon: "Crystal Mine".into(),
                entries: Some(3)
            })
        );
        assert_eq!(
            thread("You step back into Crystal Mine. It is cleared."),
            Some(ThreadLine::SteppedBack {
                dungeon: "Crystal Mine".into(),
                entries: None
            })
        );
        assert_eq!(
            thread("Monsters killed 12/35. Boss still remaining."),
            Some(ThreadLine::Kills {
                killed: 12,
                needed: 35,
                boss_left: true
            })
        );
        assert_eq!(
            thread("Monsters killed 34/35."),
            Some(ThreadLine::Kills {
                killed: 34,
                needed: 35,
                boss_left: false
            })
        );
        let cleared = Some(ThreadLine::Cleared {
            dungeon: "Daiklos Dungeon".into(),
        });
        assert_eq!(
            thread("Daiklos Dungeon is cleared. Your gem will bring you back if you fall; it crumbles when you leave by recall or the exit portal."),
            cleared
        );
        assert_eq!(
            thread("Daiklos Dungeon is cleared. Your key still opens it."),
            cleared
        );
        assert_eq!(
            thread("Your Thread Cache has formed nearby."),
            Some(ThreadLine::CacheFormed)
        );
        assert_eq!(
            thread("A Thread Cache has formed over there."),
            Some(ThreadLine::CacheFormed)
        );
        assert_eq!(
            thread("Your Thread Cache could not find room here."),
            Some(ThreadLine::CacheBlocked)
        );
        for gone in [
            "Your Thread Gem crumbles to dust.",
            "The dungeon collapses around you.",
            "Your guide thread closed before it was cleared. A fresh level 150 Guide Fragment is in your pack. Load and press it as before.",
        ] {
            assert_eq!(thread(gone), Some(ThreadLine::Closed), "{gone}");
        }
        assert_eq!(read("Your Mana Stone crumbles to dust."), None);
    }

    #[test]
    fn a_thread_held_for_a_world_event_is_told_from_the_event_s_own_lines() {
        for (text, line) in [
            (
                "[World Event] A World Event is starting at Shoushi. Your Thread is safe: it waits for you.",
                ThreadLine::Sheltered,
            ),
            (
                "[World Event] A World Event is starting. Your Thread is safe: it waits for you.",
                ThreadLine::Sheltered,
            ),
            (
                "[World Event] The World Event is over. Your Thread is held for 15 more minutes: go back.",
                ThreadLine::ShelterEnds { seconds: 900.0 },
            ),
            (
                "Your Thread is being held during the World Event. Go back after it.",
                ThreadLine::Sheltered,
            ),
        ] {
            assert_eq!(read(text), Some(Line::Thread(line)), "{text}");
        }
        let trial =
            "[World Event] The World Event is over. Your trial is held for 15 more minutes.";
        assert!(!matches!(read(trial), Some(Line::Thread(_))));
    }

    #[test]
    fn a_thread_s_collapse_survey_and_status_lines_are_read() {
        let collapses = |text: &str| match thread(text) {
            Some(ThreadLine::Collapses { dungeon, seconds }) => Some((dungeon, seconds)),
            _ => None,
        };
        let tunnels = "Blighted Rank Moarsman Tunnels".to_owned();
        assert_eq!(
            collapses("Your Thread in Blighted Rank Moarsman Tunnels collapses in 5 minutes. Use your Thread Gem to step back in before then."),
            Some((tunnels.clone(), 300.0))
        );
        assert_eq!(
            collapses("Your Thread in Blighted Rank Moarsman Tunnels collapses in 1 minute. Use your Thread Gem to step back in before then."),
            Some((tunnels.clone(), 60.0))
        );
        assert_eq!(
            collapses("Your Thread in Blighted Rank Moarsman Tunnels collapses in 30 seconds."),
            Some((tunnels.clone(), 30.0))
        );
        assert_eq!(
            thread("Your Thread in Blighted Rank Moarsman Tunnels is still open."),
            Some(ThreadLine::StillOpen { dungeon: tunnels })
        );
        assert_eq!(
            thread("Your survey is filed. The ledger counts 2 under your name today."),
            Some(ThreadLine::Survey(2))
        );
        assert_eq!(
            thread("dyndungeonsurveycount - 2 solves (1797803068)\"Dynamic Dungeons: filed surveys inside the current window (server-incremented).\" -1 0"),
            Some(ThreadLine::SurveyCount {
                count: 2,
                stamp: 1_797_803_068
            })
        );
        assert_eq!(
            thread("Daiklos Dungeon: Active, trash=12/60 (need 35), boss alive, progress=34%/58%, closes in 104 min."),
            Some(ThreadLine::Status {
                dungeon: "Daiklos Dungeon".into(),
                cleared: false,
                killed: 12,
                needed: 35,
                boss_left: Some(true),
                minutes: 104
            })
        );
        assert_eq!(
            thread("You have no dungeon open."),
            Some(ThreadLine::NoneOpen)
        );
    }

    #[test]
    fn a_gambler_s_cache_wave_gives_its_seconds_and_its_end() {
        let wave = |text: &str| match read(text) {
            Some(Line::Wave(w)) => Some(w),
            _ => None,
        };
        assert_eq!(
            wave("Ardent deepens the Gambler's Cache. Wave 1 of 4 pours through the portals! Clear it within 60 seconds!"),
            Some(WaveLine::Started {
                wave: 1,
                of: 4,
                seconds: 60.0
            })
        );
        assert_eq!(
            wave("Ardent deepens the Gambler's Cache. Wave 4 of 4 pours through the portals! Clear it within 105 seconds!"),
            Some(WaveLine::Started {
                wave: 4,
                of: 4,
                seconds: 105.0
            })
        );
        assert_eq!(
            wave("10 seconds remain to clear the wave!"),
            Some(WaveLine::SecondsLeft(10.0))
        );
        for over in [
            "Wave 1 of 4 cleared. The prize may grow. Use the cache to deepen again or take your winnings.",
            "The wave outlasted you.",
            "Ardent takes the Gambler's Cache's prize.",
            "Encounter prize: 7 bags of salvage (Amethyst, Green Jade, Obsidian x4, Tourmaline). (deepened 4 times)",
        ] {
            assert_eq!(wave(over), Some(WaveLine::Over), "{over}");
        }
        // The question before a wave is no wave.
        assert_eq!(
            read("Deepen the Gambler's Cache? Wave 2 of 4 would come, to clear within 75 seconds."),
            None
        );
    }
}
