//! What DreamWeave says of the account's characters at character select (`0x44570002`): how each
//! looks, its level, the town it is in, when it was last played and its banked offline bonus,
//! with what the bonus adds and whether the character has it switched off.
//! The client asks after the character list (`0x44570001`, the opcode alone).

use serde_json::Value;

use pyreal_client_contract::pregame::{ServedDetails, ServedLook};
use pyreal_primitives::{DataId, ObjectId};

/// Asks for the characters.
pub const ASK: u32 = 0x4457_0001;
/// The characters.
pub const REPLY: u32 = 0x4457_0002;
/// The version of the reply read here.
const VERSION: u32 = 1;
/// The longest reply read, in bytes.
const MOST: usize = 1 << 20;

/// Read a `0x44570002` body: the version, the length in bytes and the JSON. A character that
/// does not read, or is listed twice, is left out. `None` when the body itself is broken.
#[must_use]
pub fn read(body: &[u8]) -> Option<(Vec<ServedLook>, Vec<ServedDetails>)> {
    let (version, rest) = body.split_first_chunk()?;
    let (length, rest) = rest.split_first_chunk()?;
    let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
    if u32::from_le_bytes(*version) != VERSION || length > MOST {
        return None;
    }
    let sent: Value = serde_json::from_slice(rest.get(..length)?).ok()?;
    let (mut looks, mut details) = (Vec::new(), Vec::<ServedDetails>::new());
    if sent.get("enabled").and_then(Value::as_bool) == Some(false) {
        return Some((looks, details));
    }
    for c in sent.get("characters")?.as_array()? {
        let Some(d) = one(c).filter(|d| details.iter().all(|o| o.id != d.id)) else {
            continue;
        };
        looks.extend(c.get("look").and_then(|l| look(l, &d)));
        details.push(d);
    }
    Some((looks, details))
}

/// A whole number under `name`.
fn number(v: &Value, name: &str) -> Option<u32> {
    u32::try_from(v.get(name)?.as_u64()?).ok()
}

/// All but a character's look.
fn one(c: &Value) -> Option<ServedDetails> {
    let flag = |v: &Value, name: &str| v.get(name).and_then(Value::as_bool) == Some(true);
    // The server's bonus is on: the seconds banked, the share it adds (1.0 is 100%) and the
    // character's own switch, which older servers do not send.
    let bonus = c.get("offline_bonus").filter(|b| flag(b, "enabled"));
    let percent = bonus
        .and_then(|b| b.get("multiplier")?.as_f64())
        .filter(|m| (0.0..=10_000.0).contains(m));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // LINT-OK: between 0 and a million.
    let percent = percent.map_or(0, |m| (m * 100.0).round() as u32);
    Some(ServedDetails {
        id: ObjectId(number(c, "guid").filter(|g| *g != 0)?),
        heritage: number(c, "heritage")?,
        level: number(c, "level")?,
        town: c
            .get("town")
            .and_then(Value::as_str)
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty()),
        indoors: c.get("indoors").and_then(Value::as_bool) == Some(true),
        last_played: c.get("last_played_unix").and_then(Value::as_u64),
        bonus_seconds: bonus.and_then(|b| number(b, "seconds")).unwrap_or(0),
        bonus_off: bonus.is_some_and(|b| flag(b, "disabled")),
        bonus_percent: percent,
    })
}

/// An id sent with or without the bits of its `class`; 0 stays none.
fn id(v: &Value, name: &str, class: u32) -> Option<DataId> {
    let n = number(v, name)?;
    Some(DataId(if n == 0 { 0 } else { n | class }))
}

