//! RynthAi's typed words for settings, attack heights and saved profiles that Pyreal keeps in its
//! windows: `/ra fightselected`, `/ra power`, `/ra buffprofile`, `/ra settings` and their like.
//! Each goes through the same change as its window's row, so both show and keep the same value.

use pyreal_plugin_api::BotFeature;

use super::files::named::{Act, Kind};
use super::knobs::knob_of;
use super::Native;

/// What a switch word asks of its setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchTo {
    Toggle,
    Read,
    To(bool),
}

/// One of RynthAi's words for a setting that is on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switch {
    /// The setting's name as its window shows it.
    pub name: &'static str,
    /// Its key in [`super::knobs::KNOBS`].
    pub key: &'static str,
    /// The feature a plugin needs to change it.
    pub feature: BotFeature,
}

const fn switch(name: &'static str, key: &'static str, feature: BotFeature) -> Switch {
    Switch { name, key, feature }
}

/// The setting `/ra <verb>` switches, by RynthAi's names for it.
#[must_use]
pub fn switch_of(verb: &str) -> Option<Switch> {
    use BotFeature::{Combat, Loot, SelfBuff};
    Some(match verb {
        "fightselected" | "fightselect" => switch(
            "Fight Selected Monster First",
            "combat.selected_first",
            Combat,
        ),
        "debuffall" | "debuffallfirst" => {
            switch("Debuff Monsters First", "combat.debuff_all", Combat)
        }
        "meleewalls" | "meleethroughwalls" => {
            switch("Melee Through Walls", "combat.melee_through_walls", Combat)
        }
        "dfheight" => switch("Dirty Fighting Rotation", "combat.dirty_fighting", Combat),
        "buffwanddefense" | "buffwanddef" => switch(
            "Buff with the Best Melee Defense Wand",
            "buff.wand_defense",
            SelfBuff,
        ),
        "buffitems" => switch("Use Buff Items", "buff.use_items", SelfBuff),
        "chests" => switch("Loot Nearby Chests", "rynth.nearby_chests", Loot),
        _ => return None,
    })
}

/// How `/ra settings` is typed.
pub const PROFILE_USAGE: &str =
    "/ra settings list, /ra settings save, or /ra settings loadchar, savechar, saveas or new followed by a profile's name.";

impl Native {
    /// A switch word: the setting changed and kept, or read.
    ///
    /// # Errors
    /// The world does not allow its feature, or it was not kept.
    pub fn switch_word(&mut self, s: Switch, to: SwitchTo) -> Result<String, String> {
        let read = |n: &Self| {
            knob_of(s.key).is_some_and(|k| {
                let v = k.read(&n.knob_settings());
                v == "yes" || v == "true"
            })
        };
        let on = match to {
            SwitchTo::Read => read(self),
            SwitchTo::Toggle => !read(self),
            SwitchTo::To(on) => on,
        };
        if to != SwitchTo::Read {
            self.set_knob(s.key, if on { "yes" } else { "no" })?;
        }
        // RynthAi's `/ra dfheight` says how the rotation stands too.
        let line = (s.key == super::dirty_fighting::KEY).then(|| self.dirty_fighting_line(s.name));
        Ok(line
            .flatten()
            .unwrap_or_else(|| format!("{} is {}.", s.name, if on { "on" } else { "off" })))
    }

    /// `/ra meleelow`, `/ra meleemid` and `/ra meleehigh`.
    ///
    /// # Errors
    /// The world does not allow Auto-Combat.
    pub fn melee_height_word(&mut self, height: &str) -> Result<String, String> {
        self.set_knob("combat.melee_height", height)?;
        Ok(format!("Melee attack height is {height}."))
    }

    /// `/ra power`: melee and missile power, automatic (`None`) or a percentage; read with nothing
    /// said.
    ///
    /// # Errors
    /// The world does not allow Auto-Combat.
    pub fn power_word(&mut self, to: Option<Option<u8>>) -> Result<String, String> {
        match to {
            Some(None) => {
                self.set_knob("combat.melee_auto", "yes")?;
                self.set_knob("combat.missile_auto", "yes")?;
            }
            Some(Some(p)) => {
                let p = p.to_string();
                self.set_knob("combat.melee_auto", "no")?;
                self.set_knob("combat.melee_power", &p)?;
                self.set_knob("combat.missile_power", &p)?;
            }
            None => {}
        }
        let s = self.knob_settings();
        let read = |key: &str| knob_of(key).map(|k| k.read(&s)).unwrap_or_default();
        let power = |auto: &str, at: &str| {
            if read(auto) == "yes" {
                "automatic".to_owned()
            } else {
                format!("{} percent", read(at))
            }
        };
        Ok(format!(
            "Melee power is {}. Missile power is {}.",
            power("combat.melee_auto", "combat.melee_power"),
            power("combat.missile_auto", "combat.missile_power")
        ))
    }

