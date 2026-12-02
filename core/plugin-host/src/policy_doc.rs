//! A world's policy document: the small TOML file a world publishes to say which kinds of plugin
//! automation it allows (`docs/plugins/policy.md`).
//!
//! ```toml
//! policy_version = 1
//! world = "Example World"
//!
//! [automation]          # per domain: "allow" | "deny" | "interactive-only"
//! loot = "allow"
//! combat = "deny"
//! session = "allow"     # logging in and out, choosing a character
//! default = "deny"      # a domain not named (deny when absent)
//!
//! [features]            # the client's own features: "allow" | "deny"
//! sense = "deny"
//! default = "allow"     # a feature not named (allow when absent)
//!
//! [bots]                # automation features: "allow" | "attended" | "deny"
//! combat = "attended"
//! combat_unattended = "deny"
//! default = "allow"     # a feature not named (allow when absent)
//! attended_minutes = 10 # how long "attended" lasts after the player's last input
//! max_session_hours = 0 # 0: no limit
//! advertise_minutes = 0 # the least time between adverts in local chat; 0: the client's own
//!
//! [limits]
//! peers_local = 3       # other clients on the machine a plugin may coordinate (0 = none)
//! pk_automation = false # automation off while the character is a player killer
//! read_parity = false   # plugins see only what the radar shows
//!
//! [notes]
//! text = "Unattended macroing is not allowed."
//! url = "https://example.org/rules"
//! ```
//!
//! A document with `[bots]` and no `[automation]` table allows every domain, so its `[bots]` rules
//! alone decide.
//!
//! A world publishes it inline in its world entry (the `plugin_policy` field) or at an HTTPS URL
//! the entry names. Keys a later version adds are ignored; a known key of the wrong kind, or an
//! unknown rule, refuses the document (the client then applies the policy of a world that
//! publishes none, and says why).

use std::collections::BTreeMap;

use pyreal_plugin_api::{AutoDomain, BotFeature, BotRule, DomainRule, FeatureRule, WorldPolicy};

/// The document versions this client reads.
pub const VERSION: i64 = 1;

