//! How hard a swing or a shot is sent, and where it is aimed, as RynthAi picks them: a monster
//! rule's power mode, and the Dirty Fighting rotation of attack heights.
//!
//! With Dirty Fighting trained, a blow that does damage sometimes leaves an effect that goes by
//! the height it was aimed at, and the server tells the attacker so in a line of its own, the only
//! word of it there is. The rotation aims at the height whose effect the target is without.

use std::collections::BTreeMap;
use std::time::Duration;

use pyreal_plugin_api::combat::Height;

/// The skills' numbers in the skill table.
pub const RECKLESSNESS: u32 = 50;
pub const DIRTY_FIGHTING: u32 = 52;

/// The power a reckless swing or shot is sent at, in percent, and the band a varied one stays in:
/// where Recklessness adds damage.
pub const RECKLESS_POWER: u8 = 80;
pub const RECKLESS_BAND: (u8, u8) = (20, 80);

/// How long a Dirty Fighting effect lasts, and how near its end it counts as gone, so its height
/// is gone back to while it is still on.
pub const EFFECT_LASTS: Duration = Duration::from_secs(20);
pub const EFFECT_RENEWED: Duration = Duration::from_secs(5);

/// The server's best chance for a hit that does damage to leave an effect.
pub const EFFECT_CHANCE: f64 = 0.25;

/// How the line telling of a Dirty Fighting effect begins.
pub const EFFECT_LINE: &str = "Dirty Fighting! ";

/// The effects by the words of their line, and the height each comes from.
const EFFECTS: [(&str, Height); 8] = [
    ("Blinding Blow", Height::High),
    ("Blinding Assault", Height::High),
    ("Traumatic Blow", Height::High),
    ("Traumatic Assault", Height::High),
    ("Bleeding Blow", Height::Medium),
    ("Bleeding Assault", Height::Medium),
    ("Unbalancing Blow", Height::Low),
    ("Unbalancing Assault", Height::Low),
];

/// Monsters whose effects are remembered at most.
const REMEMBERED: usize = 64;

/// The power of a swing, or the accuracy of a shot, as set for the whole fight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    /// [`RECKLESS_POWER`] where Recklessness is used and trained, else the full bar.
    Auto,
    /// This many percent.
    At(u8),
}

/// How a monster rule picks the power.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PowerMode {
    /// As set: the rule's own percent, else the rule for anything else's mode, else the fight's.
    #[default]
    Set,
    /// The full bar.
    High,
    /// [`RECKLESS_POWER`], where Recklessness is trained; else the full bar.
    Reckless,
    /// A new power each swing or shot, within the fight's varied range.
    Variable,
    /// Varied, and within [`RECKLESS_BAND`] where Recklessness is trained.
    RecklessVariable,
}

impl PowerMode {
    pub const ALL: [Self; 5] = [
        Self::Set,
        Self::High,
        Self::Reckless,
        Self::Variable,
        Self::RecklessVariable,
    ];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::High => "high",
            Self::Reckless => "reckless",
            Self::Variable => "variable",
            Self::RecklessVariable => "reckless-variable",
        }
    }

    #[must_use]
    pub fn from_key(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|m| m.key().eq_ignore_ascii_case(word.trim()))
    }
}

/// What a power is worked out from.
#[derive(Debug, Clone, Copy)]
pub struct Strength {
    /// The fight's power for this kind of attack.
    pub fight: Power,
    /// Recklessness is to be used where the fight's power is [`Power::Auto`].
    pub use_recklessness: bool,
    /// The character has Recklessness trained.
    pub reckless: bool,
    /// The range a varied power is picked from, in percent.
    pub varied: (u8, u8),
}

impl Strength {
    /// The power of one swing or shot in percent by `mode`; `roll` picks within a varied range.
    #[must_use]
    pub fn percent(self, mode: PowerMode, roll: u64) -> u8 {
        let (a, b) = (self.varied.0.min(100), self.varied.1.min(100));
        let (low, high) = (a.min(b), a.max(b));
        match mode {
            PowerMode::Set => match self.fight {
                Power::At(p) => p.min(100),
                Power::Auto if self.use_recklessness && self.reckless => RECKLESS_POWER,
                Power::Auto => 100,
            },
            PowerMode::High => 100,
            PowerMode::Reckless if self.reckless => RECKLESS_POWER,
            PowerMode::Reckless => 100,
            PowerMode::Variable => pick(low, high, roll),
            PowerMode::RecklessVariable if self.reckless => {
                let (from, to) = (low.max(RECKLESS_BAND.0), high.min(RECKLESS_BAND.1));
                // A varied range wholly outside the band gives way to the band.
                if from > to {
                    pick(RECKLESS_BAND.0, RECKLESS_BAND.1, roll)
                } else {
                    pick(from, to, roll)
                }
            }
            PowerMode::RecklessVariable => pick(low, high, roll),
        }
    }
}