    /// `/ra buffprofile`: the buff profiles and the one in use, or the one of this name used.
    ///
    /// # Errors
    /// No profile of that name, or the world does not allow Auto-Buff.
    pub fn buff_profile_word(&mut self, name: &str) -> Result<String, String> {
        let (names, now) = self.buff_profiles();
        if name.is_empty() || name.eq_ignore_ascii_case("list") {
            return Ok(format!(
                "The buff profile is {now}. Your buff profiles: {}.",
                names.join(", ")
            ));
        }
        let own = |n: &str| names.iter().find(|x| x.eq_ignore_ascii_case(n)).cloned();
        // RynthAi's words for its built-in list.
        let built_in = || {
            ["none", "builtin"]
                .iter()
                .any(|w| w.eq_ignore_ascii_case(name))
                .then(|| pyreal_automation::buff::STANDARD.to_owned())
        };
        let Some(chosen) = own(name).or_else(built_in) else {
            return Err(format!(
                "No buff profile called {name}. Your buff profiles: {}.",
                names.join(", ")
            ));
        };
        self.set_buff_profile(&chosen)?;
        Ok(format!("The buff profile is {chosen}."))
    }

    /// `/ra settings`: the settings profiles, as the Loaded files drawer's Profile row has them. A
    /// change is carried out by the host at once and says what came of it.
    ///
    /// # Errors
    /// A word it does not know, or no profile of that name.
    pub fn profile_word(&mut self, args: &[String]) -> Result<String, String> {
        let verb = args.first().map(|a| a.to_ascii_lowercase());
        let name = args.get(1..).map(|a| a.join(" ")).unwrap_or_default();
        let name = name.trim().trim_matches('"').trim();
        let (names, now) = self
            .named_list(Kind::Profile)
            .ok_or("Your settings profiles load once you are in the world.")?;
        let act = match verb.as_deref() {
            Some("list") => {
                return Ok(if names.is_empty() {
                    "You have no settings profiles. /ra settings saveas followed by a name makes one."
                        .to_owned()
                } else {
                    format!(
                        "Your settings profiles: {}. {}",
                        names.join(", "),
                        now.map_or_else(
                            || "None is in use.".to_owned(),
                            |n| format!("{n} is in use.")
                        )
                    )
                })
            }
            Some("save") if name.is_empty() => Act::Save,
            Some("loadchar") if !name.is_empty() => {
                let found = names.iter().find(|n| n.eq_ignore_ascii_case(name));
                Act::Choose(found.cloned().ok_or_else(|| {
                    format!(
                        "No settings profile called {name}. Your settings profiles: {}.",
                        names.join(", ")
                    )
                })?)
            }
            Some("savechar" | "saveas") if !name.is_empty() => Act::SaveAs {
                name: name.to_owned(),
                replace: false,
            },
            Some("new") if !name.is_empty() => Act::New(name.to_owned()),
            Some("rename" | "delete" | "folder") => {
                return Err(
                    "Use the Profile row's file menu in the dashboard's Loaded Files drawer."
                        .to_owned(),
                )
            }
            _ => return Err(PROFILE_USAGE.to_owned()),
        };
        self.profile_asks.push(act);
        Ok(String::new())
    }

    /// `/ra meta list`.
    pub fn meta_list_word(&mut self) -> String {
        self.metas.relist();
        let names: Vec<&str> = self.metas.files.iter().map(|m| m.name.as_str()).collect();
        if names.is_empty() {
            "There are no metas yet. Put a .met or .af file in your metas folder.".to_owned()
        } else {
            format!("Metas ({}): {}.", names.len(), names.join(", "))
        }
    }
}

/// Whether `/ra settings` with `args` only reads.
#[must_use]
pub fn profile_only_reads(args: &[String]) -> bool {
    args.first().is_none_or(|a| a.eq_ignore_ascii_case("list"))
}

#[cfg(test)]
#[path = "ra_words_tests.rs"]
mod tests;
