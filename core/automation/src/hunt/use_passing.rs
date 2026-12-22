//! Use When Passing (RynthAi's `NavUseWhenPassing`): while a route runs, a listed object it
//! passes is used once, such as the Crystalline dungeons' Crystals, levers and switches. The
//! listed object nearest the character across the ground within the reach and about the same
//! height is picked. The route stops, the use goes out, and the route waits for its answer, the
//! object leaving or [`WAIT`], then goes on. The same object is not used again for [`COOLDOWN`],
//! whether or not the use went out, so one that stays put is not used on every pass.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::AutoDomain;

use super::{RouteKind, Sent, State};
use crate::action::{Action, ActionKind};
use crate::activity::{Answer, Step, GAVE_WAY, LET_GO};
use crate::combat::Listed;
use crate::command::Command;
use crate::world::{Observation, Place};

/// The same object is not used again for this long (`CooldownMs`).
pub const COOLDOWN: Duration = Duration::from_secs(60);
/// After the use goes out, the route waits at most this long (`WaitMs`).
pub const WAIT: Duration = Duration::from_secs(4);
/// A picked object whose use can't go out this long is let go (`SendWaitMaxMs`).
pub const SEND_WAIT_MOST: Duration = Duration::from_secs(2);
/// How often the objects about are looked through (`ScanEveryMs`).
pub const SCAN_EVERY: Duration = Duration::from_millis(500);
/// The most height difference, metres, to an object that counts as passed (`MaxHeightDiff`).
pub const MOST_HEIGHT: f32 = 3.0;
/// The reach, yards, and its bounds (`ReachYardsDefault`, `ReachYardsMin`, `ReachYardsMax`).
pub const REACH_YARDS: f32 = 5.0;
pub const REACH_YARDS_BOUNDS: (f32, f32) = (1.0, 20.0);
const YARD: f32 = 0.9144;
/// [`UsePassing::done_why`] when the use never went out (`NotSentWhy`).
pub const NOT_SENT: &str = "the use request failed to send";

/// The reach in bounds; NaN is the default (`ClampReach`).
#[must_use]
pub fn clamp_reach(yards: f32) -> f32 {
    if yards.is_nan() {
        REACH_YARDS
    } else {
        yards.clamp(REACH_YARDS_BOUNDS.0, REACH_YARDS_BOUNDS.1)
    }
}

/// The reach in metres.
#[must_use]
pub fn reach_metres(yards: f32) -> f32 {
    clamp_reach(yards) * YARD
}