/// How a character looks; `None` when a part of it does not read.
fn look(l: &Value, of: &ServedDetails) -> Option<ServedLook> {
    let rows = |name: &str| -> Option<&Vec<Value>> { l.get(name)?.as_array() };
    Some(ServedLook {
        id: of.id,
        setup: id(l, "setup", 0x0200_0000).filter(|s| s.0 != 0)?,
        motion_table: id(l, "motion", 0x0900_0000).unwrap_or(DataId(0)),
        heritage: of.heritage,
        level: of.level,
        scale_bits: 1.0f32.to_bits(),
        palette: id(l, "palette", 0x0400_0000)?,
        subpalettes: rows("sub_palettes")?
            .iter()
            .map(|p| {
                Some((
                    id(p, "id", 0x0400_0000)?,
                    number(p, "offset")?,
                    number(p, "length")?,
                ))
            })
            .collect::<Option<_>>()?,
        texture_changes: rows("texture_changes")?
            .iter()
            .map(|t| {
                Some((
                    number(t, "part")?,
                    id(t, "old", 0x0500_0000)?,
                    id(t, "new", 0x0500_0000)?,
                ))
            })
            .collect::<Option<_>>()?,
        part_changes: rows("anim_parts")?
            .iter()
            .map(|a| Some((number(a, "part")?, id(a, "model", 0x0100_0000)?)))
            .collect::<Option<_>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(json: &str) -> Vec<u8> {
        let mut b = 1u32.to_le_bytes().to_vec();
        b.extend(u32::try_from(json.len()).unwrap().to_le_bytes());
        b.extend(json.as_bytes());
        b
    }

    const CORA: &str = r#"{"guid":1342177289,"name":"Cora","level":47,"heritage":2,"gender":2,
        "template":null,"town":"Shoushi","indoors":false,"last_played_unix":1795000000,
        "offline_bonus":{"enabled":true,"multiplier":1.0,"seconds":7800},
        "look":{"setup":33554510,"motion":150994945,"palette":126,
          "sub_palettes":[{"id":4660,"offset":3,"length":2}],
          "texture_changes":[{"part":16,"old":1,"new":2}],
          "anim_parts":[{"part":16,"model":0}]}}"#;

    #[test]
    fn a_character_s_look_and_details_are_read() {
        let (looks, details) = read(&body(&format!(
            r#"{{"v":1,"enabled":true,"characters":[{CORA}]}}"#
        )))
        .unwrap();
        assert_eq!(
            details,
            [ServedDetails {
                id: ObjectId(0x5000_0009),
                heritage: 2,
                level: 47,
                town: Some("Shoushi".into()),
                indoors: false,
                last_played: Some(1_795_000_000),
                bonus_seconds: 7800,
                bonus_off: false,
                bonus_percent: 100,
            }]
        );
        let l = &looks[0];
        assert_eq!((l.id, l.setup), (details[0].id, DataId(0x0200_004E)));
        assert_eq!(l.palette, DataId(0x0400_007E));
        assert_eq!(l.subpalettes, [(DataId(0x0400_1234), 3, 2)]);
        assert_eq!(
            l.texture_changes,
            [(16, DataId(0x0500_0001), DataId(0x0500_0002))]
        );
        assert_eq!(l.part_changes, [(16, DataId(0))]);
    }

    #[test]
    fn a_character_never_played_has_no_look_and_one_that_does_not_read_is_left_out() {
        let new = r#"{"guid":7,"name":"New","level":1,"heritage":1,"gender":1,"town":null,
            "indoors":true,"last_played_unix":null,"look":null,
            "offline_bonus":{"enabled":false,"multiplier":1.0,"seconds":60}}"#;
        let broken = r#"{"guid":8,"level":"many","heritage":1}"#;
        let json = format!(r#"{{"v":1,"enabled":true,"characters":[{new},{broken},{new}]}}"#);
        let (looks, details) = read(&body(&json)).unwrap();
        assert!(looks.is_empty());
        assert_eq!(details.len(), 1);
        assert_eq!(
            (details[0].last_played, details[0].bonus_seconds),
            (None, 0)
        );
        assert!(details[0].indoors && details[0].town.is_none());
    }

    /// A character that paused its bonus keeps what it banked, and the share the bonus adds is
    /// read in percent. With the server's bonus off, none of it is read.
    #[test]
    fn a_paused_bonus_keeps_its_banked_time_and_the_share_is_read() {
        let with = |bonus: &str| {
            let c = format!(
                r#"{{"guid":7,"name":"Mira","level":9,"heritage":1,"offline_bonus":{bonus}}}"#
            );
            let json = format!(r#"{{"v":1,"enabled":true,"characters":[{c}]}}"#);
            let d = read(&body(&json)).unwrap().1.remove(0);
            (d.bonus_seconds, d.bonus_off, d.bonus_percent)
        };
        assert_eq!(
            with(r#"{"enabled":true,"multiplier":0.75,"seconds":43200,"disabled":true}"#),
            (43_200, true, 75)
        );
        assert_eq!(
            with(r#"{"enabled":true,"multiplier":0.75,"seconds":600,"disabled":false}"#),
            (600, false, 75)
        );
        // An older server sends no switch, and one that sends no share leaves it unknown.
        assert_eq!(
            with(r#"{"enabled":true,"multiplier":1.0,"seconds":600}"#),
            (600, false, 100)
        );
        assert_eq!(with(r#"{"enabled":true,"seconds":600}"#), (600, false, 0));
        assert_eq!(
            with(r#"{"enabled":true,"multiplier":-2,"seconds":600,"disabled":"yes"}"#),
            (600, false, 0)
        );
        assert_eq!(
            with(r#"{"enabled":false,"multiplier":0.75,"seconds":600,"disabled":true}"#),
            (0, false, 0)
        );
    }

    #[test]
    fn a_broken_reply_is_nothing_and_one_turned_off_lists_no_one() {
        let whole = body(&format!(
            r#"{{"v":1,"enabled":true,"characters":[{CORA}]}}"#
        ));
        for cut in 0..whole.len() {
            assert!(read(&whole[..cut]).is_none(), "{cut} bytes");
        }
        let mut newer = whole;
        newer[0] = 2;
        assert!(read(&newer).is_none());
        let (looks, details) = read(&body(r#"{"v":1,"enabled":false}"#)).unwrap();
        assert!(looks.is_empty() && details.is_empty());
    }
}
