//! Pyreal's and Empyrean's own messages, which only this client and Empyrean read. Every one is
//! `0x59500000` ([`Opcode::PY`]) then a `u16` sub-opcode ([`PySub`]) and `u16` flags (0; a reader
//! ignores bits it doesn't know), then its body, so the body starts at offset 8 and keeps the
//! alignment it had behind its own opcode. A reader drops a sub-opcode it doesn't know.
//!
//! Once its account is in, the client sends [`PyVersion`] and then [`PyExtensions`], the
//! extensions it knows; a server that knows Py answers with its own version and then those of
//! them it has. A server that knows no Py drops both unread, and its client then uses none. See
//! `docs/networking/messages/12-admin-and-misc.md`.
//!
//! - [`AI_FELLOWS`]: the server sends [`AiFellows`], the AI Players in the player's fellowship
//!   (or following them) and each one's mode, whenever that changes; the player sets a mode with
//!   the `@aifellow` command, which any client may type.
//! - [`ADVOCATE_OFFERS`]: an Advocate may offer a waypoint or a journal note; the player confirms
//!   in the game's Yes/No dialog, and on yes the server sends [`Waypoint`] or [`JournalEntry`]
//!   (a client without the extension gets the same as a chat line).
//! - [`QUEST_TIMERS`]: the server sends [`QuestTimers`], the character's quests and when each
//!   may be solved again, whole once in the world and then each change.
//! - [`AUTOMATION_STATUS`]: the client sends [`AutomationStatus`], the automation features
//!   running and whether the player is at the keyboard, when that changes and at most once every
//!   10 seconds.
//! - [`CHARACTER_LOOKS`]: the server sends [`CharacterLooks`], how each listed character looks,
//!   right after its answer, so character select can show characters never seen in the world.
//! - [`HEALTH_BARS`]: the server sends [`Healths`], the health share of the creatures the client
//!   knows, when they change; the client may stop them with [`HealthWatch`].
//! - [`DAMAGE_DEALT`]: the server sends [`DamageDealt`], each hit the player dealt or took (or
//!   their pet), with the target's id and the amount.
//! - [`LOOT_ALL`]: the client sends [`LootAll`] to take everything it may from an open corpse or
//!   chest in one walk and one pickup, and the server answers with [`LootAllResult`].

use crate::archive::{Reader, Writer};
use crate::error::MessageError;
use crate::opcodes::{Opcode, PySub};
use crate::Message;

/// The AI fellows extension.
pub const AI_FELLOWS: &str = "ai_fellows";
/// The Advocate offers extension.
pub const ADVOCATE_OFFERS: &str = "advocate_offers";
/// The quest timers extension.
pub const QUEST_TIMERS: &str = "quest_timers";
/// The automation status extension.
pub const AUTOMATION_STATUS: &str = "automation_status";
/// The character looks extension.
pub const CHARACTER_LOOKS: &str = "character_looks";
/// The health bars extension.
pub const HEALTH_BARS: &str = "health_bars";
/// The damage dealt extension.
pub const DAMAGE_DEALT: &str = "damage_dealt";
/// The Loot All extension.
pub const LOOT_ALL: &str = "loot_all";
/// The extensions this client knows, in the order it names them.
pub const KNOWN: [&str; 8] = [
    AI_FELLOWS,
    ADVOCATE_OFFERS,
    QUEST_TIMERS,
    AUTOMATION_STATUS,
    CHARACTER_LOOKS,
    HEALTH_BARS,
    DAMAGE_DEALT,
    LOOT_ALL,
];

/// The Py protocol this build speaks, raised whenever a Py message changes in a way an older
/// reader can't skip.
pub const PY_VERSION: u32 = 1;
/// The oldest Py protocol this build still speaks.
pub const PY_OLDEST: u32 = 1;

/// The sub-opcode of a Py blob (`[0x59500000][sub][flags]...`); `None` for any other blob.
#[must_use]
pub fn py_sub(blob: &[u8]) -> Option<PySub> {
    let op = u32::from_le_bytes(blob.get(..4)?.try_into().ok()?);
    let sub = u16::from_le_bytes(blob.get(4..6)?.try_into().ok()?);
    (op == Opcode::PY.0).then_some(PySub(sub))
}

/// A Py message: the sub-opcode after [`Opcode::PY`] that names it.
pub trait PyMessage: Message {
    const SUB: PySub;
}

/// Read a Py envelope's sub-opcode and flags, refusing another message's sub-opcode.
fn open(r: &mut Reader<'_>, sub: PySub) -> Result<(), MessageError> {
    let found = r.u16()?;
    if found != sub.0 {
        return Err(MessageError::InvalidValue {
            field: "sub-opcode",
            value: u64::from(found),
        });
    }
    let _flags = r.u16()?;
    Ok(())
}

/// Write a Py envelope's sub-opcode and flags.
fn seal(w: &mut Writer, sub: PySub) {
    w.u16(sub.0);
    w.u16(0);
}

/// `Py_Version` (`0x59500000`/`0x0000`, both directions): the Py protocol the sender speaks and
/// the oldest it still speaks. A reader ignores bytes after them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PyVersion {
    pub version: u32,
    pub oldest: u32,
}

impl Default for PyVersion {
    fn default() -> Self {
        Self::OURS
    }
}

impl PyVersion {
    /// This build's.
    pub const OURS: Self = Self {
        version: PY_VERSION,
        oldest: PY_OLDEST,
    };
}