/// The names of the setting, split at commas and trimmed, empty ones dropped (`ParseNames`).
#[must_use]
pub fn parse_names(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether the object's whole name is one of `names`, any case (`IsListed`).
#[must_use]
pub fn is_listed(name: &str, names: &[String]) -> bool {
    let name = name.trim();
    !name.is_empty() && names.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// An object as Use When Passing sees it (`PassingObject`).
#[derive(Debug, Clone, PartialEq)]
pub struct Passing {
    pub id: u32,
    pub name: String,
    pub place: Place,
}

/// What the route does this tick (`PassingUseStep`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseStep {
    /// Nothing under way: the route goes on.
    None,
    /// An object is picked and the route stopped: send the use now.
    Send,
    /// The use went out: the route waits.
    Wait,
    /// The use is over ([`UsePassing::done_why`]): the route goes on.
    Done,
}

/// The state of Use When Passing (`NavUseWhenPassing`).
#[derive(Debug, Clone, Default)]
pub struct UsePassing {
    used_at: BTreeMap<u32, Duration>,
    sending: bool,
    waiting: bool,
    since: Duration,
    using: Option<(u32, String)>,
    done_why: String,
}

impl UsePassing {
    /// The object being used and its name.
    #[must_use]
    pub fn using(&self) -> Option<(u32, &str)> {
        self.using.as_ref().map(|(id, n)| (*id, n.as_str()))
    }

    /// Why the last use ended.
    #[must_use]
    pub fn done_why(&self) -> &str {
        &self.done_why
    }

    /// Whether `id` was used within [`COOLDOWN`].
    #[must_use]
    pub fn used_recently(&self, id: u32, now: Duration) -> bool {
        self.used_at
            .get(&id)
            .is_some_and(|at| now.saturating_sub(*at) < COOLDOWN)
    }

    /// The listed object to use from `here`: the nearest across the ground within `reach`
    /// metres and [`MOST_HEIGHT`], not used in the last minute, with its distance. `None` when
    /// there is none or the list is empty (`Pick`).
    #[must_use]
    pub fn pick<'a>(
        &self,
        objects: impl IntoIterator<Item = &'a Passing>,
        names: &[String],
        reach: f32,
        here: &Place,
        now: Duration,
    ) -> Option<(&'a Passing, f32)> {
        if names.is_empty() {
            return None;
        }
        let mut best: Option<(&Passing, f32)> = None;
        for o in objects {
            if !is_listed(&o.name, names) || self.used_recently(o.id, now) {
                continue;
            }
            let (x, y, z) = o.place.global();
            if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                continue;
            }
            if (z - here.z).abs() >= MOST_HEIGHT {
                continue;
            }
            let d = here.across(&o.place);
            if d <= best.map_or(reach, |(_, b)| b) {
                best = Some((o, d));
            }
        }
        best
    }

    /// The picked object: the route stops for it. It counts as used from now (`Begin`).
    pub fn begin(&mut self, o: &Passing, now: Duration) {
        if self.used_at.len() >= 32 {
            self.used_at
                .retain(|_, at| now.saturating_sub(*at) < COOLDOWN);
        }
        self.used_at.insert(o.id, now);
        self.using = Some((o.id, o.name.clone()));
        self.done_why.clear();
        self.sending = true;
        self.waiting = false;
        self.since = now;
    }

    /// The use went out (`Sent`).
    pub fn sent(&mut self, now: Duration) {
        if self.sending {
            self.sending = false;
            self.waiting = true;
            self.since = now;
        }
    }

    /// This tick's step: `gone`, the object left the world; `answered`, the server answered the
    /// use. [`UseStep::Done`] comes once, then [`UseStep::None`] (`Step`).
    pub fn step(&mut self, now: Duration, gone: bool, answered: bool) -> UseStep {
        if self.sending {
            if gone {
                return self.finish("the object is no longer available");
            }
            if now.saturating_sub(self.since) >= SEND_WAIT_MOST {
                return self.finish(NOT_SENT);
            }
            return UseStep::Send;
        }
        if self.waiting {
            if gone {
                return self.finish("the object is no longer available");
            }
            if answered {
                return self.finish("used");
            }
            if now.saturating_sub(self.since) >= WAIT {
                return self.finish("the request timed out after 4 seconds");
            }
            return UseStep::Wait;
        }
        UseStep::None
    }

    /// Ends the use under way, `why`, as an answer to it does.
    pub fn end(&mut self, why: &str) {
        let _ = self.finish(why);
    }

    fn finish(&mut self, why: &str) -> UseStep {
        why.clone_into(&mut self.done_why);
        self.sending = false;
        self.waiting = false;
        self.using = None;
        UseStep::Done
    }
}

/// In a dungeon, whether `o` is in sight of the character at `here`: on its landblock and no
/// wall between them, as the client's sight says (`UseWhenPassingInSight`). One where the
/// character stands is always in sight.
#[must_use]
pub fn in_sight(o: &Listed, here: &Place) -> bool {
    if here.across(&o.place) < 0.5 {
        return true;
    }
    o.place.cell >> 16 == here.cell >> 16 && o.in_sight != Some(false)
}

impl State {
    /// Whether a route, not a follow, is under way with nothing of a portal, recall or visit
    /// going on (`UseWhenPassingRouteRuns`).
    fn passing_may_look(&self) -> bool {
        !self.settings.use_names.is_empty()
            && !self.finished
            && !self.pts.busy()
            && self
                .route
                .as_ref()
                .is_some_and(|r| r.kind != RouteKind::Follow && !r.points.is_empty())
    }

