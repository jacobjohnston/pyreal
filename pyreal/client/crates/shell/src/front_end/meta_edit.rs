//! The Meta panel's editing between the window and the host: the meta open for editing as the
//! panel reads it (RynthAi's meta snapshot), and the panel's commands as the host applies them.

use pyreal_horizon::ui::panels::automation::{
    MetaCmd, MetaEditView, MetaResult, MetaRuleDto, MetaScheduleCmd, MetaScheduleRule,
    MetaScheduleView,
};
use pyreal_plugin_host::automation::files::listing as host_listing;
use pyreal_plugin_host::automation::meta_cmds::{self, MetaCmd as HostCmd};
use pyreal_plugin_host::automation::meta_edit::{
    self as host_edit, af_write, Act, Cond, MetaRule, SaveResult,
};
use pyreal_plugin_host::automation::meta_schedule::{
    Due, RuleSettings, ScheduleCmd, ScheduleView, Trigger,
};
use pyreal_plugin_host::automation::Native;

/// A rule as the panel sees it, with how long ago it ran.
fn dto_of(r: &MetaRule, fired_ms: i64) -> MetaRuleDto {
    MetaRuleDto {
        state: r.state.clone(),
        condition: i32::try_from(r.condition.index()).unwrap_or(0),
        condition_data: r.condition_data.clone(),
        action: i32::try_from(r.action.index()).unwrap_or(0),
        action_data: r.action_data.clone(),
        children: r.children.iter().map(|c| dto_of(c, 99999)).collect(),
        action_children: r.action_children.iter().map(|c| dto_of(c, 99999)).collect(),
        enabled: r.enabled,
        name: r.name.clone(),
        last_fired_ms: fired_ms,
    }
}

/// A rule the panel sent, as RynthAi's `DtoToMetaRule` makes it.
#[must_use]
pub(crate) fn rule_of(d: &MetaRuleDto) -> MetaRule {
    MetaRule {
        state: if d.state.is_empty() {
            "Default".into()
        } else {
            d.state.clone()
        },
        condition: usize::try_from(d.condition)
            .ok()
            .and_then(Cond::from_index)
            .unwrap_or_default(),
        condition_data: d.condition_data.clone(),
        action: usize::try_from(d.action)
            .ok()
            .and_then(Act::from_index)
            .unwrap_or_default(),
        action_data: d.action_data.clone(),
        children: d.children.iter().map(rule_of).collect(),
        action_children: d.action_children.iter().map(rule_of).collect(),
        enabled: d.enabled,
        name: af_write::one_line(&d.name),
        ..MetaRule::default()
    }
}

fn result_of(r: &SaveResult) -> MetaResult {
    MetaResult {
        seq: i64::try_from(r.seq).unwrap_or(i64::MAX),
        ok: r.ok,
        text: r.text.clone(),
        path: r.path.clone(),
    }
}

/// Whole seconds, none below 0.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: clamped seconds.
fn whole(s: f64) -> u32 {
    if s.is_finite() && s > 0.0 {
        s.min(f64::from(u32::MAX)).floor() as u32
    } else {
        0
    }
}

/// How long ago a rule ran, in the panel's milliseconds. One that never ran is 99999.
fn fired_ms(fired: &[(u64, f64)], uid: u64) -> i64 {
    fired.iter().find(|f| f.0 == uid).map_or(99999, |f| {
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: milliseconds.
        let ms = (f.1 * 1000.0).round() as i64;
        ms.clamp(0, 99999)
    })
}

/// What the Meta window's rules and source were written out from. Every load, edit, apply and
/// save counts a result, so it changes whenever the meta open for editing does.
#[derive(Debug)]
struct EditKey {
    saved: u64,
    applied: u64,
    path: String,
    chosen: Option<String>,
    rules: usize,
}

/// The Meta window's data between frames. The rules and the source are written out again only
/// when the meta open for editing changed. The folders are read once a second and the clocks
/// taken only while the window is open.
#[derive(Debug, Default)]
pub(crate) struct EditCache {
    key: Option<EditKey>,
    view: MetaEditView,
    /// When the Meta and routes folders were last listed.
    listed: Option<std::time::Instant>,
    /// The window was open at the last frame.
    shown: bool,
}

/// Puts `new` in `slot`. Whether that changed it.
fn put<T: PartialEq>(slot: &mut T, new: T) -> bool {
    if *slot == new {
        return false;
    }
    *slot = new;
    true
}

