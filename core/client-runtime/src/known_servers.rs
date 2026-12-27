//! Which community server a session is on, from Pyreal's list of known servers
//! (`pyreal-plugin-host`'s `known_servers.toml`, which the client copies into
//! [`crate::config::Config::known_servers`]): matched by the host the client connected to, then by
//! the world name the server gave at login.

use pyreal_rules::fellowship::{EvenShares, EvenSplit, Rules};

/// DreamWeave's id in the list.
pub const DREAMWEAVE: &str = "dreamweave";

/// DreamWeave's fellowships: twenty members, the group's total held at nine's from nine members
/// up (2.7, so 0.3 each at nine), and the even flag as the server sends it.
pub const DREAMWEAVE_FELLOWSHIP: Rules = Rules {
    max_members: 20,
    shares: EvenShares::Plateau { total: 2.7 },
    even: EvenSplit::AsSent,
};

/// The fellowship rules of the server with `id`: retail's unless Pyreal knows the server's own.
#[must_use]
pub fn fellowship_rules(id: Option<&str>) -> Rules {
    match id {
        Some(DREAMWEAVE) => DREAMWEAVE_FELLOWSHIP,
        _ => Rules::RETAIL,
    }
}

/// A known server's identity: its id, its name, the hosts it answers on and the world names it
/// gives at login.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerIdentity {
    /// The id features key on (`dreamweave`).
    pub id: String,
    pub name: String,
    pub hosts: Vec<String>,
    pub world_names: Vec<String>,
}

/// The server a session on `host`, whose world called itself `world`, is on: a row whose hosts
/// name `host` first, else a row whose world names name `world` (players who connect by address).
#[must_use]
pub fn identify<'a>(
    list: &'a [ServerIdentity],
    host: &str,
    world: Option<&str>,
) -> Option<&'a ServerIdentity> {
    let host = host.trim().trim_end_matches('.');
    let by_host = (!host.is_empty())
        .then(|| {
            list.iter()
                .find(|s| s.hosts.iter().any(|h| h.eq_ignore_ascii_case(host)))
        })
        .flatten();
    by_host.or_else(|| {
        let world = world.map(str::trim).filter(|w| !w.is_empty())?;
        list.iter()
            .find(|s| s.world_names.iter().any(|w| w.eq_ignore_ascii_case(world)))
    })
}

#[cfg(test)]
mod tests {
    use super::{fellowship_rules, identify, ServerIdentity};
    use pyreal_rules::fellowship::Rules;

    #[test]
    fn dreamweave_s_fellowships_hold_twenty_and_every_other_server_s_are_retail_s() {
        let dw = fellowship_rules(Some("dreamweave"));
        assert_eq!(dw.max_members, 20);
        #[allow(clippy::cast_possible_truncation)]
        let tenths = |n| (f64::from(dw.even_share(n)) * 1000.0).round() as i32;
        assert_eq!([8, 9, 10, 20].map(tenths), [350, 300, 270, 135]);
        assert_eq!(fellowship_rules(Some("levistras")), Rules::RETAIL);
        assert_eq!(fellowship_rules(None), Rules::RETAIL);
    }

    fn list() -> Vec<ServerIdentity> {
        vec![
            ServerIdentity {
                id: "levistras".into(),
                name: "Levistras".into(),
                hosts: vec!["levistras.acportalstorm.com".into()],
                world_names: Vec::new(),
            },
            ServerIdentity {
                id: "dreamweave".into(),
                name: "DreamWeave".into(),
                hosts: vec!["play.acdreamweave.com".into()],
                world_names: vec!["DreamWeave".into(), "Dream Weave".into()],
            },
        ]
    }

    #[test]
    fn a_server_is_known_by_its_host_then_by_its_world_name() {
        let l = list();
        let id = |host: &str, world: Option<&str>| identify(&l, host, world).map(|s| s.id.as_str());
        assert_eq!(id("PLAY.acdreamweave.com.", None), Some("dreamweave"));
        assert_eq!(
            id("play.acdreamweave.com", Some("Other")),
            Some("dreamweave")
        );
        assert_eq!(id("203.0.113.7", Some("Dream Weave")), Some("dreamweave"));
        assert_eq!(id("203.0.113.7", Some(" dreamweave ")), Some("dreamweave"));
        assert_eq!(id("203.0.113.7", Some("DreamWeave-Stage")), None);
        assert_eq!(id("127.0.0.1", Some("Empyrean")), None);
        assert_eq!(id("", None), None);
        assert_eq!(id("levistras.acportalstorm.com", None), Some("levistras"));
    }
}
