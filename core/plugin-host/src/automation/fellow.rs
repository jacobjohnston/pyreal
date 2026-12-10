//! RynthAi's Auto Fellowship Management: a closed fellowship that a meta creates is opened.
//!
//! That is all RynthAi's does. No one is invited, asked or dismissed.

use pyreal_automation::{Phase, World as _};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::{gate, AutoDomain, BotFeature, Gate, Value};

use super::{Native, NATIVE};

/// How long a fellowship asked for is waited for.
const WAIT_SECONDS: f64 = 15.0;

/// The `[fellowship]` settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FellowSettings {
    /// `manage` (Auto Fellowship Management).
    pub manage: bool,
    /// `open_on_create` (Open fellowship on create), while managing.
    pub open_on_create: bool,
}

impl Default for FellowSettings {
    fn default() -> Self {
        Self {
            manage: false,
            open_on_create: true,
        }
    }
}

impl FellowSettings {
    /// The settings the character's `[fellowship]` table holds.
    #[must_use]
    pub fn read(t: &toml::Table) -> Self {
        let d = Self::default();
        let flag = |k: &str, d: bool| t.get(k).and_then(toml::Value::as_bool).unwrap_or(d);
        Self {
            manage: flag("manage", d.manage),
            open_on_create: flag("open_on_create", d.open_on_create),
        }
    }
}

/// The fellowship a meta just asked for, waiting to be opened.
#[derive(Debug, Default)]
pub struct Fellow {
    pub settings: FellowSettings,
    /// Waited for until then (frame time).
    until: Option<f64>,
}

impl Fellow {
    /// With the settings the character's `[fellowship]` table holds.
    #[must_use]
    pub fn new(table: &toml::Table) -> Self {
        Self {
            settings: FellowSettings::read(table),
            until: None,
        }
    }

    /// The player's Stop All or Panic.
    pub fn cancel(&mut self) {
        self.until = None;
    }
}

impl Native {
    /// The fellowship settings in force and into the character's file.
    pub(super) fn set_fellow_settings(&mut self, s: FellowSettings) -> Result<(), String> {
        self.fellow.settings = s;
        let mut t = self.doc.section("fellowship");
        t.insert("manage".into(), s.manage.into());
        t.insert("open_on_create".into(), s.open_on_create.into());
        self.doc.set_section("fellowship", t);
        self.keep_settings("Fellowship management")
    }

    /// Whether the world and the player's switches let a fellowship be opened now.
    fn may_manage_fellowship(&self) -> bool {
        let s = self.fellow.settings;
        if !s.manage
            || !s.open_on_create
            || !self.engine.is_allowed()
            || matches!(self.engine.phase(), Phase::Paused { .. })
        {
            return false;
        }
        let policy = self.world.policy();
        let ctx = self.engine.status().context;
        match gate(
            policy,
            self.world.policy_origin(),
            BotFeature::Macros,
            Some(AutoDomain::Social),
            &ctx,
        ) {
            Gate::Allowed => true,
            Gate::AtTheKeyboard { .. } => self.engine.input_within(policy.bots.attended_for()),
            _ => false,
        }
    }

    /// `asked`: a meta queued a fellowship's creation since the last frame.
    pub(super) fn fellow_step(
        &mut self,
        asked: bool,
        frame: &HookFrame<'_>,
        actions: &mut crate::actions::ActionQueue,
    ) {
        if asked && frame.view.fellowship().is_none() && self.may_manage_fellowship() {
            self.fellow.until = Some(frame.local_time + WAIT_SECONDS);
        }
        let Some(until) = self.fellow.until else {
            return;
        };
        if frame.local_time > until || !self.may_manage_fellowship() {
            self.fellow.until = None;
            return;
        }
        let Some(f) = frame.view.fellowship() else {
            return;
        };
        self.fellow.until = None;
        let mine = frame.world.player.is_some_and(|me| f.leader == me);
        if !mine || f.open_fellow {
            return;
        }
        let sent = crate::actions::plan("social.fellowship_openness", &Value::map(), frame)
            .and_then(|plan| actions.push(NATIVE, plan, frame.local_time));
        let name = &f.name;
        self.tell(match sent {
            Ok(_) => format!("Fellowship management opened {name}."),
            Err(why) => format!("Fellowship management could not open {name}. {why}"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::FellowSettings;

    #[test]
    fn nothing_is_managed_until_asked() {
        let read = |text: &str| FellowSettings::read(&text.parse().expect("toml"));
        assert_eq!(
            read(""),
            FellowSettings {
                manage: false,
                open_on_create: true
            }
        );
        assert!(read("manage = true").manage);
        assert!(!read("open_on_create = false").open_on_create);
    }
}