impl EditCache {
    /// The meta open for editing as the Meta panel reads it. `shown` says the Meta window or the
    /// Edit Meta Rule window is open.
    pub(crate) fn view(&mut self, native: &Native, shown: bool) -> &MetaEditView {
        let metas = &native.metas;
        let e = &metas.edit;
        let first = self.key.is_none();
        let rewritten = !self.key.as_ref().is_some_and(|k| {
            k.saved == e.saver.last.seq
                && k.applied == e.apply.seq
                && k.path == e.path
                && k.chosen == metas.chosen
                && k.rules == e.rules.len()
        });
        let v = &mut self.view;
        if rewritten {
            v.rules = e.rules.iter().map(|r| dto_of(r, 99999)).collect();
            let mut states: Vec<String> = Vec::new();
            for r in &e.rules {
                if !states.iter().any(|s| host_edit::ci_eq(s, &r.state)) {
                    states.push(r.state.clone());
                }
            }
            if !states.iter().any(|s| host_edit::ci_eq(s, "Default")) {
                states.push("Default".into());
            }
            states.sort_by_key(|s| s.to_lowercase());
            v.states = states;
            v.current_path.clone_from(&e.path);
            v.embedded_nav_keys = e.navs.0.iter().map(|(k, _)| k.clone()).collect();
            v.source_text = if metas.chosen.is_some() {
                af_write::write(&e.rules, &e.navs)
            } else {
                String::new()
            };
            v.apply = result_of(&e.apply);
            v.save = result_of(&e.saver.last);
            self.key = Some(EditKey {
                saved: e.saver.last.seq,
                applied: e.apply.seq,
                path: e.path.clone(),
                chosen: metas.chosen.clone(),
                rules: e.rules.len(),
            });
        }
        v.debug = e.debug;
        let opened = shown && !self.shown;
        self.shown = shown;
        if !(shown || first) {
            return &self.view;
        }
        let look = first
            || opened
            || rewritten
            || self
                .listed
                .is_none_or(|at| at.elapsed() >= host_listing::LOOK_EVERY);
        let mut changed = rewritten;
        if look {
            self.listed = Some(std::time::Instant::now());
            let files = metas
                .dir
                .as_deref()
                .map_or_else(Vec::new, meta_cmds::picker_files);
            let nav_files = metas
                .routes
                .as_deref()
                .map(pyreal_plugin_host::automation::files::navs::list)
                .unwrap_or_default();
            changed |= put(&mut v.files, files) | put(&mut v.nav_files, nav_files);
        }
        for (dto, uid) in v.rules.iter_mut().zip(&e.uids) {
            changed |= put(&mut dto.last_fired_ms, fired_ms(&e.fired, *uid));
        }
        let seen = &metas.seen;
        let watchdog = seen.get("watchdog");
        let state = seen.get("state").as_str().unwrap_or_default();
        if v.current_state != state {
            state.clone_into(&mut v.current_state);
            changed = true;
        }
        changed |= put(
            &mut v.seconds_in_state,
            whole(seen.get("seconds").as_f64().unwrap_or(0.0)),
        );
        changed |= put(
            &mut v.watchdog,
            watchdog.get("state").as_str().map(|s| {
                (
                    s.to_owned(),
                    whole(watchdog.get("left").as_f64().unwrap_or(0.0)),
                )
            }),
        );
        changed |= put(&mut v.cell, native.nav_here().map(|p| p.cell.0));
        // The panel counts on from the schedule's time by its own clock, so a view in which only
        // that time moved is the one it has.
        let mut schedule = schedule_view(&native.meta_schedule_view());
        if let (Some(old), false) = (&v.schedule, changed || look) {
            let now = std::mem::replace(&mut schedule.now_ms, old.now_ms);
            if schedule != *old {
                schedule.now_ms = now;
            }
        }
        v.schedule = Some(schedule);
        &self.view
    }
}

/// A command of the panel's as the host applies it.
#[must_use]
pub(crate) fn host_cmd(c: MetaCmd) -> HostCmd {
    match c {
        MetaCmd::SetDebug(on) => HostCmd::SetDebug(on),
        MetaCmd::SetState(s) => HostCmd::SetState(s),
        MetaCmd::LoadFile(f) => HostCmd::LoadFile(f),
        MetaCmd::SaveFile(f) => HostCmd::SaveFile(f),
        MetaCmd::SetSource(t) => HostCmd::SetSource(t),
        MetaCmd::AddRule(r) => HostCmd::AddRule(rule_of(&r)),
        MetaCmd::UpdateRule {
            index,
            rule,
            keep_name,
        } => HostCmd::UpdateRule {
            index,
            rule: rule_of(&rule),
            keep_name,
        },
        MetaCmd::DeleteRule(i) => HostCmd::DeleteRule(i),
        MetaCmd::MoveUp(i) => HostCmd::MoveUp(i),
        MetaCmd::MoveDown(i) => HostCmd::MoveDown(i),
        MetaCmd::MoveRule { index, up } => HostCmd::MoveRule { index, up },
        MetaCmd::DuplicateRule {
            index,
            rule,
            keep_name,
        } => HostCmd::DuplicateRule {
            index,
            rule: rule_of(&rule),
            keep_name,
        },
        MetaCmd::SetRuleEnabled(i, on) => HostCmd::SetRuleEnabled(i, on),
    }
}

