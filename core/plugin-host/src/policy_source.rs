//! Where a world's policy comes from (`docs/plugins/policy.md`, "Where it comes from"): its
//! server's status ping, then its world-list entry, then a `Client rules: <url>` line in the
//! server's first messages, then Pyreal's list of known servers' rules, then nothing (everything
//! allowed). The first source that has one wins.

use pyreal_plugin_api::{PolicyOrigin, PolicySource, WorldPolicy};

/// How many of the session's first chat lines are read for a `Client rules:` line.
pub const WELCOME_LINES: usize = 40;

/// The chat text types a server's own messages use (`default`/broadcast, `system`,
/// `world_broadcast`): a player's speech, tells and channels never count.
const SERVER_TEXT_TYPES: [u8; 3] = [0, 5, 20];

/// The `https://` address a server's message names in a `Client rules: <url>` line, when it is
/// a server's own message and has one.
#[must_use]
pub fn welcome_rules_url(text_type: u8, text: &str) -> Option<String> {
    if !SERVER_TEXT_TYPES.contains(&text_type) {
        return None;
    }
    text.lines().find_map(|line| {
        let line = line.trim();
        let rest = line
            .get(..13)
            .filter(|p| p.eq_ignore_ascii_case("client rules:"))
            .map(|_| line[13..].trim())?;
        let url = rest.split_whitespace().next()?;
        (url.starts_with("https://") && url.len() > 8).then(|| url.to_owned())
    })
}

/// One row of Pyreal's list of known servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownServer {
    /// The id features key on (`dreamweave`).
    pub id: String,
    pub name: String,
    pub hosts: Vec<String>,
    /// The world names the server gives at login.
    pub world_names: Vec<String>,
    /// Where the rule was read.
    pub source: String,
    /// The day it was checked, `YYYY-MM-DD`.
    pub checked: String,
    /// The policy document the client applies; empty for a server whose rules Pyreal has none of.
    pub policy: String,
}

/// The list as it ships.
const KNOWN_SERVERS: &str = include_str!("known_servers.toml");

/// Every row of the list.
///
/// # Panics
/// Never for the list as shipped (a test reads every row).
#[must_use]
pub fn known_servers() -> Vec<KnownServer> {
    let doc: toml::Table = toml::from_str(KNOWN_SERVERS).expect("known_servers.toml is TOML");
    let text = |row: &toml::Table, k: &str| {
        row.get(k)
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let list = |row: &toml::Table, k: &str| -> Vec<String> {
        row.get(k)
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .map(str::to_owned)
            .collect()
    };
    doc.get("server")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_table)
        .map(|row| KnownServer {
            id: text(row, "id"),
            name: text(row, "name"),
            hosts: list(row, "hosts"),
            world_names: list(row, "world_names"),
            source: text(row, "source"),
            checked: text(row, "checked"),
            policy: text(row, "policy"),
        })
        .collect()
}

/// The list's row for the server at `host`, when it has one.
#[must_use]
pub fn known_server(host: &str) -> Option<KnownServer> {
    let host = host.trim().trim_end_matches('.');
    known_servers()
        .into_iter()
        .find(|s| s.hosts.iter().any(|h| h.eq_ignore_ascii_case(host)))
}

/// Every row's identity, for the client's config ([`pyreal_client_runtime::known_servers`]).
#[must_use]
pub fn server_identities() -> Vec<pyreal_client_runtime::known_servers::ServerIdentity> {
    known_servers()
        .into_iter()
        .map(|s| pyreal_client_runtime::known_servers::ServerIdentity {
            id: s.id,
            name: s.name,
            hosts: s.hosts,
            world_names: s.world_names,
        })
        .collect()
}

/// What each source has for a world: a policy document or the `https://` address of one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources {
    pub server: Option<String>,
    pub world_list: Option<String>,
    /// The address a `Client rules:` line named.
    pub welcome: Option<String>,
    pub known: Option<KnownServer>,
}

impl Sources {
    /// The source that wins, with its document or address; `None` when no source has one.
    #[must_use]
    pub fn choose(&self) -> Option<(PolicySource, String)> {
        fn some(s: &Option<String>) -> Option<&str> {
            s.as_deref().map(str::trim).filter(|s| !s.is_empty())
        }
        if let Some(t) = some(&self.server) {
            return Some((PolicySource::Server, t.to_owned()));
        }
        if let Some(t) = some(&self.world_list) {
            return Some((PolicySource::WorldList, t.to_owned()));
        }
        if let Some(t) = some(&self.welcome) {
            return Some((PolicySource::WelcomeMessage, t.to_owned()));
        }
        self.known
            .as_ref()
            .filter(|k| !k.policy.trim().is_empty())
            .map(|k| {
                (
                    PolicySource::KnownServers {
                        checked: k.checked.clone(),
                    },
                    k.policy.clone(),
                )
            })
    }
}

