//! The automation features a world may limit in its policy's `[bots]` table
//! (`docs/plugins/policy.md`), and the gate every native activity and plugin action passes before
//! acting.
//!
//! Each feature has its own rule (`allow`, `attended` or `deny`) and runs only where the
//! `[automation]` domains it acts in allow it too: a denied domain refuses the feature, and an
//! `interactive-only` one makes it attended. A world that publishes nothing allows every feature.
//! [`published_rule`] says whether a rule the world published covers a feature at all, so the
//! window can show a feature allowed only for want of one as Unknown.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::permission::AutoDomain;
use crate::policy::{DomainRule, PolicyOrigin, WorldPolicy};

/// What a world allows of one automation feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BotRule {
    Allow,
    /// Only while the player is at the keyboard (input within `attended_minutes`).
    Attended,
    Deny,
}

impl BotRule {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Attended => "attended",
            Self::Deny => "deny",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Allow, Self::Attended, Self::Deny]
            .into_iter()
            .find(|r| r.name() == s)
    }
}

/// One automation feature a world's `[bots]` table names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BotFeature {
    SelfBuff,
    Vitals,
    Loot,
    VendorTrip,
    Follow,
    Macros,
    MultiClient,
    Combat,
    CombatRoute,
    CombatRoam,
    CombatUnattended,
}

impl BotFeature {
    /// Every feature, in the policy document's order.
    pub const ALL: [Self; 11] = [
        Self::SelfBuff,
        Self::Vitals,
        Self::Loot,
        Self::VendorTrip,
        Self::Follow,
        Self::Macros,
        Self::MultiClient,
        Self::Combat,
        Self::CombatRoute,
        Self::CombatRoam,
        Self::CombatUnattended,
    ];

    /// The key a world's `[bots]` table names it by.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::SelfBuff => "self_buff",
            Self::Vitals => "vitals",
            Self::Loot => "loot",
            Self::VendorTrip => "vendor_trip",
            Self::Follow => "follow",
            Self::Macros => "macros",
            Self::MultiClient => "multi_client",
            Self::Combat => "combat",
            Self::CombatRoute => "combat_route",
            Self::CombatRoam => "combat_roam",
            Self::CombatUnattended => "combat_unattended",
        }
    }

    /// The player's name for it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SelfBuff => "Auto-Buff",
            Self::Vitals => "Auto-Heal",
            Self::Loot => "Auto-Loot",
            Self::VendorTrip => "Auto-Sell",
            Self::Follow => "Follow and Assist",
            Self::Macros => "Repeating commands",
            Self::MultiClient => "Several characters at once",
            Self::Combat => "Auto-Combat",
            Self::CombatRoute => "Hunting a route",
            Self::CombatRoam => "Hunting an area",
            Self::CombatUnattended => "Keep Hunting While I Am Away",
        }
    }

    /// The `[automation]` domains its actions use. `macros` has none of its own: each command it
    /// sends is gated by its own domain.
    #[must_use]
    pub const fn domains(self) -> &'static [AutoDomain] {
        use AutoDomain::{Buff, Combat, Craft, Heal, Loot, Nav, Support, Vendor};
        match self {
            Self::SelfBuff => &[Buff],
            Self::Vitals => &[Heal, Buff],
            Self::Loot => &[Loot, Craft],
            Self::VendorTrip => &[Vendor, Nav],
            Self::Follow => &[Nav, Support],
            Self::Macros | Self::MultiClient => &[],
            Self::Combat => &[Combat, Heal, Buff, Nav],
            Self::CombatRoute | Self::CombatRoam => &[Nav],
            Self::CombatUnattended => &[Nav, Buff, Loot],
        }
    }

    /// The feature it runs inside, which must be allowed too.
    #[must_use]
    pub const fn needs(self) -> Option<Self> {
        match self {
            Self::CombatRoute | Self::CombatRoam | Self::CombatUnattended => Some(Self::Combat),
            _ => None,
        }
    }

    /// The feature whose switch takes it down with it: Keep Hunting While I Am Away is an option
    /// of Auto-Combat. Every other switch stands on its own, though a world must still allow what
    /// it [`needs`](Self::needs).
    #[must_use]
    pub const fn goes_with(self) -> Option<Self> {
        match self {
            Self::CombatRoute | Self::CombatRoam => None,
            _ => self.needs(),
        }
    }

    /// What a world must allow besides it for it to run. Nothing is locked on for it.
    #[must_use]
    pub const fn needs_allowed(self) -> &'static [Self] {
        match self {
            Self::Combat => &[Self::Vitals],
            _ => &[],
        }
    }

    /// The features turned on with it. Each stays on, and can be turned off, by its own switch:
    /// Auto-Heal comes with each of the dashboard's switches and stays on when they go off, so
    /// the bot keeps healing and recharging items with none of them on.
    #[must_use]
    pub const fn brings(self) -> &'static [Self] {
        match self {
            Self::Combat | Self::CombatRoute | Self::CombatRoam | Self::SelfBuff | Self::Loot => {
                &[Self::Vitals]
            }
            _ => &[],
        }
    }

    /// Whether it runs while nobody is at the keyboard. For such a feature an `attended` rule of its
    /// own, or a domain it acts in kept to the keyboard, refuses it; the `attended` rule of the
    /// feature it runs inside does not, as lifting that is what it is for.
    #[must_use]
    pub const fn runs_unattended(self) -> bool {
        matches!(self, Self::CombatUnattended)
    }

    /// Whether it acts in the world, and so falls under the player killer and session limits.
    #[must_use]
    pub const fn acts_in_world(self) -> bool {
        !matches!(self, Self::MultiClient)
    }

    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == key)
    }
}

