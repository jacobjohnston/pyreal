//! Which community server a session is on, from Pyreal's list of known servers
//! (`pyreal-plugin-host`'s `known_servers.toml`, which the client copies into
//! [`crate::config::Config::known_servers`]): matched by the host the client connected to, then by
//! the world name the server gave at login.

//!
//! [`facts`](crate::known_servers::facts) is what Pyreal knows of a server's own rules, by its id in that list: a server not
//! in the table plays by the original game's. The numbers were read in each server's public
//! source, at the commit its row names. A live server may be set differently, so where a server
//! says a value itself that value wins, and no number here refuses the player anything unless
//! it is sure.

use pyreal_primitives::ObjectId;
use pyreal_rules::advancement::{LevelGrowth, LevelsPastTable};
use pyreal_rules::fellowship::{EvenShares, EvenSplit, Rules, NO_LIMIT};

/// DreamWeave's id in the list.
pub const DREAMWEAVE: &str = "dreamweave";

/// What Pyreal knows of a server's own rules.
#[derive(Debug, Clone, Copy)]
pub struct ServerFacts {
    /// The id in the list the facts belong to; empty for the original game's.
    pub id: &'static str,
    /// How many a fellowship holds and how it shares.
    pub fellowship: Rules,
    /// How levels go on past the experience table's last; `None` where they end there.
    pub levels: Option<LevelsPastTable>,
    /// What enlightenment asks; `None` on a server without it.
    pub enlightenment: Option<Enlightenment>,
    /// The command that lists the character's quests.
    pub quests: QuestCommand,
    /// How the server refuses that command too soon after another; `None` where Pyreal knows of
    /// no such wait.
    pub quests_wait: Option<QuestWait>,
    /// How much chat the server takes; `None` where Pyreal knows of no limit.
    pub chat: Option<ChatPace>,
}

/// The command a server lists the character's quests with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestCommand {
    /// `/myquests`, one line a quest, with no line after the last.
    MyQuests,
    /// `@questlog`, one marked line a quest and a marked last line.
    QuestLog,
}

impl QuestCommand {
    /// The command as it is typed.
    #[must_use]
    pub const fn command(self) -> &'static str {
        match self {
            Self::MyQuests => "/myquests",
            Self::QuestLog => "@questlog",
        }
    }
}

/// A server's wait between two commands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuestWait {
    /// How the line that refuses the second begins.
    pub refusal: &'static str,
    /// Seconds until it takes one.
    pub seconds: f64,
}

/// How much chat a server takes from a character before it drops lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChatPace {
    /// The most lines in [`Self::window`] seconds.
    pub lines: usize,
    pub window: f64,
    /// The most lines of the same words in [`Self::repeat_window`] seconds.
    pub repeats: usize,
    pub repeat_window: f64,
    /// Whole lines the server counts apart from chat: queries a client sends by itself.
    pub apart: &'static [&'static str],
}

/// What a server's enlightenment asks and does.
#[derive(Debug, Clone, Copy)]
pub struct Enlightenment {
    /// The level the first asks for, and how much higher each one after it is.
    pub level: u32,
    pub level_step: u32,
    /// The most times a character can enlighten; `None` for no limit.
    pub most: Option<u32>,
    /// The first enlightenment that asks for the luminance auras; `None` where none does.
    pub auras_from: Option<u32>,
    /// The first enlightenment that asks for Master in a society; `None` where none does.
    pub society_from: Option<u32>,
    pub slots: FreeSlots,
    /// What the character's enlightenment property reads after each one, where it is not simply
    /// their number.
    pub property_steps: &'static [i32],
    /// What else the enlightenment asks, which Pyreal can't check, for the one numbered.
    pub asks_also: fn(u32) -> Option<String>,
    /// `{title}` stands where the title it earns goes.
    pub gain: &'static str,
    pub lose: &'static str,
    pub keep: &'static str,
    /// Where or how the character enlightens.
    pub place: &'static str,
}

impl Enlightenment {
    /// How many times a character whose enlightenment property reads `value` has enlightened.
    #[must_use]
    pub fn times(&self, value: i32) -> u32 {
        if self.property_steps.is_empty() {
            return u32::try_from(value).unwrap_or(0);
        }
        let done = self.property_steps.iter().filter(|&&v| v <= value).count();
        u32::try_from(done).unwrap_or(0)
    }