/// What a client of this build makes of a server's [`PyVersion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyAgreement {
    /// Both speak this version, the lower of the two.
    Speak(u32),
    /// The server needs a newer client: no extensions, and the player is told.
    ClientTooOld,
    /// The server is older than this client speaks: no extensions, and nothing said.
    ServerTooOld,
}

impl PyAgreement {
    /// What this build makes of `server`'s version.
    #[must_use]
    pub fn with(server: PyVersion) -> Self {
        if PY_VERSION < server.oldest {
            Self::ClientTooOld
        } else if server.version < PY_OLDEST {
            Self::ServerTooOld
        } else {
            Self::Speak(PY_VERSION.min(server.version))
        }
    }
}

impl Message for PyVersion {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::VERSION)?;
        let m = Self {
            version: r.u32()?,
            oldest: r.u32()?,
        };
        let _later = r.rest();
        Ok(m)
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::VERSION);
        w.u32(self.version);
        w.u32(self.oldest);
        Ok(())
    }
}

/// `Py_Extensions` (`0x59500000`/`0x0001`, both directions): extensions by name. From the client,
/// those it knows; from the server, those of them it has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PyExtensions {
    pub names: Vec<String>,
}

impl Message for PyExtensions {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::EXTENSIONS)?;
        Ok(Self {
            names: r.packed_list(Reader::pstring)?,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::EXTENSIONS);
        w.packed_list(&self.names, |w, n| w.pstring(n))
    }
}

/// One AI Player in [`AiFellows`]: its id and name, its mode (`aggressive`, `defensive`,
/// `assist`, `heal` or `passive`), and whether it is in the player's fellowship (else it only
/// follows them).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AiFellow {
    pub guid: u32,
    pub name: String,
    pub mode: String,
    pub in_fellowship: bool,
}

/// `Py_AiFellows` (`0x59500000`/`0x0002`, server to client): the AI Players in the player's company
/// and their modes, all of them each time; an empty list when none is left.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AiFellows {
    pub fellows: Vec<AiFellow>,
}

impl Message for AiFellows {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::AI_FELLOWS)?;
        Ok(Self {
            fellows: r.packed_list(|r| {
                Ok(AiFellow {
                    guid: r.u32()?,
                    name: r.pstring()?,
                    mode: r.pstring()?,
                    in_fellowship: r.u32()? != 0,
                })
            })?,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::AI_FELLOWS);
        w.packed_list(&self.fellows, |w, f| {
            w.u32(f.guid);
            w.pstring(&f.name)?;
            w.pstring(&f.mode)?;
            w.u32(u32::from(f.in_fellowship));
            Ok(())
        })
    }
}

/// `Py_Waypoint` (`0x59500000`/`0x0003`, server to client): a waypoint an Advocate offered and the
/// player accepted: who offered it, a label, and the spot (a cell and the place in its landblock).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Waypoint {
    pub from: u32,
    pub from_name: String,
    pub label: String,
    pub cell: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Message for Waypoint {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::WAYPOINT)?;
        Ok(Self {
            from: r.u32()?,
            from_name: r.pstring()?,
            label: r.pstring()?,
            cell: r.u32()?,
            x: r.f32()?,
            y: r.f32()?,
            z: r.f32()?,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::WAYPOINT);
        w.u32(self.from);
        w.pstring(&self.from_name)?;
        w.pstring(&self.label)?;
        w.u32(self.cell);
        w.f32(self.x);
        w.f32(self.y);
        w.f32(self.z);
        Ok(())
    }
}

/// `Py_JournalEntry` (`0x59500000`/`0x0004`, server to client): a note an Advocate offered and the
/// player accepted, for the client's journal: who offered it, a title and the text, and perhaps a
/// place.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JournalEntry {
    pub from: u32,
    pub from_name: String,
    pub title: String,
    pub text: String,
    /// The page's location as the journal stores it (north, east in map coordinates): a trailing
    /// `u32` flag and two `f32`s, left off when there is none and read only if bytes remain.
    pub location: Option<(f32, f32)>,
}

impl Message for JournalEntry {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::JOURNAL_ENTRY)?;
        Ok(Self {
            from: r.u32()?,
            from_name: r.pstring()?,
            title: r.pstring()?,
            text: r.pstring()?,
            // An older sender ends at the text (with under four bytes of padding).
            location: if r.remaining() >= 4 && r.u32()? != 0 {
                Some((r.f32()?, r.f32()?))
            } else {
                None
            },
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::JOURNAL_ENTRY);
        w.u32(self.from);
        w.pstring(&self.from_name)?;
        w.pstring(&self.title)?;
        w.pstring(&self.text)?;
        if let Some((ns, ew)) = self.location {
            w.u32(1);
            w.f32(ns);
            w.f32(ew);
        }
        Ok(())
    }
}

/// One quest in [`QuestTimers`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuestTimer {
    /// The quest's registry name.
    pub name: String,
    /// The quest table's message; empty when none.
    pub message: String,
    pub solves: u32,
    /// `-1` for no limit.
    pub max_solves: i32,
    /// Seconds between solves.
    pub min_delta: u32,
    /// Unix seconds of the last solve.
    pub last_solved: u32,
    /// Unix seconds when it may be solved again: 0 when it may be now, `u32::MAX` when never.
    pub ready_at: u32,
}

/// `Py_QuestTimers` (`0x59500000`/`0x0005`, server to client): the character's quest timers, the
/// whole list or the changes, with the server's Unix seconds when sent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuestTimers {
    pub now: u32,
    /// The whole list, in place of the last; else only changes.
    pub whole: bool,
    pub timers: Vec<QuestTimer>,
    /// The quests erased, by name.
    pub removed: Vec<String>,
}

