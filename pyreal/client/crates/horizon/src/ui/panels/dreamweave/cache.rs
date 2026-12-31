//! What DreamWeave said, kept in the settings folder for the next login: the class abilities and
//! what each does, the points, the bank, the boards and the mules shared with the character per
//! character ([`file_name`]), the account's mule per account ([`mule_file_name`]), and the quest
//! catalog per world ([`catalog_file_name`]). They show at once on the next login
//! and are read from DreamWeave again as usual. A kept bank never counts toward Lum/hr, and the
//! buttons that spend or refund points wait for this login's readings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{abilities, boards, catalog, mule, mule_marks, DreamWeave};

/// How often what changed is written, in seconds.
pub const EVERY: u64 = 5;

fn safe(t: &str) -> String {
    t.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// The file a character's readings are kept in.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    format!("horizon-dreamweave-{}-{}.json", safe(address), safe(name))
}

/// The file an account's mule is kept in: DreamWeave keeps one mule per account.
#[must_use]
pub fn mule_file_name(address: &str, account: &str) -> String {
    format!(
        "horizon-dreamweave-mule-{}-{}.json",
        safe(address),
        safe(account)
    )
}

/// The layout of the mule's file this build writes.
pub const MULE_VERSION: u32 = 1;

/// The name the mule is kept under in the character's backup.
pub const BACKUP_PART: &str = "dreamweave_mule";

/// The file a world's quest catalog is kept in.
#[must_use]
pub fn catalog_file_name(address: &str) -> String {
    format!("horizon-dreamweave-quests-{}.json", safe(address))
}

/// The class ability points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Points {
    pub available: Option<u32>,
    pub earned: Option<u32>,
    pub luminance: abilities::Lane,
    pub experience: abilities::Lane,
    pub xp_unlock: Option<u32>,
}

/// The bank's balances.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bank {
    pub balances: Vec<(String, String)>,
    pub luminance: Option<i64>,
    pub alt_bonus: Option<String>,
}

/// The mules shared with the character. Files before the account's mule had a file of its own
/// kept its room, setting and sharing here too, and those are still read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vault {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cap: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salvage: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<Vec<mule::Share>>,
    pub shared: Vec<mule::Share>,
}

/// The account's mule: what it holds, its room, its setting, its sharing, its activity and its
/// form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedMule {
    pub version: u32,
    /// When it was written, in seconds since 1970.
    pub saved_at: u64,
    /// When the mule's storage last showed what it holds.
    pub seen_at: Option<u64>,
    pub items: Option<Vec<mule::Stored>>,
    pub used: Option<u32>,
    pub cap: Option<u32>,
    pub salvage: Option<bool>,
    pub access: Option<Vec<mule::Share>>,
    pub log: Option<Vec<mule::Activity>>,
    pub form: Option<String>,
    pub area: Option<String>,
    /// What `/mule status` last said, and when.
    pub status: Option<mule::Status>,
    pub status_seen: Option<u64>,
    /// Its duels, off for a time after a loss.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duels: Option<mule::Duels>,
    /// What each row's assessment showed, by its id.
    pub details: BTreeMap<u32, mule::Detail>,
    /// What tells each item marked in [`super::mule_marks`] again, by the id in its file.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub looks: BTreeMap<u32, mule_marks::Seen>,
    /// The same as Pyreal wrote it before 0.6.4, for those not assessed since.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub marked: BTreeMap<u32, u64>,
}

/// The character's backup's part: the account's mule and the mules shared with the character.
#[derive(Debug, Clone, Serialize)]
struct BackupPart<'a> {
    #[serde(flatten)]
    mule: &'a SavedMule,
    character: &'a str,
    shared_with_character: &'a [mule::Share],
}

/// One character's readings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// When they were written, in seconds since 1970.
    pub saved_at: u64,
    pub abilities: Vec<catalog::Ability>,
    pub points: Option<Points>,
    pub bank: Option<Bank>,
    pub boards: BTreeMap<String, boards::Reading>,
    pub vault: Option<Vault>,
}

/// A world's quest catalog: its hash, the version its entries were read in, and the entries as
/// sent, in hex.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedCatalog {
    pub hash: String,
    pub version: u32,
    pub entries: String,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(t: &str) -> Option<Vec<u8>> {
    if !t.len().is_multiple_of(2) {
        return None;
    }
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(t.get(i..i + 2)?, 16).ok())
        .collect()
}