/// How long `attended` lasts after the player's last input, when the world does not say.
pub const DEFAULT_ATTENDED_MINUTES: u32 = 10;

/// A world's `[bots]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotPolicy {
    /// The rule for each feature the table names, by key; keys this client does not have are kept.
    pub rules: BTreeMap<String, BotRule>,
    /// The rule for a feature it does not name.
    pub default: BotRule,
    /// Whether the world wrote `default` (`false`: it is the built-in `allow`).
    pub default_published: bool,
    /// How long `attended` lasts after the player's last key, click or camera move.
    pub attended_minutes: u32,
    /// The longest an automation session may run, in hours (0: no limit).
    pub max_session_hours: u32,
    /// The least time between two adverts in local chat, in minutes (0: the client's own).
    pub advertise_minutes: u32,
}

impl BotPolicy {
    /// No `[bots]` table: every feature allowed, as far as its domains allow it.
    #[must_use]
    pub fn unpublished() -> Self {
        Self {
            rules: BTreeMap::new(),
            default: BotRule::Allow,
            default_published: false,
            attended_minutes: DEFAULT_ATTENDED_MINUTES,
            max_session_hours: 0,
            advertise_minutes: 0,
        }
    }

    /// The table's own rule for `feature`.
    #[must_use]
    pub fn rule(&self, feature: BotFeature) -> BotRule {
        self.rules
            .get(feature.key())
            .copied()
            .unwrap_or(self.default)
    }

    /// How long `attended` lasts.
    #[must_use]
    pub fn attended_for(&self) -> Duration {
        Duration::from_secs(u64::from(self.attended_minutes) * 60)
    }
}

impl Default for BotPolicy {
    fn default() -> Self {
        Self::unpublished()
    }
}

/// What the gate knows of the moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GateContext {
    /// Whether the character is a player killer.
    pub player_killer: bool,
    /// How long the automation session has run.
    pub running_for: Duration,
}

/// Why the gate limited a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The feature's own `[bots]` rule (or that of the feature it runs inside).
    Feature(BotFeature),
    /// An `[automation]` domain it acts in.
    Domain(AutoDomain),
    /// `pk_automation = false` and the character is a player killer.
    PlayerKiller,
    /// `max_session_hours` has run out.
    SessionLimit(u32),
    /// An `[automation]` domain it acts in is kept to the keyboard, and the feature runs while
    /// nobody is there.
    KeyboardOnly(AutoDomain),
    /// The feature it runs inside is kept to the keyboard and the world names no rule of its own
    /// for it, and it runs while nobody is there.
    InsideKeyboardOnly(BotFeature),
}