impl Message for QuestTimers {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::QUEST_TIMERS)?;
        Ok(Self {
            now: r.u32()?,
            whole: r.u32()? != 0,
            timers: r.packed_list(|r| {
                Ok(QuestTimer {
                    name: r.pstring()?,
                    message: r.pstring()?,
                    solves: r.u32()?,
                    max_solves: r.i32()?,
                    min_delta: r.u32()?,
                    last_solved: r.u32()?,
                    ready_at: r.u32()?,
                })
            })?,
            removed: r.packed_list(Reader::pstring)?,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::QUEST_TIMERS);
        w.u32(self.now);
        w.u32(u32::from(self.whole));
        w.packed_list(&self.timers, |w, t| {
            w.pstring(&t.name)?;
            w.pstring(&t.message)?;
            w.u32(t.solves);
            w.i32(t.max_solves);
            w.u32(t.min_delta);
            w.u32(t.last_solved);
            w.u32(t.ready_at);
            Ok(())
        })?;
        w.packed_list(&self.removed, |w, n| w.pstring(n))
    }
}

/// `Py_AutomationStatus` (`0x59500000`/`0x0006`, client to server): the automation features running
/// now, by their `[bots]` policy keys, and whether the player is at the keyboard. A reader ignores
/// flag bits and bytes after the list it doesn't know, so later fields go after it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AutomationStatus {
    pub at_keyboard: bool,
    pub features: Vec<String>,
}

impl AutomationStatus {
    /// The most features one message names.
    pub const MOST: usize = 32;
    /// The longest feature key, in bytes.
    pub const LONGEST: usize = 32;
    /// The flag bit for [`Self::at_keyboard`].
    pub const AT_KEYBOARD: u32 = 1;

    /// Why the message is not one an honest client sends: too many features, a key that is
    /// empty, too long or not lower-case letters, digits and underscores, or a key named twice.
    ///
    /// # Errors
    /// The reason, as a short phrase.
    pub fn check(&self) -> Result<(), &'static str> {
        if self.features.len() > Self::MOST {
            return Err("too many features");
        }
        for (i, f) in self.features.iter().enumerate() {
            if f.is_empty() || f.len() > Self::LONGEST {
                return Err("a feature key of the wrong length");
            }
            if !f
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            {
                return Err("a feature key with a character a key never has");
            }
            if self.features[..i].contains(f) {
                return Err("a feature named twice");
            }
        }
        Ok(())
    }
}

impl Message for AutomationStatus {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::AUTOMATION_STATUS)?;
        let flags = r.u32()?;
        let features = r.packed_list(Reader::pstring)?;
        let _later = r.rest();
        Ok(Self {
            at_keyboard: flags & Self::AT_KEYBOARD != 0,
            features,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::AUTOMATION_STATUS);
        w.u32(if self.at_keyboard {
            Self::AT_KEYBOARD
        } else {
            0
        });
        w.packed_list(&self.features, |w, f| w.pstring(f))
    }
}

/// One character in [`CharacterLooks`]: its id, as in the character list, and how it looks as it
/// last stood in the world.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CharacterLook {
    pub guid: u32,
    /// The setup it is built from (a full `0x02` id).
    pub setup: u32,
    /// Its motion table (a full `0x09` id); 0 when none.
    pub motion_table: u32,
    /// Its heritage group.
    pub heritage: u32,
    pub level: u32,
    pub scale: f32,
    /// What it wears and how it is coloured, packed as in `0xF745`.
    pub desc: crate::types::ObjDesc,
}

/// `Py_CharacterLooks` (`0x59500000`/`0x0007`, server to client): the looks of the characters in
/// the list, sent at character select. A character the server cannot describe is left out. A reader
/// ignores bytes after the list, so later fields go after it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CharacterLooks {
    pub looks: Vec<CharacterLook>,
}

impl Message for CharacterLooks {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::CHARACTER_LOOKS)?;
        let looks = r.packed_list(|r| {
            Ok(CharacterLook {
                guid: r.u32()?,
                setup: r.u32()?,
                motion_table: r.u32()?,
                heritage: r.u32()?,
                level: r.u32()?,
                scale: r.f32()?,
                desc: crate::types::ObjDesc::read(r)?,
            })
        })?;
        let _later = r.rest();
        Ok(Self { looks })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::CHARACTER_LOOKS);
        w.packed_list(&self.looks, |w, l| {
            w.u32(l.guid);
            w.u32(l.setup);
            w.u32(l.motion_table);
            w.u32(l.heritage);
            w.u32(l.level);
            w.f32(l.scale);
            l.desc.write(w)
        })
    }
}

/// One creature in [`Healths`]: its id and its health as a share of its most, from 0 to 1, as
/// `0x01C0` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Health {
    pub guid: u32,
    pub share: f32,
}

/// `Py_Healths` (`0x59500000`/`0x0008`, server to client): the health share of creatures the client
/// knows. A full snapshot lists every one the server counts; otherwise only those that changed. A
/// reader ignores flag bits and bytes after the list it doesn't know, so later fields go after it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Healths {
    pub full: bool,
    pub healths: Vec<Health>,
}

impl Healths {
    /// The flag bit for [`Self::full`].
    pub const FULL: u32 = 1;
}

