//! The assessments kept between sessions, one file per world and character.
//!
//! Every successful answer about an item is kept whole, with the item's public description as it
//! was when the answer came ([`Stamp`]). At log-in a kept answer is shown only for an object whose
//! description matches it field for field, so an id the server gave to another item after a
//! restart shows nothing rather than the old item's details. A failed assess and a creature's
//! profile are never kept.
//!
//! The file is bounded by where each item was last seen ([`Place`]): what the character carries
//! is kept while it carries it, what sits somewhere it comes back to for a week unseen, and what
//! was only passing by (a corpse's loot, the ground, a vendor's stock) for a day unseen. An item
//! that leaves the character's inventory goes at once. At most [`MAX_ENTRIES`] are kept, passing
//! things going first, then the least recently seen. The reading and writing of the file is the
//! runtime's; this module owns its bytes.

mod saving;

pub use saving::{Owner, Save, Saving, SAVED_A_FRAME};

use std::collections::BTreeMap;

use pyreal_primitives::ObjectId;
use pyreal_protocol::archive::{Reader, Writer};
use pyreal_protocol::types::{AppraisalProfile, PublicWeenieDesc};

/// The file's first four bytes.
pub const MAGIC: [u8; 4] = *b"PYAS";

/// The file's layout version. A file of another version is read as empty.
pub const VERSION: u32 = 1;

/// Where an item was when it was last seen, which decides how long its answer is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Place {
    /// On a corpse, on the ground or in a vendor's stock: its id may soon name something else.
    #[default]
    Passing,
    /// In a chest, a house's storage or on a hook, or worn by another character.
    Kept,
    /// Carried or worn by the character, or in its packs.
    Carried,
}

impl Place {
    /// How long an answer is kept after its item was last seen here, in seconds. A carried item
    /// is seen at every log-in, so this runs only once the character stops playing or the item is
    /// gone while it was away.
    #[must_use]
    pub const fn keep_for(self) -> u64 {
        const DAY: u64 = 24 * 3600;
        match self {
            Self::Passing => DAY,
            Self::Kept => 7 * DAY,
            Self::Carried => 30 * DAY,
        }
    }

    const fn byte(self) -> u8 {
        match self {
            Self::Passing => 0,
            Self::Kept => 1,
            Self::Carried => 2,
        }
    }

    const fn of_byte(b: u8) -> Self {
        match b {
            2 => Self::Carried,
            1 => Self::Kept,
            _ => Self::Passing,
        }
    }
}

/// The most answers one character's file keeps.
pub const MAX_ENTRIES: usize = 2000;

/// How long a change rests before its file's save begins, in seconds. Copying the answers for it
/// takes up to about a second more, so the file is written some five seconds after the change.
pub const SAVE_AFTER: f64 = 4.0;

/// How old a kept answer may be before the first look this session asks again: a week.
pub const TRUSTED_FOR_SECONDS: u64 = 7 * 24 * 3600;

/// The object-type bit of a creature, whose profile is never kept.
const TYPE_CREATURE: u32 = 0x10;

/// What every client is told of an item, as it was when its answer came. A kept answer is shown
/// for an object only when all of it matches.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stamp {
    pub name: String,
    pub wcid: u32,
    pub obj_type: u32,
    pub icon: u32,
    pub overlay: u32,
    pub underlay: u32,
    pub material: u32,
    pub value: u32,
    pub burden: u16,
    pub stack: u16,
    pub structure: u16,
    pub max_structure: u16,
    pub valid_locations: u32,
    /// The workmanship's bits, so the stamp compares exactly.
    pub workmanship: u32,
    pub spell: u16,
}

impl Stamp {
    /// The stamp of an object's public description.
    #[must_use]
    pub fn of(d: &PublicWeenieDesc) -> Self {
        Self {
            name: d.name.clone(),
            wcid: d.wcid,
            obj_type: d.obj_type,
            icon: d.icon_id,
            overlay: d.icon_overlay_id.unwrap_or(0),
            underlay: d.icon_underlay_id.unwrap_or(0),
            material: d.material_type.unwrap_or(0),
            value: d.value.unwrap_or(0),
            burden: d.burden.unwrap_or(0),
            stack: d.stack_size.unwrap_or(0),
            structure: d.structure.unwrap_or(0),
            max_structure: d.max_structure.unwrap_or(0),
            valid_locations: d.valid_locations.unwrap_or(0),
            workmanship: d.workmanship.map_or(0, f32::to_bits),
            spell: d.spell_id.unwrap_or(0),
        }
    }

    /// Whether both are about one thing, however it changed: what never changes of it is the same.
    #[must_use]
    pub const fn same_thing(&self, other: &Self) -> bool {
        self.wcid == other.wcid
            && self.obj_type == other.obj_type
            && self.material == other.material
    }

