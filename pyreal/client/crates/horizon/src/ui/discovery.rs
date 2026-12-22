//! The places a player has come across. A player's map starts with the towns and houses and the
//! landmarks the era's own map drew; each place of another kind joins it once the player stands
//! within the radar's reach of it, or for a spawn area once they enter its landblock. The finds
//! are kept per character, and with Share Discovered Places on, pooled on the world with every
//! character that shares its own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::ui::panels::map::{Place, PlaceKind};

/// How near a place a player comes to find it, in the game's coordinates: the outdoor radar's
/// 75 metres.
pub const REACH: f64 = 75.0 / 240.0;
/// How near a kept find stands to a place of its kind for the two to be the same: a few metres.
const SAME_SPOT: f64 = 0.02;
/// How often new finds are written, in seconds.
const SAVE_EVERY: f64 = 5.0;
/// How often a shared pool is read again for the other characters' finds, in seconds.
const POOL_EVERY: f64 = 30.0;

/// A place found: its kind, where it stands and its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub kind: PlaceKind,
    pub ns: f64,
    pub ew: f64,
    pub name: String,
}

impl Found {
    fn of(place: &Place) -> Self {
        Self {
            kind: place.kind,
            ns: place.ns,
            ew: place.ew,
            name: place.name.clone(),
        }
    }
}

/// Whether a place of `kind` is found by coming across it, rather than seen from the start.
#[must_use]
pub const fn found_by_exploring(kind: PlaceKind) -> bool {
    !kind.players_see()
}

/// Whether finding a place of `kind` is told in chat.
#[must_use]
pub const fn announced(kind: PlaceKind) -> bool {
    matches!(
        kind,
        PlaceKind::Landmark
            | PlaceKind::Dungeon
            | PlaceKind::Portal
            | PlaceKind::Lifestone
            | PlaceKind::Bindstone
    )
}

/// The chat line that tells of finding `place`.
#[must_use]
pub fn found_text(place: &Place) -> String {
    match place.kind {
        PlaceKind::Lifestone | PlaceKind::Bindstone => {
            format!("Added a {} to your map.", place.name)
        }
        _ => format!("Added {} to your map.", place.name),
    }
}

/// The landblock `(east, north)` that `(ns, ew)` stands in.
fn block_of(ns: f64, ew: f64) -> (i32, i32) {
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: map coordinates are about ±100.
    let b = |v: f64| ((v + 101.95) * 240.0 / 192.0).floor() as i32;
    (b(ew), b(ns))
}

/// The square of the map a tenth of a unit across that `(ns, ew)` stands in.
fn square_of(ns: f64, ew: f64) -> (i32, i32) {
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: map coordinates are about ±100.
    let s = |v: f64| (v * 10.0).floor() as i32;
    (s(ns), s(ew))
}

/// A list's places by landblock, by index.
type Blocks = HashMap<(i32, i32), Vec<usize>>;

/// The record of places found for whoever is playing, and which of the map's places they are.
#[derive(Debug, Default)]
pub struct Discovery {
    /// Whose finds these are, and the files they are kept in: the character's own, and the
    /// world's pool.
    kept_for: Option<String>,
    path: Option<PathBuf>,
    pool_path: Option<PathBuf>,
    /// Whether the character shares its finds with the world's pool and sees the pool's.
    share: bool,
    own: Vec<Found>,
    pool: Vec<Found>,
    unsaved: bool,
    saved_at: f64,
    pooled_at: f64,
    /// Counts each change to the finds, so the flags are worked out again.
    generation: u64,
    /// Which of a list of places are found: the list by address, the generation, the flags.
    flags: Option<(usize, u64, Vec<bool>)>,
    /// A list's places by landblock, for the list by address.
    blocks: Option<(usize, Blocks)>,
}

