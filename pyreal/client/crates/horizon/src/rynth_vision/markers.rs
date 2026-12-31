//! RynthVision's world markers: spots the player named, each with a place, kept per
//! server in RynthVision's own `rynthvision-markers.txt`. A marker removed stays in the file as
//! removed, so clients that share it can merge by the newer change.

use std::cmp::Ordering;
use std::time::SystemTime;

use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

/// The most markers a server keeps, and the longest a name goes, in characters.
pub const MOST: usize = 500;
pub const MAX_NAME: usize = 40;
/// The most drawn at once.
pub const DRAWN_MOST: usize = 48;
pub const RANGE: (f32, f32) = (20.0, 500.0);
pub const DEFAULT_RANGE: f32 = 150.0;
/// The landblock's side, metres.
const BLOCK: f32 = 192.0;

/// The colour RynthVision gives a new marker, `0xRRGGBB`. Pyreal keeps the file's colours for it
/// and draws every marker in its own.
const FILE_COLOUR: u32 = 0x00FF_D000;

#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub id: String,
    pub server: String,
    pub name: String,
    pub cell: u32,
    pub at: [f32; 3],
    /// The file's, `0xRRGGBB`.
    colour: u32,
    pub removed: bool,
    /// When it last changed, UTC, in the file's own form, which sorts as text.
    pub when: String,
}

impl Marker {
    #[must_use]
    pub const fn outdoors(&self) -> bool {
        self.cell & 0xFFFF < 0x100
    }

    /// Its place, turned to north.
    #[must_use]
    pub fn position(&self) -> Position {
        let [x, y, z] = self.at;
        Position::new(
            CellId(self.cell),
            Frame::new(Vec3::new(x, y, z), Quat::IDENTITY),
        )
    }

    /// How far it is from `here`, metres. Places are kept within their landblock, so another
    /// landblock's is moved by whole landblocks.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // under 256 landblocks
    pub fn distance(&self, here: &Position) -> f32 {
        let blocks = |shift: u32| {
            (((self.cell >> shift) & 0xFF) as f32 - ((here.cell.0 >> shift) & 0xFF) as f32) * BLOCK
        };
        let o = here.frame.origin;
        let d = [
            self.at[0] + blocks(24) - o.x,
            self.at[1] + blocks(16) - o.y,
            self.at[2] - o.z,
        ];
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    }

    /// Whether it is in the space `here` is in: the same landblock, or both out in the open.
    /// Dungeons are landblocks of their own, beside each other by number alone.
    #[must_use]
    pub const fn same_space(&self, here: &Position) -> bool {
        self.cell >> 16 == here.cell.0 >> 16 || (self.outdoors() && here.cell.0 & 0xFFFF < 0x100)
    }
}

/// `name` as one field of the file: no tabs or line breaks, trimmed, at most [`MAX_NAME`] long.
#[must_use]
pub fn clean(name: &str) -> String {
    let flat: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let short: String = flat.trim().chars().take(MAX_NAME).collect();
    short.trim_end().to_owned()
}

/// `t` as the file writes a time.
#[must_use]
pub fn stamp(t: SystemTime) -> String {
    let since = t.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let secs = i64::try_from(since.as_secs()).unwrap_or(0);
    let (y, m, d) = pyreal_assets::art_pack::civil_from_days(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:07}Z",
        s / 3600,
        s / 60 % 60,
        s % 60,
        since.subsec_nanos() / 100
    )
}

/// The markers of every server.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Markers {
    all: Vec<Marker>,
}

impl Markers {
    /// `server`'s markers.
    pub fn of<'a>(&'a self, server: &'a str) -> impl Iterator<Item = &'a Marker> {
        self.all
            .iter()
            .filter(move |m| !m.removed && m.server.eq_ignore_ascii_case(server))
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Marker> {
        self.all.iter().find(|m| m.id == id && !m.removed)
    }

    /// `server`'s markers from `here`, nearest first, those of another space after the rest.
    #[must_use]
    pub fn listed(&self, server: &str, here: Option<&Position>) -> Vec<(Marker, Option<f32>)> {
        let mut out: Vec<(Marker, Option<f32>)> = self
            .of(server)
            .map(|m| {
                let far = here.filter(|h| m.same_space(h)).map(|h| m.distance(h));
                (m.clone(), far)
            })
            .collect();
        out.sort_by(|a, b| match (a.1, b.1) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => a.0.name.to_lowercase().cmp(&b.0.name.to_lowercase()),
        });
        out
    }

    /// The markers to draw from `here`, nearest first, within `range` metres.
    #[must_use]
    pub fn near(&self, server: &str, here: &Position, range: f32) -> Vec<(Marker, f32)> {
        let mut out: Vec<(Marker, f32)> = self
            .of(server)
            .filter(|m| m.same_space(here))
            .map(|m| (m, m.distance(here)))
            .filter(|(_, d)| *d <= range)
            .map(|(m, d)| (m.clone(), d))
            .collect();
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        out.truncate(DRAWN_MOST);
        out
    }