    /// The level the enlightenment after `done` asks for.
    #[must_use]
    pub const fn level_after(&self, done: u32) -> u32 {
        self.level
            .saturating_add(self.level_step.saturating_mul(done))
    }
}

/// The free main pack slots an enlightenment asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreeSlots {
    Count(u32),
    /// One for each item worn, and one more.
    WornAndOne,
}

/// The end of retail's enlightenment, as the servers built on its data keep it.
const RETAIL_ENLIGHTENMENT: Enlightenment = Enlightenment {
    level: 275,
    level_step: 0,
    most: Some(5),
    auras_from: Some(1),
    society_from: Some(1),
    slots: FreeSlots::Count(25),
    property_steps: &[],
    asks_also: |_| None,
    gain: "1 point in every skill. 2 points of Vitality. {title} An attribute reset certificate.",
    lose: "All experience. You start again at level 1. Luminance and auras, but for the skill credit auras. Aetheria and luminance gain, until you earn them again.",
    keep: "Augmentations and skill credits. Quest flags and kill tasks. Buffs and your spellbook. Your society, after its test again.",
    place: "You enlighten at the Font of Enlightenment and Rebirth in the Temple of the Font.",
};

/// The original game's rules.
pub const RETAIL: ServerFacts = ServerFacts {
    id: "",
    fellowship: Rules::RETAIL,
    levels: None,
    enlightenment: Some(RETAIL_ENLIGHTENMENT),
    quests: QuestCommand::MyQuests,
    quests_wait: None,
    chat: None,
};

/// How far past level 275 the servers built on the same level code go: each step 1.4234603%
/// longer than the one before, and a skill credit every 5 levels.
const BY_A_FIXED_RATE: LevelsPastTable = LevelsPastTable {
    growth: LevelGrowth::Rate(0.014_234_603),
    top: None,
    total_cap: i64::MAX.unsigned_abs(),
    credit_every: 5,
};

/// The wait of the servers whose `/myquests` answers once a minute.
const ONCE_A_MINUTE: QuestWait = QuestWait {
    refusal: "[MyQuests] This command may only be run once",
    seconds: 60.0,
};

