//! The allegiance log, `logs/allegiance.log` in the settings folder, kept only while the
//! `PYREAL_ALLEGIANCE_LOG` environment variable is set: every allegiance update and info reply as
//! it arrived, the roster Pyreal reads from it, and the experience and allegiance properties the
//! server sends the player. A diagnostic, separate from the panel, so it can be dropped whole.

use std::fmt::Write as _;
use std::sync::{Mutex, OnceLock};

use pyreal_primitives::ObjectId;
use pyreal_protocol::social::{AllegianceData, AllegianceProfile};

use crate::app::App;
use crate::platform::files;
use crate::shell::Shell;

/// The environment variable that turns the log on; any value but empty or `0`.
pub const ENV: &str = "PYREAL_ALLEGIANCE_LOG";

/// Past this many bytes the older half is dropped.
const LIMIT: usize = 4 * 1024 * 1024;

/// Lines waiting for the frame's write.
static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether the log is on, read once.
#[must_use]
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os(ENV).is_some_and(|v| !v.is_empty() && v != "0"))
}

/// Queue lines for the log.
pub fn note(lines: impl IntoIterator<Item = String>) {
    if let Ok(mut p) = PENDING.lock() {
        p.extend(lines);
    }
}

/// Take the queued lines.
#[must_use]
pub fn take() -> Vec<String> {
    PENDING
        .lock()
        .map(|mut p| std::mem::take(&mut *p))
        .unwrap_or_default()
}

/// One member record with every field the wire carried.
#[must_use]
pub fn member_line(
    patron: Option<ObjectId>,
    d: &AllegianceData,
    player: Option<ObjectId>,
) -> String {
    let mut flags = Vec::new();
    for (bit, name) in [
        (AllegianceData::LOGGED_IN, "online"),
        (0x2, "update"),
        (0x4, "age"),
        (0x8, "level"),
        (AllegianceData::MAY_PASSUP_EXPERIENCE, "may-pass-up"),
    ] {
        if d.bitfield & bit != 0 {
            flags.push(name);
        }
    }
    let mut s = format!(
        "  member {:#010x} {:?} patron={} rank={} level={} cp_cached={} cp_tithed={} \
         bitfield={:#x} [{}] gender={} heritage={} loyalty={} leadership={} time_online={} \
         allegiance_age={}",
        d.id.0,
        d.name,
        patron.map_or_else(|| "none".to_owned(), |p| format!("{:#010x}", p.0)),
        d.rank,
        d.level,
        d.cp_cached,
        d.cp_tithed,
        d.bitfield,
        flags.join(" "),
        d.gender,
        d.heritage_group,
        d.loyalty,
        d.leadership,
        d.time_online,
        d.allegiance_age,
    );
    if player == Some(d.id) {
        s.push_str("  <- the player");
    }
    s
}

/// The lines for one profile: its header and every member.
#[must_use]
pub fn profile_lines(
    heading: &str,
    p: &AllegianceProfile,
    player: Option<ObjectId>,
) -> Vec<String> {
    let h = &p.hierarchy;
    let mut lines = vec![format!(
        "{heading} total_members={} total_vassals={} version={} records={} player={}",
        p.total_members,
        p.total_vassals,
        h.version,
        h.members.len(),
        player.map_or_else(|| "none".to_owned(), |id| format!("{:#010x}", id.0)),
    )];
    lines.extend(
        h.members
            .iter()
            .map(|(patron, d)| member_line(*patron, d, player)),
    );
    if player.is_some_and(|id| !h.members.iter().any(|(_, d)| d.id == id)) {
        lines.push("  the player is not among the members".to_owned());
    }
    lines
}