impl Discovery {
    /// Keep the finds of `who` (`address|name`, or explore mode's `explore|era`), in `dir`, with
    /// `world`'s pool when the character shares; the last one's are written first.
    pub fn load_for(&mut self, dir: Option<&Path>, who: &str, world: Option<&str>) {
        if who.is_empty() || self.kept_for.as_deref() == Some(who) {
            return;
        }
        self.save();
        self.path = dir.map(|d| d.join(file_name(who)));
        self.pool_path = dir.zip(world).map(|(d, w)| d.join(pool_file_name(w)));
        let (share, own) = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        self.share = share && self.pool_path.is_some();
        self.own = own;
        self.pool = if self.share {
            self.read_pool()
        } else {
            Vec::new()
        };
        self.kept_for = Some(who.to_owned());
        self.unsaved = false;
        self.generation += 1;
    }

    /// Whether the character shares its finds with the world's pool.
    #[must_use]
    pub const fn share(&self) -> bool {
        self.share
    }

    /// Whether there is a world's pool to share with: a character in a world, not explore mode.
    #[must_use]
    pub const fn can_share(&self) -> bool {
        self.pool_path.is_some()
    }

    /// Share the character's finds with the world's pool, and see the pool's, or stop.
    pub fn set_share(&mut self, on: bool) {
        let on = on && self.can_share();
        if on == self.share {
            return;
        }
        self.share = on;
        self.pool = if on { self.read_pool() } else { Vec::new() };
        self.generation += 1;
        self.unsaved = true;
        self.save();
    }

    /// How many places the character has found itself.
    #[must_use]
    pub fn own_finds(&self) -> &[Found] {
        &self.own
    }

    /// Which of `places` are found, a flag each.
    pub fn found(&mut self, places: &Arc<Vec<Place>>) -> &[bool] {
        let list = Arc::as_ptr(places) as usize;
        let fresh = matches!(&self.flags, Some((l, g, _)) if *l == list && *g == self.generation);
        if !fresh {
            let mut near: HashMap<(i32, i32), Vec<&Found>> = HashMap::new();
            for f in self.finds() {
                near.entry(square_of(f.ns, f.ew)).or_default().push(f);
            }
            let flags = places
                .iter()
                .map(|p| {
                    let (a, b) = square_of(p.ns, p.ew);
                    found_by_exploring(p.kind)
                        && (a - 1..=a + 1)
                            .flat_map(|i| (b - 1..=b + 1).map(move |j| (i, j)))
                            .filter_map(|k| near.get(&k))
                            .flatten()
                            .any(|f| {
                                f.kind == p.kind && hypot(f.ns - p.ns, f.ew - p.ew) <= SAME_SPOT
                            })
                })
                .collect();
            self.flags = Some((list, self.generation, flags));
        }
        self.flags.as_ref().map_or(&[], |(_, _, f)| f.as_slice())
    }

    /// Whether a player sees `places[i]` on the map: a town or a house, a landmark the era's map
    /// drew, or a place found.
    pub fn player_sees(&mut self, places: &Arc<Vec<Place>>, i: usize) -> bool {
        let Some(place) = places.get(i) else {
            return false;
        };
        place.kind.players_see()
            || place.on_era_map
            || self.found(places).get(i).copied().unwrap_or(false)
    }

    /// Find the places of `places` the player standing at `here` has come across: within
    /// [`REACH`], or for a spawn area in its landblock. Returns those found just now.
    pub fn follow(&mut self, places: &Arc<Vec<Place>>, here: (f64, f64)) -> Vec<Place> {
        if self.kept_for.is_none() {
            return Vec::new();
        }
        let list = Arc::as_ptr(places) as usize;
        if !matches!(&self.blocks, Some((l, _)) if *l == list) {
            let mut blocks = Blocks::new();
            for (i, p) in places.iter().enumerate() {
                if found_by_exploring(p.kind) && !p.on_era_map {
                    blocks.entry(block_of(p.ns, p.ew)).or_default().push(i);
                }
            }
            self.blocks = Some((list, blocks));
        }
        self.found(places);
        let (ns, ew) = here;
        let (bx, by) = block_of(ns, ew);
        let mut new: Vec<usize> = Vec::new();
        if let (Some((_, blocks)), Some((_, _, flags))) = (&self.blocks, &self.flags) {
            for key in (bx - 1..=bx + 1).flat_map(|x| (by - 1..=by + 1).map(move |y| (x, y))) {
                for &i in blocks.get(&key).into_iter().flatten() {
                    let p = &places[i];
                    let reached = if p.kind == PlaceKind::Spawn {
                        key == (bx, by)
                    } else {
                        hypot(p.ns - ns, p.ew - ew) <= REACH
                    };
                    if reached && !flags[i] {
                        new.push(i);
                    }
                }
            }
        }
        if new.is_empty() {
            return Vec::new();
        }
        new.sort_unstable();
        let mut found = Vec::new();
        for i in new {
            let place = &places[i];
            self.own.push(Found::of(place));
            if self.share {
                self.pool.push(Found::of(place));
            }
            if let Some((_, _, flags)) = &mut self.flags {
                flags[i] = true;
            }
            found.push(place.clone());
        }
        // The flags were kept up as the finds were added.
        self.generation += 1;
        if let Some((_, g, _)) = &mut self.flags {
            *g = self.generation;
        }
        self.unsaved = true;
        found
    }

