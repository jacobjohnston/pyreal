//! Dereth's own messages, which only this client and Empyrean read. Neither side sends one the
//! other has not asked for: the client names the extensions it knows in [`DerethExtensions`]
//! once its account is in, and a server that knows the message answers with those of them it
//! has. A retail server drops the message unread, and its client then uses none. See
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

use crate::archive::{Reader, Writer};
use crate::error::MessageError;
use crate::opcodes::Opcode;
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
/// The extensions this client knows, in the order it names them.
pub const KNOWN: [&str; 5] = [
    AI_FELLOWS,
    ADVOCATE_OFFERS,
    QUEST_TIMERS,
    AUTOMATION_STATUS,
    CHARACTER_LOOKS,
];

/// `0xF7F8 Dereth_Extensions` (both directions): extensions by name. From the client, those it
/// knows; from the server, those of them it has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DerethExtensions {
    pub names: Vec<String>,
}

impl Message for DerethExtensions {
    const OPCODE: Opcode = Opcode::DERETH_EXTENSIONS;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        Ok(Self {
            names: r.packed_list(Reader::pstring)?,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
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

/// `0xF7F9 Dereth_AiFellows` (server to client): the AI Players in the player's company and their
/// modes, all of them each time; an empty list when none is left.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AiFellows {
    pub fellows: Vec<AiFellow>,
}

impl Message for AiFellows {
    const OPCODE: Opcode = Opcode::DERETH_AI_FELLOWS;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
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
        w.packed_list(&self.fellows, |w, f| {
            w.u32(f.guid);
            w.pstring(&f.name)?;
            w.pstring(&f.mode)?;
            w.u32(u32::from(f.in_fellowship));
            Ok(())
        })
    }
}

/// `0xF7FA Dereth_Waypoint` (server to client): a waypoint an Advocate offered and the player
/// accepted: who offered it, a label, and the spot (a cell and the place in its landblock).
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
    const OPCODE: Opcode = Opcode::DERETH_WAYPOINT;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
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

/// `0xF7FB Dereth_JournalEntry` (server to client): a note an Advocate offered and the player
/// accepted, for the client's journal: who offered it, a title and the text, and perhaps a place.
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
    const OPCODE: Opcode = Opcode::DERETH_JOURNAL_ENTRY;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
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

/// `0xF7FC Dereth_QuestTimers` (server to client): the character's quest timers, the whole list
/// or the changes, with the server's Unix seconds when sent.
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
    const OPCODE: Opcode = Opcode::DERETH_QUEST_TIMERS;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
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

/// `0xF7FD Dereth_AutomationStatus` (client to server): the automation features running now, by
/// their `[bots]` policy keys, and whether the player is at the keyboard. A reader ignores flag
/// bits and bytes after the list it doesn't know, so later fields go after it.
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
    const OPCODE: Opcode = Opcode::DERETH_AUTOMATION_STATUS;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
        let flags = r.u32()?;
        let features = r.packed_list(Reader::pstring)?;
        let _later = r.rest();
        Ok(Self {
            at_keyboard: flags & Self::AT_KEYBOARD != 0,
            features,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), MessageError> {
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

/// `0xF7FE Dereth_CharacterLooks` (server to client): the looks of the characters in the list,
/// sent at character select. A character the server cannot describe is left out. A reader
/// ignores bytes after the list, so later fields go after it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CharacterLooks {
    pub looks: Vec<CharacterLook>,
}

impl Message for CharacterLooks {
    const OPCODE: Opcode = Opcode::DERETH_CHARACTER_LOOKS;

    fn read(r: &mut Reader<'_>) -> Result<Self, MessageError> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_body, write_blob};

    fn round_trip<M: Message + PartialEq + std::fmt::Debug>(m: &M, opcode: u32) {
        let blob = write_blob(m).unwrap();
        assert_eq!(&blob[0..4], &opcode.to_le_bytes());
        assert_eq!(&read_body::<M>(&blob[4..]).unwrap(), m);
    }

    #[test]
    fn each_message_reads_back_as_written() {
        round_trip(
            &DerethExtensions {
                names: vec![AI_FELLOWS.to_owned(), ADVOCATE_OFFERS.to_owned()],
            },
            0xF7F8,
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
            0xF7F9,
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
            0xF7FA,
        );
        round_trip(
            &JournalEntry {
                from: 0x5000_0003,
                from_name: "Advocate Tamsin".to_owned(),
                title: "Drudges".to_owned(),
                text: "South of town.".to_owned(),
                location: None,
            },
            0xF7FB,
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
            0xF7FC,
        );
        round_trip(
            &QuestTimers {
                now: 1_700_000_100,
                whole: false,
                timers: Vec::new(),
                removed: vec!["aerbaxdefeat".to_owned()],
            },
            0xF7FC,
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
            0xF7FE,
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
            assert_eq!(&c.bytes[..4], &0xF7FDu32.to_le_bytes(), "{}", c.name);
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
        round_trip(&m, 0xF7FD);
        assert!(KNOWN.contains(&AUTOMATION_STATUS));
        assert_eq!(AutomationStatus::OPCODE.0, 0xF7FD);
        assert!(Opcode(0xF7FD).info().is_none(), "no retail message");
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
        round_trip(&placed, 0xF7FB);
        // Without a location it is the old message; with one, the old message and then more.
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
}