/// Every server whose rules Pyreal knows, by id.
static KNOWN: [ServerFacts; 6] = [
    // Twenty members, the group's total held at nine's from nine members up (2.7, so 0.3 each at
    // nine), and the even flag as the server sends it. It retired enlightenment in August 2026.
    ServerFacts {
        id: DREAMWEAVE,
        fellowship: Rules {
            max_members: 20,
            max_is_sure: true,
            shares: EvenShares::Plateau { total: 2.7 },
            even: EvenSplit::AsSent,
        },
        levels: Some(LevelsPastTable {
            growth: LevelGrowth::TableRatio,
            top: None,
            total_cap: (i64::MAX / 2).unsigned_abs(),
            credit_every: 25,
        }),
        enlightenment: None,
        ..RETAIL
    },
    // rkroska/ACECustom 5e0fe27c5, 2026-12-27. The live server may set: the fellowship limit (none
    // by default) and what each enlightenment costs.
    ServerFacts {
        id: "infinite-leaftide",
        fellowship: Rules {
            max_members: NO_LIMIT,
            max_is_sure: false,
            shares: EvenShares::Table {
                shares: &[
                    1.0, 0.75, 0.6, 0.55, 0.5, 0.45, 0.4, 0.35, 0.32, 0.29, 0.268, 0.248, 0.232,
                    0.218, 0.206, 0.196, 0.186, 0.178, 0.171, 0.164, 0.158, 0.152, 0.147, 0.143,
                    0.139, 0.135, 0.131, 0.128,
                ],
                past: 0.125,
            },
            even: EvenSplit::AsSent,
        },
        levels: Some(BY_A_FIXED_RATE),
        enlightenment: Some(Enlightenment {
            level_step: 1,
            most: None,
            auras_from: Some(11),
            society_from: Some(31),
            slots: FreeSlots::WornAndOne,
            asks_also: |n| {
                (n > 5).then(|| {
                    "The server also asks for Enlightenment Tokens or other items, and further on for luminance and quests. It names what is missing when you type /enlighten.".to_owned()
                })
            },
            gain: "1 point in every skill. 2 points of Vitality. {title}",
            lose: "All experience. You start again at level 1, unless a Level Retention Stone keeps your level. Your skill training. Your buffs.",
            keep: "Unassigned experience. Raised attributes. Augmentations and luminance auras. Your spellbook. Your society, after its test again.",
            place: "Type /enlighten outside a dungeon, in peace mode, without a vitae penalty.",
            ..RETAIL_ENLIGHTENMENT
        }),
        quests_wait: Some(ONCE_A_MINUTE),
        ..RETAIL
    },
    // xxtindalexx/Conquest-ACE 4c5f9be1d, 2026-08-31, and its test branch at 4e26b4fd3 alike. The
    // live server may set the fellowship limit.
    ServerFacts {
        id: "conquest",
        fellowship: Rules {
            max_members: 14,
            max_is_sure: false,
            shares: EvenShares::Table {
                shares: &[1.0, 0.75, 0.6, 0.55, 0.5, 0.45, 0.4, 0.35, 0.32],
                past: 0.3,
            },
            even: EvenSplit::AsSent,
        },
        levels: Some(LevelsPastTable {
            top: Some(300),
            ..BY_A_FIXED_RATE
        }),
        enlightenment: Some(Enlightenment {
            level: 300,
            most: Some(100),
            auras_from: Some(11),
            society_from: Some(31),
            asks_also: |n| Some(conquest_cost(n)),
            gain: "1 point in every skill and attribute. 2 points of Vitality. {title} An Enlightenment Token.",
            lose: "All experience, assigned or not. You start again at level 1. Your skill training. Your buffs.",
            keep: "Raised attributes. Augmentations and luminance auras. Aetheria. Your spellbook. Your society, after its test again.",
            place: "Type /enlighten outside a dungeon, in peace mode, without a vitae penalty.",
            ..RETAIL_ENLIGHTENMENT
        }),
        quests_wait: Some(ONCE_A_MINUTE),
        ..RETAIL
    },
    // FtuoilXelrash/hollowtide-server cf6447aaa, 2026-11-10, a copy of the server's own source.
    // The live server may set the chat limits.
    ServerFacts {
        id: "hollowtide",
        fellowship: NINE_AT_THIRTY,
        quests: QuestCommand::QuestLog,
        chat: Some(ChatPace {
            lines: 6,
            window: 10.0,
            repeats: 2,
            repeat_window: 30.0,
            apart: &["@questlog", "@myquests", "@time", "@pop", "@features"],
        }),
        ..RETAIL
    },
    // AzraelTL/JawnTide bd4a09bf4, 2026-12-29. The live server may switch enlightenment off.
    ServerFacts {
        id: "jawntide",
        fellowship: NINE_AT_THIRTY,
        enlightenment: Some(Enlightenment {
            auras_from: None,
            society_from: None,
            property_steps: &[3, 5, 7, 9, 10],
            gain: "Points in every skill and attribute, and Vitality. A new perk each time. {title} An attribute reset certificate.",
            lose: "All experience. You start again at level 1 and gain experience more slowly each time. Raised attributes and your skill training.",
            keep: "Augmentations and luminance auras. Aetheria. Your society. Quest flags.",
            ..RETAIL_ENLIGHTENMENT
        }),
        // One wait for every player command, the house query at login among them.
        quests_wait: Some(QuestWait {
            refusal: "To prevent abuse, you can only issue this",
            seconds: 3.0,
        }),
        ..RETAIL
    },
    // Read at sedrosken/DarkDestiny 41e9d1ca7 (2026-12-28). Ten members, a number in its code and
    // not a setting. The level all must be at to share evenly is a setting, so the even flag is
    // the server's. Its ruleset ends levels at 126, far below enlightenment's.
    ServerFacts {
        id: "dark-destiny",
        fellowship: Rules {
            max_members: 10,
            max_is_sure: false,
            shares: EvenShares::Table {
                shares: &[1.0, 0.75, 0.6, 0.55, 0.5, 0.45, 0.4, 0.35, 0.3],
                past: 0.25,
            },
            even: EvenSplit::AsSent,
        },
        enlightenment: None,
        ..RETAIL
    },
];

/// Nine members who share as retail does, but for 30% each at nine.
const NINE_AT_THIRTY: Rules = Rules {
    max_is_sure: false,
    shares: EvenShares::Table {
        shares: &[1.0, 0.75, 0.6, 0.55, 0.5, 0.45, 0.4, 0.35],
        past: 0.3,
    },
    ..Rules::RETAIL
};