    /// Write new finds now and then, and read the world's pool again for other characters' finds.
    pub fn tick(&mut self, time: f64) {
        if self.unsaved && time - self.saved_at >= SAVE_EVERY {
            self.save();
            self.saved_at = time;
            self.pooled_at = time;
        }
        if self.share && time - self.pooled_at >= POOL_EVERY {
            self.pooled_at = time;
            let pool = self.read_pool();
            if pool.len() != self.pool.len() {
                self.pool = pool;
                self.generation += 1;
            }
        }
    }

    /// The finds that count: the character's own, and the pool's when it shares.
    fn finds(&self) -> impl Iterator<Item = &Found> {
        self.own
            .iter()
            .chain(self.pool.iter().filter(|_| self.share))
    }

    fn read_pool(&self) -> Vec<Found> {
        self.pool_path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .map(|t| parse(&t).1)
            .unwrap_or_default()
    }

    /// Write the character's finds, and when it shares, its finds into the world's pool with the
    /// pool's as the file now has them.
    pub fn save(&mut self) {
        if !self.unsaved {
            return;
        }
        self.unsaved = false;
        if let Some(path) = &self.path {
            if let Err(e) = std::fs::write(path, to_text(self.share, &self.own)) {
                tracing::warn!("the places found were not kept: {e}");
            }
        }
        if !self.share {
            return;
        }
        let Some(pool_path) = self.pool_path.clone() else {
            return;
        };
        let mut pool = self.read_pool();
        let before = pool.len();
        for f in self.own.iter().chain(&self.pool) {
            if !pool.iter().any(|p| same(p, f)) {
                pool.push(f.clone());
            }
        }
        if pool.len() != self.pool.len() {
            self.generation += 1;
        }
        if pool.len() != before {
            // Written whole and moved over, so another client reading it never sees half.
            let part = pool_path.with_extension("txt.part");
            let done = std::fs::write(&part, to_text(false, &pool))
                .and_then(|()| std::fs::rename(&part, &pool_path));
            if let Err(e) = done {
                tracing::warn!("the shared places found were not kept: {e}");
            }
        }
        self.pool = pool;
    }
}

fn hypot(a: f64, b: f64) -> f64 {
    (a * a + b * b).sqrt()
}

fn same(a: &Found, b: &Found) -> bool {
    a.kind == b.kind && hypot(a.ns - b.ns, a.ew - b.ew) <= SAME_SPOT
}

/// The file, in the settings folder, a character's finds are kept in.
#[must_use]
pub fn file_name(who: &str) -> String {
    format!("horizon-places-found-{}.txt", safe(who))
}

/// The file a world's shared finds are kept in.
#[must_use]
pub fn pool_file_name(world: &str) -> String {
    format!("horizon-places-found-shared-{}.txt", safe(world))
}