/// One of the whole numbers from `low` to `high`.
fn pick(low: u8, high: u8, roll: u64) -> u8 {
    let span = u64::from(high.saturating_sub(low)) + 1;
    low + u8::try_from(roll % span).unwrap_or(0)
}

/// Numbers for the varied powers: a small generator of its own, so a fight replays the same.
#[derive(Debug, Clone, Copy)]
pub struct Dice(u64);

impl Default for Dice {
    fn default() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }
}

impl Dice {
    /// The next number (xorshift).
    pub fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 11
    }
}

/// An order of heights as its letters: one to three of H, M and L, each once.
#[must_use]
pub fn height_order(letters: &str) -> Option<Vec<Height>> {
    let mut order = Vec::new();
    for c in letters.trim().chars() {
        let h = match c.to_ascii_uppercase() {
            'H' => Height::High,
            'M' => Height::Medium,
            'L' => Height::Low,
            _ => return None,
        };
        if order.contains(&h) {
            return None;
        }
        order.push(h);
    }
    (!order.is_empty()).then_some(order)
}

/// The letters of an order of heights.
#[must_use]
pub fn order_letters(order: &[Height]) -> String {
    order
        .iter()
        .map(|h| match h {
            Height::High => 'H',
            Height::Medium => 'M',
            Height::Low => 'L',
        })
        .collect()
}

/// A height as the player reads it.
#[must_use]
pub const fn height_name(h: Height) -> &'static str {
    match h {
        Height::High => "High",
        Height::Medium => "Medium",
        Height::Low => "Low",
    }
}

/// An order in words: "High, Medium, Low", or "Low only".
#[must_use]
pub fn order_words(order: &[Height]) -> String {
    match order {
        [one] => format!("{} only", height_name(*one)),
        _ => {
            let names: Vec<&str> = order.iter().map(|h| height_name(*h)).collect();
            names.join(", ")
        }
    }
}

/// The chance for a hit that does damage to leave its height's effect, with these buffed skills:
/// less when Dirty Fighting is under the weapon's.
#[must_use]
pub fn effect_chance(dirty: u32, weapon: u32) -> f64 {
    if weapon == 0 || dirty >= weapon {
        EFFECT_CHANCE
    } else {
        EFFECT_CHANCE * f64::from(dirty) / f64::from(weapon)
    }
}

/// How the rotation stands, for its window and `/ra dfheight`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rotation {
    pub on: bool,
    pub order: Vec<Height>,
    /// The height once the order's effects are on; none is the attack height set.
    pub then: Option<Height>,
    pub target: Option<Struck>,
}

/// The monster fought, as the rotation has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Struck {
    pub name: String,
    /// The order's heights, each with the time its effect has left.
    pub effects: Vec<(Height, Option<Duration>)>,
    /// Where the next attack is aimed, with the rotation on.
    pub next: Option<Height>,
}

impl Rotation {
    /// How it stands in words, the switch `name` first. `chance` is a hit's, none untrained.
    #[must_use]
    pub fn line(&self, name: &str, chance: Option<f64>) -> String {
        let on = if self.on { "on" } else { "off" };
        let Some(chance) = chance else {
            return format!(
                "{name} is {on}. Dirty Fighting is not trained, so attacks use the attack height \
                 you set."
            );
        };
        let then = self
            .then
            .map_or("the attack height you set", |h| height_name(h));
        let mut line = format!(
            "{name} is {on}. The order is {}, then {then}. Each hit has about a {:.0} percent \
             chance.",
            order_words(&self.order),
            chance * 100.0
        );
        let Some(t) = &self.target else {
            line.push_str(" No target.");
            return line;
        };
        if t.effects.iter().all(|(_, left)| left.is_none()) {
            line.push_str(&format!(" Nothing has landed on {} yet.", t.name));
        } else {
            let each: Vec<String> = t
                .effects
                .iter()
                .map(|(h, left)| match left.map(|l| l.as_secs_f64().ceil()) {
                    None => format!("{} off", height_name(*h)),
                    Some(s) if s <= 1.0 => format!("{} 1 second", height_name(*h)),
                    Some(s) => format!("{} {s:.0} seconds", height_name(*h)),
                })
                .collect();
            line.push_str(&format!(" {}: {}.", t.name, each.join(", ")));
        }
        if let Some(h) = t.next {
            line.push_str(&format!(" The next attack aims {}.", h.key()));
        }
        line
    }
}