/// What the player reads for a limited domain, after "automated".
const fn domain_phrase(d: AutoDomain) -> &'static str {
    match d {
        AutoDomain::Loot => "looting",
        AutoDomain::Buff => "buffing",
        AutoDomain::Heal => "healing",
        AutoDomain::Combat => "fighting",
        AutoDomain::Nav => "movement",
        AutoDomain::Vendor => "vendor trades",
        AutoDomain::Craft => "crafting",
        AutoDomain::Trade => "trades with players",
        AutoDomain::Social => "chat",
        AutoDomain::Support => "spells on other characters",
    }
}

/// The line for a domain kept to the keyboard.
fn keyboard_only(d: AutoDomain) -> String {
    format!(
        "This server requires attended play for automated {}.",
        domain_phrase(d)
    )
}

/// The line for a feature kept to the keyboard that another runs inside.
fn inside_keyboard_only(f: BotFeature) -> String {
    format!("This server requires attended play for {}.", f.name())
}

/// The gate's answer, with why and where the rule came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    Allowed,
    /// Allowed only while the player is at the keyboard.
    AtTheKeyboard {
        reason: Reason,
        origin: PolicyOrigin,
    },
    NotAllowed {
        reason: Reason,
        origin: PolicyOrigin,
    },
}

impl Gate {
    /// The line the player reads (none when allowed).
    #[must_use]
    pub fn sentence(&self) -> Option<String> {
        Some(match self {
            Self::Allowed => return None,
            Self::AtTheKeyboard { reason, .. } => match reason {
                Reason::Feature(f) => format!(
                    "This server requires attended play for {}.",
                    f.name()
                ),
                Reason::Domain(d) => format!(
                    "This server requires attended play for automated {}.",
                    domain_phrase(*d)
                ),
                Reason::KeyboardOnly(d) => keyboard_only(*d),
                Reason::InsideKeyboardOnly(f) => inside_keyboard_only(*f),
                Reason::PlayerKiller | Reason::SessionLimit(_) => {
                    "This server requires attended play for this feature.".to_owned()
                }
            },
            Self::NotAllowed { reason, .. } => match reason {
                Reason::Feature(f) => format!("This server blocks {}.", f.name()),
                Reason::Domain(d) => format!(
                    "This server blocks automated {}.",
                    domain_phrase(*d)
                ),
                Reason::PlayerKiller => {
                    "This server blocks automation while you are PK."
                        .to_owned()
                }
                Reason::SessionLimit(1) => {
                    "This server limits continuous automation to 1 hour. The timer starts when the first feature is enabled and resets when all features are off.".to_owned()
                }
                Reason::SessionLimit(h) => {
                    format!("This server limits continuous automation to {h} hours. The timer starts when the first feature is enabled and resets when all features are off.")
                }
                Reason::KeyboardOnly(d) => keyboard_only(*d),
                Reason::InsideKeyboardOnly(f) => inside_keyboard_only(*f),
            },
        })
    }

    #[must_use]
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed)
    }

    #[must_use]
    pub fn is_refused(&self) -> bool {
        matches!(self, Self::NotAllowed { .. })
    }
}