/// Read a policy document.
///
/// # Errors
/// Not TOML, a version this client does not read, or a rule or limit of the wrong kind.
pub fn parse(text: &str) -> Result<WorldPolicy, String> {
    let doc: toml::Table =
        toml::from_str(text).map_err(|e| format!("not a policy document: {e}"))?;
    let version = doc
        .get("policy_version")
        .and_then(toml::Value::as_integer)
        .ok_or("policy_version is missing")?;
    if version != VERSION {
        return Err(format!(
            "policy_version {version} is not one this client reads"
        ));
    }
    let rule = |key: &str, v: &toml::Value| -> Result<DomainRule, String> {
        v.as_str().and_then(DomainRule::parse).ok_or_else(|| {
            format!("automation.{key} must be \"allow\", \"deny\" or \"interactive-only\"")
        })
    };
    let mut automation = BTreeMap::new();
    let mut policy = WorldPolicy::published(BTreeMap::new());
    // Bot rules with no automation rules: the `[bots]` rules alone decide.
    policy.automation_published = doc.get("automation").is_some();
    if !policy.automation_published && doc.get("bots").is_some() {
        policy.default = DomainRule::Allow;
    }
    if let Some(a) = doc.get("automation") {
        let a = a.as_table().ok_or("automation must be a table")?;
        for (k, v) in a {
            match k.as_str() {
                "default" => policy.default = rule(k, v)?,
                "session" => policy.session = rule(k, v)?,
                d => {
                    if let Some(d) = AutoDomain::parse(d) {
                        automation.insert(d, rule(k, v)?);
                    }
                }
            }
        }
    }
    policy.automation = automation;
    if let Some(f) = doc.get("features") {
        let f = f.as_table().ok_or("features must be a table")?;
        for (k, v) in f {
            let rule = v
                .as_str()
                .and_then(FeatureRule::parse)
                .ok_or_else(|| format!("features.{k} must be \"allow\" or \"deny\""))?;
            if k == "default" {
                policy.features_default = rule;
            } else {
                policy.features.insert(k.clone(), rule);
            }
        }
    }
    if let Some(b) = doc.get("bots") {
        let b = b.as_table().ok_or("bots must be a table")?;
        for (k, v) in b {
            let rule = || {
                v.as_str()
                    .and_then(BotRule::parse)
                    .ok_or_else(|| format!("bots.{k} must be \"allow\", \"attended\" or \"deny\""))
            };
            let whole = |least: i64| {
                v.as_integer()
                    .filter(|n| *n >= least)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| format!("bots.{k} must be a whole number, {least} or more"))
            };
            match k.as_str() {
                "default" => {
                    policy.bots.default = rule()?;
                    policy.bots.default_published = true;
                }
                "attended_minutes" => policy.bots.attended_minutes = whole(1)?,
                "max_session_hours" => policy.bots.max_session_hours = whole(0)?,
                "advertise_minutes" => policy.bots.advertise_minutes = whole(0)?,
                f if BotFeature::parse(f).is_some() => {
                    policy.bots.rules.insert(k.clone(), rule()?);
                }
                // A later version's key: kept when it reads as a rule, else ignored.
                _ => {
                    if let Ok(r) = rule() {
                        policy.bots.rules.insert(k.clone(), r);
                    }
                }
            }
        }
    }
    policy.world = doc
        .get("world")
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    if let Some(l) = doc.get("limits") {
        let l = l.as_table().ok_or("limits must be a table")?;
        if let Some(n) = l.get("peers_local") {
            policy.peers_local = Some(
                n.as_integer()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or("limits.peers_local must be a whole number")?,
            );
        }
        let flag = |k: &str| -> Result<Option<bool>, String> {
            l.get(k)
                .map(|v| {
                    v.as_bool()
                        .ok_or(format!("limits.{k} must be true or false"))
                })
                .transpose()
        };
        if let Some(b) = flag("pk_automation")? {
            policy.pk_automation = b;
        }
        if let Some(b) = flag("read_parity")? {
            policy.read_parity = b;
        }
    }
    if let Some(n) = doc.get("notes").and_then(toml::Value::as_table) {
        policy.notes = n
            .get("text")
            .and_then(toml::Value::as_str)
            .map(str::to_owned);
        policy.notes_url = n
            .get("url")
            .and_then(toml::Value::as_str)
            .map(str::to_owned);
    }
    Ok(policy)
}

#[cfg(test)]
mod tests {
    use super::parse;
    use pyreal_plugin_api::{
        gate, published_rule, AutoDomain, BotFeature, BotRule, DomainRule, Gate, GateContext,
        PolicyOrigin, PolicySource, WorldPolicy,
    };

    #[test]
    fn a_published_document_names_its_rules_and_denies_what_it_leaves_out() {
        let p = parse(
            "policy_version = 1\nworld = \"Example\"\n[automation]\nloot = \"allow\"\n\
             heal = \"interactive-only\"\nsession = \"allow\"\nflying = \"allow\"\n\
             [limits]\npeers_local = 2\n[notes]\ntext = \"Be nice.\"\n",
        )
        .expect("valid");
        assert!(p.published);
        assert_eq!(p.rule(AutoDomain::Loot), DomainRule::Allow);
        assert_eq!(p.rule(AutoDomain::Heal), DomainRule::InteractiveOnly);
        assert_eq!(p.rule(AutoDomain::Combat), DomainRule::Deny);
        assert!(p.allows_session(false));
        assert_eq!(p.peers_local, Some(2));
        assert_eq!(p.notes.as_deref(), Some("Be nice."));
        assert_eq!(p.world.as_deref(), Some("Example"));
    }

    #[test]
    fn a_wrong_version_or_rule_refuses_the_document() {
        assert!(parse("policy_version = 2").is_err());
        assert!(parse("world = \"x\"").is_err());
        assert!(parse("policy_version = 1\n[automation]\nloot = \"sometimes\"").is_err());
        assert!(parse("policy_version = 1\n[limits]\npeers_local = -1").is_err());
        assert!(parse("policy_version = 1\n[features]\nsense = \"interactive-only\"").is_err());
        assert!(parse("policy_version = 1\nfeatures = 3").is_err());
    }