/// Whether a source's text is the `https://` address of a document rather than the document.
#[must_use]
pub fn is_url(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("https://") && !t.contains(char::is_whitespace)
}

/// The seconds since 1970 now, for [`PolicyOrigin::read_at`].
#[must_use]
pub fn now_unix() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// Read the document `source` gave (fetched from `url`, when it was): the policy with where it
/// came from. A document that is refused gives the policy of a world that publishes none, with
/// why kept in [`PolicyOrigin::refused`].
#[must_use]
pub fn read(
    source: PolicySource,
    text: Result<String, String>,
    url: Option<String>,
    read_at: Option<u64>,
) -> (WorldPolicy, PolicyOrigin) {
    let mut origin = PolicyOrigin::new(source, url, read_at);
    match text.and_then(|t| crate::policy_doc::parse(&t)) {
        Ok(p) => (p, origin),
        Err(e) => {
            origin.refused = Some(e);
            (WorldPolicy::unpublished(), origin)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{known_server, known_servers, read, welcome_rules_url, KnownServer, Sources};
    use pyreal_plugin_api::{gate, BotFeature, GateContext, PolicySource};

    fn known() -> KnownServer {
        KnownServer {
            id: "example".into(),
            name: "Example".into(),
            hosts: vec!["example.org".into()],
            world_names: Vec::new(),
            source: "https://example.org/rules".into(),
            checked: "2026-11-30".into(),
            policy: "policy_version = 1\n".into(),
        }
    }

    #[test]
    fn the_first_source_with_a_policy_wins_in_order() {
        let all = Sources {
            server: Some("policy_version = 1 # server".into()),
            world_list: Some("https://list.example/p.toml".into()),
            welcome: Some("https://welcome.example/p.toml".into()),
            known: Some(known()),
        };
        assert_eq!(all.choose().unwrap().0, PolicySource::Server);
        let no_server = Sources {
            server: Some("  ".into()),
            ..all.clone()
        };
        assert_eq!(
            no_server.choose(),
            Some((
                PolicySource::WorldList,
                "https://list.example/p.toml".into()
            ))
        );
        let welcome = Sources {
            world_list: None,
            ..no_server.clone()
        };
        assert_eq!(welcome.choose().unwrap().0, PolicySource::WelcomeMessage);
        let listed = Sources {
            welcome: None,
            ..welcome
        };
        assert_eq!(
            listed.choose().unwrap().0,
            PolicySource::KnownServers {
                checked: "2026-11-30".into()
            }
        );
        assert_eq!(
            Sources::default().choose(),
            None,
            "nothing: allow everything"
        );
        let order = [
            PolicySource::Server,
            PolicySource::WorldList,
            PolicySource::WelcomeMessage,
            PolicySource::KnownServers {
                checked: String::new(),
            },
            PolicySource::Unpublished,
        ];
        for (i, a) in order.iter().enumerate() {
            for b in &order[i + 1..] {
                assert!(a.outranks(b) && !b.outranks(a), "{a:?} over {b:?}");
            }
        }
    }

    #[test]
    fn a_client_rules_line_counts_only_in_a_servers_own_message() {
        let motd = "Welcome to Example!\n  Client rules: https://example.org/pyreal-policy.toml \nHave fun.";
        assert_eq!(
            welcome_rules_url(0, motd).as_deref(),
            Some("https://example.org/pyreal-policy.toml")
        );
        assert!(welcome_rules_url(5, "client RULES: https://e.org/p").is_some());
        assert_eq!(welcome_rules_url(2, motd), None, "a player's speech");
        assert_eq!(welcome_rules_url(3, motd), None, "a tell");
        assert_eq!(welcome_rules_url(8, motd), None, "a channel");
        assert_eq!(welcome_rules_url(0, "Client rules: http://e.org/p"), None);
        assert_eq!(welcome_rules_url(0, "Client rules:"), None);
        assert_eq!(
            welcome_rules_url(0, "Our client rules: https://e.org/p"),
            None
        );
    }

    #[test]
    fn a_known_server_with_no_policy_gives_none() {
        let s = Sources {
            known: Some(KnownServer {
                policy: String::new(),
                ..known()
            }),
            ..Sources::default()
        };
        assert_eq!(s.choose(), None, "nothing: allow everything");
    }

    #[test]
    fn dreamweave_is_known_by_its_host_and_world_names_and_has_no_policy() {
        let dw = known_server("play.acdreamweave.com").expect("matched by host");
        assert_eq!(dw.id, "dreamweave");
        assert!(dw.policy.is_empty());
        assert_eq!(
            dw.world_names,
            ["DreamWeave", "Dream Weave", "DreamWeave-Stage"]
        );
        let ids = super::server_identities();
        let by_world =
            pyreal_client_runtime::known_servers::identify(&ids, "10.0.0.2", Some("Dream Weave"));
        assert_eq!(by_world.map(|s| s.id.as_str()), Some("dreamweave"));
    }

    /// The servers whose own rules Pyreal knows are in the list, and matched by host or world.
    #[test]
    fn each_server_with_rules_of_its_own_is_known_by_its_host_and_its_world_name() {
        use pyreal_client_runtime::known_servers::{facts, identify};
        let ids = super::server_identities();
        for (id, host, world) in [
            ("dreamweave", "play.acdreamweave.com", "DreamWeave"),
            (
                "infinite-leaftide",
                "game.infiniteleaftide.online",
                "InfiniteLeaftide",
            ),
            ("conquest", "acconquest.ddns.net", "Conquest"),
            ("hollowtide", "hollowtide.org", "Hollowtide PK"),
            ("jawntide", "play.jawntide.com", "JawnTide"),
        ] {
            for (host, world) in [(host, None), ("10.0.0.2", Some(world))] {
                let found = identify(&ids, host, world).map(|s| s.id.as_str());
                assert_eq!(found, Some(id), "{host} {world:?}");
                assert_eq!(facts(found).id, id);
            }
        }
        // Dark Destiny by its host alone.
        let dark = identify(&ids, "darkdestiny.xyz", None).map(|s| s.id.as_str());
        assert_eq!(dark, Some("dark-destiny"));
        assert_eq!(facts(dark).id, "dark-destiny");
        assert_eq!(facts(Some("levistras")).id, "", "no rules of its own known");
    }

    #[test]
    fn the_known_servers_list_reads_and_every_policy_row_is_a_policy() {
        let rows = known_servers();
        assert!(!rows.is_empty());
        let mut ids = std::collections::BTreeSet::new();
        for r in &rows {
            assert!(
                !r.hosts.is_empty() && r.source.starts_with("https://"),
                "{}",
                r.name
            );
            assert!(
                !r.id.is_empty() && ids.insert(r.id.clone()),
                "{} id",
                r.name
            );
            if r.policy.is_empty() {
                continue;
            }
            assert!(
                r.checked.len() == 10 && r.checked.as_bytes()[4] == b'-',
                "{} checked {}",
                r.name,
                r.checked
            );
            let (p, o) = read(
                PolicySource::KnownServers {
                    checked: r.checked.clone(),
                },
                Ok(r.policy.clone()),
                None,
                None,
            );
            assert_eq!(o.refused, None, "{}", r.name);
            assert!(p.published);
        }
        let lev = known_server("LEVISTRAS.acportalstorm.com.").expect("matched by host");
        let (p, o) = read(
            PolicySource::KnownServers {
                checked: lev.checked.clone(),
            },
            Ok(lev.policy),
            None,
            None,
        );
        assert_eq!(
            o.describe(),
            "From Pyreal's list of server rules, checked 2026-11-30"
        );
        let ctx = GateContext::default();
        assert!(gate(&p, &o, BotFeature::SelfBuff, None, &ctx).is_refused());
        assert!(gate(&p, &o, BotFeature::MultiClient, None, &ctx).is_allowed());
        assert_eq!(known_server("levistras.example.org"), None);
    }

    #[test]
    fn a_refused_document_allows_everything_and_keeps_why() {
        let (p, o) = read(
            PolicySource::Server,
            Ok("policy_version = 1\n[bots]\ncombat = \"maybe\"".into()),
            None,
            Some(7),
        );
        assert!(!p.published);
        assert!(o.refused.as_deref().unwrap().contains("bots.combat"));
        assert_eq!(o.read_at, Some(7));
        assert_eq!(
            o.describe(),
            "This server's rules for automation could not be read. Every feature reads Unknown \
             and can be used."
        );
        let (_, fetch_failed) = read(
            PolicySource::WelcomeMessage,
            Err("404".into()),
            Some("https://e.org/p".into()),
            None,
        );
        assert_eq!(fetch_failed.refused.as_deref(), Some("404"));
        assert_eq!(fetch_failed.url.as_deref(), Some("https://e.org/p"));
    }
}