    /// A new marker at `at`, "Marker 3" and so on with no name; `None` once the server is full.
    pub fn add(
        &mut self,
        server: &str,
        name: &str,
        at: &Position,
        now: SystemTime,
    ) -> Option<Marker> {
        if self.of(server).count() >= MOST {
            return None;
        }
        let mut name = clean(name);
        if name.is_empty() {
            name = (1..)
                .map(|n| format!("Marker {n}"))
                .find(|n| !self.of(server).any(|m| m.name.eq_ignore_ascii_case(n)))?;
        }
        let o = at.frame.origin;
        let marker = Marker {
            id: self.new_id(server, &name, now),
            server: clean_server(server),
            name,
            cell: at.cell.0,
            at: [o.x, o.y, o.z],
            colour: FILE_COLOUR,
            removed: false,
            when: stamp(now),
        };
        self.all.push(marker.clone());
        Some(marker)
    }

    /// Twelve hex digits no marker has.
    fn new_id(&self, server: &str, name: &str, now: SystemTime) -> String {
        use std::hash::BuildHasher;
        loop {
            let hasher = std::collections::hash_map::RandomState::new();
            let n = hasher.hash_one((server, name, now, self.all.len()));
            let id = format!("{:012x}", n & 0xFFFF_FFFF_FFFF);
            if !self.all.iter().any(|m| m.id == id) {
                return id;
            }
        }
    }

    fn change(&mut self, id: &str, now: SystemTime, to: impl FnOnce(&mut Marker)) -> bool {
        let Some(m) = self.all.iter_mut().find(|m| m.id == id && !m.removed) else {
            return false;
        };
        to(m);
        m.when = stamp(now);
        true
    }

    pub fn remove(&mut self, id: &str, now: SystemTime) -> bool {
        self.change(id, now, |m| m.removed = true)
    }

    pub fn rename(&mut self, id: &str, name: &str, now: SystemTime) -> bool {
        let name = clean(name);
        !name.is_empty() && self.change(id, now, |m| m.name = name)
    }

    /// The marker a command names: the exact name, else one that contains it; of several, the
    /// nearest `here`.
    #[must_use]
    pub fn pick(&self, server: &str, name: &str, here: Option<&Position>) -> Option<Marker> {
        let name = name.trim().to_lowercase();
        if name.is_empty() {
            return None;
        }
        let listed = self.listed(server, here);
        let by = |exact: bool| {
            listed.iter().find(|(m, _)| {
                let own = m.name.to_lowercase();
                if exact {
                    own == name
                } else {
                    own.contains(&name)
                }
            })
        };
        by(true).or_else(|| by(false)).map(|(m, _)| m.clone())
    }

    /// Takes in what another client saved: of each marker, the newer change. Whether any was new.
    pub fn merge(&mut self, other: Self) -> bool {
        let mut any = false;
        for theirs in other.all {
            match self.all.iter_mut().find(|m| m.id == theirs.id) {
                Some(mine) if mine.when >= theirs.when => continue,
                Some(mine) => *mine = theirs,
                None => self.all.push(theirs),
            }
            any = true;
        }
        any
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::from(
            "# RynthVision world markers (id, server, name, cell, x, y, z, colour, +|- removed, when)\n",
        );
        for m in &self.all {
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{:08X}\t{}\t{}\t{}\t{:06X}\t{}\t{}",
                m.id,
                m.server,
                m.name,
                m.cell,
                hundredths(m.at[0]),
                hundredths(m.at[1]),
                hundredths(m.at[2]),
                m.colour,
                if m.removed { '-' } else { '+' },
                m.when
            );
        }
        out
    }

    /// The file's markers; a line that does not read is left out.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let [id, server, name, cell, x, y, z, colour, kept, when, ..] = f.as_slice() else {
                continue;
            };
            let number = |s: &str| s.parse::<f32>().ok().filter(|v| v.is_finite());
            let (Ok(cell), Some(x), Some(y), Some(z)) = (
                u32::from_str_radix(cell, 16),
                number(x),
                number(y),
                number(z),
            ) else {
                continue;
            };
            let name = clean(name);
            if id.is_empty() || name.is_empty() || out.all.iter().any(|m| m.id == *id) {
                continue;
            }
            out.all.push(Marker {
                id: (*id).to_owned(),
                server: (*server).to_owned(),
                name,
                cell,
                at: [x, y, z],
                colour: u32::from_str_radix(colour, 16).map_or(FILE_COLOUR, |c| c & 0x00FF_FFFF),
                removed: *kept == "-",
                when: (*when).to_owned(),
            });
        }
        out
    }
}