    /// Whether the object is a creature (a monster, a character), whose answer is not kept.
    #[must_use]
    pub const fn is_creature(&self) -> bool {
        self.obj_type & TYPE_CREATURE != 0
    }

    fn write(&self, w: &mut Writer) -> Result<(), pyreal_protocol::MessageError> {
        w.pstring(&self.name)?;
        for v in [
            self.wcid,
            self.obj_type,
            self.icon,
            self.overlay,
            self.underlay,
            self.material,
            self.value,
            self.valid_locations,
            self.workmanship,
        ] {
            w.u32(v);
        }
        for v in [
            self.burden,
            self.stack,
            self.structure,
            self.max_structure,
            self.spell,
        ] {
            w.u16(v);
        }
        Ok(())
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, pyreal_protocol::MessageError> {
        Ok(Self {
            name: r.pstring()?,
            wcid: r.u32()?,
            obj_type: r.u32()?,
            icon: r.u32()?,
            overlay: r.u32()?,
            underlay: r.u32()?,
            material: r.u32()?,
            value: r.u32()?,
            valid_locations: r.u32()?,
            workmanship: r.u32()?,
            burden: r.u16()?,
            stack: r.u16()?,
            structure: r.u16()?,
            max_structure: r.u16()?,
            spell: r.u16()?,
        })
    }
}

/// One kept answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// The object's description when the answer came.
    pub stamp: Stamp,
    /// When the answer came, in seconds since 1970.
    pub assessed: u64,
    /// When the object was last seen, in seconds since 1970.
    pub seen: u64,
    /// Where it was when last seen.
    pub place: Place,
    /// The whole answer.
    pub profile: AppraisalProfile,
}

impl Kept {
    /// Whether the answer is old enough, or about something that changes unseen (spells cast on
    /// it, a lifespan), that the first look this session asks again.
    #[must_use]
    pub fn worth_asking_again(&self, wall: u64) -> bool {
        wall.saturating_sub(self.assessed) >= TRUSTED_FOR_SECONDS || changes_unseen(&self.profile)
    }
}

/// Whether an answer holds what can change with no message to the client: an enchantment on the
/// item (an enchanted stat's bit, or a spell listed with its enchantment bit), or a lifespan.
#[must_use]
pub fn changes_unseen(p: &AppraisalProfile) -> bool {
    const ENCHANTMENT_SPELL: u32 = 0x8000_0000;
    const REMAINING_LIFESPAN: u32 = 0x10C;
    let enchanted = [
        p.armor_enchantment,
        p.weapon_enchantment,
        p.resist_enchantment,
    ]
    .into_iter()
    .flatten()
    .any(|bits| bits & 0xFFFF != 0);
    let spells = p
        .spell_book
        .as_ref()
        .is_some_and(|s| s.iter().any(|id| id & ENCHANTMENT_SPELL != 0));
    let lifespan = p
        .tables
        .ints
        .as_ref()
        .is_some_and(|t| t.entries.iter().any(|(k, _)| *k == REMAINING_LIFESPAN));
    enchanted || spells || lifespan
}

/// Whether `key` counts down while an item is worn or carried: its mana or its lifespan.
#[must_use]
pub fn property_counts_down(key: crate::qualities::StatKey) -> bool {
    const ITEM_CUR_MANA: u32 = 0x6B;
    const REMAINING_LIFESPAN: u32 = 0x10C;
    key.stat_type() == crate::qualities::StatType::Int
        && matches!(key.property(), ITEM_CUR_MANA | REMAINING_LIFESPAN)
}

/// Whether an update of property `key` on an item means its answer is out of date: any of its
/// numbers, words, flags or data ids, but not its place (owner changes are followed apart) or what
/// [counts down](property_counts_down) or its experience, whose update carries its new value.
#[must_use]
pub fn property_changes_answer(key: crate::qualities::StatKey) -> bool {
    use crate::qualities::StatType;
    const CURRENT_WIELDED_LOCATION: u32 = 0x0A;
    const PLACEMENT_POSITION: u32 = 0x41;
    match key.stat_type() {
        StatType::Int => {
            !property_counts_down(key)
                && !matches!(
                    key.property(),
                    CURRENT_WIELDED_LOCATION | PLACEMENT_POSITION
                )
        }
        StatType::Int64 => key.property() != crate::appraisal::ITEM_TOTAL_XP,
        StatType::Float | StatType::String | StatType::Did | StatType::Bool => true,
        _ => false,
    }
}

