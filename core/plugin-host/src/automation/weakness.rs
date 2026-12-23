//! Auto-Combat's weakness tables in the game: Pyreal's table for the world's era, the world's own
//! table fetched from the `https://` address its list entry names (and fetched again while
//! playing, so a change reaches the client), and the rows the character's blows teach, kept per
//! world in the suite folder's `<ServerName>/`.

use crate::trace::cat_log;
use pyreal_plugin_api::LogCat;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use pyreal_automation::weakness::{shipped, words, Learned, Origin, Shares, Table, Weakness};
use pyreal_automation::{Monster, Weaknesses};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::platform::files;
use pyreal_plugin_api::combat::{CombatEvent, DamageType, Side};
use pyreal_primitives::ObjectId;

use crate::net::{HttpRequest, HttpResponse};

/// Seconds between fetches of a world's table.
pub const REFETCH: f64 = 600.0;
/// Seconds between writes of the learned rows while they change.
pub const SAVE_EVERY: f64 = 60.0;
/// The largest world table read, in bytes.
pub const MAX_TABLE: usize = 4 << 20;
/// The learned rows' file in the world's folder.
pub const LEARNED_FILE: &str = "weakness-learned.tsv";
/// The last copy of the world's own table.
pub const WORLD_FILE: &str = "weakness-world.tsv";
/// The damage seed the players' files import keeps.
pub const SEED_FILE: &str = "damage-seed.toml";
/// Int property 2, a creature's species.
pub const CREATURE_TYPE: u32 = 2;

/// Auto-Combat's hold on the tables, shared with the client's.
#[derive(Debug, Clone)]
pub struct Shared(pub Rc<RefCell<Weakness>>);

impl Weaknesses for Shared {
    fn share(&self, monster: &Monster, damage: DamageType) -> Option<f32> {
        self.0.borrow().share(monster, damage)
    }

    fn spell_share(&self, monster: &Monster, damage: DamageType) -> Option<f32> {
        self.0.borrow().spell_share(monster, damage)
    }

    fn says(&self, monster: &Monster) -> Option<String> {
        self.0.borrow().says(monster)
    }
}

/// A world's folder name, as the players' files name it.
#[must_use]
pub fn folder(world: &str) -> String {
    super::files::layout::safe_name(world)
}