/// The height whose effect a line says the character named `me` put on a monster, and that
/// monster's name; none for any other line, another's effect among them.
#[must_use]
pub fn effect_landed<'a>(line: &'a str, me: &str) -> Option<(Height, &'a str)> {
    if me.is_empty() {
        return None;
    }
    let rest = line
        .trim()
        .strip_prefix(EFFECT_LINE)?
        .strip_prefix(me)?
        .strip_prefix(" delivers ")?;
    let rest = rest
        .strip_prefix("a ")
        .or_else(|| rest.strip_prefix("an "))?;
    let (height, target) = EFFECTS.iter().find_map(|(words, h)| {
        rest.strip_prefix(words)?
            .strip_prefix(" to ")
            .map(|t| (*h, t))
    })?;
    let target = target.strip_suffix('!').unwrap_or(target).trim();
    (!target.is_empty()).then_some((height, target))
}

/// The Dirty Fighting effects the character put on monsters, by id: when each runs out.
#[derive(Debug, Default)]
pub struct Afflicted(BTreeMap<u32, [Option<Duration>; 3]>);

const fn slot(h: Height) -> usize {
    match h {
        Height::High => 0,
        Height::Medium => 1,
        Height::Low => 2,
    }
}

impl Afflicted {
    /// The effect of height `h` landed on monster `id`.
    pub fn landed(&mut self, id: u32, h: Height, now: Duration) {
        self.0
            .retain(|_, until| until.iter().flatten().any(|u| *u > now));
        if self.0.len() >= REMEMBERED && !self.0.contains_key(&id) {
            let first = self
                .0
                .iter()
                .min_by_key(|(_, until)| until.iter().flatten().max().copied())
                .map(|(id, _)| *id);
            if let Some(first) = first {
                self.0.remove(&first);
            }
        }
        self.0.entry(id).or_default()[slot(h)] = Some(now + EFFECT_LASTS);
    }

    pub fn forget(&mut self, id: u32) {
        self.0.remove(&id);
    }

    /// How long the effect of height `h` on monster `id` has left; none when it is off.
    #[must_use]
    pub fn left(&self, id: u32, h: Height, now: Duration) -> Option<Duration> {
        let until = self.0.get(&id)?[slot(h)]?;
        until.checked_sub(now).filter(|l| !l.is_zero())
    }