/// Whether `feature` may run, and `action` (an action it is about to take in that domain, if any)
/// with it. Called when the player turns a feature on, before each action, and whenever the policy,
/// the attended timer or the character's player killer status changes.
#[must_use]
pub fn gate(
    policy: &WorldPolicy,
    origin: &PolicyOrigin,
    feature: BotFeature,
    action: Option<AutoDomain>,
    ctx: &GateContext,
) -> Gate {
    let refuse = |reason| Gate::NotAllowed {
        reason,
        origin: origin.clone(),
    };
    let chain: Vec<BotFeature> = feature.needs().into_iter().chain([feature]).collect();
    let domains: Vec<AutoDomain> = chain
        .iter()
        .flat_map(|f| f.domains().iter().copied())
        .chain(action)
        .collect();
    if let Some(f) = chain
        .iter()
        .find(|f| policy.bots.rule(**f) == BotRule::Deny)
    {
        return refuse(Reason::Feature(*f));
    }
    if let Some(d) = domains
        .iter()
        .find(|d| policy.rule(**d) == DomainRule::Deny)
    {
        return refuse(Reason::Domain(*d));
    }
    if feature.acts_in_world() {
        if ctx.player_killer && !policy.pk_automation {
            return refuse(Reason::PlayerKiller);
        }
        let hours = policy.bots.max_session_hours;
        if hours > 0 && ctx.running_for >= Duration::from_secs(u64::from(hours) * 3600) {
            return refuse(Reason::SessionLimit(hours));
        }
    }
    if feature.runs_unattended() {
        let own = policy.bots.rules.contains_key(feature.key()) || policy.bots.default_published;
        if own && policy.bots.rule(feature) == BotRule::Attended {
            return refuse(Reason::Feature(feature));
        }
        if let Some(inside) = feature
            .needs()
            .filter(|f| !own && policy.bots.rule(*f) == BotRule::Attended)
        {
            return refuse(Reason::InsideKeyboardOnly(inside));
        }
        return match domains
            .iter()
            .find(|d| policy.rule(**d) == DomainRule::InteractiveOnly)
        {
            Some(d) => refuse(Reason::KeyboardOnly(*d)),
            None => Gate::Allowed,
        };
    }
    let attended = chain
        .iter()
        .find(|f| policy.bots.rule(**f) == BotRule::Attended)
        .map(|f| Reason::Feature(*f))
        .or_else(|| {
            domains
                .iter()
                .find(|d| policy.rule(**d) == DomainRule::InteractiveOnly)
                .map(|d| Reason::Domain(*d))
        });
    match attended {
        Some(reason) => Gate::AtTheKeyboard {
            reason,
            origin: origin.clone(),
        },
        None => Gate::Allowed,
    }
}

/// One of RynthSuite's features that answer other players' tells. A world names each in its
/// `[bots]` table like the features above; none of them runs inside the engine's switches, so the
/// client asks [`tell_gate`] before it answers or acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TellFeature {
    /// The Trade Shop: buyers ask for prices by tell and the shop sells them items.
    Shop,
    /// The Trade Shop's adverts on a chat channel.
    ShopAdvertise,
    /// The buff bot: a player tells a keyword and is buffed.
    BuffBot,
}

impl TellFeature {
    pub const ALL: [Self; 3] = [Self::Shop, Self::ShopAdvertise, Self::BuffBot];

    /// The key a world's `[bots]` table names it by.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Shop => "shop",
            Self::ShopAdvertise => "shop_advertise",
            Self::BuffBot => "buff_bot",
        }
    }

    /// The player's name for it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shop => "the Trade Shop",
            Self::ShopAdvertise => "Trade Shop advertisements",
            Self::BuffBot => "Buff Bot",
        }
    }

    /// The `[automation]` domains its actions use.
    #[must_use]
    pub const fn domains(self) -> &'static [AutoDomain] {
        match self {
            Self::Shop => &[AutoDomain::Trade, AutoDomain::Social],
            Self::ShopAdvertise => &[AutoDomain::Social],
            Self::BuffBot => &[AutoDomain::Support, AutoDomain::Social],
        }
    }

    /// The feature it runs inside, which must be allowed too.
    #[must_use]
    pub const fn needs(self) -> Option<Self> {
        match self {
            Self::ShopAdvertise => Some(Self::Shop),
            _ => None,
        }
    }

    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == key)
    }
}

