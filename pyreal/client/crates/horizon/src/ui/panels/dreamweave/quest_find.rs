//! Find Quests' choices: which of the catalog's quests show, in what order, and what a row says of
//! its quest.

use super::abilities::num;
use super::quests::{Amounts, Catalog, CatalogEntry, Kind, RewardNote, Status};

/// The quests shown, by their standing.
pub const FILTERS: [&str; 5] = ["Can Do Now", "Started", "Ready Again", "On Cooldown", "All"];
pub const ON_COOLDOWN: usize = 3;
pub const ALL: usize = 4;

/// The orders: each one's button and its tooltip. Those past [`PLAIN`] go by what the server says a
/// quest pays.
pub const ORDERS: [(&str, &str); 5] = [
    ("LVL", "Sort by Level"),
    ("XP", "Sort by Experience"),
    ("LUM", "Sort by Luminance"),
    ("Stamps", "Sort by Quest Stamps"),
    ("MMDs", "Sort by Trade Notes"),
];
pub const BY_LEVEL: usize = 0;
pub const PLAIN: usize = 2;

/// The pyreals one MMD note is worth.
const MMD: u32 = 250_000;

/// Whether a quest of standing `s` shows under `filter`. One still being read shows only among all.
#[must_use]
pub fn fits(filter: usize, s: Option<Status>) -> bool {
    let Some(s) = s else {
        return filter >= ALL;
    };
    let open = s.eligible && !s.locked && !s.out_of_season && !s.started && !s.cooldown;
    match filter {
        0 => open && s.group != 3,
        1 => s.started && !s.complete,
        2 => open && s.group == 2,
        ON_COOLDOWN => s.cooldown,
        _ => true,
    }
}

/// What `order` sorts a quest by; 0 when it has nothing to go by.
#[must_use]
pub fn key(order: usize, e: &CatalogEntry, pay: Option<Amounts>, span: Option<u64>) -> u64 {
    match (order, pay) {
        (BY_LEVEL, _) => u64::from(e.levels.0) << 16 | u64::from(e.levels.1),
        (1, Some(a)) if a.xp > 0 => a.xp,
        (1, _) => e.experience(span),
        (2, Some(a)) => u64::from(a.luminance),
        (3, Some(a)) => u64::from(a.stamps),
        (_, Some(a)) => u64::from(a.notes),
        (_, None) => 0,
    }
}

/// An amount of experience in a few characters, its billions to two places: "2.4B".
fn experience(v: u64) -> String {
    if !(1_000_000_000..1_000_000_000_000).contains(&v) {
        return super::native::short(v);
    }
    #[allow(clippy::cast_precision_loss)] // LINT-OK: two places of a billion.
    let n = format!("{:.2}", v as f64 / 1e9);
    format!("{}B", n.trim_end_matches('0').trim_end_matches('.'))
}

/// What a quest pays of `order`'s kind, in words; `None` when it pays none of it.
#[must_use]
pub fn amount(order: usize, a: &Amounts) -> Option<String> {
    let (words, up_to) = match order {
        1 if a.xp > 0 => (format!("{} XP", experience(a.xp)), a.up_to[0]),
        2 if a.luminance > 0 => (
            format!("{} luminance", num(u64::from(a.luminance))),
            a.up_to[1],
        ),
        3 if a.stamps > 0 => {
            let s = if a.stamps == 1 { "" } else { "s" };
            (format!("{} stamp{s}", a.stamps), false)
        }
        4 if a.notes > 0 => {
            let n = f64::from(a.notes) / f64::from(MMD);
            if n < 0.1 {
                ("under 0.1 MMD".to_owned(), false)
            } else {
                let n = format!("{n:.1}");
                let n = n.trim_end_matches(".0");
                let s = if n == "1" { "" } else { "s" };
                (format!("{n} MMD{s}"), a.up_to[2])
            }
        }
        _ => return None,
    };
    Some(if up_to {
        format!("up to {words}")
    } else {
        words
    })
}

