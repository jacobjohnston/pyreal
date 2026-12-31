//! A world's records published over HTTP, as the AC Overlay client patch reads them (the
//! AcclientDatMerging project, MIT, whose `PROTOCOL.md` this follows).
//!
//! A server that takes part publishes plain GETs under a base address: `<base>/manifest`, a text
//! listing every record it adds or replaces ([`manifest`](crate::ac_overlay::manifest)), and
//! `<base>/rec/<ID>`, one record behind a small header
//! ([`check_record`](crate::ac_overlay::manifest::check_record)). The base is
//! `http://host:port/ac-overlay` at the game's own address, or an `https://` address the project's
//! signed list of servers names for it ([`list`](crate::ac_overlay::list),
//! [`address`](crate::ac_overlay::address)). A sync fetches them while the client runs
//! ([`sync`](crate::ac_overlay::sync)).
//!
//! The patch is a DLL for the retail client. This client reads the same files itself and lays the
//! records over the installed data as it does a world's own data patch ([`crate::ddd`]): nothing
//! a player installed is written.
//!
//! - **Never code.** A manifest's `PATCH` line offers the patch's own DLL. It is skipped, and
//!   `<base>/patch` is never asked for.
//! - **Stricter than the patch.** Every record must carry its SHA-256, the manifest must end in
//!   its `END` line, and a record line that does not read whole refuses the manifest.
//! - **Under its own name.** A server may take log-ons only from addresses that show its records,
//!   and learns them from `hello` ([`hello_for`](crate::ac_overlay::hello_for)). This client sends
//!   it as `Pyreal`, once it has a manifest it lays, and only to servers on the signed list, whose
//!   keeper has agreed to it.
//! - **No address from a server.** The paths asked for are made here from the base and a record's
//!   id; nothing a server sends names one.

pub mod address;
pub mod list;
pub mod manifest;
pub mod sync;

use address::Base;

/// The setting that turns published records off for a world.
pub const OFF: &str = "off";
/// The setting that names `/ac-overlay` at the game's own address.
pub const AT_GAME: &str = "game";

/// Where the world whose game is at `host`:`port` publishes records, if anywhere: what `setting`
/// says ([`crate::config::Config::published_records`]), else what `list` names for it. An address
/// this client does not ask ([`Base::allowed_for`]) is none, with a line in the log.
#[must_use]
pub fn base_for(
    setting: Option<&str>,
    list: Option<&list::ServerList>,
    host: &str,
    port: u32,
) -> Option<Base> {
    let port = u16::try_from(port).ok()?;
    let named = match setting.map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case(OFF) => return None,
        Some(s) if s.eq_ignore_ascii_case(AT_GAME) => Base::at_game_address(host, port),
        Some(s) if !s.is_empty() => Base::parse(s),
        _ => Ok(list?.find(host, port)?.base.clone()),
    };
    match named.and_then(|b| b.allowed_for(host)) {
        Ok(base) => Some(base),
        Err(e) => {
            tracing::warn!("this world's published records are not asked for: {e}");
            None
        }
    }
}

/// The `hello` owed to the game at `host`:`port` before the log-on: for a server on `list` whose
/// records are read from `base`, where the list says they are. Records at the game's own address
/// need none, since the server sees them asked for.
#[must_use]
pub fn hello_for(
    list: Option<&list::ServerList>,
    host: &str,
    port: u32,
    base: &Base,
) -> Option<String> {
    let port = u16::try_from(port).ok()?;
    let at_game = Base::at_game_address(host, port).ok()?;
    let listed = list?.find(host, port)?;
    (listed.base == *base && at_game != *base).then(|| at_game.hello_url())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_is_owed_only_to_a_listed_server_whose_listed_records_are_read() {
        let list = list::bundled();
        let owed = |setting: Option<&str>, host: &str| {
            let base = base_for(setting, list, host, 9020)?;
            hello_for(list, host, 9020, &base)
        };
        assert_eq!(
            owed(None, "Aelrynth.com").as_deref(),
            Some("http://aelrynth.com:9020/ac-overlay/hello")
        );
        assert_eq!(
            owed(None, "144.217.84.148").as_deref(),
            Some("http://144.217.84.148:9020/ac-overlay/hello")
        );
        assert_eq!(owed(Some("off"), "aelrynth.com"), None);
        assert_eq!(owed(Some("game"), "aelrynth.com"), None);
        let elsewhere = Some("https://files.example.org/x");
        assert_eq!(owed(elsewhere, "aelrynth.com"), None);
        assert_eq!(owed(elsewhere, "play.example.org"), None);
    }

    #[test]
    fn the_setting_wins_over_the_list_and_off_is_none() {
        let list = list::bundled();
        let listed = base_for(None, list, "Aelrynth.com", 9020).expect("listed");
        assert_eq!(listed.url(), "https://aelrynth.com/overlay");
        assert_eq!(base_for(None, list, "play.example.org", 9000), None);
        assert_eq!(base_for(None, None, "aelrynth.com", 9020), None);
        assert_eq!(base_for(Some("off"), list, "aelrynth.com", 9020), None);
        assert_eq!(
            base_for(Some("game"), list, "aelrynth.com", 9020).map(|b| b.url()),
            Some("http://aelrynth.com:9020/ac-overlay".to_owned())
        );
        assert_eq!(
            base_for(
                Some("https://files.example.org/x/"),
                list,
                "aelrynth.com",
                9020
            )
            .map(|b| b.url()),
            Some("https://files.example.org/x".to_owned())
        );
        // Plain HTTP to another host than the game's is never asked.
        assert_eq!(
            base_for(
                Some("http://files.example.org/x"),
                list,
                "aelrynth.com",
                9020
            ),
            None
        );
        assert_eq!(base_for(Some("game"), list, "a host", 9020), None);
    }
}