fn read<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let text = pyreal_client_runtime::platform::files::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write<T: Serialize>(path: &Path, what: &T) {
    let written = serde_json::to_string(what)
        .map_err(std::io::Error::other)
        .and_then(|text| {
            path.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(path, text))
        });
    if let Err(e) = written {
        tracing::warn!("DreamWeave's readings were not kept: {e}");
    }
}

/// Where the window keeps its readings, and what was last written.
#[derive(Debug, Clone, Default)]
pub struct Cache {
    path: Option<PathBuf>,
    mule_path: Option<PathBuf>,
    catalog_path: Option<PathBuf>,
    /// What was last read or written, its time left out.
    last: Saved,
    last_mule: SavedMule,
    /// Who the readings are for, as the backup names them.
    character: String,
    /// The mule is due to go to the character's backup; it went there this login.
    pub part_due: bool,
    pub part_sent: bool,
    last_catalog: Option<[u8; 8]>,
    checked: u64,
    /// When the mule's file was last written.
    mule_saved_at: u64,
    /// When the readings loaded at sign-in were written.
    pub loaded_from: Option<u64>,
}

impl DreamWeave {
    /// When the readings loaded at sign-in were written, while nothing has been read since.
    #[must_use]
    pub fn kept_from(&self) -> Option<u64> {
        self.cache
            .loaded_from
            .filter(|_| self.bank.saved || self.bank.read_at.is_none())
    }

    /// What the window holds now, to keep.
    #[must_use]
    pub fn to_saved(&self) -> Saved {
        let a = &self.abilities;
        let mut boards: BTreeMap<String, boards::Reading> = self
            .boards
            .saved
            .iter()
            .map(|(k, r)| ((*k).to_owned(), r.clone()))
            .collect();
        for (k, (r, _)) in &self.boards.read {
            boards.insert((*k).to_owned(), r.clone());
        }
        let b = &self.bank;
        Saved {
            saved_at: 0,
            abilities: self.catalog.abilities.clone(),
            points: a.available.map(|_| Points {
                available: a.available,
                earned: a.earned,
                luminance: a.luminance,
                experience: a.experience,
                xp_unlock: a.xp_unlock,
            }),
            bank: (b.luminance.is_some() || !b.balances.is_empty()).then(|| Bank {
                balances: b.balances.clone(),
                luminance: b.luminance,
                alt_bonus: b.alt_bonus.clone(),
            }),
            boards,
            vault: (!self.mule.shared.is_empty()).then(|| Vault {
                shared: self.mule.shared.clone(),
                ..Vault::default()
            }),
        }
    }

    /// The account's mule as the window holds it now, to keep.
    #[must_use]
    pub fn to_saved_mule(&self) -> SavedMule {
        let m = &self.mule;
        SavedMule {
            version: MULE_VERSION,
            saved_at: 0,
            seen_at: m.seen_at,
            items: m.items.clone(),
            used: m.used,
            cap: m.cap,
            salvage: m.salvage,
            access: m.access.clone(),
            log: m.log.clone(),
            form: m.form.clone(),
            area: m.area.clone(),
            status: m.status.clone(),
            status_seen: m.status_seen,
            duels: m.duels,
            details: m.details.clone(),
            looks: m.marks.looks.clone(),
            marked: m.marks.old.clone(),
        }
    }

    /// The account's mule kept from an earlier login, shown until this login's readings come.
    pub fn restore_mule(&mut self, s: SavedMule) {
        let m = &mut self.mule;
        m.seen_at = s.seen_at;
        m.items = s.items;
        m.used = s.used;
        m.cap = s.cap;
        m.salvage = s.salvage;
        m.access = s.access;
        m.log = s.log;
        m.form = s.form;
        m.area = s.area;
        m.status = s.status;
        m.status_seen = s.status_seen;
        m.duels = s.duels;
        m.details = s.details;
        m.marks.looks = s.looks;
        m.marks.old = s.marked;
    }

    /// The mule as the character's backup keeps it.
    fn backup_part(&self, mule: &SavedMule) -> String {
        let part = BackupPart {
            mule,
            character: &self.cache.character,
            shared_with_character: &self.mule.shared,
        };
        serde_json::to_string(&part).unwrap_or_default()
    }

