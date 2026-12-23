//! RynthAi's `/ra ammo` words, ported from `RynthAiPlugin.Ammo.cs`. With nothing, or `status`, they
//! say what the pack holds and makes for the launcher in hand and what Make ammo when low is
//! doing. `make` is Make ammo now and `stop` stops it. `kind` reads or sets Ammo to make, and
//! `auto` reads or sets Make ammo when low and its two numbers. `show` opens the Settings window,
//! where the Crafting tab's Ammo part is in Pyreal. RynthAi's lines are said in Pyreal's words.

use pyreal_automation::combat::fletching::{recipes, MAX_BELOW, MAX_UP_TO};
use pyreal_plugin_api::BotFeature;

use super::Native;

/// What `/ra ammo` takes.
pub const USAGE: &str =
    "/ra ammo [status | make | stop | show | kind [highest | <kind>] | auto [on | off | status | \
     below N | upto M]]";
/// What `/ra ammo auto` takes.
pub const AUTO_USAGE: &str = "/ra ammo auto [status | on | off | below <1-5000> | upto <1-10000>]";

/// Whether `/ra ammo` with `args` only reads, so anyone may ask it.
#[must_use]
pub fn only_reads(args: &[String]) -> bool {
    let w = |i: usize| {
        args.get(i)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    match w(0).as_str() {
        "" | "status" | "show" => true,
        "kind" => args.len() < 2,
        "auto" => match w(1).as_str() {
            "" | "status" => true,
            "below" | "upto" => args.len() < 3,
            _ => false,
        },
        _ => false,
    }
}

impl Native {
    /// The run going with Auto-Combat on, which is RynthAi's macro running for the crafter.
    fn ammo_macro_on(&self) -> bool {
        self.engine.phase() == pyreal_automation::Phase::Running
            && self.engine.is_on(BotFeature::Combat)
    }

    /// In the world with the weapons and the pack not read, as with Auto-Combat off.
    fn ammo_unread(&self) -> bool {
        self.world.obs.position.is_some() && self.world.obs.field.is_none()
    }

    /// RynthAi's `/ra ammo`.
    ///
    /// # Errors
    /// The word is not one it takes, a number is out of its range, or the world does not allow
    /// Auto-Combat.
    pub fn ammo_word(&mut self, args: &[String]) -> Result<String, String> {
        let verb = args
            .first()
            .map_or_else(|| "status".to_owned(), |a| a.trim().to_ascii_lowercase());
        let now = self.clock.now();
        match verb.as_str() {
            "auto" => self.ammo_auto_word(args),
            "kind" => self.ammo_kind_word(args),
            "show" => {
                self.ammo_window = true;
                Ok("Make ammo is in the Settings window, on its Combat tab.".to_owned())
            }
            "status" => {
                let macro_on = self.ammo_macro_on();
                if self.ammo_unread() {
                    self.combat.ammo_ask_unread(false, macro_on);
                    return Ok(String::new());
                }
                Ok(self
                    .combat
                    .ammo_status(&self.world.obs, now, macro_on)
                    .join("\n"))
            }
            "make" => {
                if let Some(why) = self.refusal(BotFeature::Combat) {
                    return Err(why);
                }
                if self.ammo_unread() {
                    self.combat.ammo_ask_unread(true, false);
                    return Ok(String::new());
                }
                let (line, ok) = self.combat.ammo_make_now(&self.world.obs, now);
                if ok {
                    Ok(line)
                } else {
                    Err(line)
                }
            }
            "stop" => Ok(self.combat.ammo_stop(now)),
            _ => Err(format!(
                "/ra ammo has no option {}. {USAGE}",
                args.first().map_or("", String::as_str)
            )),
        }
    }

    /// `/ra ammo kind`, which ammunition crafting makes.
    fn ammo_kind_word(&mut self, args: &[String]) -> Result<String, String> {
        let typed = args.get(1..).unwrap_or_default().join(" ");
        let typed = typed.trim();
        if typed.is_empty() {
            let current = self.combat.settings().ammo.tier();
            let now = if current.is_empty() {
                recipes::HIGHEST.to_owned()
            } else {
                format!("{current} only")
            };
            return Ok(format!(
                "Ammo to make is {now}. /ra ammo kind highest, or /ra ammo kind with a kind such \
                 as deadly prismatic, changes it."
            ));
        }
        let Some(tier) = recipes::resolve_tier(typed) else {
            let kinds: Vec<&str> = recipes::tiers()
                .iter()
                .take(8)
                .map(String::as_str)
                .collect();
            return Err(format!(
                "There is no kind of ammunition called {typed}. The kinds are highest, {} and \
                 more.",
                kinds.join(", ")
            ));
        };
        self.set_knob("combat.ammo_kind", &tier)?;
        self.combat.ammo_look_now();
        Ok(if tier.is_empty() {
            format!(
                "Ammo to make is {}, the best kind your bundles and Fletching make reliably.",
                recipes::HIGHEST
            )
        } else {
            format!(
                "Ammo to make is {tier} only, and bundles of other kinds in the pack are left \
                 alone."
            )
        })
    }

    /// `/ra ammo auto`, for Make ammo when low and its numbers.
    fn ammo_auto_word(&mut self, args: &[String]) -> Result<String, String> {
        let verb = args
            .get(1)
            .map_or_else(|| "status".to_owned(), |a| a.trim().to_ascii_lowercase());
        let macro_on = self.ammo_macro_on();
        match verb.as_str() {
            "status" => Ok(self.combat.ammo_auto_line(macro_on)),
            "on" | "off" => {
                let on = verb == "on";
                self.set_knob("combat.make_ammo_when_low", if on { "yes" } else { "no" })?;
                let s = self.combat.settings().ammo;
                let needs = if on && !s.craft {
                    " It needs Enable Missile Crafting on."
                } else if on && !macro_on {
                    " It works while Auto-Combat runs."
                } else {
                    ""
                };
                Ok(format!(
                    "Make ammo when low is {verb}, under {} and making up to {}.{needs}",
                    s.below(),
                    s.up_to()
                ))
            }
            "below" | "upto" => {
                let below = verb == "below";
                let most = if below { MAX_BELOW } else { MAX_UP_TO };
                let Some(typed) = args.get(2) else {
                    let s = self.combat.settings().ammo;
                    return Ok(if below {
                        format!(
                            "Make ammo when low starts under {}. {AUTO_USAGE}",
                            s.below()
                        )
                    } else {
                        format!(
                            "Make ammo when low makes up to {} a top-off. {AUTO_USAGE}",
                            s.up_to()
                        )
                    });
                };
                let n = typed
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=most).contains(n))
                    .ok_or_else(|| {
                        format!(
                            "The number for {verb} must be from 1 to {most}, and {typed} is not. \
                             {AUTO_USAGE}"
                        )
                    })?;
                let key = if below {
                    "combat.make_ammo_below"
                } else {
                    "combat.make_ammo_up_to"
                };
                self.set_knob(key, &n.to_string())?;
                self.combat.ammo_look_now();
                let s = self.combat.settings().ammo;
                let off = if s.when_low {
                    ""
                } else {
                    " It is off. /ra ammo auto on turns it on."
                };
                Ok(if below {
                    format!("Make ammo when low starts when you carry fewer than {n}.{off}")
                } else {
                    let floor = if s.up_to() > n {
                        format!(
                            " It never makes up to less than the start line, {}.",
                            s.below()
                        )
                    } else {
                        String::new()
                    };
                    format!(
                        "Make ammo when low makes up to {} a top-off.{floor}{off}",
                        s.up_to()
                    )
                })
            }
            _ => Err(format!(
                "Make ammo when low has no option {}. {AUTO_USAGE}",
                args.get(1).map_or("", String::as_str)
            )),
        }
    }
}