/// The kept answers of one world and character.
#[derive(Debug, Clone, Default)]
pub struct AppraisalStore {
    pub entries: BTreeMap<ObjectId, Kept>,
    /// The file these answers belong to, as the runtime names it; `None` while no character is in
    /// the world, when nothing is kept.
    pub file: Option<std::path::PathBuf>,
    /// The wall clock, in seconds since 1970, as the runtime last gave it.
    pub wall: u64,
    /// When the first change not yet written was made, on the client's clock.
    pub unsaved_since: Option<f64>,
    /// The client's clock, as the runtime last gave it.
    pub now: f64,
    /// The save under way ([`World::save_appraisals`]).
    ///
    /// [`World::save_appraisals`]: crate::world::World::save_appraisals
    pub saving: Option<Saving>,
    /// A save to write, whole.
    pub pending: Option<Save>,
}

/// The file, in the settings folder, a character's kept answers are in: by its world's address
/// and its name. Anything a file name cannot hold is made an underscore.
#[must_use]
pub fn file_name(address: &str, character: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("assessments-{}-{}.bin", safe(address), safe(character))
}

/// The file, in the settings folder, the answers about an account's own storage are in (a
/// server's account-wide vault, open as a vendor): by its world's address and the account.
#[must_use]
pub fn account_file_name(address: &str, account: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!(
        "assessments-account-{}-{}.bin",
        safe(address),
        safe(account)
    )
}

impl AppraisalStore {
    /// Keep `profile` for `id`, whose description is `stamp`. A failed answer, a creature's and one
    /// with no file to go to are not kept.
    pub fn keep(&mut self, id: ObjectId, stamp: Stamp, place: Place, profile: &AppraisalProfile) {
        if self.file.is_none() || profile.success_flag == 0 || stamp.is_creature() {
            return;
        }
        self.entries.insert(
            id,
            Kept {
                stamp,
                assessed: self.wall,
                seen: self.wall,
                place,
                profile: profile.clone(),
            },
        );
        self.touch();
    }

    /// Stop keeping `id`'s answer: the item changed since it came.
    pub fn forget(&mut self, id: ObjectId) {
        if self.entries.remove(&id).is_some() {
            self.touch();
        }
    }

    fn touch(&mut self) {
        self.unsaved_since.get_or_insert(self.now);
    }

    /// Whether the file is owed a write at the client's time `now`.
    #[must_use]
    pub fn save_due(&self, now: f64) -> bool {
        self.unsaved_since.is_some_and(|t| now - t >= SAVE_AFTER)
    }

    /// Drop what has not been seen for its place's time, then past [`MAX_ENTRIES`] the passing
    /// things first and the least recently seen. Whether anything went.
    pub fn prune(&mut self, wall: u64) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|_, k| wall.saturating_sub(k.seen) < k.place.keep_for());
        if self.entries.len() > MAX_ENTRIES {
            let mut by_seen: Vec<(Place, u64, ObjectId)> = self
                .entries
                .iter()
                .map(|(id, k)| (k.place, k.seen, *id))
                .collect();
            for (_, _, id) in saving::too_many(&mut by_seen) {
                self.entries.remove(id);
            }
        }
        self.entries.len() != before
    }

    /// The answers in a file's bytes. A file this build cannot read is empty, and an entry it
    /// cannot read is passed over.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> BTreeMap<ObjectId, Kept> {
        let mut out = BTreeMap::new();
        let mut r = Reader::new(bytes);
        let head = (|| -> Result<u32, pyreal_protocol::MessageError> {
            let magic = r.bytes(4)?;
            if magic != MAGIC || r.u32()? != VERSION {
                return Ok(0);
            }
            r.u32()
        })();
        let Ok(count) = head else {
            return out;
        };
        for _ in 0..count {
            let entry = (|| -> Result<_, pyreal_protocol::MessageError> {
                let id = ObjectId(r.u32()?);
                let assessed = r.u64()?;
                let seen = r.u64()?;
                let place = Place::of_byte(r.u8()?);
                let len = r.u32()? as usize;
                Ok((id, assessed, seen, place, r.bytes(len)?))
            })();
            let Ok((id, assessed, seen, place, body)) = entry else {
                break;
            };
            let mut e = Reader::new(body);
            let Ok(stamp) = Stamp::read(&mut e) else {
                continue;
            };
            let Ok(profile) = AppraisalProfile::read(&mut e) else {
                continue;
            };
            if e.remaining() != 0 {
                continue;
            }
            out.insert(
                id,
                Kept {
                    stamp,
                    assessed,
                    seen,
                    place,
                    profile,
                },
            );
        }
        out
    }
}

