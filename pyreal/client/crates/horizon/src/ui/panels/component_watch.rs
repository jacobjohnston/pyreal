//! Spell component and Mana Stone warnings, the wanted counts on a world whose server keeps none,
//! and the wanted Mana Stones: all kept per world and character in a small text file in the
//! client's settings folder ([`file_name`]). It has one line per class, `691 20 50` (class, warn
//! at, wanted), [`STONE`] with a Mana Stone's class and its wanted count, and [`TRACKED`] with `1`
//! or `0` once the player has cleared or ticked the Components tab's Show All Components box.
//!
//! A component carried at or below its warning shows on the HUD's status row. A world speaking
//! the 1999 protocol keeps no wanted counts, so they are given back to the game after each player
//! description and written out whenever the game's counts change. No server keeps a count for a
//! Mana Stone, so those go the same way on every world.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_client_contract::view::{ComponentCategory, ComponentRow, ManaStoneRow};
use pyreal_client_contract::UiRequest;

/// The file's word for the Show All Components box, followed by `1` (clear) or `0` (ticked).
pub const TRACKED: &str = "tracked";

/// The file's word for a wanted Mana Stone count, followed by its class and the count.
pub const STONE: &str = "stone";

/// The highest warning, the same bound as a wanted count.
pub const MOST_WARN: i32 = 5000;

/// What is kept of one component class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Watch {
    /// Warn when this many or fewer are carried; 0 is no warning.
    pub warn: i32,
    /// The wanted count, kept only for a world whose server keeps none.
    pub wanted: i32,
}

/// A component carried at or below its warning, for the HUD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowComponent {
    pub wcid: u32,
    pub name: String,
    pub icon: Option<pyreal_primitives::DataId>,
    pub carried: i64,
    pub warn: i32,
}

/// The kept components of the character in the world, and where they are kept.
#[derive(Debug, Default)]
pub struct ComponentWatch {
    entries: BTreeMap<u32, Watch>,
    /// The wanted Mana Stone counts, by class.
    stones: BTreeMap<u32, i32>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    components_followed: Followed,
    stones_followed: Followed,
    /// Whether the player last cleared Show All Components; `None` before they have set it.
    tracked_choice: Option<bool>,
    /// The box is ticked because nothing was tracked, over what the player last set.
    all_held: bool,
    /// The player cleared the box with nothing tracked.
    cleared_empty: bool,
}

/// Wanted counts the game holds only while it runs, as they were last seen there.
#[derive(Debug, Default)]
struct Followed {
    /// The player description the counts were last given back after.
    restored_after: Option<u64>,
    /// The game's counts when last looked at.
    seen: Vec<(u32, i32)>,
}

/// What [`Followed::step`] asks for.
enum Follow {
    /// A new player description: give the kept counts back to the game.
    GiveBack,
    /// The game's counts changed: keep them.
    Keep,
    Nothing,
}

impl Followed {
    fn step(&mut self, serial: u64, now: &[(u32, i32)]) -> Follow {
        if self.restored_after != Some(serial) {
            self.restored_after = Some(serial);
            self.seen = now.to_vec();
            Follow::GiveBack
        } else if self.seen != now {
            self.seen = now.to_vec();
            Follow::Keep
        } else {
            Follow::Nothing
        }
    }
}

impl ComponentWatch {
    /// The warning set for class `wcid`; 0 when none.
    #[must_use]
    pub fn warn_at(&self, wcid: u32) -> i32 {
        self.entries.get(&wcid).map_or(0, |w| w.warn)
    }

    /// Warn when `wcid` falls to `warn` or fewer; 0 takes the warning off.
    pub fn set_warn(&mut self, wcid: u32, warn: i32) {
        let warn = warn.clamp(0, MOST_WARN);
        if self.warn_at(wcid) == warn {
            return;
        }
        self.entries.entry(wcid).or_default().warn = warn;
        self.tidy();
        self.save();
    }