/// Everything a quest pays, in words; `None` for nothing counted.
#[must_use]
pub fn pays(a: &Amounts) -> Option<String> {
    let parts: Vec<String> = (1..ORDERS.len()).filter_map(|o| amount(o, a)).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// The kinds of reward by their bit in [`CatalogEntry::categories`], grouped as the website does.
const TYPES: [(&str, &[(u32, &str)]); 5] = [
    (
        "Weapons",
        &[
            (0, "Heavy"),
            (1, "Light"),
            (2, "Finesse"),
            (3, "Two-Handed"),
            (4, "Missile"),
            (5, "Caster"),
            (6, "Shield"),
        ],
    ),
    (
        "Armor",
        &[
            (7, "Head"),
            (8, "Chest"),
            (9, "Arms"),
            (10, "Hands"),
            (11, "Legs"),
            (12, "Feet"),
            (13, "Clothing"),
            (14, "Cloak"),
        ],
    ),
    (
        "Jewelry",
        &[
            (15, "Ring"),
            (16, "Bracelet"),
            (17, "Necklace"),
            (18, "Trinket"),
        ],
    ),
    (
        "Progress",
        &[(20, "XP"), (21, "Luminance"), (22, "Skill"), (26, "Title")],
    ),
    (
        "Other",
        &[
            (23, "Currency"),
            (24, "Key"),
            (25, "Random Loot"),
            (27, "Consumable"),
            (19, "Sigil"),
            (28, "Other Item"),
        ],
    ),
];

/// Each kind of reward `mask` holds: its group and its name.
pub fn kinds(mask: u32) -> impl Iterator<Item = (&'static str, &'static str)> {
    TYPES.iter().flat_map(move |(group, kinds)| {
        let has = kinds.iter().filter(move |(bit, _)| mask & (1 << bit) != 0);
        has.map(move |(_, name)| (*group, *name))
    })
}

/// The kinds of reward `mask` holds: "Weapons (Heavy, Missile), Progress (XP)"; `None` for none
/// known.
#[must_use]
pub fn reward_types(mask: u32) -> Option<String> {
    let groups: Vec<String> = TYPES
        .iter()
        .filter_map(|(group, kinds)| {
            let has: Vec<&str> = kinds
                .iter()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, name)| *name)
                .collect();
            (!has.is_empty()).then(|| format!("{group} ({})", has.join(", ")))
        })
        .collect();
    (!groups.is_empty()).then(|| groups.join(", "))
}

/// How often a quest of `kind` can be done; `None` when the server has not said.
#[must_use]
pub const fn repeats(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Unknown => None,
        Kind::Once => Some("One-time quest"),
        Kind::Daily => Some("Repeatable quest, daily"),
        Kind::Repeatable => Some("Repeatable quest"),
    }
}

/// What to know of a quest's rewards beside their lines.
#[must_use]
pub fn reward_notes(e: &CatalogEntry) -> Option<String> {
    let mut says = Vec::new();
    match e.reward_note {
        RewardNote::Listed => {}
        RewardNote::Some {
            chance,
            varies,
            partial,
        } => {
            says.extend(chance.then_some("Some rewards come by chance."));
            says.extend(varies.then_some("The rewards differ from player to player."));
            says.extend(partial.then_some("It may give more than is listed."));
        }
        RewardNote::Pending => says.push("DreamWeave is still working out its rewards."),
        RewardNote::Unlisted => says.push("DreamWeave does not list its rewards."),
    }
    if e.rewards.iter().any(|l| l.starts_with("One of")) {
        says.push("You pick one reward.");
    }
    (!says.is_empty()).then(|| says.join(" "))
}

/// The earliest quest still to do on the way to the locked quest at `i`: the one to start with.
#[must_use]
pub fn starts_with(c: &Catalog, i: usize) -> Option<&CatalogEntry> {
    let place = |id: &str| c.entries.iter().position(|e| e.id.eq_ignore_ascii_case(id));
    let standing = |i: usize| c.status.get(i).copied().flatten();
    let mut seen = vec![i];
    let mut left = vec![i];
    while let Some(at) = left.pop() {
        let before: Vec<usize> = c.entries[at]
            .requires
            .iter()
            .filter_map(|r| place(r))
            .collect();
        // The first named is looked at first.
        for b in before.into_iter().rev() {
            if !seen.contains(&b) && !standing(b).is_some_and(|s| s.complete) {
                seen.push(b);
                left.push(b);
            }
        }
        let next = left.last().copied()?;
        if standing(next).is_some_and(|s| !s.locked) {
            return Some(&c.entries[next]);
        }
    }
    None
}

/// When a seasonal quest is open, from its window and the server's time `now`.
#[must_use]
pub fn season(window: Option<(u32, u32)>, closed: bool, now: i64) -> String {
    let (from, to) = match window {
        Some((from, to)) => (i64::from(from), i64::from(to)),
        None if closed => return "Seasonal. Its event is not on now.".to_owned(),
        None => return "Seasonal. It is open only while its event is on.".to_owned(),
    };
    match (closed, now) {
        (true, n) if n < from => format!("Seasonal. It returns on {}.", day(from)),
        (false, n) if (from..=to).contains(&n) => {
            format!("Seasonal. It is open until {}.", day(to))
        }
        (true, _) => "Seasonal. Its event is not on now.".to_owned(),
        (false, _) => "Seasonal. It is open only while its event is on.".to_owned(),
    }
}