/// The roster the Allegiance window reads after an update.
#[must_use]
pub fn roster_line(r: &pyreal_client_contract::AllegianceRoster) -> String {
    let who = |e: &Option<pyreal_client_contract::view::AllegianceEntry>| {
        e.as_ref().map_or_else(
            || "none".to_owned(),
            |e| {
                format!(
                    "{:#010x} {:?} cp_tithed={}",
                    e.id.0, e.full_name, e.cp_tithed
                )
            },
        )
    };
    let mut s = format!(
        "  read: subject={} own_cp_tithed={} patron={} monarch={} vassals=[",
        who(&r.subject),
        r.own_cp_tithed,
        who(&r.patron),
        who(&r.monarch),
    );
    for (i, v) in r.vassals.iter().enumerate() {
        let _ = write!(
            s,
            "{}{:#010x} cp_tithed={}",
            if i > 0 { ", " } else { "" },
            v.id.0,
            v.cp_tithed
        );
    }
    s.push(']');
    s
}

/// Whether a player property is one the log keeps: every `Int64` (the experience totals and the
/// three allegiance experience counters), the level and allegiance rank, and the patron and
/// monarch ids.
#[must_use]
pub fn logs_property(key: pyreal_client_model::qualities::StatKey) -> bool {
    use pyreal_client_model::StatType;
    match key.stat_type() {
        StatType::Int64 => true,
        StatType::Int => matches!(key.property(), 25 | 30),
        StatType::Iid => matches!(key.property(), 25 | 26),
        _ => false,
    }
}

impl<S: Shell> App<S> {
    /// Append the queued lines to the log.
    pub(crate) fn write_allegiance_log(&mut self) {
        if !enabled() {
            return;
        }
        let lines = take();
        if lines.is_empty() {
            return;
        }
        let Some(dir) = self
            .cfg
            .preferences_file
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
        else {
            return;
        };
        let dir = dir.join("logs");
        let path = dir.join("allegiance.log");
        let mut text = files::read_to_string(&path).unwrap_or_default();
        if text.len() > LIMIT {
            let from = text
                .bytes()
                .enumerate()
                .skip(text.len() / 2)
                .find(|&(_, b)| b == b'\n')
                .map_or(text.len(), |(i, _)| i + 1);
            text.drain(..from);
        }
        let wall = crate::platform::clock::system_unix_time().unwrap_or_default();
        let stamp = format!("{}.{:03}", wall.as_secs(), wall.subsec_millis());
        for line in lines {
            let _ = writeln!(text, "{stamp} {line}");
        }
        let written = files::make_dirs(&dir).and_then(|()| files::write(&path, text));
        if let Err(error) = written {
            tracing::warn!(%error, "the allegiance log could not be saved");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: u32, bitfield: u32) -> AllegianceData {
        AllegianceData {
            id: ObjectId(id),
            name: format!("M{id}"),
            gender: 1,
            heritage_group: 1,
            rank: 1,
            level: 20,
            bitfield,
            cp_tithed: 1_234,
            cp_cached: 56,
            loyalty: 10,
            leadership: 11,
            time_online: 3,
            allegiance_age: 4,
        }
    }

    /// Each member is logged with both experience fields, its flags, and which is the player.
    #[test]
    fn the_log_names_every_field_and_the_player() {
        let mut p = AllegianceProfile {
            total_members: 3,
            total_vassals: 0,
            hierarchy: Default::default(),
        };
        p.hierarchy.members = vec![
            (None, member(1, 0x8 | 0x4)),
            (Some(ObjectId(1)), member(2, 0x1 | 0x8 | 0x4 | 0x10)),
        ];
        let lines = profile_lines("0x0020 update", &p, Some(ObjectId(2)));
        assert_eq!(lines.len(), 3, "{lines:#?}");
        assert!(lines[0].starts_with("0x0020 update total_members=3 total_vassals=0"));
        assert!(lines[0].ends_with("records=2 player=0x00000002"));
        assert!(lines[1].contains("patron=none") && !lines[1].contains("<- the player"));
        assert!(
            lines[2].contains("cp_cached=56 cp_tithed=1234")
                && lines[2].contains("[online age level may-pass-up]")
                && lines[2].ends_with("<- the player"),
            "{}",
            lines[2]
        );
        let missing = profile_lines("x", &p, Some(ObjectId(9)));
        assert_eq!(
            missing.last().map(String::as_str),
            Some("  the player is not among the members")
        );
    }
}