impl Message for Healths {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::HEALTHS)?;
        let flags = r.u32()?;
        let healths = r.packed_list(|r| {
            Ok(Health {
                guid: r.u32()?,
                share: r.f32()?,
            })
        })?;
        let _later = r.rest();
        Ok(Self {
            full: flags & Self::FULL != 0,
            healths,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::HEALTHS);
        w.u32(if self.full { Self::FULL } else { 0 });
        w.packed_list(&self.healths, |w, h| {
            w.u32(h.guid);
            w.f32(h.share);
            Ok(())
        })
    }
}

/// `Py_HealthWatch` (`0x59500000`/`0x0009`, client to server): whether the client wants
/// [`Healths`]; on until it says otherwise. A reader ignores bytes after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HealthWatch {
    /// 0 for off; anything else for on.
    pub on: u32,
}

impl Message for HealthWatch {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::HEALTH_WATCH)?;
        let on = r.u32()?;
        let _later = r.rest();
        Ok(Self { on })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::HEALTH_WATCH);
        w.u32(self.on);
        Ok(())
    }
}

/// One hit in [`DamageDealt`], 24 bytes on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DamageHit {
    /// Who dealt it; 0 when none.
    pub attacker: u32,
    pub target: u32,
    /// One of [`DamageHit::HEALTH`], [`DamageHit::STAMINA`] or [`DamageHit::MANA`].
    pub vital: u8,
    /// One of the `SOURCE_` values.
    pub source: u8,
    /// The `FLAG_` bits.
    pub flags: u16,
    /// The amount the vital actually went down by.
    pub amount: u32,
    /// The damage type, as retail numbers it (`DamageType`).
    pub damage_type: u32,
    /// The spell; 0 when none.
    pub spell_id: u32,
}

impl DamageHit {
    pub const HEALTH: u8 = 1;
    pub const STAMINA: u8 = 2;
    pub const MANA: u8 = 3;

    pub const SOURCE_OTHER: u8 = 0;
    pub const SOURCE_MELEE: u8 = 1;
    pub const SOURCE_MISSILE: u8 = 2;
    pub const SOURCE_SPELL: u8 = 3;
    pub const SOURCE_DRAIN: u8 = 4;
    pub const SOURCE_DOT: u8 = 5;
    pub const SOURCE_NETHER_DOT: u8 = 6;

    pub const FLAG_CRIT: u16 = 0x0001;
    /// The target's health was 0 after the hit.
    pub const FLAG_KILLING_BLOW: u16 = 0x0002;
    pub const FLAG_SNEAK: u16 = 0x0004;
    pub const FLAG_OVERPOWER: u16 = 0x0008;
    /// A damage over time tick.
    pub const FLAG_PERIODIC: u16 = 0x0010;
}

/// `Py_DamageDealt` (`0x59500000`/`0x000A`, server to client): the hits since the last one, at most
/// [`DamageDealt::MOST`]. A reader ignores bytes after the list, so later fields go after it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DamageDealt {
    pub hits: Vec<DamageHit>,
}

impl DamageDealt {
    /// The most hits one message carries.
    pub const MOST: usize = 64;
}

impl Message for DamageDealt {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::DAMAGE_DEALT)?;
        let hits = r.packed_list(|r| {
            Ok(DamageHit {
                attacker: r.u32()?,
                target: r.u32()?,
                vital: r.u8()?,
                source: r.u8()?,
                flags: r.u16()?,
                amount: r.u32()?,
                damage_type: r.u32()?,
                spell_id: r.u32()?,
            })
        })?;
        let _later = r.rest();
        Ok(Self { hits })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::DAMAGE_DEALT);
        w.packed_list(&self.hits, |w, h| {
            w.u32(h.attacker);
            w.u32(h.target);
            w.u8(h.vital);
            w.u8(h.source);
            w.u16(h.flags);
            w.u32(h.amount);
            w.u32(h.damage_type);
            w.u32(h.spell_id);
            Ok(())
        })
    }
}

/// `Py_LootAll` (`0x59500000`/`0x000B`, client to server): take from `container`, an open corpse or
/// chest, the listed items, or everything when the list is empty. `flags` has no bits yet. A
/// reader ignores bytes after the list, so later fields go after it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LootAll {
    pub request_id: u32,
    pub container: u32,
    pub flags: u32,
    pub items: Vec<u32>,
}

impl Message for LootAll {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::LOOT_ALL)?;
        let request_id = r.u32()?;
        let container = r.u32()?;
        let flags = r.u32()?;
        let items = r.packed_list(Reader::u32)?;
        let _later = r.rest();
        Ok(Self {
            request_id,
            container,
            flags,
            items,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::LOOT_ALL);
        w.u32(self.request_id);
        w.u32(self.container);
        w.u32(self.flags);
        w.packed_list(&self.items, |w, i| {
            w.u32(*i);
            Ok(())
        })
    }
}

/// Why a Loot All ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LootAllEnd(pub u32);

impl LootAllEnd {
    /// Everything that could be taken was.
    pub const DONE: Self = Self(0);
    /// An item had no room in the packs.
    pub const PACK_FULL: Self = Self(1);
    /// An item was too heavy to carry.
    pub const OVERLOADED: Self = Self(2);
    /// The container was not open to this player, or closed partway.
    pub const CLOSED: Self = Self(3);
    /// The player was busy, so nothing was taken.
    pub const BUSY: Self = Self(4);
    /// The walk or the pickup was cut short.
    pub const CANCELLED: Self = Self(5);
}

/// One item a Loot All took: what moved, where to, and how many (a merge names the stack it
/// joined and the amount it gave).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LootTaken {
    pub item: u32,
    pub into: u32,
    pub amount: u32,
}

