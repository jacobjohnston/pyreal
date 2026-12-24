//! RynthAi's `/ra hunt` typed in chat or sent by a meta: start, stop, status, the Hunt Range, the
//! Hunt Radius, the pick and Hunt On Login, as its `HandleHuntCommand` answers them. Alone it
//! turns the hunt on or off. Each does what the dashboard's Hunt key or the setting's row does.

use pyreal_automation::hunt::HuntPick;
use pyreal_plugin_api::BotFeature;

use super::{Ask, Native};

/// What `/ra hunt` answers.
pub const USAGE: &str = "/ra hunt [start|stop|status], /ra hunt range <meters>, /ra hunt radius <meters, 0 for anywhere>, /ra hunt pick [nearest|pack|xp], /ra hunt login [on|off], or /ra hunt fence <x> <y> <radius> [walk], here <radius> [walk] or off.";

/// Whether the words only read: the status, or a setting named with no value.
#[must_use]
pub fn only_reads(args: &[String]) -> bool {
    match args.first().map(|a| a.to_ascii_lowercase()).as_deref() {
        Some("status") => true,
        Some("range" | "radius" | "pick" | "login") => args.len() < 2,
        _ => false,
    }
}

/// The pick a word of RynthAi's `/ra hunt pick` names.
fn pick_of(word: &str) -> Option<HuntPick> {
    match word.trim().to_ascii_lowercase().as_str() {
        "nearest" | "near" | "closest" | "0" => Some(HuntPick::Nearest),
        "pack" | "biggest" | "biggest pack" | "dense" | "densest" | "most dense" | "1" => {
            Some(HuntPick::Pack)
        }
        "xp" | "exp" | "experience" | "most xp" | "highest experience" | "2" => {
            Some(HuntPick::Experience)
        }
        _ => None,
    }
}

impl Native {
    /// Whether the hunt runs: Hunting an area, or in a dungeon the patrol its key starts there.
    fn hunt_runs(&self) -> bool {
        if self.where_to_hunt.patrol && self.engine.is_on(BotFeature::CombatRoute) {
            self.nav_in_dungeon()
        } else {
            self.engine.is_on(BotFeature::CombatRoam)
        }
    }

    /// `/ra hunt` with what follows it, but the fence.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn hunt_word(&mut self, args: &[String]) -> Result<String, String> {
        let first = args
            .first()
            .map(|a| a.to_ascii_lowercase())
            .unwrap_or_default();
        let rest = args.get(1..).unwrap_or_default().join(" ");
        match first.as_str() {
            "" if self.hunt_runs() => Ok(self.hunt_stop()),
            "" | "start" | "on" => Ok(self.hunt_start()),
            "stop" | "off" => Ok(self.hunt_stop()),
            "status" => Ok(self.hunt_status()),
            "range" | "radius" | "pick" | "login" if rest.is_empty() => Ok(self.hunt_settings()),
            "range" => self.hunt_option("outdoorhuntrange", &rest),
            "radius" => self.hunt_option("outdoorhuntradius", &rest),
            "pick" => {
                let pick = pick_of(&rest).ok_or("The pick is nearest, pack or xp.")?;
                self.hunt_option("outdoorhuntpick", pick.word())
            }
            "login" => self.hunt_option("huntonlogin", &rest),
            other => Err(format!("/ra hunt doesn't know {other}. {USAGE}")),
        }
    }

    /// The hunt started where the character stands; in a dungeon, the Dungeon Patrol.
    fn hunt_start(&mut self) -> String {
        if self.hunt_runs() {
            return "The hunt is on.".into();
        }
        if self.nav_in_dungeon() {
            self.hunt_patrol();
            return String::new();
        }
        // An area is hunted with no patrol and no route.
        let mut w = self.where_to_hunt.clone();
        w.patrol = false;
        w.route = None;
        self.set_where_to_hunt(w);
        self.drop_route();
        if self.engine.is_on(BotFeature::CombatRoute) {
            self.ask(Ask::Switch(BotFeature::CombatRoute, false));
        }
        self.ask(Ask::Switch(BotFeature::CombatRoam, true));
        "The hunt starts here.".into()
    }

    fn hunt_stop(&mut self) -> String {
        if !self.hunt_runs() {
            return "The hunt is off.".into();
        }
        if self.where_to_hunt.patrol {
            let mut w = self.where_to_hunt.clone();
            w.patrol = false;
            self.set_where_to_hunt(w);
            self.ask(Ask::Switch(BotFeature::CombatRoute, false));
        }
        self.ask(Ask::Switch(BotFeature::CombatRoam, false));
        "The hunt is stopped.".into()
    }

    fn hunt_status(&self) -> String {
        let on = if self.hunt_runs() { "on" } else { "off" };
        format!("The hunt is {on}. {}", self.hunt_settings())
    }

    /// The hunt's settings, each with what it does.
    fn hunt_settings(&self) -> String {
        let w = &self.where_to_hunt;
        let radius = if w.radius == 0 {
            "anywhere it goes".to_owned()
        } else {
            format!("within {} meters of where it started", w.radius)
        };
        format!(
            "It looks for monsters out to {} meters (Hunt Range), {radius} (Hunt Radius), and picks by {}. Hunt On Login is {}.",
            w.range,
            w.pick.word(),
            if w.on_login { "on" } else { "off" }
        )
    }
}

#[cfg(test)]
mod tests {
    use pyreal_plugin_api::BotFeature;

    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn the_hunt_words_set_its_range_radius_pick_and_login() {
        let mut n = Native::open(None, "Thistledown", "Mira");
        assert!(n.hunt_word(&words("range 300")).is_ok());
        assert!(n.hunt_word(&words("radius 0")).is_ok());
        assert!(n.hunt_word(&words("pick xp")).is_ok());
        assert!(n.hunt_word(&words("login on")).is_ok());
        let w = &n.where_to_hunt;
        assert_eq!((w.range, w.radius, w.on_login), (300, 0, true));
        assert_eq!(w.pick, HuntPick::Experience);
        assert!(n.hunt_word(&words("pick 1")).is_ok());
        assert_eq!(n.where_to_hunt.pick, HuntPick::Pack);
        assert!(n.hunt_word(&words("pick biggest pack")).is_ok());
        assert!(n.hunt_word(&words("pick best")).is_err());
        assert!(n.hunt_word(&words("range far")).is_err());
        assert!(n.hunt_word(&words("dance")).is_err());
        let said = n.hunt_word(&words("status")).expect("said");
        assert!(
            said.starts_with("The hunt is off. It looks for monsters out to 300 meters"),
            "{said}"
        );
        assert!(only_reads(&words("range")) && !only_reads(&words("range 40")));
        assert!(!only_reads(&[]), "alone it turns the hunt on or off");
    }

    #[test]
    fn start_and_stop_switch_hunting_an_area_and_alone_it_does_the_other() {
        let mut n = Native::open(None, "Thistledown", "Mira");
        let on = Ask::Switch(BotFeature::CombatRoam, true);
        assert!(n.hunt_word(&words("start")).is_ok());
        assert!(n.asks.contains(&on), "{:?}", n.asks);
        n.asks.clear();
        assert!(n.hunt_word(&[]).is_ok());
        assert!(
            n.asks.contains(&on),
            "off, so alone it starts: {:?}",
            n.asks
        );
        n.asks.clear();
        assert_eq!(
            n.hunt_word(&words("stop")).as_deref(),
            Ok("The hunt is off.")
        );
        assert!(n.asks.is_empty());
    }
}