    /// Whether the Components tab lists only the tracked components (its Show All Components box
    /// clear). With nothing tracked the box is ticked, whatever was kept, and stays so until the
    /// player clears it or the character is loaded again; otherwise it is as the player last set
    /// it, clear at first. `known` once the character's counts have come: until then nothing is
    /// settled.
    pub fn tracked_only(&mut self, any_tracked: bool, known: bool) -> bool {
        if any_tracked {
            self.cleared_empty = false;
        } else if !known {
            return false;
        } else if !self.cleared_empty {
            self.all_held = true;
        }
        !self.all_held && self.tracked_choice.unwrap_or(true)
    }

    /// Whether the player last cleared the Show All Components box, if they have set it.
    #[must_use]
    pub fn tracked_choice(&self) -> Option<bool> {
        self.tracked_choice
    }

    /// List only the tracked components (Show All Components clear) or all, kept with the character.
    pub fn set_tracked_only(&mut self, on: bool) {
        self.all_held = false;
        self.cleared_empty = on;
        if self.tracked_choice == Some(on) {
            return;
        }
        self.tracked_choice = Some(on);
        self.save();
    }

    /// The classes kept: those with a warning or a kept wanted count.
    pub fn kept(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.keys().copied()
    }

    /// The classes with a warning, and the warning.
    pub fn warned(&self) -> impl Iterator<Item = (u32, i32)> + '_ {
        self.entries
            .iter()
            .filter(|(_, w)| w.warn > 0)
            .map(|(id, w)| (*id, w.warn))
    }

    /// The kept wanted counts above none.
    pub fn wanted(&self) -> impl Iterator<Item = (u32, i32)> + '_ {
        self.entries
            .iter()
            .filter(|(_, w)| w.wanted > 0)
            .map(|(id, w)| (*id, w.wanted))
    }

    /// The wanted Mana Stone counts.
    pub fn stones(&self) -> impl Iterator<Item = (u32, i32)> + '_ {
        self.stones.iter().map(|(id, n)| (*id, *n))
    }

    /// The list for character `name` on the world at `address`, read from `dir` once per
    /// character.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        let text = self
            .path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        self.entries = parse(&text);
        self.stones = parse_stones(&text);
        self.tracked_choice =
            text.lines()
                .find_map(|l| match l.trim().strip_prefix(TRACKED)?.trim() {
                    "1" => Some(true),
                    "0" => Some(false),
                    _ => None,
                });
        self.all_held = false;
        self.cleared_empty = false;
        self.loaded_for = Some(key);
        self.components_followed = Followed::default();
        self.stones_followed = Followed::default();
    }

    /// Keep the wanted counts on a world whose server keeps none (`keeps_none`): after each
    /// player description (`desc`, its serial) the kept counts go back to the game, and when the
    /// game's counts (`desired`) change they are kept. Returns what to ask the game for.
    pub fn follow_wanted(
        &mut self,
        keeps_none: bool,
        desc: Option<u64>,
        desired: &[(u32, i32)],
    ) -> Vec<UiRequest> {
        let Some(serial) = desc.filter(|_| keeps_none && self.loaded_for.is_some()) else {
            return Vec::new();
        };
        match self.components_followed.step(serial, desired) {
            Follow::GiveBack => {
                return self
                    .wanted()
                    .map(|(wcid, level)| UiRequest::SetDesiredComponentLevel { wcid, level })
                    .collect();
            }
            Follow::Keep => {
                for w in self.entries.values_mut() {
                    w.wanted = 0;
                }
                for (wcid, level) in desired {
                    self.entries.entry(*wcid).or_default().wanted = (*level).max(0);
                }
                self.tidy();
                self.save();
            }
            Follow::Nothing => {}
        }
        Vec::new()
    }

    /// Keep the wanted Mana Stone counts (`wanted`, the game's) as [`Self::follow_wanted`] keeps
    /// the components' on a 1999 world.
    pub fn follow_stones(&mut self, desc: Option<u64>, wanted: &[(u32, i32)]) -> Vec<UiRequest> {
        let Some(serial) = desc.filter(|_| self.loaded_for.is_some()) else {
            return Vec::new();
        };
        match self.stones_followed.step(serial, wanted) {
            Follow::GiveBack => {
                return self
                    .stones()
                    .map(|(wcid, level)| UiRequest::SetManaStoneWanted { wcid, level })
                    .collect();
            }
            Follow::Keep => {
                self.stones = wanted.iter().copied().filter(|(_, n)| *n > 0).collect();
                self.save();
            }
            Follow::Nothing => {}
        }
        Vec::new()
    }

    fn tidy(&mut self) {
        self.entries.retain(|_, w| w.warn > 0 || w.wanted > 0);
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                let mut text = to_text(&self.entries);
                for (id, wanted) in &self.stones {
                    text.push_str(&format!("{STONE} {id} {wanted}\n"));
                }
                if let Some(on) = self.tracked_choice {
                    text.push_str(&format!("{TRACKED} {}\n", u8::from(on)));
                }
                std::fs::write(path, text)
            });
        if let Err(e) = written {
            tracing::warn!("the component warnings were not kept: {e}");
        }
    }
}