    #[test]
    fn a_features_table_turns_client_features_off_and_keeps_keys_it_does_not_know() {
        let p = parse(
            "policy_version = 1\n[features]\nsense = \"deny\"\ndungeon_map = \"allow\"\n\
             hover_boots = \"deny\"\n",
        )
        .expect("valid");
        assert!(!p.allows_feature("sense"));
        assert!(p.allows_feature("dungeon_map"));
        assert!(p.allows_feature("tracker"), "a feature not named stays on");
        assert!(!p.allows_feature("hover_boots"));
        let strict =
            parse("policy_version = 1\n[features]\ndefault = \"deny\"\ntracker = \"allow\"")
                .expect("valid");
        assert!(!strict.allows_feature("sense"));
        assert!(strict.allows_feature("tracker"));
        let plugins_only =
            parse("policy_version = 1\n[automation]\nloot = \"allow\"").expect("valid");
        assert!(plugins_only.allows_feature("sense"));
    }

    /// The doc page's status-ping example, without its comments: it fits the ping's 640 bytes
    /// (`pyreal_transport::status_ping::MAX_POLICY_LEN`) and reads as the page says.
    #[test]
    fn the_doc_pages_bots_example_fits_the_status_ping_and_reads_as_written() {
        let doc = include_str!("../../../docs/plugins/policy.md");
        let block = doc
            .split("```toml\n")
            .skip(1)
            .map(|b| b.split("```").next().unwrap_or_default())
            .find(|b| b.contains("[bots]") && b.contains("combat_unattended"))
            .expect("the page has a [bots] example");
        let bare: String = block
            .lines()
            .map(|l| l.split(" #").next().unwrap_or_default().trim_end())
            .filter(|l| !l.trim_start().starts_with('#'))
            .map(|l| format!("{l}\n"))
            .collect();
        assert!(bare.len() <= 640, "{} bytes", bare.len());
        let p = parse(&bare).expect("valid");
        assert_eq!(p.bots.rule(BotFeature::SelfBuff), BotRule::Allow);
        assert_eq!(p.bots.rule(BotFeature::Combat), BotRule::Attended);
        assert_eq!(p.bots.rule(BotFeature::CombatUnattended), BotRule::Deny);
        assert_eq!(p.bots.rule(BotFeature::BuffBotAdvertise), BotRule::Deny);
        assert_eq!(p.bots.default, BotRule::Attended);
        assert_eq!((p.bots.attended_minutes, p.bots.max_session_hours), (10, 0));
        let o = PolicyOrigin::unpublished();
        let ctx = GateContext::default();
        assert!(gate(&p, &o, BotFeature::Loot, None, &ctx).is_allowed());
        assert!(gate(&p, &o, BotFeature::CombatUnattended, None, &ctx).is_refused());
        assert!(matches!(
            gate(&p, &o, BotFeature::CombatRoute, None, &ctx),
            Gate::AtTheKeyboard { .. }
        ));
    }

    /// Every feature key with every rule reads back as written, and the gate follows it.
    #[test]
    fn every_bots_key_reads_each_rule() {
        let o = PolicyOrigin::unpublished();
        let ctx = GateContext::default();
        for f in BotFeature::ALL {
            for r in [BotRule::Allow, BotRule::Attended, BotRule::Deny] {
                let text = format!(
                    "policy_version = 1\n[automation]\ndefault = \"allow\"\n[bots]\n{} = \"{}\"\n",
                    f.key(),
                    r.name()
                );
                let p = parse(&text).expect("valid");
                assert_eq!(p.bots.rule(f), r, "{f:?}");
                let g = gate(&p, &o, f, None, &ctx);
                let expect = match r {
                    BotRule::Allow => g.is_allowed(),
                    // Kept to the keyboard, a feature that runs while nobody is there can't run.
                    BotRule::Attended if f.runs_unattended() => g.is_refused(),
                    BotRule::Attended => matches!(g, Gate::AtTheKeyboard { .. }),
                    BotRule::Deny => g.is_refused(),
                };
                assert!(expect, "{f:?} = {r:?}: {g:?}");
            }
        }
    }