    /// Every [`SCAN_EVERY`], the listed object to use from where the character stands, begun:
    /// whether one was (`TickUseWhenPassing`'s look). In a dungeon one behind a wall is passed by
    /// and said once.
    pub(super) fn passing_look(&mut self, w: &Observation, now: Duration) -> bool {
        if self.passing.using().is_some() || now < self.passing_look_at || !self.passing_may_look()
        {
            return false;
        }
        self.passing_look_at = now + SCAN_EVERY;
        let (Some(here), Some(f)) = (w.position, w.field.as_ref()) else {
            return false;
        };
        let reach = reach_metres(self.settings.use_reach);
        let dungeon = self.in_dungeon(&here);
        let mut near = Vec::new();
        for o in &f.listed {
            let within = here.across(&o.place) <= reach;
            if dungeon && within && !self.passing.used_recently(o.id, now) && !in_sight(o, &here) {
                if self.passing_walled.len() > 64 {
                    self.passing_walled.clear();
                }
                if self.passing_walled.insert(o.id) {
                    self.details.push(format!(
                        "Skipping the {} 0x{:08X} because it is behind a wall.",
                        o.name, o.id
                    ));
                }
                continue;
            }
            near.push(Passing {
                id: o.id,
                name: o.name.clone(),
                place: o.place,
            });
        }
        let Some((pick, d)) = self
            .passing
            .pick(&near, &self.settings.use_names, reach, &here, now)
        else {
            return false;
        };
        let pick = pick.clone();
        self.details.push(format!(
            "Use When Passing: {} 0x{:08X} is {d:.1} m away.",
            pick.name, pick.id
        ));
        self.note(format!("Using the {} along the route.", pick.name));
        self.passing.begin(&pick, now);
        true
    }

    /// The use under way, if any: sent once the route has the turn, else let go after
    /// [`SEND_WAIT_MOST`] (`TickUseWhenPassing`).
    pub(super) fn passing_use<C: From<Command>>(
        &mut self,
        w: &Observation,
        now: Duration,
    ) -> Option<Step<C>> {
        let (id, name) = self.passing.using().map(|(id, n)| (id, n.to_owned()))?;
        let gone = passing_gone(w, id);
        match self.passing.step(now, gone, false) {
            UseStep::Send => {
                self.passing.sent(now);
                self.sent = Some(Sent::Passing);
                self.say(format!("Using the {name} along the route."), false);
                Some(Step::Act(
                    Action::command(
                        ActionKind::Use,
                        Some(AutoDomain::Nav),
                        C::from(Command::Use(id)),
                        format!("using the {name} along the route"),
                    )
                    .with_timeout(WAIT),
                ))
            }
            UseStep::Wait => Some(Step::Working),
            UseStep::Done => {
                let why = self.passing.done_why().to_owned();
                self.details.push(format!(
                    "The {name} 0x{id:08X} was not used ({why}). Resuming the route."
                ));
                None
            }
            UseStep::None => None,
        }
    }

    /// The use's answer: the route goes on.
    pub(super) fn passing_answered(&mut self, answer: &Answer) {
        let Some((id, name)) = self.passing.using().map(|(id, n)| (id, n.to_owned())) else {
            return;
        };
        let why = match answer {
            Answer::Done => "used".to_owned(),
            Answer::TimedOut => "the request timed out after 4 seconds".to_owned(),
            Answer::Failed(why) if why == LET_GO => "the object is no longer available".to_owned(),
            Answer::Failed(why) if why == GAVE_WAY => "gave way".to_owned(),
            Answer::Failed(why) | Answer::Refused(why) => why.clone(),
        };
        self.passing.end(&why);
        self.details
            .push(format!("Use When Passing: {name} 0x{id:08X} ({why})."));
    }

    /// Whether the use in flight is for an object that left the world.
    pub(super) fn passing_left(&self, w: &Observation) -> bool {
        self.passing
            .using()
            .is_some_and(|(id, _)| passing_gone(w, id))
    }
}

/// Whether `id` is no longer among the listed objects about; not while nothing is seen.
fn passing_gone(w: &Observation, id: u32) -> bool {
    w.field
        .as_ref()
        .is_some_and(|f| !f.listed.iter().any(|o| o.id == id))
}