/// The file a character's component warnings are kept in, beside its marks.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    super::marks::file_name(address, name).replacen("horizon-marks-", "horizon-components-", 1)
}

/// The kept components as the file keeps them: `class warn wanted`, a line each.
#[must_use]
pub fn to_text(entries: &BTreeMap<u32, Watch>) -> String {
    entries
        .iter()
        .map(|(id, w)| format!("{id} {} {}\n", w.warn, w.wanted))
        .collect()
}

/// The kept components in a file's text; a line it cannot read is passed over.
#[must_use]
pub fn parse(text: &str) -> BTreeMap<u32, Watch> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let id = parts.next()?.parse::<u32>().ok()?;
            let warn = parts.next()?.parse::<i32>().ok()?.clamp(0, MOST_WARN);
            let wanted = parts.next().map_or(Some(0), |t| t.parse::<i32>().ok())?;
            let w = Watch {
                warn,
                wanted: wanted.max(0),
            };
            (w.warn > 0 || w.wanted > 0).then_some((id, w))
        })
        .collect()
}

/// The wanted Mana Stone counts in a file's text; a line it cannot read is passed over.
#[must_use]
pub fn parse_stones(text: &str) -> BTreeMap<u32, i32> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().strip_prefix(STONE)?.split_whitespace();
            let id = parts.next()?.parse::<u32>().ok()?;
            let wanted = parts.next()?.parse::<i32>().ok()?.min(MOST_WARN);
            (wanted > 0).then_some((id, wanted))
        })
        .collect()
}

/// The components list with the rows of classes carried none of added: each in its category,
/// in tier order (then name) among the carried rows.
#[must_use]
pub fn with_kept(
    carried: &[ComponentCategory],
    kept: &[(u32, ComponentRow)],
) -> Vec<ComponentCategory> {
    let mut out = carried.to_vec();
    for (category, row) in kept {
        if out
            .iter()
            .any(|c| c.rows.iter().any(|r| r.wcid == row.wcid))
        {
            continue;
        }
        let at = match out.iter().position(|c| c.category == *category) {
            Some(i) => i,
            None => {
                out.push(ComponentCategory {
                    category: *category,
                    rows: Vec::new(),
                });
                out.sort_by_key(|c| c.category);
                out.iter()
                    .position(|c| c.category == *category)
                    .unwrap_or(0)
            }
        };
        let rows = &mut out[at].rows;
        let i = rows
            .iter()
            .position(|r| (r.tier, r.name.as_str()) > (row.tier, row.name.as_str()))
            .unwrap_or(rows.len());
        rows.insert(i, row.clone());
    }
    out
}

/// The world's components (`in_world`) as the Components tab lists them, with any carried or kept
/// row it lacks added.
#[must_use]
pub fn listed(
    carried: &[ComponentCategory],
    in_world: &[ComponentCategory],
    kept: &[(u32, ComponentRow)],
) -> Vec<ComponentCategory> {
    let mut extra: Vec<(u32, ComponentRow)> = carried
        .iter()
        .flat_map(|c| c.rows.iter().map(|r| (c.category, r.clone())))
        .collect();
    extra.extend(kept.iter().cloned());
    with_kept(in_world, &extra)
}