/// What Conquest's enlightenment number `n` costs: 100 coins and a million luminance for each
/// step so far, dearer from the 25th, 50th and 75th.
fn conquest_cost(n: u32) -> String {
    let tenths: u64 = match n {
        75.. => 75,
        50.. => 50,
        25.. => 25,
        _ => 10,
    };
    let coins = u64::from(n) * 10 * tenths;
    // Whole hundred thousands of luminance.
    let luminance = u64::from(n) * tenths;
    let millions = match luminance % 10 {
        0 => format!("{}", luminance / 10),
        tenth => format!("{}.{tenth}", luminance / 10),
    };
    let coins = match coins {
        0..1_000 => coins.to_string(),
        _ => format!("{},{:03}", coins / 1_000, coins % 1_000),
    };
    format!("This one also costs {coins} Conquest Coins and {millions} million luminance, both from your bank.")
}

/// Whether the object `id` called `name` is a character's fighting mule on DreamWeave, which
/// describes it as a player: no player has a creature's id.
#[must_use]
pub fn is_fighting_mule(id: ObjectId, name: &str) -> bool {
    /// The first id a server gives to what it makes while it runs.
    const MADE: u32 = 0x8000_0000;
    let owner = name.strip_suffix("'s Mule");
    id.0 >= MADE && owner.is_some_and(|o| !o.is_empty())
}

/// What Pyreal knows of the server with `id`: the original game's rules for a server not in the
/// table.
#[must_use]
pub fn facts(id: Option<&str>) -> &'static ServerFacts {
    static OTHER: ServerFacts = RETAIL;
    id.and_then(|id| KNOWN.iter().find(|f| f.id == id))
        .unwrap_or(&OTHER)
}

/// A known server's identity: its id, its name, the hosts it answers on and the world names it
/// gives at login.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerIdentity {
    /// The id features key on (`dreamweave`).
    pub id: String,
    pub name: String,
    pub hosts: Vec<String>,
    pub world_names: Vec<String>,
}

/// The server a session on `host`, whose world called itself `world`, is on: a row whose hosts
/// name `host` first, else a row whose world names name `world` (players who connect by address).
#[must_use]
pub fn identify<'a>(
    list: &'a [ServerIdentity],
    host: &str,
    world: Option<&str>,
) -> Option<&'a ServerIdentity> {
    let host = host.trim().trim_end_matches('.');
    let by_host = (!host.is_empty())
        .then(|| {
            list.iter()
                .find(|s| s.hosts.iter().any(|h| h.eq_ignore_ascii_case(host)))
        })
        .flatten();
    by_host.or_else(|| {
        let world = world.map(str::trim).filter(|w| !w.is_empty())?;
        list.iter()
            .find(|s| s.world_names.iter().any(|w| w.eq_ignore_ascii_case(world)))
    })
}

#[cfg(test)]
mod tests {
    use super::{
        facts, identify, is_fighting_mule, FreeSlots, QuestCommand, ServerIdentity, KNOWN,
    };
    use pyreal_primitives::ObjectId;
    use pyreal_rules::fellowship::{EvenSplit, Rules, NO_LIMIT};

    #[allow(clippy::cast_possible_truncation)]
    fn tenths(rules: Rules, members: usize) -> i32 {
        (f64::from(rules.even_share(members)) * 1000.0).round() as i32
    }

    #[test]
    fn a_fighting_mule_is_told_from_a_player_by_its_name_and_its_id() {
        let mule = |id, name| is_fighting_mule(ObjectId(id), name);
        assert!(mule(0x8000_0012, "Tester's Mule"));
        assert!(!mule(0x5000_0012, "Tester's Mule"));
        assert!(!mule(0x8000_0012, "Tester") && !mule(0x8000_0012, "'s Mule"));
    }

    #[test]
    fn dreamweave_s_fellowships_hold_twenty_and_every_other_server_s_are_retail_s() {
        let dw = facts(Some("dreamweave")).fellowship;
        assert_eq!((dw.max_members, dw.max_is_sure), (20, true));
        assert_eq!([8, 9, 10, 20].map(|n| tenths(dw, n)), [350, 300, 270, 135]);
        for other in [Some("levistras"), Some(""), None] {
            assert_eq!(facts(other).fellowship, Rules::RETAIL);
            assert_eq!(facts(other).levels, None);
            assert_eq!(facts(other).quests, QuestCommand::MyQuests);
            assert_eq!(facts(other).chat, None);
        }
    }

