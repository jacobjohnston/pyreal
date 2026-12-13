//! Which community server a session is on, from Pyreal's list of known servers
//! (`pyreal-plugin-host`'s `known_servers.toml`, which the client copies into
//! [`crate::config::Config::known_servers`]): matched by the host the client connected to, then by
//! the world name the server gave at login.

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
    use super::{identify, ServerIdentity};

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