/// The day of `unix` by DreamWeave's calendar, five hours behind UTC: "Oct 31".
fn day(unix: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (_, month, day) = crate::chat_settings::civil_date((unix - 5 * 3_600).div_euclid(86_400));
    let name = usize::try_from(month - 1).ok().and_then(|m| MONTHS.get(m));
    format!("{} {day}", name.unwrap_or(&""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quest_s_reward_types_repeats_and_notes_are_told() {
        assert_eq!(
            reward_types(1 | 1 << 4 | 1 << 20).as_deref(),
            Some("Weapons (Heavy, Missile), Progress (XP)")
        );
        assert_eq!(reward_types(0), None);
        // Each of the 29 kinds the server has is named once.
        let mut bits: Vec<u32> = TYPES
            .iter()
            .flat_map(|(_, k)| k.iter().map(|(b, _)| *b))
            .collect();
        bits.sort_unstable();
        assert_eq!(bits, (0..29).collect::<Vec<_>>());
        assert_eq!(repeats(Kind::Once), Some("One-time quest"));
        assert_eq!(repeats(Kind::Unknown), None);
        let e = CatalogEntry {
            rewards: vec!["One of: a ring, a bracelet".into()],
            reward_note: RewardNote::Some {
                chance: true,
                varies: false,
                partial: false,
            },
            ..CatalogEntry::default()
        };
        assert_eq!(
            reward_notes(&e).as_deref(),
            Some("Some rewards come by chance. You pick one reward.")
        );
        assert_eq!(reward_notes(&CatalogEntry::default()), None);
    }

    #[test]
    fn a_locked_quest_names_the_first_quest_still_to_do() {
        let quest = |id: &str, requires: &[&str]| CatalogEntry {
            id: id.into(),
            requires: requires.iter().map(|r| (*r).to_owned()).collect(),
            ..CatalogEntry::default()
        };
        let s = |complete, locked| {
            Some(Status {
                complete,
                locked,
                ..OPEN
            })
        };
        let mut c = Catalog::default();
        c.entries = vec![
            quest("last", &["done", "Middle"]),
            quest("middle", &["first"]),
            quest("first", &[]),
            quest("done", &[]),
        ];
        c.status = vec![
            s(false, true),
            s(false, true),
            s(false, false),
            s(true, false),
        ];
        let first = |c: &Catalog| starts_with(c, 0).map(|e| e.id.clone());
        assert_eq!(first(&c).as_deref(), Some("first"));
        // Quests that name each other end the walk.
        c.entries[2].requires = vec!["last".into()];
        c.status[2] = s(false, true);
        assert_eq!(first(&c), None);
    }

    #[test]
    fn a_seasonal_quest_says_when_it_is_open() {
        // Oct 1 and Nov 1 2026, midnight US Eastern by DreamWeave's fixed five hours.
        let window = Some((1_790_830_800, 1_793_509_199));
        assert_eq!(
            season(window, true, 1_790_000_000),
            "Seasonal. It returns on Oct 1."
        );
        assert_eq!(
            season(window, false, 1_791_000_000),
            "Seasonal. It is open until Oct 31."
        );
        assert_eq!(
            season(window, true, 1_798_000_000),
            "Seasonal. Its event is not on now."
        );
    }

    const OPEN: Status = Status {
        tracked: false,
        started: false,
        complete: false,
        cooldown: false,
        eligible: true,
        max_solves: false,
        locked: false,
        out_of_season: false,
        kind: super::super::quests::Kind::Repeatable,
        group: 2,
        available_at: 0,
        completed_at: 0,
    };

    #[test]
    fn a_repeatable_quest_done_before_is_ready_again_until_it_cools_down() {
        let shown = |s: Status| -> Vec<usize> {
            (0..FILTERS.len()).filter(|f| fits(*f, Some(s))).collect()
        };
        assert_eq!(shown(OPEN), [0, 2, 4]);
        let cooling = Status {
            cooldown: true,
            ..OPEN
        };
        assert_eq!(shown(cooling), [3, 4]);
        assert_eq!(shown(Status { group: 1, ..OPEN }), [0, 4]);
        let started = Status {
            started: true,
            group: 0,
            ..OPEN
        };
        assert_eq!(shown(started), [1, 4]);
        assert_eq!(
            (0..FILTERS.len())
                .filter(|f| fits(*f, None))
                .collect::<Vec<_>>(),
            [4]
        );
    }

    #[test]
    fn a_quest_s_pay_is_told_and_sorted_by_each_kind() {
        let a = Amounts {
            xp: 12_500_000,
            luminance: 1_500,
            notes: 625_000,
            stamps: 1,
            up_to: [true, false, false],
        };
        assert_eq!(
            pays(&a).as_deref(),
            Some("up to 12.50M XP, 1,500 luminance, 1 stamp, 2.5 MMDs")
        );
        let xp = |xp| {
            amount(
                1,
                &Amounts {
                    xp,
                    ..Amounts::default()
                },
            )
        };
        assert_eq!(xp(2_400_000_000).as_deref(), Some("2.4B XP"));
        assert_eq!(xp(5_000_000_000).as_deref(), Some("5B XP"));
        let note = |notes| amount(4, &Amounts { notes, ..a });
        assert_eq!(note(250_000).as_deref(), Some("1 MMD"));
        assert_eq!(note(5_000).as_deref(), Some("under 0.1 MMD"));
        assert_eq!(note(0), None);
        assert_eq!(pays(&Amounts::default()), None);
        let e = CatalogEntry {
            levels: (20, 40, 80),
            rewards: vec!["1,000 experience".into()],
            ..CatalogEntry::default()
        };
        let keys = |pay| (0..ORDERS.len()).map(move |o| key(o, &e, pay, None));
        assert_eq!(
            keys(Some(a)).collect::<Vec<_>>(),
            [(20 << 16) + 40, 12_500_000, 1_500, 1, 625_000]
        );
    }
}