/// Whether `feature` may answer and act now, with the player at the keyboard or not: `None` when
/// it may, else the line the player reads. A `deny` of its own or a domain refuses it, `attended`
/// or an `interactive-only` domain keeps it to the keyboard, and a player killer runs it only where
/// the world allows a player killer to automate.
#[must_use]
pub fn tell_gate(
    policy: &WorldPolicy,
    feature: TellFeature,
    at_keyboard: bool,
    player_killer: bool,
) -> Option<String> {
    let chain: Vec<TellFeature> = feature.needs().into_iter().chain([feature]).collect();
    let rule = |f: TellFeature| {
        policy
            .bots
            .rules
            .get(f.key())
            .copied()
            .unwrap_or(policy.bots.default)
    };
    if let Some(f) = chain.iter().find(|f| rule(**f) == BotRule::Deny) {
        return Some(format!("This server blocks {}.", f.name()));
    }
    let domains = chain.iter().flat_map(|f| f.domains().iter().copied());
    if let Some(d) = domains
        .clone()
        .find(|d| policy.rule(*d) == DomainRule::Deny)
    {
        return Some(format!(
            "This server blocks automated {}.",
            domain_phrase(d)
        ));
    }
    if player_killer && !policy.pk_automation {
        return Some("This server blocks automation while you are PK.".to_owned());
    }
    if at_keyboard {
        return None;
    }
    if let Some(f) = chain.iter().find(|f| rule(**f) == BotRule::Attended) {
        return Some(format!(
            "This server requires attended play for {}.",
            f.name()
        ));
    }
    domains
        .into_iter()
        .find(|d| policy.rule(*d) == DomainRule::InteractiveOnly)
        .map(keyboard_only)
}