#[cfg(test)]
mod tests {
    //! `NavUseWhenPassingTests.cs`.

    use super::*;

    /// 5 yd, 4.572 m.
    const REACH: f32 = 5.0 * YARD;

    fn obj(id: u32, name: &str, x: f32, y: f32, z: f32) -> Passing {
        Passing {
            id,
            name: name.into(),
            place: Place { cell: 1, x, y, z },
        }
    }

    const HERE: Place = Place {
        cell: 1,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    fn names(text: &str) -> Vec<String> {
        parse_names(text)
    }

    fn picked(u: &UsePassing, objs: &[Passing], list: &str, reach: f32, now: u64) -> Option<u32> {
        u.pick(objs, &names(list), reach, &HERE, Duration::from_millis(now))
            .map(|(o, _)| o.id)
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_nearest_listed_object_within_reach_is_picked() {
        let u = UsePassing::default();
        let objs = [
            obj(1, "Crystal", 4.0, 0.0, 0.0),
            obj(2, "Crystal", 0.0, 2.0, 0.0),
            obj(3, "Crystal", 3.0, 3.0, 0.0),
        ];
        let (o, d) = u
            .pick(&objs, &names("Crystal"), REACH, &HERE, ms(0))
            .expect("one");
        assert_eq!(o.id, 2, "the nearest of three crystals in reach");
        assert!((d - 2.0).abs() < 1e-5, "its distance across the ground");
        let edge = [obj(4, "Lever", 4.5, 0.0, 0.0)];
        assert_eq!(
            picked(&u, &edge, "Lever", REACH, 0),
            Some(4),
            "4.5 m is inside 5 yd"
        );
    }

    #[test]
    fn out_of_reach_another_floor_and_other_names_are_left_alone() {
        let u = UsePassing::default();
        let objs = [
            obj(1, "Crystal", 4.7, 0.0, 0.0),       // just past 5 yd
            obj(2, "Crystal", 1.0, 0.0, 3.5),       // the floor above
            obj(3, "Crystal", 1.0, 0.0, -3.0),      // 3 m below: not the same floor
            obj(4, "Crystal Shard", 1.0, 0.0, 0.0), // another name
            obj(5, "Drudge", 0.5, 0.0, 0.0),
            obj(6, "Crystal", f32::NAN, 0.0, 0.0), // a bad position read
        ];
        assert_eq!(picked(&u, &objs, "Crystal", REACH, 0), None);
        let slope = [obj(7, "Crystal", 2.0, 0.0, 2.5)];
        let (o, d) = u
            .pick(&slope, &names("Crystal"), REACH, &HERE, ms(0))
            .expect("one");
        assert_eq!(o.id, 7, "2.5 m higher (a slope, a step) still counts");
        assert!((d - 2.0).abs() < 1e-5, "the distance is across the ground");
        let far = [obj(8, "Crystal", 9.0, 0.0, 0.0)];
        assert_eq!(
            picked(&u, &far, "Crystal", reach_metres(10.0), 0),
            Some(8),
            "a longer reach takes it"
        );
    }

    #[test]
    fn whole_names_any_case_spaces_round_the_commas() {
        let list = parse_names(" Crystal ,lever,, Switch ");
        assert_eq!(list.len(), 3, "the empty one dropped");
        assert!(is_listed("crystal", &list));
        assert!(is_listed("LEVER", &list));
        assert!(is_listed("Switch", &list));
        assert!(!is_listed("Crystalline Wisp", &list), "a longer name");
        assert!(!is_listed("Lev", &list), "a part of a name");
        assert!(!is_listed("", &list));
        let u = UsePassing::default();
        let objs = [
            obj(1, "Crystalline Wisp", 1.0, 0.0, 0.0),
            obj(2, "LEVER", 2.0, 0.0, 0.0),
        ];
        assert_eq!(picked(&u, &objs, "crystal, lever", REACH, 0), Some(2));
    }

    #[test]
    fn the_same_object_is_used_again_only_after_60_s_others_meanwhile() {
        let mut u = UsePassing::default();
        let both = [
            obj(1, "Crystal", 1.0, 0.0, 0.0),
            obj(2, "Crystal", 3.0, 0.0, 0.0),
        ];
        let t = 1_000_000;
        assert_eq!(
            picked(&u, &both, "Crystal", REACH, t),
            Some(1),
            "the nearer first"
        );
        u.begin(&both[0], ms(t));
        assert!(u.used_recently(1, ms(t)), "counts as used from the pick");
        assert_eq!(picked(&u, &both, "Crystal", REACH, t + 1_000), Some(2));
        u.begin(&both[1], ms(t + 1_000));
        assert_eq!(picked(&u, &both, "Crystal", REACH, t + 59_999), None);
        assert_eq!(picked(&u, &both, "Crystal", REACH, t + 60_000), Some(1));
        assert!(
            u.used_recently(2, ms(t + 60_000)),
            "the second still cools down"
        );
    }

    #[test]
    fn an_empty_or_blank_list_is_off() {
        let mut u = UsePassing::default();
        let objs = [obj(1, "Crystal", 1.0, 0.0, 0.0)];
        assert_eq!(picked(&u, &objs, "", REACH, 0), None);
        assert_eq!(picked(&u, &objs, " , ,", REACH, 0), None);
        assert!(parse_names("  ").is_empty());
        assert_eq!(u.step(ms(0), false, false), UseStep::None);
    }

    #[test]
    fn the_route_waits_for_the_answer_the_object_leaving_or_4_s() {
        let o = obj(1, "Crystal", 1.0, 0.0, 0.0);
        let mut u = UsePassing::default();
        u.begin(&o, ms(0));
        assert_eq!(u.using(), Some((1, "Crystal")));
        assert_eq!(
            u.step(ms(100), false, true),
            UseStep::Send,
            "before the use goes out an answer means nothing"
        );
        u.sent(ms(300));
        assert_eq!(u.step(ms(1_000), false, false), UseStep::Wait);
        assert_eq!(u.step(ms(1_200), false, true), UseStep::Done);
        assert_eq!(u.done_why(), "used");
        assert_eq!(u.using(), None, "free again");
        assert_eq!(u.step(ms(1_300), false, false), UseStep::None, "Done once");

        let mut u = UsePassing::default();
        u.begin(&o, ms(0));
        u.sent(ms(500));
        assert_eq!(u.step(ms(4_499), false, false), UseStep::Wait);
        assert_eq!(
            u.step(ms(4_500), false, false),
            UseStep::Done,
            "4 s after the use"
        );

        let mut u = UsePassing::default();
        u.begin(&o, ms(0));
        u.sent(ms(0));
        assert_eq!(
            u.step(ms(200), true, false),
            UseStep::Done,
            "the object left"
        );
        assert_eq!(u.done_why(), "the object is no longer available");
    }

    #[test]
    fn a_use_that_cant_go_out_is_let_go_and_still_cools_down() {
        let o = obj(1, "Lever", 1.0, 0.0, 0.0);
        let mut u = UsePassing::default();
        u.begin(&o, ms(0));
        let most = u64::try_from(SEND_WAIT_MOST.as_millis()).unwrap();
        assert_eq!(u.step(ms(most - 1), false, false), UseStep::Send);
        assert_eq!(u.step(ms(most), false, false), UseStep::Done, "gave up");
        assert_eq!(u.done_why(), NOT_SENT);
        assert_eq!(
            picked(&u, std::slice::from_ref(&o), "Lever", REACH, 5_000),
            None,
            "not picked again at once"
        );
    }

    #[test]
    fn the_reach_is_kept_to_1_to_20_yards_nan_to_the_default() {
        assert!((clamp_reach(0.0) - 1.0).abs() < f32::EPSILON);
        assert!((clamp_reach(50.0) - 20.0).abs() < f32::EPSILON);
        assert!((clamp_reach(f32::NAN) - REACH_YARDS).abs() < f32::EPSILON);
        assert!((clamp_reach(7.5) - 7.5).abs() < f32::EPSILON);
    }
}
