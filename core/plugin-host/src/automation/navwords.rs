//! RynthAi's route words typed in chat: `/ra nav` (save, list, import, addjump, restart), `/ra navtrail`
//! (the breadcrumb trail, and a route made of it) and `/ra navrec` (recording on or off), as its
//! `HandleNavCommand`, `HandleNavTrailCommand` and `HandleNavRecordCommand` answer them. Each
//! goes through the Navigation window's own asks, so the window, the hunt and the route's file
//! see the same thing as a press of its buttons. `/ra nav load` is the same word as
//! `/vt nav load`.

use super::files::navs;
use super::route_edit::{At, NavAsk, NewStep};
use super::Native;

/// What `/ra nav` answers (RynthAi's `NavUsage`, for the words Pyreal answers).
pub const NAV_USAGE: &str = "/ra nav save [name], /ra nav load <name>, /ra nav list, /ra nav import, /ra nav restart, or /ra nav addjump [ms] [shift] [heading <degrees>].";

/// Whether the word only reads: a list, or the trail's state.
#[must_use]
pub fn only_reads(verb: &str, args: &[String]) -> bool {
    let first = args
        .first()
        .map(|a| a.to_ascii_lowercase())
        .unwrap_or_default();
    match verb {
        "nav" => first.is_empty() || first == "list",
        "navtrail" => first.is_empty() || first == "status",
        _ => false,
    }
}

/// `/ra nav addjump`'s words read (RynthAi's `AddJumpHere`): the hold in milliseconds (0 to
/// 1000, 300 unless given), `shift` for a walking jump, and `heading <degrees>` for a facing
/// other than the character's.
///
/// # Errors
/// A word it does not know.
pub fn jump_args(args: &[String]) -> Result<NewStep, String> {
    const USAGE: &str = "/ra nav addjump [ms] [shift] [heading <degrees>]. The ms is how long the jump is held, 0 to 1000.";
    let mut ms = super::route_edit::JUMP_MS;
    let mut shift = false;
    let mut heading = None;
    let mut i = 0;
    while i < args.len() {
        let word = &args[i];
        if word.eq_ignore_ascii_case("shift") {
            shift = true;
        } else if word.eq_ignore_ascii_case("heading") {
            let h = args
                .get(i + 1)
                .and_then(|h| h.parse::<f64>().ok())
                .filter(|h| h.is_finite())
                .ok_or(USAGE)?;
            let tenths = (super::route_edit::tenth_degrees(h) * 10.0).round();
            heading = Some(u32::try_from(pyreal_primitives::num::to_i64_f64(tenths)).unwrap_or(0));
            i += 1;
        } else if let Ok(n) = word.parse::<i64>() {
            ms = u32::try_from(n.clamp(0, 1000)).unwrap_or(0);
        } else {
            return Err(USAGE.into());
        }
        i += 1;
    }
    Ok(NewStep::JumpAs { heading, ms, shift })
}