fn settings_of(r: &MetaScheduleRule) -> RuleSettings {
    RuleSettings {
        enabled: r.enabled,
        trigger: Trigger::from_number(i64::from(r.trigger)),
        quest: r.quest.clone(),
        minutes: r.minutes.trim().parse().unwrap_or(0.0),
        meta: r.meta.clone(),
        only_on_meta: r.only_on_meta.clone(),
        repeat: r.repeat,
        fired: r.fired,
        countdown_ends_unix_ms: r.countdown_ends_ms.unwrap_or(0),
    }
}

/// A command of the Schedule view's as the host applies it.
#[must_use]
pub(crate) fn schedule_cmd(c: MetaScheduleCmd) -> ScheduleCmd {
    match c {
        MetaScheduleCmd::Enabled(on) => ScheduleCmd::Enabled(on),
        MetaScheduleCmd::PollMinutes(n) => ScheduleCmd::PollMinutes(n),
        MetaScheduleCmd::MaxWait(n) => ScheduleCmd::MaxWait(n),
        MetaScheduleCmd::MinGap(n) => ScheduleCmd::MinGap(n),
        MetaScheduleCmd::AllowStopped(on) => ScheduleCmd::AllowStopped(on),
        MetaScheduleCmd::Add(r) => ScheduleCmd::Add(settings_of(&r)),
        MetaScheduleCmd::Update(i, r) => ScheduleCmd::Update(i, settings_of(&r)),
        MetaScheduleCmd::Delete(i) => ScheduleCmd::Delete(i),
        MetaScheduleCmd::Move(i, by) => ScheduleCmd::Move(i, by),
        MetaScheduleCmd::RuleEnabled(i, on) => ScheduleCmd::RuleEnabled(i, on),
        MetaScheduleCmd::CountdownStart(i, m) => {
            ScheduleCmd::CountdownStart(i, m.trim().parse::<f64>().ok().filter(|m| *m > 0.0))
        }
        MetaScheduleCmd::CountdownStop(i) => ScheduleCmd::CountdownStop(i),
        MetaScheduleCmd::Reset(i) => ScheduleCmd::Reset(i),
        MetaScheduleCmd::PollNow => ScheduleCmd::PollNow,
    }
}

fn number_text(n: f64) -> String {
    pyreal_plugin_host::automation::files::nav::dotnet_number(n)
}

/// The Meta Manager as the Schedule view reads it.
#[must_use]
pub(crate) fn schedule_view(v: &ScheduleView) -> MetaScheduleView {
    MetaScheduleView {
        enabled: v.enabled,
        poll_minutes: v.poll_minutes,
        max_wait_seconds: v.max_wait_seconds,
        min_gap_seconds: v.min_gap_seconds,
        allow_while_stopped: v.allow_while_stopped,
        polling: v.polling,
        server_disabled: v.server_disabled,
        have_quest_list: v.have_quest_list,
        quest_count: i32::try_from(v.quest_count).unwrap_or(i32::MAX),
        last_poll_ms: v.last_poll_ms,
        last_switch: v.last_switch.clone(),
        last_switch_ms: v.last_switch_ms,
        first_match: v.first_match,
        now_ms: v.now_ms,
        rules: v
            .rules
            .iter()
            .map(|r| MetaScheduleRule {
                enabled: r.settings.enabled,
                trigger: i32::try_from(r.settings.trigger.number()).unwrap_or(0),
                quest: r.settings.quest.clone(),
                minutes: number_text(r.settings.minutes),
                meta: r.settings.meta.clone(),
                only_on_meta: r.settings.only_on_meta.clone(),
                repeat: r.settings.repeat,
                fired: r.settings.fired,
                countdown_ends_ms: (r.settings.countdown_ends_unix_ms > 0)
                    .then_some(r.settings.countdown_ends_unix_ms),
                fire_count: i32::try_from(r.fire_count).unwrap_or(i32::MAX),
                last_fired_ms: r.last_fired_ms,
                due_ms: match r.due {
                    Due::Unknown => None,
                    Due::Never => Some(-1),
                    Due::At(ms) => Some(ms),
                },
                state: r.state.clone(),
            })
            .collect(),
    }
}