/// Whether a rule the world published covers `feature`: its `[bots]` table names the feature or
/// has a `default`, or the feature acts in domains and the world has an `[automation]` table.
/// When none does and [`gate`] answers Allowed, the window shows the feature as Unknown; the gate
/// is not changed by it.
#[must_use]
pub fn published_rule(policy: &WorldPolicy, feature: BotFeature) -> bool {
    policy.published
        && (policy.bots.rules.contains_key(feature.key())
            || policy.bots.default_published
            || (policy.automation_published && !feature.domains().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::{
        gate, published_rule, tell_gate, BotFeature, BotRule, Gate, GateContext, Reason,
        TellFeature,
    };
    use crate::permission::AutoDomain;
    use crate::policy::{DomainRule, PolicyOrigin, PolicySource, WorldPolicy};
    use std::collections::BTreeMap;
    use std::time::Duration;

    fn origin() -> PolicyOrigin {
        PolicyOrigin::new(PolicySource::Server, None, Some(1_700_000_000))
    }

    fn allowing() -> WorldPolicy {
        let mut p = WorldPolicy::published(BTreeMap::new());
        p.default = DomainRule::Allow;
        p
    }

    #[test]
    fn keys_are_unique_lowercase_and_listed_in_the_policy_doc_and_rules_round_trip() {
        let doc = include_str!("../../../docs/plugins/policy.md");
        for (i, f) in BotFeature::ALL.iter().enumerate() {
            assert!(f.key().bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            assert!(BotFeature::ALL[..i].iter().all(|o| o.key() != f.key()));
            assert_eq!(BotFeature::parse(f.key()), Some(*f));
            assert!(
                doc.contains(&format!("`{}`", f.key())),
                "docs/plugins/policy.md lists `{}`",
                f.key()
            );
            assert!(
                !f.name().contains('\u{2014}'),
                "{} has no em-dash",
                f.name()
            );
        }
        for r in [BotRule::Allow, BotRule::Attended, BotRule::Deny] {
            assert_eq!(BotRule::parse(r.name()), Some(r));
        }
        assert_eq!(BotRule::parse("interactive-only"), None);
    }

    #[test]
    fn a_world_with_no_policy_allows_every_feature_and_action() {
        let p = WorldPolicy::unpublished();
        let ctx = GateContext {
            player_killer: true,
            running_for: Duration::from_secs(86_400 * 7),
        };
        for f in BotFeature::ALL {
            for d in AutoDomain::ALL.into_iter().map(Some).chain([None]) {
                assert_eq!(
                    gate(&p, &PolicyOrigin::unpublished(), f, d, &ctx),
                    Gate::Allowed,
                    "{f:?} {d:?}"
                );
            }
        }
    }

    #[test]
    fn a_published_rule_covers_a_feature_by_name_by_default_or_by_its_domains() {
        let none = WorldPolicy::unpublished();
        assert!(BotFeature::ALL.iter().all(|f| !published_rule(&none, *f)));
        // Rules not from the world cover nothing.
        let mut unpublished = WorldPolicy::unpublished();
        unpublished.bots.rules.insert("loot".into(), BotRule::Allow);
        assert!(!published_rule(&unpublished, BotFeature::Loot));
        // A `[bots]` table alone covers what it names.
        let mut named = WorldPolicy::unpublished();
        named.published = true;
        named.bots.rules.insert("loot".into(), BotRule::Allow);
        assert!(published_rule(&named, BotFeature::Loot));
        assert!(!published_rule(&named, BotFeature::SelfBuff));
        // Its default covers every feature.
        named.bots.default_published = true;
        assert!(BotFeature::ALL.iter().all(|f| published_rule(&named, *f)));
        // An `[automation]` table covers every feature that acts in a domain.
        let domains = allowing();
        for f in BotFeature::ALL {
            assert_eq!(
                published_rule(&domains, f),
                !f.domains().is_empty(),
                "{f:?}"
            );
        }
    }

    /// Every feature against every domain rule: its own rule, then each domain it acts in.
    #[test]
    fn every_feature_and_domain_combination() {
        let rules = [BotRule::Allow, BotRule::Attended, BotRule::Deny];
        let domain_rules = [
            DomainRule::Allow,
            DomainRule::InteractiveOnly,
            DomainRule::Deny,
        ];
        let ctx = GateContext::default();
        for f in BotFeature::ALL {
            for own in rules {
                for d in AutoDomain::ALL {
                    for dr in domain_rules {
                        let mut p = allowing();
                        p.bots.rules.insert(f.key().into(), own);
                        p.automation.insert(d, dr);
                        let got = gate(&p, &origin(), f, None, &ctx);
                        let uses = f
                            .needs()
                            .into_iter()
                            .chain([f])
                            .any(|g| g.domains().contains(&d));
                        let away = f.runs_unattended();
                        let want = match (own, uses, dr) {
                            (BotRule::Deny, ..) => "refused",
                            (_, true, DomainRule::Deny) => "refused",
                            (BotRule::Attended, ..) if away => "refused",
                            (BotRule::Attended, ..) => "attended",
                            (_, true, DomainRule::InteractiveOnly) if away => "refused",
                            (_, true, DomainRule::InteractiveOnly) => "attended",
                            _ => "allowed",
                        };
                        let is = match &got {
                            Gate::Allowed => "allowed",
                            Gate::AtTheKeyboard { .. } => "attended",
                            Gate::NotAllowed { .. } => "refused",
                        };
                        assert_eq!(is, want, "{f:?} = {own:?}, {d:?} = {dr:?}: {got:?}");
                        if let Gate::NotAllowed { reason, origin: o }
                        | Gate::AtTheKeyboard { reason, origin: o } = &got
                        {
                            assert_eq!(o.source, PolicySource::Server);
                            let expected = match (own, uses, dr) {
                                (BotRule::Deny, ..) => Reason::Feature(f),
                                (_, true, DomainRule::Deny) => Reason::Domain(d),
                                (BotRule::Attended, ..) => Reason::Feature(f),
                                _ if away => Reason::KeyboardOnly(d),
                                _ => Reason::Domain(d),
                            };
                            assert_eq!(*reason, expected, "{f:?} {d:?}");
                        }
                        // An action in a denied domain is refused whatever the feature uses.
                        if dr == DomainRule::Deny {
                            assert!(gate(&p, &origin(), f, Some(d), &ctx).is_refused());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_refused_feature_says_why_and_where_from_and_its_children_are_refused_too() {
        let mut p = allowing();
        p.bots.rules.insert("combat".into(), BotRule::Deny);
        p.bots
            .rules
            .insert("combat_unattended".into(), BotRule::Allow);
        let g = gate(
            &p,
            &origin(),
            BotFeature::CombatUnattended,
            None,
            &GateContext::default(),
        );
        assert_eq!(
            g,
            Gate::NotAllowed {
                reason: Reason::Feature(BotFeature::Combat),
                origin: origin()
            }
        );
        assert_eq!(
            g.sentence().as_deref(),
            Some("This server blocks Auto-Combat.")
        );
        // An attended parent makes the child attended.
        p.bots.rules.insert("combat".into(), BotRule::Attended);
        assert!(matches!(
            gate(
                &p,
                &origin(),
                BotFeature::CombatRoam,
                None,
                &GateContext::default()
            ),
            Gate::AtTheKeyboard {
                reason: Reason::Feature(BotFeature::Combat),
                ..
            }
        ));
    }

    /// Keep Hunting While I Am Away needs `combat` not denied and its own rule allowed: Auto-Combat
    /// kept to the keyboard does not hold it back, and its own `attended` or a domain kept to the
    /// keyboard refuses it, each with its own line.
    #[test]
    fn hunting_while_away_answers_to_its_own_rule_over_combat_kept_to_the_keyboard() {
        let away = |p: &WorldPolicy| {
            gate(
                p,
                &origin(),
                BotFeature::CombatUnattended,
                None,
                &GateContext::default(),
            )
        };
        let mut p = allowing();
        p.bots.rules.insert("combat".into(), BotRule::Attended);
        p.bots
            .rules
            .insert("combat_unattended".into(), BotRule::Deny);
        assert_eq!(
            away(&p).sentence().as_deref(),
            Some("This server blocks Keep Hunting While I Am Away.")
        );
        p.bots
            .rules
            .insert("combat_unattended".into(), BotRule::Allow);
        assert!(
            away(&p).is_allowed(),
            "combat at the keyboard, away allowed"
        );
        assert!(matches!(
            gate(
                &p,
                &origin(),
                BotFeature::Combat,
                None,
                &GateContext::default()
            ),
            Gate::AtTheKeyboard { .. }
        ));
        p.bots
            .rules
            .insert("combat_unattended".into(), BotRule::Attended);
        assert_eq!(
            away(&p),
            Gate::NotAllowed {
                reason: Reason::Feature(BotFeature::CombatUnattended),
                origin: origin()
            }
        );
        p.bots
            .rules
            .insert("combat_unattended".into(), BotRule::Allow);
        p.automation
            .insert(AutoDomain::Nav, DomainRule::InteractiveOnly);
        let g = away(&p);
        assert_eq!(
            g.sentence().as_deref(),
            Some("This server requires attended play for automated movement.")
        );
        assert!(g.is_refused());
        p.automation.insert(AutoDomain::Nav, DomainRule::Allow);
        // A world that keeps Auto-Combat to the keyboard and names no rule for hunting away
        // does not allow it; a `default` it wrote counts as a rule of its own.
        p.bots.rules.remove("combat_unattended");
        assert_eq!(
            away(&p),
            Gate::NotAllowed {
                reason: Reason::InsideKeyboardOnly(BotFeature::Combat),
                origin: origin()
            }
        );
        assert_eq!(
            away(&p).sentence().as_deref(),
            Some("This server requires attended play for Auto-Combat.")
        );
        p.bots.default = BotRule::Allow;
        p.bots.default_published = true;
        assert!(away(&p).is_allowed());
        p.bots.default_published = false;
        p.bots.rules.insert("combat".into(), BotRule::Allow);
        assert!(
            away(&p).is_allowed(),
            "Auto-Combat allowed, no rule for away"
        );
        p.bots.rules.insert("combat".into(), BotRule::Deny);
        assert_eq!(
            away(&p).sentence().as_deref(),
            Some("This server blocks Auto-Combat.")
        );
    }

    #[test]
    fn the_default_covers_features_the_table_does_not_name() {
        let mut p = allowing();
        p.bots.default = BotRule::Attended;
        p.bots.rules.insert("loot".into(), BotRule::Allow);
        let ctx = GateContext::default();
        assert!(gate(&p, &origin(), BotFeature::Loot, None, &ctx).is_allowed());
        assert!(matches!(
            gate(&p, &origin(), BotFeature::Follow, None, &ctx),
            Gate::AtTheKeyboard { .. }
        ));
    }

    #[test]
    fn player_killers_and_long_sessions_are_refused_where_the_world_says() {
        let mut p = allowing();
        p.pk_automation = false;
        p.bots.max_session_hours = 4;
        let pk = GateContext {
            player_killer: true,
            running_for: Duration::ZERO,
        };
        let g = gate(&p, &origin(), BotFeature::SelfBuff, None, &pk);
        assert_eq!(
            g.sentence().as_deref(),
            Some("This server blocks automation while you are PK.")
        );
        assert!(
            gate(&p, &origin(), BotFeature::MultiClient, None, &pk).is_allowed(),
            "several characters at once does not act in the world"
        );
        let long = GateContext {
            player_killer: false,
            running_for: Duration::from_secs(4 * 3600),
        };
        let g = gate(&p, &origin(), BotFeature::Loot, None, &long);
        assert!(matches!(
            g,
            Gate::NotAllowed {
                reason: Reason::SessionLimit(4),
                ..
            }
        ));
        let short = GateContext {
            running_for: Duration::from_secs(4 * 3600 - 1),
            ..long
        };
        assert!(gate(&p, &origin(), BotFeature::Loot, None, &short).is_allowed());
    }

    #[test]
    fn sentences_for_the_player() {
        let at = |reason| {
            Gate::AtTheKeyboard {
                reason,
                origin: origin(),
            }
            .sentence()
            .unwrap()
        };
        assert_eq!(
            at(Reason::Feature(BotFeature::Follow)),
            "This server requires attended play for Follow and Assist."
        );
        assert_eq!(
            at(Reason::Domain(AutoDomain::Combat)),
            "This server requires attended play for automated fighting."
        );
        assert_eq!(Gate::Allowed.sentence(), None);
    }

    #[test]
    fn a_world_refuses_the_shop_and_the_buff_bot_by_their_own_keys_or_their_domains() {
        let open = WorldPolicy::unpublished();
        for f in TellFeature::ALL {
            assert_eq!(tell_gate(&open, f, false, false), None, "{}", f.key());
            assert_eq!(TellFeature::parse(f.key()), Some(f));
        }
        let mut p = WorldPolicy::unpublished();
        p.bots.rules.insert("buff_bot".into(), BotRule::Deny);
        p.bots.rules.insert("shop".into(), BotRule::Attended);
        assert_eq!(
            tell_gate(&p, TellFeature::BuffBot, true, false).as_deref(),
            Some("This server blocks Buff Bot.")
        );
        assert_eq!(tell_gate(&p, TellFeature::Shop, true, false), None);
        assert_eq!(
            tell_gate(&p, TellFeature::Shop, false, false).as_deref(),
            Some("This server requires attended play for the Trade Shop.")
        );
        // Adverts need the shop allowed too.
        p.bots.rules.insert("shop".into(), BotRule::Deny);
        assert_eq!(
            tell_gate(&p, TellFeature::ShopAdvertise, true, false).as_deref(),
            Some("This server blocks the Trade Shop.")
        );
        let mut d = WorldPolicy::unpublished();
        d.automation.insert(AutoDomain::Trade, DomainRule::Deny);
        d.automation
            .insert(AutoDomain::Support, DomainRule::InteractiveOnly);
        assert_eq!(
            tell_gate(&d, TellFeature::Shop, true, false).as_deref(),
            Some("This server blocks automated trades with players.")
        );
        assert_eq!(tell_gate(&d, TellFeature::BuffBot, true, false), None);
        assert_eq!(
            tell_gate(&d, TellFeature::BuffBot, false, false).as_deref(),
            Some("This server requires attended play for automated spells on other characters.")
        );
        let mut pk = WorldPolicy::unpublished();
        pk.pk_automation = false;
        assert!(tell_gate(&pk, TellFeature::BuffBot, true, true).is_some());
        // A world's default covers both.
        let mut none = WorldPolicy::unpublished();
        none.bots.default = BotRule::Deny;
        assert!(tell_gate(&none, TellFeature::Shop, true, false).is_some());
    }
}