fn clean_server(server: &str) -> String {
    server
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// A number to at most two places, as the file writes it.
fn hundredths(v: f32) -> String {
    let text = format!("{v:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(cell: u32, x: f32, y: f32) -> Position {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(x, y, 1.25), Quat::IDENTITY),
        )
    }

    fn t(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn a_marker_is_kept_in_rynthvisions_own_file() {
        let mut m = Markers::default();
        let made = m
            .add(
                "Thistledown",
                "Lugian\tcamp",
                &at(0xA9B4_0001, 10.5, 20.0),
                t(1_767_052_800),
            )
            .expect("room");
        assert_eq!(made.name, "Lugian camp");
        assert_eq!(made.when, "2025-12-30T00:00:00.0000000Z");
        let text = m.to_text();
        assert!(
            text.contains("\tThistledown\tLugian camp\tA9B40001\t10.5\t20\t1.25\tFFD000\t+\t2025"),
            "{text}"
        );
        assert_eq!(Markers::parse(&text), m);
        // A file of RynthVision's own, its line ends Windows'.
        let theirs = "# x\r\n0123456789ab\tThistledown\tBank\t01A30121\t-3.5\t7\t0\t40E060\t+\t2026-12-21T10:00:00.1234567Z\r\nbroken\tline\r\n";
        let read = Markers::parse(theirs);
        assert_eq!(read.of("thistledown").count(), 1);
        assert_eq!(read.get("0123456789ab").map(|m| m.at[0]), Some(-3.5));
    }

    #[test]
    fn a_nameless_marker_is_numbered_and_a_full_server_takes_no_more() {
        let mut m = Markers::default();
        let here = at(0xA9B4_0001, 0.0, 0.0);
        for n in 1..=MOST {
            let made = m.add("A", "", &here, t(1)).expect("room");
            assert_eq!(made.name, format!("Marker {n}"));
        }
        assert!(m.add("A", "", &here, t(1)).is_none());
        assert!(m.add("B", "", &here, t(1)).is_some(), "another server");
    }

    #[test]
    fn the_newer_change_of_each_marker_is_kept() {
        let here = at(0xA9B4_0001, 0.0, 0.0);
        let mut mine = Markers::default();
        let a = mine.add("A", "Here", &here, t(10)).expect("room");
        let mut theirs = mine.clone();
        assert!(theirs.remove(&a.id, t(20)));
        assert!(mine.rename(&a.id, "There", t(15)));
        assert!(mine.merge(theirs.clone()));
        assert_eq!(mine.of("A").count(), 0, "removed later than renamed");
        assert!(!mine.merge(theirs), "nothing new");
    }

    #[test]
    fn a_name_picks_the_exact_one_then_the_nearest_that_holds_it() {
        let mut m = Markers::default();
        m.add("A", "Olthoi nest", &at(0xA9B4_0001, 100.0, 0.0), t(1));
        m.add("A", "Olthoi camp", &at(0xAAB4_0001, 5.0, 0.0), t(1));
        m.add("A", "Olthoi", &at(0xB0B4_0001, 0.0, 0.0), t(1));
        let here = at(0xA9B4_0039, 190.0, 0.0);
        let name = |n: &str| m.pick("A", n, Some(&here)).map(|m| m.name);
        assert_eq!(name("olthoi").as_deref(), Some("Olthoi"));
        assert_eq!(name("OLTHOI ").as_deref(), Some("Olthoi"));
        assert_eq!(name("olthoi c").as_deref(), Some("Olthoi camp"));
        assert_eq!(name("olth").as_deref(), Some("Olthoi camp"), "the nearest");
        assert_eq!(name(""), None);
    }

    #[test]
    fn markers_show_in_their_own_space_within_the_range() {
        let mut m = Markers::default();
        m.add("A", "Next block", &at(0xAAB4_0001, 5.0, 0.0), t(1));
        m.add("A", "Dungeon", &at(0x01A3_0121, 5.0, 0.0), t(1));
        m.add("A", "Far", &at(0xC0B4_0001, 5.0, 0.0), t(1));
        let names = |here: &Position| -> Vec<String> {
            m.near("A", here, 150.0)
                .into_iter()
                .map(|(m, _)| m.name)
                .collect()
        };
        assert_eq!(names(&at(0xA9B4_0039, 190.0, 0.0)), ["Next block"]);
        assert_eq!(names(&at(0x01A3_0125, 0.0, 0.0)), ["Dungeon"]);
        assert!(
            names(&at(0x01A4_0125, 0.0, 0.0)).is_empty(),
            "beside it by number alone"
        );
        let listed = m.listed("A", Some(&at(0xA9B4_0039, 190.0, 0.0)));
        assert_eq!(listed[0].0.name, "Next block");
        assert_eq!(listed[2].1, None, "elsewhere");
    }
}