impl Native {
    /// One of RynthAi's route words: `verb` is `nav`, `navtrail`, `navrec` or `addnavpt`.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn nav_word(&mut self, verb: &str, args: &[String]) -> Result<String, String> {
        let first = args
            .first()
            .map(|a| a.to_ascii_lowercase())
            .unwrap_or_default();
        let rest = args.get(1..).map(|r| r.join(" ")).unwrap_or_default();
        let rest = rest.trim();
        match verb {
            "navrec" => {
                let on = match first.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => self.route_edit.recording().is_none(),
                };
                self.nav_try(NavAsk::Record(on))?;
                Ok(if self.route_edit.recording().is_some() {
                    "Recording is on. Walk the route, and the portals you take are added.".into()
                } else {
                    "Recording is off.".into()
                })
            }
            "navtrail" => self.nav_trail_word(&first, rest),
            "addnavpt" => {
                self.nav_try(NavAsk::Add(NewStep::Point, At::End))?;
                Ok(format!(
                    "Added a waypoint as step {}, to {}.",
                    self.route_edit.points().len(),
                    self.route_edit
                        .file
                        .as_deref()
                        .unwrap_or("the unsaved route")
                ))
            }
            _ => match first.as_str() {
                "" => Ok(NAV_USAGE.into()),
                "save" => {
                    if rest.is_empty() {
                        self.nav_try(NavAsk::Save)
                    } else {
                        self.nav_try(NavAsk::SaveOver(rest.to_owned()))
                    }
                }
                "list" => {
                    let names = self.route_names_now();
                    Ok(if names.is_empty() {
                        "There are no routes in the Nav folder.".into()
                    } else {
                        format!("Routes ({}): {}.", names.len(), names.join(", "))
                    })
                }
                "import" => self.nav_import(),
                "restart" => self.nav_restart_word(),
                "addjump" => {
                    let step = jump_args(args.get(1..).unwrap_or_default())?;
                    let recording = self.route_edit.recording().is_some();
                    self.nav_try(NavAsk::Add(step, At::End))?;
                    let n = self.route_edit.points().len();
                    let jump = self.route_edit.points().last().cloned().unwrap_or_default();
                    let name = self
                        .route_edit
                        .file
                        .clone()
                        .unwrap_or_else(|| "the unsaved route".into());
                    Ok(format!(
                        "Added a jump as step {n}, facing {:.0} degrees, held {:.0} ms{}, to {name}{}",
                        jump.get("heading").as_f64().unwrap_or(0.0),
                        jump.get("ms").as_f64().unwrap_or(0.0),
                        if jump.get("shift").as_bool() == Some(true) {
                            ", walking"
                        } else {
                            ""
                        },
                        if recording {
                            ". Jump now, and recording goes on once you land."
                        } else {
                            "."
                        }
                    ))
                }
                other => Err(format!("/ra nav doesn't know {other}. {NAV_USAGE}")),
            },
        }
    }

    /// `/vt reverseroute`: the route hunted walked the other way round, or the way `want` says,
    /// from the same step. The file stays as it is, and a route newly loaded is its own way round.
    ///
    /// # Errors
    /// No route is loaded, or it is one a patrol, an explore or a dungeon hunt made.
    pub fn reverse_route(&mut self, want: Option<bool>) -> Result<String, String> {
        // Each of these knows its route by itself.
        if self.where_to_hunt.patrol
            || self.dun_explore.is_active()
            || self.dun_hunt.is_busy()
            || self.dun_nav_to.on_trip()
            || self.camp.is_active()
        {
            return Err(
                "Routes generated by Dungeon Patrol, dungeon exploration, dungeon hunts or Camp cannot be reversed."
                    .into(),
            );
        }
        let was = self.hunt.reversed();
        let want = want.unwrap_or(!was);
        if !self.hunt.reverse(want) {
            return Err("Load a route before reversing it.".into());
        }
        Ok(match (want == was, want) {
            (true, true) => "The route is already reversed.".into(),
            (true, false) => "The route is already in its original direction.".into(),
            (false, true) => "Route direction reversed.".into(),
            (false, false) => "Original route direction restored.".into(),
        })
    }

    /// `/ra nav restart`: the route followed begins again from its first step, a finished one too.
    fn nav_restart_word(&mut self) -> Result<String, String> {
        let route = self.hunt.route().filter(|r| !r.points.is_empty());
        let route = route.ok_or("Load a route before restarting it.")?;
        if route.kind == pyreal_automation::hunt::RouteKind::Follow {
            return Err("Follow routes have no steps to restart.".into());
        }
        self.hunt.restart();
        Ok(format!("Restarting {} at the first step.", route.name))
    }

    /// `/ra navtrail [on|off|toggle|clear|route [name]|back [name]]`.
    fn nav_trail_word(&mut self, first: &str, name: &str) -> Result<String, String> {
        match first {
            "route" | "back" => {
                let back = first == "back";
                let made = self.nav_try(NavAsk::TrailToRoute { back })?;
                if name.is_empty() {
                    return Ok(made);
                }
                let saved = self.nav_try(NavAsk::SaveOver(name.to_owned()))?;
                Ok(format!(
                    "{} {saved}",
                    made.trim_end_matches(" (unsaved).").to_owned() + "."
                ))
            }
            "clear" => {
                self.nav_try(NavAsk::ClearCrumbs)?;
                Ok("Breadcrumb trail cleared.".into())
            }
            "on" | "off" | "toggle" => {
                let on = match first {
                    "on" => true,
                    "off" => false,
                    _ => !self.route_edit.crumbs_on,
                };
                self.nav_try(NavAsk::Crumbs(on))?;
                Ok(format!(
                    "Breadcrumb tracking is {}.",
                    if on { "on" } else { "off" }
                ))
            }
            "" | "status" => {
                let crumbs = self.route_edit.crumbs();
                let metres: f64 = crumbs
                    .windows(2)
                    .filter(|w| !w[1].after_teleport)
                    .map(|w| crate::places::ground_distance(&w[0].at, &w[1].at))
                    .sum();
                Ok(format!(
                    "Breadcrumbs are {}. The trail has {} points over {metres:.0} meters. Use /ra navtrail on, off or clear, or /ra navtrail route [name] to make the trail your route (back [name] to walk it backwards).",
                    if self.route_edit.crumbs_on { "on" } else { "off" },
                    crumbs.len()
                ))
            }
            other => Err(format!(
                "/ra navtrail doesn't know {other}. Use on, off, toggle, clear, route [name] or back [name]."
            )),
        }
    }

    /// `/ra nav import`: VirindiTank routes put in other folders copied into the routes folder
    /// (RynthAi's `CopyStrayNavs`).
    fn nav_import(&mut self) -> Result<String, String> {
        let files = self
            .files
            .as_ref()
            .ok_or("The RynthSuite folder is missing. Route operations are unavailable.")?;
        let routes = files.routes_dir();
        let env = std::env::var("RYNTHNAV_NAVDATA").ok();
        let folders = navs::candidate_folders(files, env.as_deref());
        let found = navs::strays(&folders, &routes);
        let r = navs::copy_into(&found, &routes);
        let line = navs::copy_reply(&r, &routes);
        if r.failed > 0 && r.copied == 0 {
            Err(line)
        } else {
            Ok(line)
        }
    }

    /// RynthAi's `ranav[]`: the route Hunting a route walks, as one JSON line for a meta's
    /// expression (`ExpressionEngine.EvalRaNav`), as in
    /// `{"name":"Hunt","points":24,"index":3,"type":"Once","finished":false,"nav":true,"macro":true}`.
    /// The name is the file's without `.nav`, empty for a route a meta chose.
    #[must_use]
    pub fn ranav(&self) -> String {
        use pyreal_automation::RouteKind;
        let route = self.hunt.route();
        let name = if self.engine.meta().is_some() {
            String::new()
        } else {
            self.where_to_hunt
                .route
                .as_deref()
                .map(|f| {
                    let f = f.rsplit(['/', '\\']).next().unwrap_or(f);
                    f.strip_suffix(".nav")
                        .or_else(|| f.strip_suffix(".NAV"))
                        .unwrap_or(f)
                        .to_owned()
                })
                .unwrap_or_default()
        };
        let kind = match route.as_ref().map(|r| r.kind) {
            Some(RouteKind::Circular) => "Circular",
            Some(RouteKind::Linear) => "Linear",
            Some(RouteKind::Once) => "Once",
            Some(RouteKind::Follow) => "Follow",
            None => "None",
        };
        format!(
            "{{\"name\":{},\"points\":{},\"index\":{},\"type\":\"{kind}\",\"finished\":{},\"nav\":{},\"macro\":{}}}",
            serde_json::to_string(&name).unwrap_or_else(|_| "\"\"".into()),
            route.as_ref().map_or(0, |r| r.points.len()),
            self.hunt.next_walked().unwrap_or(0),
            self.hunt.route_finished(),
            self.engine
                .is_on(pyreal_plugin_api::BotFeature::CombatRoute),
            matches!(self.engine.phase(), pyreal_automation::Phase::Running)
        )
    }

    /// The line about VirindiTank routes left outside the routes folder, said once at login
    /// (RynthAi's `StrayNavs.Notice`); empty when there are none.
    #[must_use]
    pub fn nav_strays_notice(&self) -> String {
        let Some(files) = self.files.as_ref() else {
            return String::new();
        };
        let routes = files.routes_dir();
        let env = std::env::var("RYNTHNAV_NAVDATA").ok();
        let folders = navs::candidate_folders(files, env.as_deref());
        navs::notice(&navs::strays(&folders, &routes), &routes)
    }
}

#[cfg(test)]
mod tests {
    use super::{jump_args, only_reads};
    use crate::automation::route_edit::NewStep;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn addjump_reads_its_hold_walk_and_heading() {
        assert_eq!(
            jump_args(&[]),
            Ok(NewStep::JumpAs {
                heading: None,
                ms: 300,
                shift: false
            })
        );
        assert_eq!(
            jump_args(&words("5000 shift heading -90")),
            Ok(NewStep::JumpAs {
                heading: Some(2700),
                ms: 1000,
                shift: true
            })
        );
        assert!(jump_args(&words("high")).is_err());
        assert!(jump_args(&words("heading")).is_err());
    }

    #[test]
    fn only_the_lists_and_the_trail_state_read() {
        assert!(only_reads("nav", &words("list")));
        assert!(only_reads("navtrail", &[]));
        assert!(!only_reads("nav", &words("save Hunt")));
        assert!(!only_reads("navrec", &[]));
    }
}