fn hash(b: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

/// The tables for one session's world.
#[derive(Debug)]
pub struct Tables {
    pub shared: Rc<RefCell<Weakness>>,
    /// The suite folder, where each world's folder goes.
    dir: Option<PathBuf>,
    /// The world's folder, once the world is known.
    world_dir: Option<PathBuf>,
    /// The address of the world's own table.
    url: Option<String>,
    fetched_at: Option<f64>,
    in_flight: bool,
    /// The last body read from the address, to tell a change.
    last: Option<u64>,
    saved_at: Option<f64>,
    /// Why the world's table was last refused, for the log.
    pub refused: Option<String>,
}

impl Tables {
    /// No world yet: no table.
    #[must_use]
    pub fn new(dir: Option<&Path>) -> Self {
        Self {
            shared: Rc::new(RefCell::new(Weakness::default())),
            dir: dir.map(Path::to_path_buf),
            world_dir: None,
            url: None,
            fetched_at: None,
            in_flight: false,
            last: None,
            saved_at: None,
            refused: None,
        }
    }

    /// Auto-Combat's handle on the tables.
    #[must_use]
    pub fn handle(&self) -> Box<dyn Weaknesses> {
        Box::new(Shared(Rc::clone(&self.shared)))
    }

    /// The session's world: its name, its era (`launch`, `infiltration`, `eor`) and the address
    /// of its own table. Pyreal's table and the world's learned rows and last copy are read.
    pub fn set_world(&mut self, world: &str, era: Option<&str>, url: Option<&str>) {
        self.flush();
        let world_dir = self.dir.as_ref().map(|d| d.join(folder(world)));
        let read = |name: &str| {
            world_dir
                .as_ref()
                .and_then(|d| files::read_to_string(&d.join(name)).ok())
        };
        let book = world_dir.as_ref().map(|d| d.join(LEARNED_FILE));
        let learned = book
            .filter(|p| files::exists(p))
            .and_then(|p| {
                match files::read_to_string(&p)
                    .map_err(|e| e.to_string())
                    .and_then(|t| Learned::read(&t))
                {
                    Ok(l) => Some(l),
                    Err(e) => {
                        super::files::layout::keep_damaged(&p);
                        cat_log!(
                            warn,
                            "automation",
                            LogCat::Combat,
                            "{LEARNED_FILE} was not read: {e}"
                        );
                        None
                    }
                }
            })
            .unwrap_or_else(|| Learned::new(world));
        let mut learned = learned;
        // An imported damage seed joins the learned rows as a layer of its own.
        if let Some(t) = read(SEED_FILE) {
            match super::files::seed::learned_rows(&t) {
                Ok(rows) => learned.set_seed(rows),
                Err(e) => cat_log!(
                    warn,
                    "automation",
                    LogCat::Combat,
                    "{SEED_FILE} was not read: {e}"
                ),
            }
        }
        self.url = url
            .map(str::trim)
            .filter(|u| crate::net::https_authority(u).is_some())
            .map(str::to_owned);
        // The last copy stands in until the address answers, and only for the same address.
        let kept = self
            .url
            .as_ref()
            .and(read(WORLD_FILE))
            .and_then(|t| Table::read(&t).ok());
        *self.shared.borrow_mut() = Weakness {
            world: kept,
            pyreal: era.and_then(shipped),
            learned,
        };
        self.world_dir = world_dir;
        self.fetched_at = None;
        self.in_flight = false;
        self.last = None;
        self.saved_at = None;
        self.refused = None;
    }

    /// The fetch of the world's table that is due at `now`, when one is.
    pub fn due(&mut self, now: f64) -> Option<HttpRequest> {
        let url = self.url.clone()?;
        if self.in_flight
            || self
                .fetched_at
                .is_some_and(|t| now - t < REFETCH && now >= t)
        {
            return None;
        }
        self.in_flight = true;
        self.fetched_at = Some(now);
        Some(HttpRequest {
            method: "GET".into(),
            url,
            headers: Vec::new(),
            body: None,
        })
    }

    /// The world's table came, or did not: a table that changed takes the place of the last
    /// and is kept; one that cannot be read leaves the last in force.
    pub fn came(&mut self, result: Result<HttpResponse, String>) {
        self.in_flight = false;
        let body = match result {
            Ok(r) if r.status == 200 && r.body.len() <= MAX_TABLE => r.body,
            Ok(r) if r.status == 200 => {
                self.refused = Some(format!("the table is over {MAX_TABLE} bytes"));
                return;
            }
            Ok(r) => {
                self.refused = Some(format!("the server answered {}", r.status));
                return;
            }
            Err(e) => {
                self.refused = Some(e);
                return;
            }
        };
        let h = hash(&body);
        if self.last == Some(h) {
            return;
        }
        let text = String::from_utf8_lossy(&body);
        match Table::read(&text) {
            Ok(t) => {
                self.last = Some(h);
                self.refused = None;
                self.shared.borrow_mut().world = Some(t);
                if let Some(d) = &self.world_dir {
                    let _ = std::fs::create_dir_all(d);
                    if let Err(e) =
                        pyreal_client_runtime::platform::files::write(&d.join(WORLD_FILE), &body)
                    {
                        cat_log!(
                            warn,
                            "automation",
                            LogCat::Combat,
                            "the world's weakness table was not kept: {e}"
                        );
                    }
                }
            }
            Err(e) => {
                cat_log!(
                    warn,
                    "automation",
                    LogCat::Combat,
                    "the world's weakness table was not used: {e}"
                );
                self.refused = Some(e);
            }
        }
    }

    /// The fights' events: each blow the character landed is learned against the creature it
    /// struck, by its weenie class id and name.
    pub fn note(&mut self, events: &[CombatEvent], frame: &HookFrame<'_>, now: f64) {
        use pyreal_rules::weenie::bitfield;
        let who = |id: u32| {
            frame
                .world
                .weenie(ObjectId(id))
                .map(|w| (w.pwd.wcid, w.pwd.bitfield & bitfield::PLAYER != 0))
        };
        self.learn(events, &who, now);
    }

    /// The fights' events, `who` telling each object's weenie class id and whether it is a
    /// player: a blow the character landed on a creature is learned; blows taken and blows on
    /// players are not.
    pub fn learn(
        &mut self,
        events: &[CombatEvent],
        who: &dyn Fn(u32) -> Option<(u32, bool)>,
        now: f64,
    ) {
        let mut any = false;
        for e in events {
            let CombatEvent::Damage {
                side: Side::Dealt,
                other,
                name,
                amount,
                damage_type,
                ..
            } = e
            else {
                continue;
            };
            let known = other.and_then(who);
            if known.is_some_and(|(_, player)| player) {
                continue;
            }
            let wcid = known.map(|(w, _)| w).filter(|w| *w != 0);
            self.shared
                .borrow_mut()
                .learned
                .note(wcid, name, *damage_type, *amount);
            any = true;
        }
        if any
            && self
                .saved_at
                .is_none_or(|t| now - t >= SAVE_EVERY || now < t)
        {
            self.save();
            self.saved_at = Some(now);
        }
    }

    fn save(&mut self) {
        let mut w = self.shared.borrow_mut();
        if !w.learned.changed() {
            return;
        }
        let Some(d) = &self.world_dir else {
            return;
        };
        let _ = std::fs::create_dir_all(d);
        match pyreal_client_runtime::platform::files::write(
            &d.join(LEARNED_FILE),
            w.learned.write().as_bytes(),
        ) {
            Ok(()) => w.learned.saved(),
            Err(e) => cat_log!(
                warn,
                "automation",
                LogCat::Combat,
                "the learned weakness rows were not kept: {e}"
            ),
        }
    }

    /// Write what was learned, at logout and shutdown.
    pub fn flush(&mut self) {
        self.save();
    }

    /// The row for the creature `id` in a sentence, as the client sees it now.
    #[must_use]
    pub fn words_for_object(
        &self,
        world: &pyreal_client_model::World,
        id: ObjectId,
    ) -> Option<String> {
        let w = world.weenie(id)?;
        let wcid = Some(w.pwd.wcid).filter(|w| *w != 0);
        let species =
            crate::reads::int(world, id, CREATURE_TYPE).and_then(|v| u32::try_from(v).ok());
        let t = self.shared.borrow();
        t.row(wcid, &w.pwd.name, species).map(|(s, o)| words(&s, o))
    }

    /// The row of a creature by its weenie class, name and species, and where it came from.
    #[must_use]
    pub fn row(
        &self,
        wcid: Option<u32>,
        name: &str,
        species: Option<u32>,
    ) -> Option<(Shares, Origin)> {
        self.shared.borrow().row(wcid, name, species)
    }

    /// The table's row for the creatures named `name` in a sentence.
    #[must_use]
    pub fn words_for_name(&self, name: &str) -> Option<String> {
        let t = self.shared.borrow();
        t.row(None, name, None).map(|(s, o)| words(&s, o))
    }
}

#[cfg(test)]
mod tests {
    use super::{folder, Tables, LEARNED_FILE, REFETCH, WORLD_FILE};
    use crate::net::HttpResponse;
    use pyreal_automation::weakness::{Learned, Origin};
    use pyreal_plugin_api::combat::DamageType;

    const URL: &str = "https://example.org/weakness.tsv";

    fn table(name: &str, fire: f32) -> String {
        let cells = |v: f32| {
            [0.5, 0.5, 0.5, v, 0.5, 0.5, 0.5, 0.5]
                .map(|x| x.to_string())
                .join("\t")
        };
        format!(
            "format = 1\nworld = Alba\nera = eor\nmade = 2026-12-01\nsource = the world\n---\n90001\t{name}\t-\t{}\t{}\n",
            cells(fire),
            cells(fire)
        )
    }

    fn ok(body: &str) -> Result<HttpResponse, String> {
        Ok(HttpResponse {
            status: 200,
            content_type: None,
            body: body.as_bytes().to_vec(),
        })
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("pyreal-weakness-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn learned_rows_that_do_not_read_are_kept_beside_the_file_written_over_them() {
        let dir = scratch("damaged");
        let world = dir.join(folder("Alba"));
        std::fs::create_dir_all(&world).unwrap();
        let damaged = "format = 1\nworld = Alba\n---\n7\tDrudge\tplay\t3:90";
        std::fs::write(world.join(LEARNED_FILE), damaged).unwrap();
        for _ in 0..2 {
            let mut t = Tables::new(Some(&dir));
            t.set_world("Alba", None, None);
        }
        let mut t = Tables::new(Some(&dir));
        t.set_world("Alba", None, None);
        t.shared
            .borrow_mut()
            .learned
            .note(Some(7), "Drudge", DamageType::Fire, 10);
        t.flush();
        let kept = world.join(format!("{LEARNED_FILE}.damaged"));
        assert_eq!(std::fs::read_to_string(kept).unwrap(), damaged);
        let again = world.join(format!("{LEARNED_FILE}.damaged (2)"));
        assert!(!again.exists(), "one copy of the same file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_worlds_folder_is_the_one_the_players_files_use() {
        for w in ["Local 2005", "  ../Frost/../", "...", "Alba"] {
            assert_eq!(
                folder(w),
                crate::automation::files::layout::safe_name(w),
                "{w}"
            );
        }
        assert_eq!(folder("Local 2005"), "Local 2005");
    }

    #[test]
    fn the_era_chooses_pyreals_table_and_the_world_is_fetched_at_login_then_every_ten_minutes() {
        let mut t = Tables::new(None);
        t.set_world("Local", Some("infiltration"), Some(URL));
        assert_eq!(
            t.shared.borrow().pyreal.map(|p| p.era.as_str()),
            Some("infiltration")
        );
        let req = t.due(1.0).expect("fetched at once");
        assert_eq!(req.url, URL);
        assert!(t.due(2.0).is_none(), "one at a time");
        t.came(Err("offline".into()));
        assert_eq!(t.refused.as_deref(), Some("offline"));
        assert!(t.due(100.0).is_none());
        assert!(t.due(1.0 + REFETCH).is_some());
        // An address that is not https is not fetched.
        t.set_world("Local", Some("eor"), Some("http://example.org/t.tsv"));
        assert!(t.due(1.0).is_none());
        t.set_world("Local", Some("1998"), None);
        assert!(t.shared.borrow().pyreal.is_none());
    }

    #[test]
    fn the_worlds_table_takes_over_when_it_changes_and_a_bad_one_leaves_the_last() {
        let dir = scratch("world");
        let mut t = Tables::new(Some(&dir));
        t.set_world("Alba", Some("eor"), Some(URL));
        t.due(0.0);
        t.came(ok(&table("Ethangar's Pet", 1.5)));
        assert_eq!(
            t.words_for_name("Ethangar's Pet").as_deref(),
            Some("Weak to fire.")
        );
        assert_eq!(
            t.shared
                .borrow()
                .row(None, "Ethangar's Pet", None)
                .map(|r| r.1),
            Some(Origin::World)
        );
        let kept = dir.join("Alba").join(WORLD_FILE);
        assert_eq!(
            std::fs::read_to_string(&kept).unwrap(),
            table("Ethangar's Pet", 1.5)
        );
        // The same again: nothing changes. Then a new one takes over.
        t.due(REFETCH);
        t.came(ok(&table("Ethangar's Pet", 1.5)));
        t.due(2.0 * REFETCH);
        t.came(ok(&table("Ethangar's Pet", 0.5)));
        assert_eq!(
            t.words_for_name("Ethangar's Pet").as_deref(),
            Some("No clear weakness.")
        );
        // A table that cannot be read, or an error, leaves the last.
        t.due(3.0 * REFETCH);
        t.came(ok("format = 9\n---\n"));
        assert!(t.refused.as_deref().is_some_and(|r| r.contains("newer")));
        t.due(4.0 * REFETCH);
        t.came(Ok(HttpResponse {
            status: 404,
            content_type: None,
            body: Vec::new(),
        }));
        assert_eq!(t.refused.as_deref(), Some("the server answered 404"));
        assert_eq!(
            t.words_for_name("Ethangar's Pet").as_deref(),
            Some("No clear weakness.")
        );
        // The next login reads the kept copy until the address answers; with no address, not.
        let mut again = Tables::new(Some(&dir));
        again.set_world("Alba", Some("eor"), Some(URL));
        assert!(again.shared.borrow().world.is_some());
        again.set_world("Alba", Some("eor"), None);
        assert!(again.shared.borrow().world.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_blows_the_character_lands_on_creatures_are_learned_and_kept_as_they_come() {
        use pyreal_plugin_api::combat::{CombatEvent, Side};
        let dir = scratch("blows");
        let mut t = Tables::new(Some(&dir));
        t.set_world("Alba", Some("eor"), None);
        let blow = |side: Side, other: u32| CombatEvent::Damage {
            side,
            other: Some(other),
            name: if other == 2 { "Ethangar" } else { "Wisp" }.into(),
            amount: 30,
            damage_type: DamageType::Fire,
            critical: false,
            share: None,
            location: None,
            spell: None,
        };
        // Object 1 is a Wisp (wcid 3001), object 2 a player.
        let who = |id: u32| match id {
            1 => Some((3001, false)),
            2 => Some((1, true)),
            _ => None,
        };
        t.learn(&[blow(Side::Taken, 1), blow(Side::Dealt, 2)], &who, 0.0);
        assert!(
            t.shared.borrow().learned.rows().is_empty(),
            "taken, and a player's"
        );
        t.learn(&[blow(Side::Dealt, 1)], &who, 1.0);
        let row = t
            .shared
            .borrow()
            .learned
            .row(Some(3001), "Wisp")
            .cloned()
            .expect("learned");
        assert_eq!(row.tallies[3].hits, 1);
        // The first blow is written at once, the next a minute on.
        let file = dir.join("Alba").join(LEARNED_FILE);
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("3001\tWisp\tplay\t"));
        t.learn(&[blow(Side::Dealt, 1)], &who, 2.0);
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("\t0:0\t0:0\t1:30\t"));
        t.learn(&[blow(Side::Dealt, 1)], &who, 70.0);
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("\t0:0\t0:0\t3:90\t"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_imported_damage_seed_joins_the_learned_rows_at_login_and_goes_with_its_file() {
        use crate::automation::files::seed::{self, LearnedRows as _, SeedFile};
        let dir = scratch("seed");
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/files/ub-mob-seed.json"),
        )
        .unwrap();
        let (rows, _) = seed::read(&text).unwrap();
        let mut file = SeedFile::for_world(&dir, "Alba");
        file.learn(&rows).unwrap();
        // Kept in the learned-row shape too: fire's 120 blows at 41.5.
        let kept = std::fs::read_to_string(&file.path).unwrap();
        assert!(kept.contains("\"120:4980\""), "{kept}");
        let back = seed::learned_rows(&kept).unwrap();
        assert_eq!(
            back,
            rows.iter().map(seed::SeedRow::learned).collect::<Vec<_>>()
        );
        let mut t = Tables::new(Some(&dir));
        t.set_world("Alba", Some("eor"), None);
        assert_eq!(t.shared.borrow().learned.seed().len(), 2);
        assert_eq!(
            t.shared
                .borrow()
                .row(Some(3), "Olthoi Worker", None)
                .map(|r| r.1),
            Some(Origin::Pyreal),
            "Pyreal's table knows the worker"
        );
        assert_eq!(
            t.shared
                .borrow()
                .row(None, "Drudge Skulker", None)
                .map(|r| r.1),
            Some(Origin::Pyreal)
        );
        // A creature only the seed has.
        let mut custom = rows[0].clone();
        custom.name = "Ethangar's Pet".into();
        custom.wcid = Some(90_001);
        file.learn(&[custom]).unwrap();
        t.set_world("Alba", Some("eor"), None);
        assert_eq!(
            t.words_for_name("Ethangar's Pet").as_deref(),
            Some("No clear weakness. From the damage records you imported.")
        );
        // The seed's own file never takes it in, and with the seed gone so is the row.
        t.flush();
        assert!(!dir.join("Alba").join(LEARNED_FILE).exists());
        std::fs::remove_file(&file.path).unwrap();
        t.set_world("Alba", Some("eor"), None);
        assert_eq!(t.words_for_name("Ethangar's Pet"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn learned_rows_are_kept_per_world_and_read_at_the_next_login() {
        let dir = scratch("learned");
        let mut t = Tables::new(Some(&dir));
        t.set_world("Alba", Some("eor"), None);
        for _ in 0..5 {
            t.shared.borrow_mut().learned.note(
                Some(90_001),
                "Ethangar's Pet",
                DamageType::Fire,
                30,
            );
        }
        t.flush();
        let file = dir.join("Alba").join(LEARNED_FILE);
        let read = Learned::read(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(read.rows().len(), 1);
        let mut other = Tables::new(Some(&dir));
        other.set_world("Frostfell", Some("eor"), None);
        assert!(
            other.shared.borrow().learned.rows().is_empty(),
            "another world's are its own"
        );
        other.set_world("Alba", Some("eor"), None);
        assert_eq!(
            other.words_for_name("Ethangar's Pet").as_deref(),
            Some("No clear weakness. Learned from your own fights.")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