    #[test]
    fn a_bots_table_keeps_a_later_key_and_refuses_a_wrong_value() {
        let p = parse(
            "policy_version = 1\n[bots]\nhover_hunt = \"deny\"\nsome_limit = 30\n\
             loot = \"attended\"\n",
        )
        .expect("a later version's keys are not an error");
        assert_eq!(p.bots.rules.get("hover_hunt"), Some(&BotRule::Deny));
        assert!(!p.bots.rules.contains_key("some_limit"));
        assert_eq!(p.bots.rule(BotFeature::Loot), BotRule::Attended);
        assert_eq!(
            p.bots.rule(BotFeature::Shop),
            BotRule::Allow,
            "default allows"
        );
        for bad in [
            "[bots]\nloot = \"sometimes\"",
            "[bots]\nloot = \"interactive-only\"",
            "[bots]\ndefault = true",
            "[bots]\nattended_minutes = 0",
            "[bots]\nattended_minutes = \"ten\"",
            "[bots]\nmax_session_hours = -1",
            "bots = \"deny\"",
        ] {
            assert!(
                parse(&format!("policy_version = 1\n{bad}")).is_err(),
                "{bad}"
            );
        }
    }

    /// A `[bots]` table with no `[automation]` table leaves the unnamed domains allowed, so the
    /// `[bots]` rules alone decide; with an `[automation]` table its unnamed domains stay denied.
    #[test]
    fn bots_without_automation_rules_leave_the_domains_allowed() {
        let ctx = GateContext::default();
        let o = PolicyOrigin::unpublished();
        let p = parse("policy_version = 1\n[bots]\nloot = \"allow\"\ncombat = \"deny\"")
            .expect("valid");
        assert_eq!(p.rule(AutoDomain::Loot), DomainRule::Allow);
        assert!(!p.allows_session(true), "session control is not a domain");
        assert!(gate(&p, &o, BotFeature::Loot, None, &ctx).is_allowed());
        assert!(gate(&p, &o, BotFeature::Vitals, None, &ctx).is_allowed());
        assert_eq!(
            gate(&p, &o, BotFeature::CombatRoam, None, &ctx)
                .sentence()
                .as_deref(),
            Some("This server does not allow Auto-Combat.")
        );
        let both =
            parse("policy_version = 1\n[automation]\nbuff = \"allow\"\n[bots]\nloot = \"allow\"")
                .expect("valid");
        assert_eq!(
            gate(&both, &o, BotFeature::Loot, None, &ctx)
                .sentence()
                .as_deref(),
            Some("This server does not allow automated looting.")
        );
        assert!(gate(&both, &o, BotFeature::SelfBuff, None, &ctx).is_allowed());
        let neither = parse("policy_version = 1\n[features]\nsense = \"deny\"").expect("valid");
        assert_eq!(
            neither.rule(AutoDomain::Loot),
            DomainRule::Deny,
            "unchanged"
        );
    }

