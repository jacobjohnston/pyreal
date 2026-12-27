//! DreamWeave's own switch for automation (Rynth), which its owners can turn off for everyone.
//! While RynthSuite is enabled the host asks once in the world
//! ([`pyreal_client_model::server_feed::rynth`]). While the server says it is not allowed, the
//! policy in force is one that denies automation, as a policy the server published would, and
//! what the sources gave ([`crate::policy_source`]) comes back when the server allows it again.
//! No answer means allowed. Threads are not this: [`crate::automation`]'s `threads` keeps them.

use pyreal_client_contract::view::UiRequest;
use pyreal_client_model::server_feed::rynth;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::{PolicyOrigin, PolicySource, WorldPolicy};

/// The policy in force while the server has automation switched off.
const OFF_POLICY: &str = r#"
policy_version = 1
world = "DreamWeave"
[automation]
default = "deny"
session = "deny"
[bots]
default = "deny"
multi_client = "allow"
[notes]
text = "DreamWeave has automation switched off."
"#;

/// What the host keeps of the switch.
#[derive(Debug, Default)]
pub(crate) struct ServerSwitch {
    /// Asked since the character last entered the world.
    asked: bool,
    /// The server's last word this session was that automation is not allowed.
    off: bool,
    /// The policy the sources gave and its origin, kept while the switch's own is in force.
    pub(crate) sourced: Option<(WorldPolicy, PolicyOrigin)>,
}

impl crate::PluginHost {
    /// Whether the server's switch holds automation off now.
    #[must_use]
    pub fn server_switch_off(&self) -> bool {
        self.server_switch.sourced.is_some()
    }

    /// Where the policy the sources gave came from, whichever is in force.
    pub(crate) fn sourced_origin(&self) -> &PolicyOrigin {
        self.server_switch
            .sourced
            .as_ref()
            .map_or(&self.config.policy_origin, |(_, origin)| origin)
    }

    /// One frame: ask DreamWeave once the character stands in the world with RynthSuite enabled,
    /// and put the switch's policy in force or take it out again by the server's last word.
    pub(crate) fn server_switch_step(&mut self, frame: &mut HookFrame<'_>) {
        let feed = &frame.world.server_feed;
        let standing = feed.dreamweave
            && crate::context_of(frame) == crate::Context::World
            && !frame.session.portal_space;
        if frame.world.player.is_none() {
            self.server_switch.asked = false;
        } else if standing && self.automations_allowed && !self.server_switch.asked {
            self.server_switch.asked = true;
            frame.request(UiRequest::DreamWeaveMessage(rynth::subscribe()));
        }
        if let Some(allowed) = feed.rynth.allowed.filter(|_| feed.dreamweave) {
            self.server_switch.off = !allowed;
        }
        match (self.server_switch.off, self.server_switch.sourced.take()) {
            (true, None) => {
                let Ok(policy) = crate::policy_doc::parse(OFF_POLICY) else {
                    return;
                };
                tracing::info!("DreamWeave has automation switched off: automation is held");
                let origin =
                    PolicyOrigin::new(PolicySource::Server, None, crate::policy_source::now_unix());
                let sourced = (
                    std::mem::replace(&mut self.config.policy, policy),
                    std::mem::replace(&mut self.config.policy_origin, origin),
                );
                self.server_switch.sourced = Some(sourced);
                self.policy_changed = true;
            }
            (false, Some((policy, origin))) => {
                tracing::info!("DreamWeave allows automation again");
                self.config.policy = policy;
                self.config.policy_origin = origin;
                self.policy_changed = true;
            }
            (_, kept) => self.server_switch.sourced = kept,
        }
    }

    /// A new session: nothing is known of its server's switch.
    pub(crate) fn forget_server_switch(&mut self) {
        if let Some((policy, origin)) = self.server_switch.sourced.take() {
            self.config.policy = policy;
            self.config.policy_origin = origin;
            self.policy_changed = true;
        }
        self.server_switch = ServerSwitch::default();
    }
}

#[cfg(test)]
mod tests {
    use super::OFF_POLICY;
    use pyreal_plugin_api::{gate, BotFeature, GateContext, PolicyOrigin};

    /// The switch's policy reads, refuses automation with the server's word in its note, and
    /// leaves several characters at once and the client's own features alone.
    #[test]
    fn the_switch_s_policy_refuses_automation_and_nothing_else() {
        let p = crate::policy_doc::parse(OFF_POLICY).expect("a policy");
        let origin = PolicyOrigin::default();
        let ctx = GateContext::default();
        for f in [BotFeature::Combat, BotFeature::Loot, BotFeature::SelfBuff] {
            assert!(gate(&p, &origin, f, None, &ctx).is_refused(), "{f:?}");
        }
        assert!(gate(&p, &origin, BotFeature::MultiClient, None, &ctx).is_allowed());
        assert!(p.allows_feature("enlightenment_calculator"));
        assert_eq!(
            p.notes.as_deref(),
            Some("DreamWeave has automation switched off.")
        );
    }
}
