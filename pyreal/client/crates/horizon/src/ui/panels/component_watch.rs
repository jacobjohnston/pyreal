//! Spell component warnings, and the wanted counts on a world whose server keeps none: both kept
//! per world and character in a small text file in the client's settings folder ([`file_name`]),
//! one line per component class, `691 20 50` (class, warn at, wanted).
//!
//! A component carried at or below its warning shows on the HUD's status row. A world speaking
//! the 1999 protocol keeps no wanted counts, so they are given back to the game after each player
//! description and written out whenever the game's counts change.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_client_contract::view::{ComponentCategory, ComponentRow};
use pyreal_client_contract::UiRequest;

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
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    /// The player description the wanted counts were last given back after.
    restored_after: Option<u64>,
    /// The game's wanted counts when last looked at.
    seen: Vec<(u32, i32)>,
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

    /// The list for character `name` on the world at `address`, read from `dir` once per
    /// character.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.entries = self
            .path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        self.loaded_for = Some(key);
        self.restored_after = None;
        self.seen.clear();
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
        if self.restored_after != Some(serial) {
            self.restored_after = Some(serial);
            self.seen = desired.to_vec();
            return self
                .wanted()
                .map(|(wcid, level)| UiRequest::SetDesiredComponentLevel { wcid, level })
                .collect();
        }
        if self.seen != desired {
            self.seen = desired.to_vec();
            for w in self.entries.values_mut() {
                w.wanted = 0;
            }
            for (wcid, level) in desired {
                self.entries.entry(*wcid).or_default().wanted = (*level).max(0);
            }
            self.tidy();
            self.save();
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
            .and_then(|()| std::fs::write(path, to_text(&self.entries)));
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

/// The components list with the rows of classes carried none of added: each in its category,
/// in name order among the carried rows.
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
            .position(|r| r.name.as_str() > row.name.as_str())
            .unwrap_or(rows.len());
        rows.insert(i, row.clone());
    }
    out
}

/// The components carried at or below their warning, in the list's order.
#[must_use]
pub fn low(rows: &[ComponentCategory], watch: &ComponentWatch) -> Vec<LowComponent> {
    rows.iter()
        .flat_map(|c| c.rows.iter())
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
        }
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
        let low = low(&rows, &w);
        assert_eq!(low.len(), 1);
        assert_eq!((low[0].wcid, low[0].carried, low[0].warn), (1, 10, 10));
        w.set_warn(1, 0);
        assert!(super::low(&rows, &w).is_empty(), "0 takes the warning off");
        assert_eq!(w.kept().collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn a_kept_class_carried_none_of_joins_its_category_in_name_order() {
        let carried = vec![ComponentCategory {
            category: 0,
            rows: vec![row(1, "Iron Scarab", 3), row(3, "Pyreal Scarab", 1)],
        }];
        let kept = vec![
            (0, row(2, "Lead Scarab", 0)),
            (5, row(188, "Prismatic Taper", 0)),
            (0, row(1, "Iron Scarab", 0)),
        ];
        let out = with_kept(&carried, &kept);
        let names: Vec<Vec<&str>> = out
            .iter()
            .map(|c| c.rows.iter().map(|r| r.name.as_str()).collect())
            .collect();
        assert_eq!(
            names,
            vec![
                vec!["Iron Scarab", "Lead Scarab", "Pyreal Scarab"],
                vec!["Prismatic Taper"]
            ]
        );
        assert_eq!(out[0].rows[0].owned, 3, "a carried row is not replaced");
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