    /// What the Automation window's chip shows for `f`: Unknown when the gate allows it with no
    /// published rule behind it.
    fn chip(p: &WorldPolicy, origin: &PolicyOrigin, f: BotFeature) -> &'static str {
        match gate(p, origin, f, None, &GateContext::default()) {
            Gate::Allowed if published_rule(p, f) => "Allowed",
            Gate::Allowed => "Unknown",
            Gate::AtTheKeyboard { .. } => "At the keyboard",
            Gate::NotAllowed { .. } => "Not allowed",
        }
    }

    /// Which features read Unknown, and which read their rule, in a world with no policy, one
    /// whose `[automation]` names some domains, one whose `[bots]` names some features, one whose
    /// `[bots]` has a default, and a row of Pyreal's list of known servers. Unknown never changes
    /// the gate's Allowed.
    #[test]
    fn a_feature_reads_unknown_only_when_no_published_rule_covers_it() {
        use BotFeature::{
            BuffBot, BuffBotAdvertise, BuffBotAi, Combat, CombatRoam, CombatRoute,
            CombatUnattended, Follow, Loot, Macros, MultiClient, SelfBuff, Shop, ShopAdvertise,
            ShopAi, VendorTrip, Vitals,
        };
        let server = PolicyOrigin::new(PolicySource::Server, None, Some(1));
        let levistras = crate::policy_source::known_server("levistras.acportalstorm.com")
            .expect("the list's Levistras row");
        let known = PolicyOrigin::new(
            PolicySource::KnownServers {
                checked: levistras.checked.clone(),
            },
            None,
            None,
        );
        let doc = |body: &str| parse(&format!("policy_version = 1\n{body}")).expect("valid");
        // Each world: the state every feature reads unless listed, and the ones that differ.
        type Case<'a> = (
            &'a str,
            WorldPolicy,
            PolicyOrigin,
            &'a str,
            Vec<(BotFeature, &'a str)>,
        );
        let cases: Vec<Case> = vec![
            (
                "no policy",
                WorldPolicy::unpublished(),
                PolicyOrigin::unpublished(),
                "Unknown",
                vec![],
            ),
            (
                "[automation] naming some domains",
                doc(
                    "[automation]\nbuff = \"allow\"\nheal = \"allow\"\nvendor = \"allow\"\n\
                     nav = \"interactive-only\"\n",
                ),
                server.clone(),
                "Not allowed",
                vec![
                    (SelfBuff, "Allowed"),
                    (Vitals, "Allowed"),
                    (VendorTrip, "At the keyboard"),
                    (Macros, "Unknown"),
                    (MultiClient, "Unknown"),
                ],
            ),
            (
                "[bots] naming some features",
                doc("[bots]\nself_buff = \"allow\"\ncombat = \"attended\"\nfollow = \"deny\"\n"),
                server.clone(),
                "Unknown",
                vec![
                    (SelfBuff, "Allowed"),
                    (Follow, "Not allowed"),
                    (Combat, "At the keyboard"),
                    (CombatRoute, "At the keyboard"),
                    (CombatRoam, "At the keyboard"),
                    // Hunting while away has no rule of its own and Auto-Combat is kept to the
                    // keyboard.
                    (CombatUnattended, "Not allowed"),
                ],
            ),
            (
                "[bots] with a default",
                doc("[bots]\ndefault = \"allow\"\nloot = \"attended\"\nshop = \"deny\"\n"),
                server.clone(),
                "Allowed",
                vec![
                    (Loot, "At the keyboard"),
                    (Shop, "Not allowed"),
                    (ShopAi, "Not allowed"),
                    (ShopAdvertise, "Not allowed"),
                ],
            ),
            (
                "[automation] allowing every domain and [bots] naming one feature",
                doc("[automation]\ndefault = \"allow\"\n[bots]\nbuff_bot = \"deny\"\n"),
                server.clone(),
                "Allowed",
                vec![
                    (Macros, "Unknown"),
                    (MultiClient, "Unknown"),
                    (ShopAi, "Unknown"),
                    (BuffBot, "Not allowed"),
                    (BuffBotAi, "Not allowed"),
                    (BuffBotAdvertise, "Not allowed"),
                ],
            ),
            (
                "the known servers' Levistras row",
                parse(&levistras.policy).expect("the row reads"),
                known,
                "Not allowed",
                vec![(MultiClient, "Allowed")],
            ),
        ];
        for (name, p, origin, most, differ) in cases {
            for f in BotFeature::ALL {
                let want = differ
                    .iter()
                    .find(|(g, _)| *g == f)
                    .map_or(most, |(_, w)| *w);
                assert_eq!(chip(&p, &origin, f), want, "{name}: {f:?}");
                if want == "Unknown" {
                    assert!(!published_rule(&p, f), "{name}: {f:?}");
                    assert_eq!(
                        gate(&p, &origin, f, None, &GateContext::default()),
                        Gate::Allowed,
                        "{name}: {f:?} is still allowed"
                    );
                }
            }
        }
        // A world with no policy stays allowed for a player killer on a long session too.
        let long = GateContext {
            player_killer: true,
            running_for: std::time::Duration::from_secs(86_400),
        };
        let none = WorldPolicy::unpublished();
        for f in BotFeature::ALL {
            assert!(gate(&none, &PolicyOrigin::unpublished(), f, None, &long).is_allowed());
        }
    }

    #[test]
    fn the_parser_notes_which_tables_the_world_wrote() {
        let bots_only = parse("policy_version = 1\n[bots]\nloot = \"allow\"\n").expect("valid");
        assert!(!bots_only.automation_published && !bots_only.bots.default_published);
        let both = parse(
            "policy_version = 1\n[automation]\nloot = \"allow\"\n[bots]\ndefault = \"deny\"\n",
        )
        .expect("valid");
        assert!(both.automation_published && both.bots.default_published);
        let empty_automation = parse("policy_version = 1\n[automation]\n").expect("valid");
        assert!(empty_automation.automation_published);
    }
}