/// Whether a row is tracked: it has a warning or a wanted count.
#[must_use]
pub fn is_tracked(row: &ComponentRow, watch: &ComponentWatch) -> bool {
    row.desired > 0 || watch.warn_at(row.wcid) > 0
}

/// `list` narrowed to its tracked rows, carried or not.
#[must_use]
pub fn tracked(list: &[ComponentCategory], watch: &ComponentWatch) -> Vec<ComponentCategory> {
    list.iter()
        .map(|c| ComponentCategory {
            category: c.category,
            rows: c
                .rows
                .iter()
                .filter(|r| is_tracked(r, watch))
                .cloned()
                .collect(),
        })
        .collect()
}

/// The components and then the Mana Stones carried at or below their warning, in the list's order.
#[must_use]
pub fn low(
    rows: &[ComponentCategory],
    stones: &[ManaStoneRow],
    watch: &ComponentWatch,
) -> Vec<LowComponent> {
    rows.iter()
        .flat_map(|c| c.rows.iter())
        .chain(stones.iter().map(|s| &s.row))
        .filter_map(|r| {
            let warn = watch.warn_at(r.wcid);
            (warn > 0 && r.owned <= i64::from(warn)).then(|| LowComponent {
                wcid: r.wcid,
                name: r.name.clone(),
                icon: r.icon,
                carried: r.owned,
                warn,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(wcid: u32, name: &str, owned: i64) -> ComponentRow {
        ComponentRow {
            wcid,
            name: name.into(),
            icon: None,
            owned,
            desired: 0,
            object: None,
            tier: 0,
        }
    }

    #[test]
    fn the_box_clear_lists_the_tracked_components_carried_or_not() {
        let carried = vec![ComponentCategory {
            category: 0,
            rows: vec![
                ComponentRow {
                    tier: 2,
                    ..row(689, "Iron Scarab", 4)
                },
                ComponentRow {
                    tier: 3,
                    ..row(686, "Copper Scarab", 9)
                },
            ],
        }];
        let in_world = vec![ComponentCategory {
            category: 0,
            rows: vec![
                ComponentRow {
                    tier: 1,
                    desired: 20,
                    ..row(691, "Lead Scarab", 0)
                },
                ComponentRow {
                    tier: 2,
                    ..row(689, "Iron Scarab", 4)
                },
                ComponentRow {
                    tier: 3,
                    ..row(686, "Copper Scarab", 9)
                },
            ],
        }];
        let mut watch = ComponentWatch::default();
        watch.set_warn(689, 2);
        let names = |list: &[ComponentCategory]| -> Vec<(String, i64)> {
            list.iter()
                .flat_map(|c| c.rows.iter())
                .map(|r| (r.name.clone(), r.owned))
                .collect()
        };
        let list = listed(&carried, &in_world, &[]);
        assert_eq!(
            names(&list),
            [
                ("Lead Scarab".to_owned(), 0),
                ("Iron Scarab".to_owned(), 4),
                ("Copper Scarab".to_owned(), 9)
            ]
        );
        assert_eq!(
            names(&tracked(&list, &watch)),
            [("Lead Scarab".to_owned(), 0), ("Iron Scarab".to_owned(), 4)],
            "a wanted count or a warning, carried or not; the Copper Scarab carried has neither"
        );
        assert_eq!(
            names(&listed(&carried, &[], &[])),
            [
                ("Iron Scarab".to_owned(), 4),
                ("Copper Scarab".to_owned(), 9)
            ],
            "carried rows stay when the world's list is not in"
        );
    }

    #[test]
    fn the_box_starts_clear_only_with_something_tracked_and_is_kept_once_set() {
        let dir = std::env::temp_dir().join(format!("pyreal-component-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let load = || {
            let mut w = ComponentWatch::default();
            w.load_for(Some(&dir), "127.0.0.1:9000", "Tester");
            w
        };
        let mut w = load();
        assert!(!w.tracked_only(false, true), "all with nothing tracked");
        assert!(!w.tracked_only(true, true), "a first count set leaves it");
        assert!(load().tracked_only(true, true), "tracked at first");
        w.set_warn(691, 5);
        w.set_tracked_only(true);
        assert!(w.tracked_only(true, true));
        let path = dir.join(file_name("127.0.0.1:9000", "Tester"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.lines().any(|l| l == "tracked 1"), "{text}");
        assert_eq!(parse(&text).len(), 1, "the line is no component's");
        let mut again = load();
        assert_eq!(again.tracked_choice(), Some(true));
        assert!(again.tracked_only(true, true));
        assert_eq!(again.warn_at(691), 5);
        again.set_tracked_only(false);
        assert!(!load().tracked_only(true, true), "the choice is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_nothing_tracked_the_box_is_ticked_whatever_was_kept() {
        let mut w = ComponentWatch {
            tracked_choice: Some(true),
            ..ComponentWatch::default()
        };
        assert!(!w.tracked_only(false, false), "before the counts have come");
        assert!(w.tracked_only(true, true), "nothing was settled by that");
        assert!(!w.tracked_only(false, true), "the last count taken off");
        assert!(!w.tracked_only(true, true), "a count set leaves it ticked");
        assert_eq!(w.tracked_choice(), Some(true), "what was kept stays");
        // Cleared by hand with nothing tracked it stays clear, until a count comes and goes.
        w.set_tracked_only(true);
        assert!(w.tracked_only(false, true));
        assert!(w.tracked_only(true, true));
        assert!(!w.tracked_only(false, true));
    }

    #[test]
    fn wanted_mana_stones_are_given_back_after_each_description_and_kept_when_changed() {
        let dir = std::env::temp_dir().join(format!("pyreal-stones-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let load = || {
            let mut w = ComponentWatch::default();
            w.load_for(Some(&dir), "127.0.0.1:9000", "Tester");
            w
        };
        let mut w = load();
        w.set_warn(691, 5);
        assert!(w.follow_stones(None, &[]).is_empty());
        assert!(w.follow_stones(Some(1), &[]).is_empty(), "none kept");
        w.follow_stones(Some(1), &[(2435, 6), (9060, 2)]);
        let text =
            std::fs::read_to_string(dir.join(file_name("127.0.0.1:9000", "Tester"))).unwrap();
        assert_eq!(text, "691 5 0\nstone 2435 6\nstone 9060 2\n");
        // A new login's game holds none until they are given back, once for each description.
        let mut w = load();
        let back = vec![
            UiRequest::SetManaStoneWanted {
                wcid: 2435,
                level: 6,
            },
            UiRequest::SetManaStoneWanted {
                wcid: 9060,
                level: 2,
            },
        ];
        assert_eq!(w.follow_stones(Some(1), &[]), back);
        assert!(w.follow_stones(Some(1), &[]).is_empty());
        assert_eq!(w.follow_stones(Some(2), &[]), back);
        // Another world's wanted components are written beside them and leave them be.
        w.follow_wanted(true, Some(1), &[]);
        w.follow_wanted(true, Some(1), &[(691, 9)]);
        assert_eq!(load().stones().collect::<Vec<_>>(), [(2435, 6), (9060, 2)]);
        w.follow_stones(Some(2), &[(2435, 6), (9060, 2)]);
        w.follow_stones(Some(2), &[]);
        assert_eq!(load().stones().count(), 0, "cleared");
        assert_eq!(load().warn_at(691), 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_file_keeps_each_class_s_warning_and_wanted_count() {
        let mut e = BTreeMap::new();
        e.insert(
            691,
            Watch {
                warn: 20,
                wanted: 50,
            },
        );
        e.insert(
            188,
            Watch {
                warn: 0,
                wanted: 250,
            },
        );
        let text = to_text(&e);
        assert_eq!(text, "188 0 250\n691 20 50\n");
        assert_eq!(parse(&text), e);
        assert_eq!(
            parse("691 20\nnonsense\n5 0 0\n"),
            BTreeMap::from([(
                691,
                Watch {
                    warn: 20,
                    wanted: 0
                }
            )]),
            "a line with only a warning reads, an unreadable or empty one is passed over"
        );
    }

    #[test]
    fn a_component_at_or_under_its_warning_is_low() {
        let mut w = ComponentWatch::default();
        w.set_warn(1, 10);
        w.set_warn(2, 10);
        let rows = vec![ComponentCategory {
            category: 0,
            rows: vec![row(1, "Lead Scarab", 10), row(2, "Iron Scarab", 11)],
        }];
        let stone = |wcid, owned| ManaStoneRow {
            row: row(wcid, "Mana Stone", owned),
            filled: 0,
        };
        let low = low(&rows, &[stone(2435, 0)], &w);
        assert_eq!(low.len(), 1);
        assert_eq!((low[0].wcid, low[0].carried, low[0].warn), (1, 10, 10));
        w.set_warn(1, 0);
        assert!(
            super::low(&rows, &[], &w).is_empty(),
            "0 takes the warning off"
        );
        w.set_warn(2435, 3);
        let low = super::low(&rows, &[stone(2435, 3), stone(2434, 0)], &w);
        assert_eq!((low.len(), low[0].wcid), (1, 2435), "a Mana Stone too");
        w.set_warn(2435, 0);
        assert_eq!(w.kept().collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn a_kept_class_carried_none_of_joins_its_category_in_tier_order() {
        let ranked = |wcid: u32, name: &str, owned: i64, tier: u32| ComponentRow {
            tier,
            ..row(wcid, name, owned)
        };
        let carried = vec![ComponentCategory {
            category: 0,
            rows: vec![
                ranked(2, "Iron Scarab", 3, 2),
                ranked(3, "Pyreal Scarab", 1, 6),
            ],
        }];
        let kept = vec![
            (0, ranked(1, "Lead Scarab", 0, 1)),
            (0, ranked(4, "Copper Scarab", 0, 3)),
            (5, ranked(188, "Prismatic Taper", 0, (5 << 16) | 188)),
            (0, ranked(2, "Iron Scarab", 0, 2)),
        ];
        let out = with_kept(&carried, &kept);
        let names: Vec<Vec<&str>> = out
            .iter()
            .map(|c| c.rows.iter().map(|r| r.name.as_str()).collect())
            .collect();
        assert_eq!(
            names,
            vec![
                vec![
                    "Lead Scarab",
                    "Iron Scarab",
                    "Copper Scarab",
                    "Pyreal Scarab"
                ],
                vec!["Prismatic Taper"]
            ]
        );
        assert_eq!(out[0].rows[1].owned, 3, "a carried row is not replaced");
    }

    #[test]
    fn on_a_world_keeping_no_counts_they_go_back_after_each_description_and_are_kept() {
        let dir = std::env::temp_dir().join(format!("pyreal-comp-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut w = ComponentWatch::default();
        w.load_for(Some(&dir), "127.0.0.1:9030", "Bram");
        assert!(
            w.follow_wanted(true, None, &[]).is_empty(),
            "no description yet"
        );
        assert!(
            w.follow_wanted(true, Some(1), &[]).is_empty(),
            "nothing kept"
        );
        // The player sets one; the game's count changes and is kept.
        assert!(w.follow_wanted(true, Some(1), &[(691, 50)]).is_empty());
        let mut again = ComponentWatch::default();
        again.load_for(Some(&dir), "127.0.0.1:9030", "Bram");
        assert_eq!(again.wanted().collect::<Vec<_>>(), vec![(691, 50)]);
        // The next session's description wipes the game's counts; they are given back.
        assert_eq!(
            again.follow_wanted(true, Some(1), &[]),
            vec![UiRequest::SetDesiredComponentLevel {
                wcid: 691,
                level: 50
            }]
        );
        assert!(again.follow_wanted(true, Some(1), &[]).is_empty(), "once");
        // A second description in the session gives them back again.
        assert_eq!(again.follow_wanted(true, Some(2), &[]).len(), 1);
        // Cleared in the game, they are cleared in the file.
        again.follow_wanted(true, Some(2), &[(691, 50)]);
        again.follow_wanted(true, Some(2), &[]);
        assert_eq!(again.wanted().count(), 0);
        assert!(
            ComponentWatch::default()
                .follow_wanted(false, Some(1), &[])
                .is_empty(),
            "a server that keeps the counts is left to"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