    /// The mule for the character's backup, when it changed or was loaded since it last went.
    pub fn take_backup_part(&mut self) -> Option<String> {
        if !self.cache.part_due {
            return None;
        }
        self.cache.part_due = false;
        self.cache.part_sent = true;
        let mut mule = self.cache.last_mule.clone();
        mule.saved_at = self.cache.mule_saved_at;
        // The backup has the items' assessments whole.
        mule.details.clear();
        mule.looks.clear();
        mule.marked.clear();
        mule.duels = None;
        Some(self.backup_part(&mule))
    }

    /// Readings kept from an earlier login, shown until this login's come.
    pub fn restore(&mut self, s: Saved) {
        self.catalog.abilities = s.abilities;
        if let Some(p) = s.points {
            let a = &mut self.abilities;
            a.available = p.available;
            a.earned = p.earned;
            a.luminance = p.luminance;
            a.experience = p.experience;
            a.xp_unlock = p.xp_unlock;
        }
        if let Some(b) = s.bank {
            self.bank.balances = b.balances;
            self.bank.luminance = b.luminance;
            self.bank.alt_bonus = b.alt_bonus;
            self.bank.saved = true;
        }
        if let Some(v) = s.vault {
            let m = &mut self.mule;
            m.used = v.used.or(m.used);
            m.cap = v.cap.or(m.cap);
            m.salvage = v.salvage.or(m.salvage);
            m.access = v.access.or(m.access.take());
            m.shared = v.shared;
        }
        self.boards.saved = s
            .boards
            .into_iter()
            .filter_map(|(k, r)| Some((boards::BOARDS[boards::by_key(&k)?].key, r)))
            .collect();
    }

    /// The readings kept for the character `name` of `account` on the world at `address`, from
    /// `dir`. With no account name the mule is kept with the character.
    pub fn load_cache(&mut self, dir: Option<&Path>, address: &str, name: &str, account: &str) {
        let path = dir.map(|d| d.join(file_name(address, name)));
        let owner = if account.is_empty() {
            format!("character {name}")
        } else {
            account.to_owned()
        };
        let mule_path = dir.map(|d| d.join(mule_file_name(address, &owner)));
        let catalog_path = dir.map(|d| d.join(catalog_file_name(address)));
        let mut older = false;
        if let Some(s) = path.as_deref().and_then(read::<Saved>) {
            self.cache.loaded_from = Some(s.saved_at);
            older = s.vault.as_ref().is_some_and(|v| {
                v.used.is_some() || v.cap.is_some() || v.salvage.is_some() || v.access.is_some()
            });
            self.restore(s);
        }
        let kept_mule = mule_path.as_deref().and_then(read::<SavedMule>);
        let empty = SavedMule {
            version: MULE_VERSION,
            ..SavedMule::default()
        };
        // An older character file's mule is written to the account's at the first keep.
        self.cache.last_mule = empty.clone();
        if let Some(s) = kept_mule {
            self.cache.mule_saved_at = s.saved_at;
            self.restore_mule(s);
            self.cache.last_mule = self.to_saved_mule();
        }
        let looks = std::mem::take(&mut self.mule.marks.looks);
        let marks_path = dir.map(|d| d.join(mule_marks::file_name(address, &owner)));
        let old = std::mem::take(&mut self.mule.marks.old);
        self.mule.marks.load(marks_path, looks, old);
        self.mule.settle_marks();
        self.cache.mule_path = mule_path;
        self.cache.character = name.to_owned();
        self.cache.part_due = self.to_saved_mule() != empty;
        if let Some(c) = catalog_path.as_deref().and_then(read::<SavedCatalog>) {
            let hash = unhex(&c.hash).and_then(|h| <[u8; 8]>::try_from(h).ok());
            if let (Some(hash), Some(raw)) = (hash, unhex(&c.entries)) {
                if self.quests.catalog.restore(hash, c.version, raw) {
                    self.cache.last_catalog = Some(hash);
                }
            }
        }
        // An older file is written again without the mule's room, setting and sharing.
        self.cache.last = if older {
            Saved::default()
        } else {
            self.to_saved()
        };
        self.cache.path = path;
        self.cache.catalog_path = catalog_path;
    }