/// A file's bytes, holding `entries`.
#[must_use]
pub fn to_bytes(entries: &BTreeMap<ObjectId, Kept>) -> Vec<u8> {
    let mut w = Writer::new();
    w.bytes(&MAGIC);
    w.u32(VERSION);
    let mut kept = Vec::new();
    for (id, k) in entries {
        let mut entry = Writer::new();
        if k.stamp.write(&mut entry).is_err() || k.profile.write(&mut entry).is_err() {
            continue;
        }
        kept.push((*id, k, entry.into_inner()));
    }
    w.u32(u32::try_from(kept.len()).unwrap_or(u32::MAX));
    for (id, k, entry) in kept {
        w.u32(id.0);
        w.u64(k.assessed);
        w.u64(k.seen);
        w.u8(k.place.byte());
        w.u32(u32::try_from(entry.len()).unwrap_or(u32::MAX));
        w.bytes(&entry);
    }
    w.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qualities::{StatKey, StatType, StatValue};
    use crate::world::World;
    use pyreal_primitives::ServerTime;
    use pyreal_protocol::archive::PackedHash;

    mod edge_cases;
    mod saving;
    use pyreal_protocol::types::{
        appraisal::flags, ArmorProfile, HookAppraisalProfile, PropertyTables, WeaponProfile,
    };

    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const CORPSE: ObjectId = ObjectId(0x8000_0100);
    const SWORD: ObjectId = ObjectId(0x8000_0200);
    const DAY: u64 = 24 * 3600;
    const NOW: ServerTime = ServerTime(1.0);

    fn sword_desc(container: ObjectId) -> PublicWeenieDesc {
        PublicWeenieDesc {
            name: "Silver Sword".into(),
            wcid: 351,
            obj_type: 0x1,
            icon_id: 0x0600_1234,
            value: Some(4500),
            burden: Some(200),
            stack_size: Some(1),
            max_stack_size: Some(1),
            material_type: Some(0x2A),
            workmanship: Some(7.0),
            container_id: Some(container),
            ..PublicWeenieDesc::default()
        }
    }

    /// An answer with every block: property tables, an inscription, spells (one an enchantment
    /// on the item), the armour, weapon and hook profiles, the three enchantment fields and the
    /// base armour.
    fn full_answer() -> AppraisalProfile {
        AppraisalProfile {
            flags: flags::INT | flags::STRING | flags::FLOAT | flags::SPELL_BOOK,
            success_flag: 1,
            tables: PropertyTables {
                ints: Some(PackedHash {
                    table_size: 16,
                    entries: vec![(19, 4500), (0x2C, 22), (0x6B, 900)],
                }),
                strings: Some(PackedHash {
                    table_size: 8,
                    entries: vec![(7, "Kept for the vault".into()), (8, "Ardent".into())],
                }),
                floats: Some(PackedHash {
                    table_size: 8,
                    entries: vec![(0x1D, 1.18)],
                }),
                bools: Some(PackedHash {
                    table_size: 8,
                    entries: vec![(0x63, 1)],
                }),
                ..PropertyTables::default()
            },
            spell_book: Some(vec![2101, 0x8000_0000 | 3037]),
            armor_profile: Some(ArmorProfile {
                mod_vs_slash: 1.2,
                ..ArmorProfile::default()
            }),
            weapon_profile: Some(WeaponProfile {
                damage_type: 1,
                weapon_damage: 22,
                damage_mod: 1.18,
                ..WeaponProfile::default()
            }),
            hook_profile: Some(HookAppraisalProfile {
                bitfield: 1,
                valid_locations: 0x10_0000,
                ammo_type: 0,
            }),
            armor_enchantment: Some(0),
            weapon_enchantment: Some(0x8 | 0x8_0000),
            resist_enchantment: Some(0),
            base_armor: Some([1, 2, 3, 4, 5, 6, 7, 8, 9]),
            ..AppraisalProfile::default()
        }
        .with_flags()
    }

    trait WithFlags {
        fn with_flags(self) -> Self;
    }

    impl WithFlags for AppraisalProfile {
        /// The flags the blocks present call for, so the answer reads back as it was written.
        fn with_flags(mut self) -> Self {
            let t = &self.tables;
            let mut f = 0;
            for (on, bit) in [
                (t.ints.is_some(), flags::INT),
                (t.bools.is_some(), flags::BOOL),
                (t.floats.is_some(), flags::FLOAT),
                (t.strings.is_some(), flags::STRING),
                (self.spell_book.is_some(), flags::SPELL_BOOK),
                (self.weapon_profile.is_some(), flags::WEAPON_PROFILE),
                (self.hook_profile.is_some(), flags::HOOK_PROFILE),
                (self.armor_profile.is_some(), flags::ARMOR_PROFILE),
                (self.creature_profile.is_some(), flags::CREATURE_PROFILE),
                (self.armor_enchantment.is_some(), flags::ARMOR_ENCHANTMENT),
                (self.resist_enchantment.is_some(), flags::RESIST_ENCHANTMENT),
                (self.weapon_enchantment.is_some(), flags::WEAPON_ENCHANTMENT),
                (self.base_armor.is_some(), flags::BASE_ARMOR),
            ] {
                if on {
                    f |= bit;
                }
            }
            self.flags = f;
            self
        }
    }

    fn add(w: &mut World, id: ObjectId, pwd: PublicWeenieDesc) {
        let mut wn = crate::weenie::Weenie::new(id);
        wn.pwd = pwd;
        wn.valid = true;
        w.tables.weenies.insert(id, wn);
    }

    /// A player over a corpse with the sword on it, keeping answers to `file` at `wall`.
    fn world_at(wall: u64, bytes: Option<&[u8]>) -> World {
        let mut w = World::new();
        add(
            &mut w,
            PLAYER,
            PublicWeenieDesc {
                name: "Ardent".into(),
                obj_type: 0x10,
                ..PublicWeenieDesc::default()
            },
        );
        add(
            &mut w,
            CORPSE,
            PublicWeenieDesc {
                name: "Corpse of Drudge Slinker".into(),
                bitfield: pyreal_rules::weenie::bitfield::CORPSE,
                ..PublicWeenieDesc::default()
            },
        );
        w.player = Some(PLAYER);
        w.load_kept_appraisals("assessments-test.bin".into(), bytes, wall, 0.0);
        w
    }

    fn answer(w: &mut World, id: ObjectId, p: AppraisalProfile) {
        let mut out = crate::RecordingSink::default();
        w.set_appraise_info(id, p, &mut out);
    }

    /// One session: the sword seen in the pack and assessed, then the character leaves.
    fn first_session() -> Vec<u8> {
        let mut w = world_at(1000 * DAY, None);
        add(&mut w, SWORD, sword_desc(PLAYER));
        answer(&mut w, SWORD, full_answer());
        w.close_appraisals(Owner::Character);
        w.appraisal
            .kept
            .pending
            .take()
            .expect("owed a write")
            .to_bytes()
    }

    const VAULT: ObjectId = ObjectId(0x800D_A672);
    const GEM: ObjectId = ObjectId(0x8000_0201);

    /// The account's storage open as the vendor `VAULT`, its stock `items`.
    fn open_storage(w: &mut World, items: &[ObjectId]) {
        w.shop.vendor_id = Some(VAULT);
        w.shop.stock = items
            .iter()
            .map(|id| crate::vendor::ItemProfile {
                amount: 1,
                iid: *id,
                pwd: PublicWeenieDesc::default(),
            })
            .collect();
        w.set_account_storage(Some(VAULT));
    }

    fn with_account(wall: u64, bytes: Option<&[u8]>) -> World {
        let mut w = world_at(wall, None);
        w.appraisal.account_kept = true;
        w.load_account_appraisals("assessments-account-test.bin".into(), bytes, wall, 0.0);
        w
    }

    #[test]
    fn the_account_s_storage_keeps_its_answers_for_every_character_of_the_account() {
        let mut w = with_account(1000 * DAY, None);
        add(&mut w, SWORD, sword_desc(ObjectId(0)));
        open_storage(&mut w, &[SWORD]);
        answer(&mut w, SWORD, full_answer());
        assert!(w.appraisal.account.entries.contains_key(&SWORD));
        assert!(
            !w.appraisal.kept.entries.contains_key(&SWORD),
            "not the character's, as passing vendor stock"
        );
        // A gem assessed in the pack and then stored: its answer goes with the account's.
        let mut gem = sword_desc(PLAYER);
        gem.name = "Black Opal".into();
        add(&mut w, GEM, gem.clone());
        answer(&mut w, GEM, full_answer());
        gem.container_id = None;
        add(&mut w, GEM, gem);
        w.appraised_object_moved(GEM, PLAYER);
        open_storage(&mut w, &[SWORD, GEM]);
        w.close_appraisals(Owner::Account);
        let bytes = w
            .appraisal
            .account
            .pending
            .take()
            .expect("owed a write")
            .to_bytes();
        let kept = AppraisalStore::parse(&bytes);
        assert!(kept.contains_key(&SWORD) && kept.contains_key(&GEM));

        // Another character of the account, ten days on: the sword's answer is there at once,
        // and is asked about again once.
        let mut w = with_account(1010 * DAY, Some(&bytes));
        add(&mut w, SWORD, sword_desc(ObjectId(0)));
        w.follow_appraisal_desc(SWORD);
        assert_eq!(w.appraisal.get(SWORD), Some(&full_answer()));
        let o = w.appraisal.origin(SWORD).unwrap();
        assert!(o.remembered && o.ask_again);

        // With no interface keeping them, nothing is kept for the account.
        let mut w = world_at(1000 * DAY, None);
        add(&mut w, SWORD, sword_desc(ObjectId(0)));
        open_storage(&mut w, &[SWORD]);
        answer(&mut w, SWORD, full_answer());
        assert!(w.appraisal.account.entries.is_empty());
        assert!(w.appraisal.kept.entries.contains_key(&SWORD));
    }

    #[test]
    fn the_account_s_file_is_named_by_world_and_account() {
        assert_eq!(
            account_file_name("play.acdreamweave.com:9000", "ethan acct"),
            "assessments-account-play_acdreamweave_com_9000-ethan_acct.bin"
        );
    }

    #[test]
    fn a_whole_answer_is_saved_and_read_back_as_it_came() {
        let bytes = first_session();
        let read = AppraisalStore::parse(&bytes);
        let k = read.get(&SWORD).expect("the sword is kept");
        assert_eq!(k.profile, full_answer(), "every table and profile survives");
        assert_eq!(k.stamp, Stamp::of(&sword_desc(PLAYER)));
        assert_eq!(
            (k.assessed, k.seen, k.place),
            (1000 * DAY, 1000 * DAY, Place::Carried)
        );
        assert!(AppraisalStore::parse(b"not a file").is_empty());
        let mut other = bytes.clone();
        other[4] = 9;
        assert!(
            AppraisalStore::parse(&other).is_empty(),
            "another version reads as empty"
        );
        assert!(
            AppraisalStore::parse(&bytes[..bytes.len() - 3]).is_empty(),
            "a cut-off entry is passed over"
        );
    }

    #[test]
    fn an_item_assessed_once_shows_its_answer_at_once_after_a_relog() {
        let bytes = first_session();
        // The next day the sword comes again in the pack, after the file is read.
        let mut w = world_at(1001 * DAY, Some(&bytes));
        assert!(w.appraisal.get(SWORD).is_none());
        add(&mut w, SWORD, sword_desc(PLAYER));
        w.follow_appraisal_desc(SWORD);
        assert_eq!(w.appraisal.get(SWORD), Some(&full_answer()));
        let o = w.appraisal.origin(SWORD).unwrap();
        assert!(o.remembered && !o.changed);
        assert!(
            o.ask_again,
            "its weapon spell may have run out, so it is asked once"
        );
        assert!(
            w.appraisal.delivery(SWORD) > 0,
            "it is a delivery of its own"
        );
        // And the same when the sword came before the file was read.
        let mut w = World::new();
        add(&mut w, PLAYER, PublicWeenieDesc::default());
        w.player = Some(PLAYER);
        add(&mut w, SWORD, sword_desc(PLAYER));
        w.load_kept_appraisals("f".into(), Some(&bytes), 1001 * DAY, 0.0);
        assert!(w.appraisal.get(SWORD).is_some());
    }

    #[test]
    fn a_plain_item_s_kept_answer_is_trusted_for_a_week() {
        let mut p = full_answer();
        p.spell_book = Some(vec![2101]);
        p.weapon_enchantment = Some(0);
        let kept = Kept {
            stamp: Stamp::default(),
            assessed: 10 * DAY,
            seen: 10 * DAY,
            place: Place::Carried,
            profile: p,
        };
        assert!(!kept.worth_asking_again(16 * DAY));
        assert!(kept.worth_asking_again(17 * DAY));
    }

    #[test]
    fn a_reused_id_never_shows_another_item_s_answer() {
        let bytes = first_session();
        for (what, desc) in [
            (
                "another name",
                PublicWeenieDesc {
                    name: "Iron Sword".into(),
                    ..sword_desc(PLAYER)
                },
            ),
            (
                "another class",
                PublicWeenieDesc {
                    wcid: 352,
                    ..sword_desc(PLAYER)
                },
            ),
            (
                "another type",
                PublicWeenieDesc {
                    obj_type: 0x2,
                    ..sword_desc(PLAYER)
                },
            ),
            (
                "another value",
                PublicWeenieDesc {
                    value: Some(4400),
                    ..sword_desc(PLAYER)
                },
            ),
            (
                "another workmanship",
                PublicWeenieDesc {
                    workmanship: Some(6.0),
                    ..sword_desc(PLAYER)
                },
            ),
        ] {
            let mut w = world_at(1001 * DAY, Some(&bytes));
            add(&mut w, SWORD, desc);
            w.follow_appraisal_desc(SWORD);
            assert!(w.appraisal.get(SWORD).is_none(), "{what} shows nothing");
            assert!(
                w.appraisal.kept.entries.is_empty(),
                "{what} drops the entry"
            );
            assert!(
                w.appraisal.kept.unsaved_since.is_some(),
                "and the file is owed a write"
            );
        }
    }

    #[test]
    fn a_failed_assess_and_a_creature_are_kept_only_for_the_session() {
        let mut w = world_at(1000 * DAY, None);
        add(&mut w, SWORD, sword_desc(PLAYER));
        let failed = AppraisalProfile {
            success_flag: 0,
            ..full_answer()
        };
        answer(&mut w, SWORD, failed);
        assert!(
            w.appraisal.get(SWORD).is_some(),
            "shown as failed this session"
        );
        assert!(w.appraisal.kept.entries.is_empty(), "never saved");
        let drudge = ObjectId(0x8000_0300);
        add(
            &mut w,
            drudge,
            PublicWeenieDesc {
                name: "Drudge".into(),
                obj_type: 0x10,
                ..PublicWeenieDesc::default()
            },
        );
        answer(&mut w, drudge, full_answer());
        assert!(
            w.appraisal.kept.entries.is_empty(),
            "a creature's health is not kept"
        );
    }

    /// The sword assessed this session, its answer kept.
    fn assessed_in(container: ObjectId) -> World {
        let mut w = world_at(1000 * DAY, None);
        let mut d = sword_desc(container);
        d.max_stack_size = Some(10);
        add(&mut w, SWORD, d);
        answer(&mut w, SWORD, full_answer());
        assert!(w.appraisal.kept.entries.contains_key(&SWORD));
        w
    }

    fn changed(w: &World) -> bool {
        w.appraisal.origin(SWORD).is_some_and(|o| o.changed)
    }

    #[test]
    fn a_property_update_marks_the_answer_changed_and_stops_keeping_it() {
        let mut w = assessed_in(PLAYER);
        let mut out = crate::RecordingSink::default();
        let mana = StatKey::new(StatType::Int, 0x6B);
        assert!(w.apply_stat_update(SWORD, mana, StatValue::Int(800), 1, &mut out));
        assert!(!changed(&w), "mana counting down is not a change");
        let wielded = StatKey::new(StatType::Int, 0x0A);
        assert!(w.apply_stat_update(SWORD, wielded, StatValue::Int(0x0010_0000), 1, &mut out));
        assert!(!changed(&w), "wielding it is not a change");
        assert!(w.appraisal.kept.entries.contains_key(&SWORD));
        let structure = StatKey::new(StatType::Int, 0x5C);
        assert!(w.apply_stat_update(SWORD, structure, StatValue::Int(3), 1, &mut out));
        assert!(changed(&w));
        assert!(!w.appraisal.kept.entries.contains_key(&SWORD));
        // The new answer clears it, and is kept.
        answer(&mut w, SWORD, full_answer());
        assert!(!changed(&w));
        assert!(w.appraisal.kept.entries.contains_key(&SWORD));
    }

    #[test]
    fn each_update_of_an_item_s_experience_is_counted() {
        let mut w = assessed_in(PLAYER);
        let mut out = crate::RecordingSink::default();
        assert_eq!(w.appraisal.xp_updates(SWORD), 0);
        let total_xp = StatKey::new(StatType::Int64, 4);
        assert!(w.apply_stat_update(SWORD, total_xp, StatValue::Int64(5_000), 1, &mut out));
        assert!(w.apply_stat_update(SWORD, total_xp, StatValue::Int64(9_000), 2, &mut out));
        assert_eq!(w.appraisal.xp_updates(SWORD), 2);
        let other = StatKey::new(StatType::Int64, 5);
        assert!(w.apply_stat_update(SWORD, other, StatValue::Int64(1), 3, &mut out));
        assert_eq!(w.appraisal.xp_updates(SWORD), 2, "only the experience");
    }

    #[test]
    fn a_stack_change_a_new_description_and_a_spell_mark_the_answer_changed() {
        let mut w = assessed_in(PLAYER);
        let mut out = crate::RecordingSink::default();
        assert!(w.server_says_set_stack_size(SWORD, 1, 2, 9000, &mut out));
        assert!(changed(&w), "the stack");

        let mut w = assessed_in(PLAYER);
        w.tables.weenies.get_mut(SWORD).unwrap().pwd.name = "Silver Sword of Ardent".into();
        w.follow_appraisal_desc(SWORD);
        assert!(changed(&w), "a description unlike the one assessed");

        let mut w = assessed_in(PLAYER);
        w.follow_appraisal_desc(SWORD);
        assert!(!changed(&w), "the same description again");

        let mut w = assessed_in(PLAYER);
        let mut req = crate::RecordingRequests::default();
        w.free_hands_and_cast(&mut req, 2101, Some(SWORD));
        assert!(changed(&w), "a spell cast at it");
    }

    #[test]
    fn an_owner_change_keeps_the_answer_for_the_new_place() {
        // Looted: the same item, now carried, and not asked about again.
        let mut w = assessed_in(CORPSE);
        assert_eq!(w.appraisal.kept.entries[&SWORD].place, Place::Passing);
        let mut out = crate::RecordingSink::default();
        w.server_says_move_item(SWORD, PLAYER, 0, ObjectId(0), 0, true, &mut out);
        assert!(!changed(&w));
        assert_eq!(w.appraisal.kept.entries[&SWORD].place, Place::Carried);
        // Dropped: it has left the inventory and is no longer kept.
        w.server_says_move_item(SWORD, ObjectId(0), 0, ObjectId(0), 0, true, &mut out);
        assert!(!w.appraisal.kept.entries.contains_key(&SWORD));
        assert!(w.appraisal.get(SWORD).is_some(), "still shown this session");
        // Sold or used up: the server removes it.
        let mut w = assessed_in(PLAYER);
        w.server_says_remove(SWORD, NOW, &mut out);
        assert!(!w.appraisal.kept.entries.contains_key(&SWORD));
    }

    #[test]
    fn each_place_is_kept_for_its_time_unseen() {
        let kept = |place, seen| Kept {
            stamp: Stamp::default(),
            assessed: seen,
            seen,
            place,
            profile: AppraisalProfile::default(),
        };
        let mut s = AppraisalStore::default();
        let at = 100 * DAY;
        s.entries
            .insert(ObjectId(1), kept(Place::Passing, at - DAY + 1));
        s.entries
            .insert(ObjectId(2), kept(Place::Passing, at - DAY));
        s.entries
            .insert(ObjectId(3), kept(Place::Kept, at - 7 * DAY + 1));
        s.entries
            .insert(ObjectId(4), kept(Place::Kept, at - 7 * DAY));
        s.entries
            .insert(ObjectId(5), kept(Place::Carried, at - 30 * DAY + 1));
        s.entries
            .insert(ObjectId(6), kept(Place::Carried, at - 30 * DAY));
        assert!(s.prune(at));
        let left: Vec<u32> = s.entries.keys().map(|id| id.0).collect();
        assert_eq!(left, [1, 3, 5]);
    }

    #[test]
    fn past_the_most_kept_passing_things_go_first_then_the_least_recently_seen() {
        let mut s = AppraisalStore::default();
        let at = 100 * DAY;
        for i in 0..u32::try_from(MAX_ENTRIES).unwrap() {
            s.entries.insert(
                ObjectId(i),
                Kept {
                    stamp: Stamp::default(),
                    assessed: at,
                    seen: at - u64::from(i % 1000),
                    place: Place::Carried,
                    profile: AppraisalProfile::default(),
                },
            );
        }
        let passing = ObjectId(0x9000_0000);
        s.entries.insert(
            passing,
            Kept {
                stamp: Stamp::default(),
                assessed: at,
                seen: at,
                place: Place::Passing,
                profile: AppraisalProfile::default(),
            },
        );
        let oldest_carried = ObjectId(999);
        s.entries.insert(
            ObjectId(0x9000_0001),
            Kept {
                stamp: Stamp::default(),
                assessed: at,
                seen: at,
                place: Place::Carried,
                profile: AppraisalProfile::default(),
            },
        );
        assert!(s.prune(at));
        assert_eq!(s.entries.len(), MAX_ENTRIES);
        assert!(
            !s.entries.contains_key(&passing),
            "the passing one went first"
        );
        assert!(
            !s.entries.contains_key(&oldest_carried),
            "then the least recently seen"
        );
    }

    #[test]
    fn a_full_file_stays_under_a_megabyte_and_a_half() {
        let mut s = AppraisalStore::default();
        for i in 0..u32::try_from(MAX_ENTRIES).unwrap() {
            s.entries.insert(
                ObjectId(i),
                Kept {
                    stamp: Stamp::of(&sword_desc(PLAYER)),
                    assessed: 1,
                    seen: 1,
                    place: Place::Carried,
                    profile: full_answer(),
                },
            );
        }
        let bytes = to_bytes(&s.entries);
        assert!(bytes.len() < 1_500_000, "{} bytes", bytes.len());
        assert_eq!(AppraisalStore::parse(&bytes).len(), MAX_ENTRIES);
    }

    #[test]
    fn the_file_is_named_by_world_and_character() {
        assert_eq!(
            file_name("127.0.0.1:9000", "Ardent the Bold"),
            "assessments-127_0_0_1_9000-Ardent_the_Bold.bin"
        );
    }
}