/// One item a Loot All left: the `WeenieError` a single take would have given and its text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LootRefused {
    pub item: u32,
    pub weenie_error: u32,
    pub text: String,
}

/// `Py_LootAllResult` (`0x59500000`/`0x000C`, server to client): the answer to one [`LootAll`]. A
/// reader ignores bytes after the refused list, so later fields go after it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LootAllResult {
    pub request_id: u32,
    pub container: u32,
    pub end: LootAllEnd,
    pub taken: Vec<LootTaken>,
    pub refused: Vec<LootRefused>,
}

impl Message for LootAllResult {
    const OPCODE: Opcode = Opcode::PY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        open(r, PySub::LOOT_ALL_RESULT)?;
        let request_id = r.u32()?;
        let container = r.u32()?;
        let end = LootAllEnd(r.u32()?);
        let taken = r.packed_list(|r| {
            Ok(LootTaken {
                item: r.u32()?,
                into: r.u32()?,
                amount: r.u32()?,
            })
        })?;
        let refused = r.packed_list(|r| {
            Ok(LootRefused {
                item: r.u32()?,
                weenie_error: r.u32()?,
                text: r.pstring()?,
            })
        })?;
        let _later = r.rest();
        Ok(Self {
            request_id,
            container,
            end,
            taken,
            refused,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
        seal(w, PySub::LOOT_ALL_RESULT);
        w.u32(self.request_id);
        w.u32(self.container);
        w.u32(self.end.0);
        w.packed_list(&self.taken, |w, t| {
            w.u32(t.item);
            w.u32(t.into);
            w.u32(t.amount);
            Ok(())
        })?;
        w.packed_list(&self.refused, |w, f| {
            w.u32(f.item);
            w.u32(f.weenie_error);
            w.pstring(&f.text)
        })
    }
}

impl PyMessage for PyVersion {
    const SUB: PySub = PySub::VERSION;
}
impl PyMessage for PyExtensions {
    const SUB: PySub = PySub::EXTENSIONS;
}
impl PyMessage for AiFellows {
    const SUB: PySub = PySub::AI_FELLOWS;
}
impl PyMessage for Waypoint {
    const SUB: PySub = PySub::WAYPOINT;
}
impl PyMessage for JournalEntry {
    const SUB: PySub = PySub::JOURNAL_ENTRY;
}
impl PyMessage for QuestTimers {
    const SUB: PySub = PySub::QUEST_TIMERS;
}
impl PyMessage for AutomationStatus {
    const SUB: PySub = PySub::AUTOMATION_STATUS;
}
impl PyMessage for CharacterLooks {
    const SUB: PySub = PySub::CHARACTER_LOOKS;
}
impl PyMessage for Healths {
    const SUB: PySub = PySub::HEALTHS;
}
impl PyMessage for HealthWatch {
    const SUB: PySub = PySub::HEALTH_WATCH;
}
impl PyMessage for DamageDealt {
    const SUB: PySub = PySub::DAMAGE_DEALT;
}
impl PyMessage for LootAll {
    const SUB: PySub = PySub::LOOT_ALL;
}
impl PyMessage for LootAllResult {
    const SUB: PySub = PySub::LOOT_ALL_RESULT;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_body, write_blob};

    fn round_trip<M: PyMessage + PartialEq + std::fmt::Debug>(m: &M, sub: u16) {
        let blob = write_blob(m).unwrap();
        assert_eq!(&blob[0..4], &0x5950_0000u32.to_le_bytes());
        assert_eq!(&blob[4..6], &sub.to_le_bytes());
        assert_eq!(&blob[6..8], &[0, 0], "flags");
        assert_eq!(M::SUB.0, sub);
        assert_eq!(py_sub(&blob), Some(PySub(sub)));
        assert_eq!(&read_body::<M>(&blob[4..]).unwrap(), m);
        assert_eq!(&crate::read_checked::<M>(&blob).unwrap(), m);
    }

    #[test]
    fn each_message_reads_back_as_written() {
        round_trip(&PyVersion::OURS, 0x0000);
        round_trip(
            &PyExtensions {
                names: vec![AI_FELLOWS.to_owned(), ADVOCATE_OFFERS.to_owned()],
            },
            0x0001,
        );
        round_trip(
            &AiFellows {
                fellows: vec![AiFellow {
                    guid: 0x5000_0002,
                    name: "Aerin".to_owned(),
                    mode: "heal".to_owned(),
                    in_fellowship: true,
                }],
            },
            0x0002,
        );
        round_trip(
            &Waypoint {
                from: 0x5000_0003,
                from_name: "Advocate Tamsin".to_owned(),
                label: "Holtburg square".to_owned(),
                cell: 0xA9B4_0031,
                x: 84.0,
                y: 7.5,
                z: 94.0,
            },
            0x0003,
        );
        round_trip(
            &JournalEntry {
                from: 0x5000_0003,
                from_name: "Advocate Tamsin".to_owned(),
                title: "Drudges".to_owned(),
                text: "South of town.".to_owned(),
                location: None,
            },
            0x0004,
        );
        round_trip(
            &QuestTimers {
                now: 1_700_000_000,
                whole: true,
                timers: vec![QuestTimer {
                    name: "aerbaxdefeat".to_owned(),
                    message: "Aerbax's Defeat".to_owned(),
                    solves: 3,
                    max_solves: -1,
                    min_delta: 72_000,
                    last_solved: 1_699_990_000,
                    ready_at: 1_700_062_000,
                }],
                removed: Vec::new(),
            },
            0x0005,
        );
        round_trip(
            &QuestTimers {
                now: 1_700_000_100,
                whole: false,
                timers: Vec::new(),
                removed: vec!["aerbaxdefeat".to_owned()],
            },
            0x0005,
        );
        round_trip(
            &CharacterLooks {
                looks: vec![CharacterLook {
                    guid: 0x5000_0001,
                    setup: 0x0200_0001,
                    motion_table: 0x0900_0001,
                    heritage: 1,
                    level: 42,
                    scale: 1.0,
                    desc: crate::types::ObjDesc {
                        palette_id: 0x0400_007E,
                        subpalettes: vec![crate::types::objdesc::Subpalette {
                            sub_id: 0x0400_1234,
                            offset: 3,
                            num_colors: 2,
                        }],
                        texture_changes: vec![crate::types::objdesc::TextureMapChange {
                            part_index: 16,
                            old_tex_id: 0x0500_0001,
                            new_tex_id: 0x0500_0002,
                        }],
                        anim_part_changes: vec![crate::types::objdesc::AnimPartChange {
                            part_index: 16,
                            part_id: 0x0100_0003,
                        }],
                    },
                }],
            },
            0x0007,
        );
    }