    /// Where the next blow at `id` is aimed: the first height of `order` whose effect it is
    /// without or is about to be, else `then`.
    #[must_use]
    pub fn aim(&self, id: u32, order: &[Height], then: Height, now: Duration) -> Height {
        let until = self.0.get(&id);
        order
            .iter()
            .copied()
            .find(|h| {
                until
                    .and_then(|u| u[slot(*h)])
                    .is_none_or(|u| u <= now + EFFECT_RENEWED)
            })
            .unwrap_or(then)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strength(
        fight: Power,
        use_recklessness: bool,
        reckless: bool,
        varied: (u8, u8),
    ) -> Strength {
        Strength {
            fight,
            use_recklessness,
            reckless,
            varied,
        }
    }

    #[test]
    fn the_set_power_is_the_fights_and_auto_is_reckless_only_when_trained_and_used() {
        let set = |f, u, t| strength(f, u, t, (50, 100)).percent(PowerMode::Set, 7);
        assert_eq!(set(Power::At(85), true, true), 85);
        assert_eq!(set(Power::Auto, true, true), 80);
        assert_eq!(set(Power::Auto, true, false), 100);
        assert_eq!(set(Power::Auto, false, true), 100);
        let reckless =
            |t| strength(Power::At(85), false, t, (50, 100)).percent(PowerMode::Reckless, 7);
        assert_eq!((reckless(true), reckless(false)), (80, 100));
    }

    #[test]
    fn a_varied_power_stays_in_its_range_and_a_reckless_one_in_the_band_too() {
        let seen = |mode, trained, varied| {
            let mut dice = Dice::default();
            let s = strength(Power::At(85), false, trained, varied);
            let all: Vec<u8> = (0..2000).map(|_| s.percent(mode, dice.roll())).collect();
            (
                *all.iter().min().expect("some"),
                *all.iter().max().expect("some"),
            )
        };
        assert_eq!(seen(PowerMode::Variable, true, (50, 100)), (50, 100));
        assert_eq!(seen(PowerMode::Variable, true, (90, 60)), (60, 90));
        assert_eq!(seen(PowerMode::RecklessVariable, true, (50, 100)), (50, 80));
        assert_eq!(seen(PowerMode::RecklessVariable, true, (85, 100)), (20, 80));
        assert_eq!(
            seen(PowerMode::RecklessVariable, false, (85, 100)),
            (85, 100)
        );
    }

    #[test]
    fn an_order_of_heights_is_one_to_three_letters_each_once() {
        assert_eq!(
            height_order("hml"),
            Some(vec![Height::High, Height::Medium, Height::Low])
        );
        assert_eq!(height_order("L"), Some(vec![Height::Low]));
        assert_eq!(order_letters(&[Height::Low, Height::High]), "LH");
        for bad in ["", "HH", "HMLH", "X"] {
            assert_eq!(height_order(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_the_characters_own_effect_lines_are_read() {
        let read = |line| effect_landed(line, "Alba");
        assert_eq!(
            read("Dirty Fighting! Alba delivers a Bleeding Assault to Drudge Skulker!"),
            Some((Height::Medium, "Drudge Skulker"))
        );
        assert_eq!(
            read("Dirty Fighting! Alba delivers an Unbalancing Blow to Olthoi!\n"),
            Some((Height::Low, "Olthoi"))
        );
        for other in [
            "Dirty Fighting! Drudge Skulker delivers a Bleeding Blow to Alba!",
            "Dirty Fighting! Albat delivers a Bleeding Blow to Olthoi!",
            "Bob says, \"Dirty Fighting! Alba delivers a Bleeding Blow to Olthoi!\"",
            "Dirty Fighting! Alba delivers a Mystery Blow to Olthoi!",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    #[test]
    fn the_rotation_goes_down_its_order_and_back_as_an_effect_nears_its_end() {
        let order = height_order("HML").expect("an order");
        let mut on = Afflicted::default();
        let at = Duration::from_secs;
        let aim = |on: &Afflicted, now| on.aim(1, &order, Height::Medium, at(now));
        assert_eq!(aim(&on, 0), Height::High);
        on.landed(1, Height::High, at(0));
        assert_eq!(aim(&on, 1), Height::Medium);
        on.landed(1, Height::Medium, at(2));
        assert_eq!(aim(&on, 3), Height::Low);
        on.landed(1, Height::Low, at(4));
        assert_eq!(aim(&on, 5), Height::Medium, "all on: the height given");
        assert_eq!(aim(&on, 14), Height::Medium);
        assert_eq!(aim(&on, 15), Height::High, "five seconds from its end");
        assert_eq!(
            on.aim(2, &order, Height::Low, at(5)),
            Height::High,
            "another monster"
        );
        assert_eq!(on.left(1, Height::High, at(5)), Some(at(15)));
        assert_eq!(on.left(1, Height::High, at(20)), None);
        on.forget(1);
        assert_eq!(aim(&on, 5), Height::High);
        assert_eq!(on.left(1, Height::High, at(5)), None);
    }

    #[test]
    fn the_chance_shrinks_with_dirty_fighting_under_the_weapon_skill() {
        let is = |df, weapon, chance: f64| (effect_chance(df, weapon) - chance).abs() < 1e-9;
        assert!(is(400, 400, 0.25) && is(500, 400, 0.25) && is(200, 400, 0.125));
        assert!(is(200, 0, 0.25) && is(0, 400, 0.0));
    }

    #[test]
    fn the_rotations_line_says_what_is_on_the_target_and_where_the_next_attack_aims() {
        let mut r = Rotation {
            on: true,
            order: height_order("HML").expect("an order"),
            ..Rotation::default()
        };
        let head =
            "The rotation is on. The order is High, Medium, Low, then the attack height you \
                    set. Each hit has about a 25 percent chance.";
        let says = |r: &Rotation| r.line("The rotation", Some(0.25));
        assert_eq!(says(&r), format!("{head} No target."));
        r.target = Some(Struck {
            name: "Olthoi".into(),
            effects: r.order.iter().map(|h| (*h, None)).collect(),
            next: Some(Height::High),
        });
        assert_eq!(
            says(&r),
            format!("{head} Nothing has landed on Olthoi yet. The next attack aims high.")
        );
        let t = r.target.as_mut().expect("a target");
        t.effects[0].1 = Some(Duration::from_millis(13_200));
        t.effects[2].1 = Some(Duration::from_millis(900));
        t.next = Some(Height::Medium);
        assert_eq!(
            says(&r),
            format!(
                "{head} Olthoi: High 14 seconds, Medium off, Low 1 second. The next attack aims \
                 medium."
            )
        );
        r = Rotation {
            order: vec![Height::Low],
            then: Some(Height::High),
            ..Rotation::default()
        };
        assert_eq!(
            r.line("The rotation", Some(0.1)),
            "The rotation is off. The order is Low only, then High. Each hit has about a 10 \
             percent chance. No target."
        );
        assert!(r.line("The rotation", None).contains("not trained"));
    }
}