    /// Write what changed since the last time, at most every [`EVERY`] seconds unless `now`.
    pub fn keep(&mut self, wall: u64, now: bool) {
        if !now && wall < self.cache.checked + EVERY {
            return;
        }
        self.cache.checked = wall;
        if let Some(path) = self.cache.path.clone() {
            let s = self.to_saved();
            if s != self.cache.last {
                write(
                    &path,
                    &Saved {
                        saved_at: wall,
                        ..s.clone()
                    },
                );
                // The mules shared with the character go in its backup too.
                self.cache.part_due |= s.vault != self.cache.last.vault;
                self.cache.last = s;
            }
        }
        if let Some(path) = self.cache.mule_path.clone() {
            let s = self.to_saved_mule();
            if s != self.cache.last_mule {
                write(
                    &path,
                    &SavedMule {
                        saved_at: wall,
                        ..s.clone()
                    },
                );
                self.cache.last_mule = s;
                self.cache.mule_saved_at = wall;
                self.cache.part_due = true;
            }
        }
        let c = &self.quests.catalog;
        if let (Some(path), Some(hash)) = (&self.cache.catalog_path, c.held) {
            if self.cache.last_catalog != Some(hash) && !c.raw.is_empty() {
                let saved = SavedCatalog {
                    hash: hex(&hash),
                    version: c.entry_version,
                    entries: hex(&c.raw),
                };
                write(path, &saved);
                self.cache.last_catalog = Some(hash);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{hex, unhex, DreamWeave};
    use crate::ui::game::{ChatLine, GameState};
    use crate::ui::Outcome;

    fn on() -> GameState {
        GameState {
            in_world: true,
            name: "Me".into(),
            address: "play.acdreamweave.com:9000".into(),
            server_id: Some("dreamweave".into()),
            wall: 1_000,
            ..GameState::default()
        }
    }

    fn hear(dw: &mut DreamWeave, lines: &[&str], now: f64) {
        let lines: Vec<ChatLine> = lines
            .iter()
            .map(|t| ChatLine {
                chat_type: 0,
                text: (*t).into(),
                window: 0,
            })
            .collect();
        dw.hear(&lines, now, None, &mut Outcome::default());
    }

    #[test]
    fn what_dreamweave_said_comes_back_at_the_next_login_and_is_read_again() {
        let dir = std::env::temp_dir().join(format!("pyreal-dw-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut dw = DreamWeave::default();
        dw.follow(&on(), Some(&dir));
        hear(
            &mut dw,
            &[
                "Class abilities:",
                "  Multi-Shot (multishot) - rank 1/3, next rank costs 4 points",
                "Multi-Shot (multishot)",
                "  Fires extra arrows at nearby foes.",
                "  Max rank: 3. Cost per rank: 2, 4, 6. Your rank: 1.",
                "Points: 12 available, 30 lifetime earned.",
                "[BANK] Your balances:",
                "[BANK] Luminance: 8,904,758",
                "[BANK] Type /bank for the full list of commands.",
                "=== Level Leaderboard (Top 20) ===\n1. Alpha - 344\n2. Me - 300",
                "Vault: 72 of 1000 entries. A whole stack of one item counts as a single entry, however many units it holds.",
                "Your vault is shared with:",
                "  Ethangar (deposit and withdraw)",
            ],
            1.0,
        );
        dw.keep(1_000, true);
        // The next login: what was said shows before anything is read.
        let mut next = DreamWeave::default();
        next.follow(&on(), Some(&dir));
        assert_eq!(next.cache.loaded_from, Some(1_000));
        let a = &next.catalog.abilities[0];
        assert_eq!((a.name.as_str(), a.rank), ("multishot", 1));
        assert_eq!(a.info, ["Fires extra arrows at nearby foes."]);
        assert_eq!(next.abilities.available, Some(12));
        assert_eq!(next.bank.luminance, Some(8_904_758));
        assert_eq!(next.boards.standing("level", "Me"), "#2");
        assert_eq!((next.mule.used, next.mule.cap), (Some(72), Some(1000)));
        assert_eq!(next.mule.access.as_ref().map(Vec::len), Some(1));
        // Kept readings are not this login's: no Lum/hr, no refunds, info read again.
        assert_eq!(next.bank.earned_luminance(), None);
        assert!(!next.catalog.fresh && next.abilities.read_at.is_none());
        assert!(next.boards.read.is_empty());
        next.choose_ability(0);
        assert!(next.wanted.contains(&crate::ui::quiet::Ask::AbilityInfo));
        // Read again, the bank counts and the readings are this login's.
        hear(&mut next, &["[BANK] Luminance: 9,000,000"], 2.0);
        assert_eq!(next.bank.earned_luminance(), Some(9_000_000));
        // Nothing new is not written again; something new is.
        let file = dir.join(super::file_name("play.acdreamweave.com:9000", "Me"));
        let before = std::fs::metadata(&file).unwrap().modified().unwrap();
        let mut same = DreamWeave::default();
        same.follow(&on(), Some(&dir));
        same.keep(2_000, true);
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            before
        );
        next.keep(2_000, true);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("9000000") && text.contains("\"saved_at\":2000"));
        // Another character starts with nothing.
        let mut alt = on();
        alt.name = "Alt".into();
        next.follow(&alt, Some(&dir));
        assert!(next.catalog.abilities.is_empty() && next.bank.luminance.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_from_before_the_mule_had_its_own_is_read_and_its_mule_kept_with_the_account() {
        let dir = std::env::temp_dir().join(format!("pyreal-dw-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let address = "play.acdreamweave.com:9000";
        let old = r#"{"saved_at":500,"vault":{"used":72,"cap":1000,"salvage":false,
            "access":[{"name":"Ethangar","level":"Withdraw"}],
            "shared":[{"name":"Borin","level":"DepositOnly"}]}}"#;
        std::fs::write(dir.join(super::file_name(address, "Me")), old).unwrap();
        let mut state = on();
        state.account = "acct".into();
        let mut dw = DreamWeave::default();
        dw.follow(&state, Some(&dir));
        let m = &dw.mule;
        assert_eq!(
            (m.used, m.cap, m.salvage),
            (Some(72), Some(1000), Some(false))
        );
        assert_eq!(m.access.as_ref().map(Vec::len), Some(1));
        assert_eq!(m.shared.len(), 1);
        assert_eq!(m.items, None);
        assert!(dw.take_backup_part().is_some_and(|p| p.contains("Borin")));
        // Kept again: the mule goes to the account's file, the character keeps who shares with it.
        dw.keep(1_000, true);
        let mule =
            std::fs::read_to_string(dir.join(super::mule_file_name(address, "acct"))).unwrap();
        assert!(mule.contains("\"used\":72") && mule.contains("Ethangar"));
        let own = std::fs::read_to_string(dir.join(super::file_name(address, "Me"))).unwrap();
        assert!(own.contains("Borin") && !own.contains("\"used\"") && !own.contains("Ethangar"));
        // A later build's file: what this one knows of it is read.
        let later = r#"{"version":9,"used":5,"cap":1145,"future":[1,2],"items":[{"id":7,"name":"Shadow Pearl","count":3,"colour":1}]}"#;
        std::fs::write(dir.join(super::mule_file_name(address, "acct")), later).unwrap();
        let mut next = DreamWeave::default();
        next.follow(&state, Some(&dir));
        assert_eq!((next.mule.used, next.mule.cap), (Some(5), Some(1145)));
        let items = next.mule.items.clone().unwrap();
        assert_eq!(
            (items[0].name.as_str(), items[0].count),
            ("Shadow Pearl", 3)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_seen_is_said_plainly() {
        use crate::ui::panels::dreamweave::native::mule_page::seen_words;
        assert_eq!(seen_words(5), "Last seen just now.");
        assert_eq!(seen_words(60), "Last seen 1 minute ago.");
        assert_eq!(seen_words(7_300), "Last seen 2 hours ago.");
        assert_eq!(seen_words(86_400), "Last seen 1 day ago.");
    }

    #[test]
    fn hex_goes_both_ways() {
        assert_eq!(hex(&[0, 1, 0xab]), "0001ab");
        assert_eq!(unhex("0001ab"), Some(vec![0, 1, 0xab]));
        assert_eq!(unhex("0g"), None);
        assert_eq!(unhex("abc"), None);
    }
}