    /// One line of the byte fixture both this client and Empyrean test against.
    struct Case {
        ok: bool,
        name: String,
        at_keyboard: bool,
        features: Vec<String>,
        bytes: Vec<u8>,
    }

    fn fixture() -> Vec<Case> {
        include_str!("../tests/fixtures/automation_status.txt")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                assert_eq!(c.len(), 5, "five columns: {l}");
                let bytes = (0..c[4].len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&c[4][i..i + 2], 16).expect("hex"))
                    .collect();
                Case {
                    ok: c[0] == "ok",
                    name: c[1].to_owned(),
                    at_keyboard: c[2] == "1",
                    features: if c[3] == "-" {
                        Vec::new()
                    } else {
                        c[3].split(',').map(str::to_owned).collect()
                    },
                    bytes,
                }
            })
            .collect()
    }

    #[test]
    fn the_automation_status_fixture_is_what_the_encoder_writes_and_the_decoder_reads() {
        let cases = fixture();
        assert!(cases.iter().filter(|c| c.ok).count() >= 5);
        assert!(cases.iter().filter(|c| !c.ok).count() >= 6);
        for c in cases.iter().filter(|c| c.ok) {
            assert_eq!(&c.bytes[..8], &[0, 0, 0x50, 0x59, 6, 0, 0, 0], "{}", c.name);
            let m: AutomationStatus = read_body(&c.bytes[4..]).unwrap_or_else(|e| {
                panic!("{}: {e}", c.name);
            });
            assert_eq!(m.at_keyboard, c.at_keyboard, "{}", c.name);
            assert_eq!(m.features, c.features, "{}", c.name);
            assert_eq!(m.check(), Ok(()), "{}", c.name);
            // A later client's extra flag bit and field are read past; every other case is
            // byte for byte what this client writes.
            if !c.name.starts_with("a_later_client") {
                assert_eq!(write_blob(&m).unwrap(), c.bytes, "{}", c.name);
            }
        }
    }

    #[test]
    fn every_bad_automation_status_in_the_fixture_is_refused() {
        for c in fixture().into_iter().filter(|c| !c.ok) {
            let refused =
                read_body::<AutomationStatus>(&c.bytes[4..]).map_or(true, |m| m.check().is_err());
            assert!(refused, "{} was taken", c.name);
        }
    }

    #[test]
    fn every_feature_key_passes_the_check_and_the_extension_is_named() {
        let m = AutomationStatus {
            at_keyboard: true,
            features: [
                "self_buff",
                "vitals",
                "loot",
                "vendor_trip",
                "follow",
                "macros",
                "buff_bot",
                "buff_bot_ai",
                "buff_bot_advertise",
                "shop",
                "shop_ai",
                "shop_advertise",
                "multi_client",
                "combat",
                "combat_route",
                "combat_roam",
                "combat_unattended",
            ]
            .map(str::to_owned)
            .to_vec(),
        };
        assert_eq!(m.check(), Ok(()));
        round_trip(&m, 0x0006);
        assert!(KNOWN.contains(&AUTOMATION_STATUS));
        assert_eq!(AutomationStatus::OPCODE.0, 0x5950_0000);
        assert!(Opcode::PY.info().is_none(), "no retail message");
    }

    #[test]
    fn a_journal_entry_s_location_reads_back_and_older_ends_tolerate_it() {
        let plain = JournalEntry {
            from: 0x5000_0003,
            from_name: "Advocate Tamsin".to_owned(),
            title: "To Fort Tethana (1/2)".to_owned(),
            text: "Step to the Portal to Town Network.".to_owned(),
            location: None,
        };
        let placed = JournalEntry {
            location: Some((42.3, -33.3)),
            ..plain.clone()
        };
        round_trip(&placed, 0x0004);
        // Without a location it is the older message; with one, the old message and then more.
        let (old, new) = (write_blob(&plain).unwrap(), write_blob(&placed).unwrap());
        assert_eq!(&new[..old.len()], &old[..]);
        assert_eq!(new.len(), old.len() + 12);
        // An older sender's entry, padded, has no location.
        let mut padded = old[4..].to_vec();
        padded.extend([0; 3]);
        assert_eq!(
            crate::read_body_padded::<JournalEntry>(&padded).unwrap(),
            plain
        );
    }

    /// One line of the Py messages fixture both this client and Empyrean test against.
    struct PyCase {
        ok: bool,
        name: String,
        kind: String,
        fields: String,
        bytes: Vec<u8>,
    }

    fn py_fixture() -> Vec<PyCase> {
        include_str!("../tests/fixtures/py_messages.txt")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                assert_eq!(c.len(), 5, "five columns: {l}");
                PyCase {
                    ok: c[0] == "ok",
                    name: c[1].to_owned(),
                    kind: c[2].to_owned(),
                    fields: c[3].to_owned(),
                    bytes: (0..c[4].len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&c[4][i..i + 2], 16).expect("hex"))
                        .collect(),
                }
            })
            .collect()
    }

    /// A fixture number: decimal, or hex after `0x`.
    fn num(v: &str) -> u32 {
        v.strip_prefix("0x").map_or_else(
            || v.parse::<u32>().unwrap(),
            |h| u32::from_str_radix(h, 16).unwrap(),
        )
    }

    /// `s` split at `sep`; none for `-`.
    fn list(s: &str, sep: char) -> Vec<&str> {
        if s == "-" {
            Vec::new()
        } else {
            s.split(sep).collect()
        }
    }

    /// Read a case's message as `M`, or panic with the case's name.
    fn py_read<M: PyMessage>(c: &PyCase) -> M {
        read_body(&c.bytes[4..]).unwrap_or_else(|e| panic!("{}: {e}", c.name))
    }

    /// What this crate writes for a case's message, from its columns; `None` for a case whose
    /// later flag bits or fields are only read.
    fn py_written(c: &PyCase) -> Option<Vec<u8>> {
        let later = c.name.starts_with("a_later");
        let blob = match c.kind.as_str() {
            "version" => {
                let m: PyVersion = py_read(c);
                let (v, o) = c.fields.split_once(',').expect("version,oldest");
                assert_eq!(m.version, v.parse::<u32>().unwrap(), "{}", c.name);
                assert_eq!(m.oldest, o.parse::<u32>().unwrap(), "{}", c.name);
                return Some(write_blob(&m).unwrap());
            }
            "extensions" => {
                let m: PyExtensions = py_read(c);
                assert_eq!(m.names, list(&c.fields, ','), "{}", c.name);
                return Some(write_blob(&m).unwrap());
            }
            "healths" => {
                let m: Healths = py_read(c);
                let (full, healths) = c.fields.split_once(';').expect("full;list");
                assert_eq!(m.full, full == "full", "{}", c.name);
                let want: Vec<Health> = list(healths, ',')
                    .into_iter()
                    .map(|e| {
                        let (g, s) = e.split_once('=').expect("guid=share");
                        Health {
                            guid: u32::from_str_radix(g, 16).unwrap(),
                            share: s.parse().unwrap(),
                        }
                    })
                    .collect();
                assert_eq!(m.healths, want, "{}", c.name);
                write_blob(&m).unwrap()
            }
            "health_watch" => {
                let m: HealthWatch = py_read(c);
                assert_eq!(m.on, num(&c.fields), "{}", c.name);
                write_blob(&m).unwrap()
            }
            "damage" => {
                let m: DamageDealt = py_read(c);
                let want: Vec<DamageHit> = list(&c.fields, ';')
                    .into_iter()
                    .map(|h| {
                        let v: Vec<u32> = h.split(',').map(num).collect();
                        DamageHit {
                            attacker: v[0],
                            target: v[1],
                            vital: v[2].try_into().unwrap(),
                            source: v[3].try_into().unwrap(),
                            flags: v[4].try_into().unwrap(),
                            amount: v[5],
                            damage_type: v[6],
                            spell_id: v[7],
                        }
                    })
                    .collect();
                assert_eq!(m.hits, want, "{}", c.name);
                if c.bytes.len() != 12 + 24 * want.len() {
                    return None;
                }
                write_blob(&m).unwrap()
            }
            "loot_all" => {
                let m: LootAll = py_read(c);
                let f: Vec<&str> = c.fields.split(',').collect();
                let want = LootAll {
                    request_id: num(f[0]),
                    container: num(f[1]),
                    flags: num(f[2]),
                    items: list(f[3], '+').into_iter().map(num).collect(),
                };
                assert_eq!(m, want, "{}", c.name);
                write_blob(&m).unwrap()
            }
            "loot_all_result" => {
                let m: LootAllResult = py_read(c);
                let parts: Vec<&str> = c.fields.splitn(3, ';').collect();
                let f: Vec<&str> = parts[0].split(',').collect();
                let want = LootAllResult {
                    request_id: num(f[0]),
                    container: num(f[1]),
                    end: LootAllEnd(num(f[2])),
                    taken: list(parts[1], '|')
                        .into_iter()
                        .map(|t| {
                            let t: Vec<&str> = t.split('/').collect();
                            LootTaken {
                                item: num(t[0]),
                                into: num(t[1]),
                                amount: num(t[2]),
                            }
                        })
                        .collect(),
                    refused: list(parts[2], '|')
                        .into_iter()
                        .map(|r| {
                            let r: Vec<&str> = r.splitn(3, '/').collect();
                            LootRefused {
                                item: num(r[0]),
                                weenie_error: num(r[1]),
                                text: r[2].to_owned(),
                            }
                        })
                        .collect(),
                };
                assert_eq!(m, want, "{}", c.name);
                write_blob(&m).unwrap()
            }
            k => panic!("{}: no kind {k}", c.name),
        };
        (!later).then_some(blob)
    }

    #[test]
    fn the_py_messages_fixture_is_what_the_encoder_writes_and_the_decoder_reads() {
        let cases = py_fixture();
        for kind in [
            "version",
            "extensions",
            "healths",
            "health_watch",
            "damage",
            "loot_all",
            "loot_all_result",
        ] {
            assert!(cases.iter().any(|c| c.ok && c.kind == kind), "{kind}");
        }
        for c in cases.iter().filter(|c| c.ok) {
            assert_eq!(&c.bytes[..4], &[0, 0, 0x50, 0x59], "{}", c.name);
            let Some(written) = py_written(c) else {
                continue;
            };
            if c.bytes[6..8] == [0, 0] && c.bytes.len() == written.len() {
                assert_eq!(written, c.bytes, "{}", c.name);
            } else {
                // Unknown flags and later fields are read past: what is known is written back.
                assert_eq!(written[..6], c.bytes[..6], "{}", c.name);
                assert_eq!(written[8..], c.bytes[8..written.len()], "{}", c.name);
            }
        }
    }

    #[test]
    fn every_bad_py_message_in_the_fixture_is_refused() {
        for c in py_fixture().into_iter().filter(|c| !c.ok) {
            let body = &c.bytes[4..];
            let refused = match c.kind.as_str() {
                "version" => read_body::<PyVersion>(body).is_err(),
                "extensions" => read_body::<PyExtensions>(body).is_err(),
                "healths" => read_body::<Healths>(body).is_err(),
                "health_watch" => read_body::<HealthWatch>(body).is_err(),
                "damage" => read_body::<DamageDealt>(body).is_err(),
                "loot_all" => read_body::<LootAll>(body).is_err(),
                "loot_all_result" => read_body::<LootAllResult>(body).is_err(),
                k => panic!("{}: no kind {k}", c.name),
            };
            assert!(refused, "{} was taken", c.name);
        }
    }

    #[test]
    fn the_health_damage_and_loot_messages_read_back_as_written() {
        round_trip(
            &Healths {
                full: true,
                healths: vec![
                    Health {
                        guid: 0x8000_0100,
                        share: 0.25,
                    },
                    Health {
                        guid: 0x5000_0002,
                        share: 1.0,
                    },
                ],
            },
            0x0008,
        );
        round_trip(&HealthWatch { on: 0 }, 0x0009);
        let hit = DamageHit {
            attacker: 0x5000_0001,
            target: 0x8000_1234,
            vital: DamageHit::HEALTH,
            source: DamageHit::SOURCE_SPELL,
            flags: DamageHit::FLAG_CRIT | DamageHit::FLAG_KILLING_BLOW,
            amount: 180,
            damage_type: 0x10,
            spell_id: 4433,
        };
        round_trip(&DamageDealt { hits: vec![hit; 2] }, 0x000A);
        assert_eq!(
            write_blob(&DamageDealt { hits: vec![hit] }).unwrap().len(),
            12 + 24,
            "24 bytes a hit"
        );
        round_trip(
            &LootAll {
                request_id: 3,
                container: 0x8000_0100,
                flags: 0,
                items: vec![0x8000_0101],
            },
            0x000B,
        );
        round_trip(
            &LootAllResult {
                request_id: 3,
                container: 0x8000_0100,
                end: LootAllEnd::OVERLOADED,
                taken: vec![LootTaken {
                    item: 0x8000_0101,
                    into: 0x5000_0001,
                    amount: 1,
                }],
                refused: vec![LootRefused {
                    item: 0x8000_0102,
                    weenie_error: 0,
                    text: "You are too encumbered to carry that!".to_owned(),
                }],
            },
            0x000C,
        );
        for name in [HEALTH_BARS, DAMAGE_DEALT, LOOT_ALL] {
            assert!(KNOWN.contains(&name), "{name}");
        }
    }

    #[test]
    fn a_py_message_read_as_another_names_the_sub_opcode() {
        let blob = write_blob(&PyExtensions::default()).unwrap();
        assert_eq!(
            read_body::<PyVersion>(&blob[4..]),
            Err(MessageError::InvalidValue {
                field: "sub-opcode",
                value: 1
            })
        );
        assert_eq!(py_sub(&blob[..5]), None, "too short");
        assert_eq!(py_sub(&0xF7F8u32.to_le_bytes()), None);
    }

    #[test]
    fn the_versions_agree_on_the_lower_and_refuse_either_side_too_old() {
        let v = |version, oldest| PyVersion { version, oldest };
        assert_eq!(
            PyAgreement::with(PyVersion::OURS),
            PyAgreement::Speak(PY_VERSION)
        );
        assert_eq!(
            PyAgreement::with(v(PY_VERSION + 3, PY_OLDEST)),
            PyAgreement::Speak(PY_VERSION)
        );
        assert_eq!(
            PyAgreement::with(v(PY_VERSION + 3, PY_VERSION + 1)),
            PyAgreement::ClientTooOld
        );
        assert_eq!(
            PyAgreement::with(v(PY_OLDEST - 1, 0)),
            PyAgreement::ServerTooOld
        );
    }

    #[test]
    fn the_codecs_tell_py_messages_apart_by_sub_opcode() {
        use crate::codecs::{read_blob, Dir};
        let fellows = write_blob(&AiFellows::default()).unwrap();
        let read = read_blob(Dir::S2c, &fellows).unwrap();
        assert_eq!(read.mtype, 0x5950_0000);
        assert_eq!(read.fields.unwrap().0, "extensions::AiFellows");
        let status = write_blob(&AutomationStatus::default()).unwrap();
        let read = read_blob(Dir::C2s, &status).unwrap();
        assert_eq!(read.fields.unwrap().0, "extensions::AutomationStatus");
    }
}