    #[test]
    fn each_server_s_fellowships_hold_and_share_as_its_source_says() {
        let rules = |id| facts(Some(id)).fellowship;
        let l = rules("infinite-leaftide");
        assert_eq!((l.max_members, l.even), (NO_LIMIT, EvenSplit::AsSent));
        assert_eq!(
            [8, 9, 12, 20, 28, 29, 60].map(|n| tenths(l, n)),
            [350, 320, 248, 164, 128, 125, 125]
        );
        let c = rules("conquest");
        assert_eq!((c.max_members, c.even), (14, EvenSplit::AsSent));
        assert_eq!([8, 9, 10, 14].map(|n| tenths(c, n)), [350, 320, 300, 300]);
        for id in ["hollowtide", "jawntide"] {
            let r = rules(id);
            assert_eq!((r.max_members, r.even), (9, EvenSplit::ByLevel), "{id}");
            assert_eq!([1, 6, 8, 9].map(|n| tenths(r, n)), [1000, 450, 350, 300]);
        }
        let d = rules("dark-destiny");
        assert_eq!((d.max_members, d.even), (10, EvenSplit::AsSent));
        assert_eq!([1, 8, 9, 10].map(|n| tenths(d, n)), [1000, 350, 300, 250]);
        // A setting the server may have changed never refuses a recruit.
        assert!(KNOWN
            .iter()
            .all(|f| f.id == "dreamweave" || !f.fellowship.max_is_sure));
    }

    #[test]
    fn enlightenment_asks_what_each_server_s_source_asks() {
        let of = |id| facts(Some(id)).enlightenment.expect("enlightenment");
        assert!(facts(Some("dreamweave")).enlightenment.is_none());
        let retail = of("levistras");
        assert_eq!((retail.level_after(4), retail.most), (275, Some(5)));
        let l = of("infinite-leaftide");
        assert_eq!((l.level_after(0), l.level_after(40)), (275, 315));
        assert_eq!((l.most, l.slots), (None, FreeSlots::WornAndOne));
        let c = of("conquest");
        assert_eq!((c.level_after(40), c.most), (300, Some(100)));
        let cost = |n| (c.asks_also)(n).expect("a cost");
        assert!(cost(1).contains("costs 100 Conquest Coins and 1 million"));
        assert!(cost(25).contains("costs 6,250 Conquest Coins and 62.5 million"));
        assert!(cost(100).contains("costs 75,000 Conquest Coins and 750 million"));
        // JawnTide's property goes up by more than one at a time.
        let j = of("jawntide");
        assert_eq!([0, 3, 5, 9, 10].map(|v| j.times(v)), [0, 1, 2, 4, 5]);
        assert_eq!([-1, 0, 7].map(|v| c.times(v)), [0, 0, 7]);
    }

    fn list() -> Vec<ServerIdentity> {
        vec![
            ServerIdentity {
                id: "levistras".into(),
                name: "Levistras".into(),
                hosts: vec!["levistras.acportalstorm.com".into()],
                world_names: Vec::new(),
            },
            ServerIdentity {
                id: "dreamweave".into(),
                name: "DreamWeave".into(),
                hosts: vec!["play.acdreamweave.com".into()],
                world_names: vec!["DreamWeave".into(), "Dream Weave".into()],
            },
        ]
    }

    #[test]
    fn a_server_is_known_by_its_host_then_by_its_world_name() {
        let l = list();
        let id = |host: &str, world: Option<&str>| identify(&l, host, world).map(|s| s.id.as_str());
        assert_eq!(id("PLAY.acdreamweave.com.", None), Some("dreamweave"));
        assert_eq!(
            id("play.acdreamweave.com", Some("Other")),
            Some("dreamweave")
        );
        assert_eq!(id("203.0.113.7", Some("Dream Weave")), Some("dreamweave"));
        assert_eq!(id("203.0.113.7", Some(" dreamweave ")), Some("dreamweave"));
        assert_eq!(id("203.0.113.7", Some("DreamWeave-Stage")), None);
        assert_eq!(id("127.0.0.1", Some("Empyrean")), None);
        assert_eq!(id("", None), None);
        assert_eq!(id("levistras.acportalstorm.com", None), Some("levistras"));
    }
}