fn safe(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// A finds file: a `share=1` line when the character shares, then a line a find, its kind,
/// place and name parted by tabs.
#[must_use]
pub fn to_text(share: bool, finds: &[Found]) -> String {
    let mut text = String::new();
    if share {
        text.push_str("share=1\n");
    }
    for f in finds {
        let name = f.name.replace(['\t', '\n'], " ");
        text.push_str(&format!(
            "{}\t{:.4}\t{:.4}\t{name}\n",
            f.kind.name(),
            f.ns,
            f.ew
        ));
    }
    text
}

/// Whether a finds file shares, and its finds; lines it cannot read are passed over.
#[must_use]
pub fn parse(text: &str) -> (bool, Vec<Found>) {
    let mut share = false;
    let mut finds = Vec::new();
    for line in text.lines() {
        if line.trim() == "share=1" {
            share = true;
            continue;
        }
        let mut f = line.splitn(4, '\t');
        let (Some(kind), Some(ns), Some(ew), Some(name)) = (f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let (Some(kind), Ok(ns), Ok(ew)) =
            (PlaceKind::named(kind), ns.parse::<f64>(), ew.parse::<f64>())
        else {
            continue;
        };
        if ns.is_finite() && ew.is_finite() {
            finds.push(Found {
                kind,
                ns,
                ew,
                name: name.to_owned(),
            });
        }
    }
    (share, finds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(kind: PlaceKind, name: &str, ns: f64, ew: f64) -> Place {
        Place {
            kind,
            name: name.to_owned(),
            ns,
            ew,
            detail: None,
            on_era_map: false,
            at: None,
            to: None,
        }
    }

    fn holtburg() -> Arc<Vec<Place>> {
        Arc::new(vec![
            Place {
                on_era_map: true,
                ..place(PlaceKind::Town, "Holtburg", 42.1, 33.6)
            },
            Place {
                on_era_map: true,
                ..place(PlaceKind::Landmark, "Mountain Keep", 54.7, 32.9)
            },
            place(PlaceKind::Dungeon, "Drudge Hideout", 41.0, 33.6),
            place(PlaceKind::Vendor, "Shopkeep", 42.1, 33.7),
            place(PlaceKind::Spawn, "Drudge Skulker", 41.4, 33.75),
            place(PlaceKind::Cottage, "Cottage", 30.0, 30.0),
            place(PlaceKind::Landmark, "Freehold", 41.2, 33.6),
        ])
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pyreal-discovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// A player starts with the towns, the houses and the era map's landmarks, and finds the
    /// rest by coming within the radar's reach of them, or into a spawn area's landblock.
    #[test]
    fn a_player_finds_a_place_by_coming_within_the_radar_s_reach_of_it() {
        let places = holtburg();
        let mut d = Discovery::default();
        d.load_for(None, "127.0.0.1:9000|Ardent", Some("127.0.0.1:9000"));
        let seen = |d: &mut Discovery| -> Vec<&str> {
            (0..places.len())
                .filter(|&i| d.player_sees(&places, i))
                .map(|i| places[i].name.as_str())
                .collect()
        };
        assert_eq!(seen(&mut d), ["Holtburg", "Mountain Keep", "Cottage"]);
        // Standing in Holtburg: the vendor is a few metres off, the hideout over a kilometre.
        let found = d.follow(&places, (42.1, 33.6));
        let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Shopkeep"]);
        assert!(!announced(found[0].kind), "a vendor joins quietly");
        assert!(d.follow(&places, (42.1, 33.6)).is_empty(), "found once");
        // 75 metres short of the hideout's portal is near enough, and its spawn area's landblock
        // is the one stood in; the world's own landmark beside it is found too.
        let found = d.follow(&places, (41.0 + REACH - 0.001, 33.6));
        let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Drudge Hideout", "Drudge Skulker", "Freehold"]);
        assert_eq!(found_text(&found[0]), "Added Drudge Hideout to your map.");
        assert!(announced(PlaceKind::Dungeon) && announced(PlaceKind::Lifestone));
        assert_eq!(
            found_text(&place(PlaceKind::Lifestone, "Life Stone", 0.0, 0.0)),
            "Added a Life Stone to your map."
        );
        assert_eq!(
            seen(&mut d),
            [
                "Holtburg",
                "Mountain Keep",
                "Drudge Hideout",
                "Shopkeep",
                "Drudge Skulker",
                "Cottage",
                "Freehold"
            ]
        );
        assert_eq!(d.own_finds().len(), 4);
    }

    /// A spawn area is found in its own landblock, not from the next one however near.
    #[test]
    fn a_spawn_area_is_found_on_entering_its_landblock() {
        let places = Arc::new(vec![place(PlaceKind::Spawn, "Rats", 0.1, 0.1)]);
        let mut d = Discovery::default();
        d.load_for(None, "w|A", Some("w"));
        let (bx, _) = block_of(0.1, 0.1);
        // Just west of the landblock's west edge.
        let west = f64::from(bx) * 192.0 / 240.0 - 101.95 - 0.01;
        assert!(d.follow(&places, (0.1, west)).is_empty());
        assert_eq!(d.follow(&places, (0.1, west + 0.02)).len(), 1);
    }

    /// The finds are kept per character and come back the next time it plays; another
    /// character starts afresh.
    #[test]
    fn a_character_s_finds_are_kept_and_another_s_are_its_own() {
        let dir = temp_dir("kept");
        let places = holtburg();
        let mut d = Discovery::default();
        d.load_for(Some(&dir), "127.0.0.1:9000|Ardent", Some("127.0.0.1:9000"));
        assert_eq!(d.follow(&places, (41.0, 33.6)).len(), 2);
        d.tick(10.0);
        assert!(dir.join(file_name("127.0.0.1:9000|Ardent")).exists());
        let mut other = Discovery::default();
        other.load_for(Some(&dir), "127.0.0.1:9000|Bram", Some("127.0.0.1:9000"));
        assert!(!other.player_sees(&places, 2), "Bram has found nothing");
        let mut again = Discovery::default();
        again.load_for(Some(&dir), "127.0.0.1:9000|Ardent", Some("127.0.0.1:9000"));
        assert_eq!(again.own_finds(), d.own_finds());
        assert!(again.player_sees(&places, 2), "the hideout is still found");
        // Text it cannot read is passed over.
        assert_eq!(
            parse("share=1\nfountain\t1\t2\tWell\nvendor\tx\t2\tShop\n"),
            (true, vec![])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With Share Discovered Places on, characters on a world see each other's finds, whatever
    /// their account; one that does not share sees only its own.
    #[test]
    fn characters_that_share_see_each_other_s_finds() {
        let dir = temp_dir("shared");
        let places = holtburg();
        let world = Some("127.0.0.1:9000");
        let mut ardent = Discovery::default();
        ardent.load_for(Some(&dir), "127.0.0.1:9000|Ardent", world);
        assert!(ardent.can_share() && !ardent.share());
        ardent.follow(&places, (41.0, 33.6));
        ardent.set_share(true);
        assert!(dir.join(pool_file_name("127.0.0.1:9000")).exists());
        let mut bram = Discovery::default();
        bram.load_for(Some(&dir), "127.0.0.1:9000|Bram", world);
        assert!(!bram.player_sees(&places, 2), "Bram does not share yet");
        bram.set_share(true);
        assert!(bram.player_sees(&places, 2), "Bram sees Ardent's hideout");
        assert!(bram.own_finds().is_empty());
        // Bram's own find goes into the pool, and Ardent sees it on reading the pool again.
        bram.follow(&places, (42.1, 33.6));
        bram.tick(10.0);
        assert!(!ardent.player_sees(&places, 3));
        ardent.tick(100.0);
        assert!(
            ardent.player_sees(&places, 3),
            "Ardent sees Bram's shopkeeper"
        );
        // The choice is kept with the character.
        let mut again = Discovery::default();
        again.load_for(Some(&dir), "127.0.0.1:9000|Bram", world);
        assert!(again.share() && again.player_sees(&places, 2));
        again.set_share(false);
        assert!(!again.player_sees(&places, 2) && again.player_sees(&places, 3));
        // Explore mode has no world to share with.
        let mut explore = Discovery::default();
        explore.load_for(Some(&dir), "explore|End of Retail", None);
        explore.set_share(true);
        assert!(!explore.share());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
