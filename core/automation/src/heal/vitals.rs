//! Auto-Heal's vitals step, as RynthAi's (BuffManager.CheckVitals and its helpers): each look goes
//! through the emergency step, then health, then mana, then stamina, and the first thing it can do
//! is the job. Health uses Heal At in a fight Auto-Combat fights and Top Off HP otherwise. A kit
//! goes before Heal Self and a potion after it, and the kit Kit Min Success skipped is the last
//! resort. Out of the magic stance a vital spell starts no caster swap while a kit or potion can do
//! the job. Only Heal Self, Stamina to Health, Revitalize and Stamina to Mana are cast, at the
//! levels Life Magic allows. The magic stance is never asked for without a caster in hand, so with
//! none held or carried a spell is skipped and the kit or potion goes.

use std::collections::BTreeMap;
use std::time::Duration;

use super::{
    casts_left, component_lacking, components, kit_chance_in, spell_chance, Act, AutoHeal, Choice,
    HealSettings, Method, Restorative, RestorativeKind, Unusable, Vital, VitalEffect, VitalPlan,
    VitalSpell, HEALING, HEAL_INSTEAD, STAMINA_FLOOR,
};
use crate::character::{Character, School, Stance};
use crate::script_spells::{Kind, Outcome as Asked};

/// The four self spells the vitals step casts, by family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VitalFamily {
    HealSelf,
    StaminaToHealth,
    Revitalize,
    StaminaToMana,
}

impl VitalFamily {
    /// Its name as RynthAi's spell picker names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::HealSelf => "Heal Self",
            Self::StaminaToHealth => "Stamina to Health Self",
            Self::Revitalize => "Revitalize Self",
            Self::StaminaToMana => "Stamina to Mana Self",
        }
    }

    /// The family `sp` is of, by what it does to the caster's vitals, and none for the rest.
    #[must_use]
    pub const fn of(sp: &VitalSpell) -> Option<Self> {
        match sp.effect {
            VitalEffect::Restore {
                vital: Vital::Health,
                ..
            } => Some(Self::HealSelf),
            VitalEffect::Restore {
                vital: Vital::Stamina,
                ..
            } => Some(Self::Revitalize),
            VitalEffect::Move {
                from: Vital::Stamina,
                to: Vital::Health,
                ..
            } => Some(Self::StaminaToHealth),
            VitalEffect::Move {
                from: Vital::Stamina,
                to: Vital::Mana,
                ..
            } => Some(Self::StaminaToMana),
            _ => None,
        }
    }

    /// The vital it is cast for (RynthAi's VitalLabel).
    #[must_use]
    pub const fn vital(self) -> Vital {
        match self {
            Self::HealSelf | Self::StaminaToHealth => Vital::Health,
            Self::Revitalize => Vital::Stamina,
            Self::StaminaToMana => Vital::Mana,
        }
    }

    /// A heal: never held back by its cost, and the lowest level above the allowed ones is tried
    /// when none at them is known.
    const fn heals(self) -> bool {
        matches!(self, Self::HealSelf | Self::StaminaToHealth)
    }
}

/// Health that fell this lately makes it a fight.
const HEALTH_FELL_COUNTS: Duration = Duration::from_secs(5);
/// How far back the health readings go for its trend.
const HEALTH_TREND_WINDOW_MS: u64 = 4000;
/// A stamina use with nothing else for the vitals meanwhile: a kit's 2.4 seconds and the look
/// after it.
pub const STAMINA_USE_BLIND_MS: u64 = 3000;
/// The fall's rate is never taken over less than this.
const HEALTH_TREND_MIN_SPAN_MS: u64 = 1000;
/// A cast in a fight: once begun it runs on the server, and a kit asked for meanwhile waits
/// behind it.
pub const CAST_AHEAD_MS: u64 = 3000;
/// Nothing could heal first: the stamina uses go this long without asking again.
const HEAL_FIRST_UNAVAILABLE: Duration = Duration::from_secs(3);
/// One potion at most this often.
const POTION_EVERY: Duration = Duration::from_millis(2500);
/// After the server refused a kit, the next waits this long.
const KIT_RETRY_AFTER_REFUSAL: Duration = Duration::from_millis(1000);
/// A kit refused this many times within [`KIT_REFUSED_STREAK`] no longer counts as a heal for the
/// caster swap.
const KIT_REFUSED_STREAK_MAX: u32 = 3;
const KIT_REFUSED_STREAK: Duration = Duration::from_secs(10);
/// Kit Min Success with a melee or missile weapon out, when Kit Min Success is higher.
pub const WEAPON_OUT_KIT_MIN: u32 = 30;
/// "You're too busy!" waits this long the first time, doubling to the most.
const BUSY_BACKOFF_BASE_MS: u64 = 500;
const BUSY_BACKOFF_MAX_MS: u64 = 8000;
/// A heal waits at most this long between tries while the game says the character is too busy.
const BUSY_HEAL_RETRY: Duration = Duration::from_millis(1500);
/// A refusal of a vital spell for mana: no recast of its family for this long.
pub const LOW_MANA_REST: Duration = Duration::from_secs(2);
/// A refusal for mana counts this long when the costs are not known.
const MANA_REFUSAL_MEMORY: Duration = Duration::from_secs(5);
/// Any other hard refusal rests the spell's family this long.
pub const FAMILY_REST: Duration = Duration::from_secs(120);
/// A level refused for its components is passed over this long.
pub const NO_COMPONENTS_REST: Duration = Duration::from_secs(600);
/// A wand gate episode with no refusal this long is over.
const WAND_GATE_QUIET: Duration = Duration::from_secs(5);
/// A swap to a caster counts as under way this long after its wield went out.
const SWAP_UNDER_WAY: Duration = Duration::from_secs(5);
/// The switch to a caster failed: no new one for this long.
pub const SWAP_BLOCKED_RETRY: Duration = Duration::from_secs(10);
/// How often the same routine line about the vitals is said again.
const SAY_EVERY: Duration = Duration::from_secs(10);

/// Each kit's bonus to the Healing skill by name, for a kit whose own was never read.
const KIT_BOOSTS: [(&str, u32); 14] = [
    ("Light Infused Healing Kit", 250),
    ("Plentiful Healing Kit", 100),
    ("Gifted Healing Kit", 100),
    ("Adept Healing Kit", 75),
    ("Handy Healing Kit", 50),
    ("Treated Healing Kit", 25),
    ("Peerless Healing Kit", 20),
    ("Excellent Healing Kit", 10),
    ("Plain Healing Kit", 0),
    ("Medicated Stamina Kit", 500),
    ("Gauntlet Stamina Kit", 225),
    ("Greater Stamina Kit", 200),
    ("Lesser Stamina Kit", 100),
    ("Eternal Stamina Kit", 100),
];

/// Better healing kits heal more a use: the best in the pack goes first.
const KIT_RANKS: [&str; 5] = ["Peerless", "Excellent", "Gifted", "Adept", "Treated"];

/// What the vitals step remembers from one look to the next.
#[derive(Debug, Default)]
pub(super) struct VitalsState {
    /// A Re-stam To run is under way, and the stamina actions it sent.
    pub restam_run: bool,
    pub restam_casts: u32,
    pub last_potion: Option<Duration>,
    pub kit_refused_at: Option<Duration>,
    /// Kits the server refused lately, by id: how many times, the first and the last.
    pub kit_streaks: BTreeMap<u32, (u32, Duration, Duration)>,
    /// Whether Healing read trained when the server refused a kit for it (0x04FC).
    pub kit_untrained_refusal: Option<bool>,
    /// The server refused a kit because an item of the character's is in a trade (0x0453), which
    /// is still open.
    pub kit_traded: bool,
    /// Health readings of the last few seconds, in percent.
    pub samples: Vec<(Duration, u32)>,
    pub fell_last: Option<u32>,
    pub fell_at: Option<Duration>,
    pub heal_first_unavailable: Option<Duration>,
    pub busy_until: Option<Duration>,
    pub busy_streak: u32,
    pub last_cast: Option<Duration>,
    /// Families resting after a refusal, until a time, and why.
    pub parked: BTreeMap<VitalFamily, (Duration, String)>,
    /// When a wield of a caster for a vital spell went out.
    pub swap_since: Option<Duration>,
    pub swap_blocked_until: Option<Duration>,
    /// The vitals whose spell the wand gate refuses now: the spell and the last refusal.
    pub gate: BTreeMap<Vital, (String, Duration)>,
    pub mana_refused_at: Option<Duration>,
    pub mana_starved_said: bool,
    /// Out of stamina, resting to Re-stam At.
    pub resting: bool,
    pub said_at: BTreeMap<&'static str, Duration>,
    pub kit_skill_said: String,
}

/// What the vitals step sees on one look.
pub(super) struct Ctx<'a> {
    pub c: &'a Character,
    pub s: &'a HealSettings,
    /// The kits, potions and food carried, with what each restores.
    pub items: Vec<Restorative>,
    pub now: Duration,
    /// A monster within Monster Range, or health fell lately (RynthAi's InCombatNow).
    pub in_combat: bool,
    /// The fight's lines for stamina and mana: in a fight, or through a round of buffs.
    pub fight_lines: bool,
    /// Heal At for health: in a fight Auto-Combat fights, or through a round of buffs.
    pub fight_hp_line: bool,
    /// Auto-Combat fights with a caster.
    pub magic_fighter: bool,
    /// Auto-Combat is on with a monster within Monster Range: a cast may come next.
    pub monster_near: bool,
    /// The caster from the pack a spell may hold.
    pub hold: Option<u32>,
    /// Combat has the turn because no heal landed: no stance change or peace switch now.
    pub heal_hold: bool,
    /// The mana a buff of the round under way waits for.
    pub buff_needs: Option<u32>,
    /// A monster struck at the character lately.
    pub struck: bool,
}

impl Ctx<'_> {
    fn magic(&self) -> bool {
        self.c.stance == Stance::Magic
    }

    /// No stance change for a vital spell: combat has the turn and the stance is not Magic.
    fn no_stance_change(&self) -> bool {
        self.heal_hold && !self.magic()
    }
}

/// What the vitals step does now.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Got {
    Do(Choice),
    /// Handled, waiting: nothing else goes for the vitals meanwhile.
    Wait(String),
}

/// Why a method did nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Why {
    pub text: String,
    /// A kit there and skipped only for its Kit Min Success.
    pub under_min: bool,
}

impl From<String> for Why {
    fn from(text: String) -> Self {
        Self {
            text,
            under_min: false,
        }
    }
}

impl From<&str> for Why {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

type Try = Result<Got, Why>;

/// What a pass the player asked for does now.
pub(super) enum Pick {
    /// Restore `vital` with `choice`. `restam` counts it toward a Re-stam To run, and `aside`
    /// is said after what it does.
    Do {
        vital: Vital,
        choice: Choice,
        restam: bool,
        aside: &'static str,
    },
    /// A step toward it waits: why.
    Wait(String),
    /// Nothing to do, or nothing could: the line to say.
    Said(String),
}

/// The vitals as an asked pass's line gives them.
pub(super) fn vitals_line(c: &Character) -> String {
    format!(
        "health {}%, stamina {}%, mana {}%",
        pct(c.health),
        pct(c.stamina),
        pct(c.mana)
    )
}

fn or_dash(why: &str) -> &str {
    if why.is_empty() {
        "-"
    } else {
        why
    }
}

/// The vitals step's result.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Outcome {
    /// Restore `vital` with `choice`. `restam` counts it toward a Re-stam To run.
    Do {
        vital: Vital,
        choice: Choice,
        restam: bool,
    },
    /// Waiting for `vital`, and why.
    Wait { vital: Vital, why: String },
}

fn outcome(vital: Vital, got: Got) -> Outcome {
    match got {
        Got::Do(choice) => Outcome::Do {
            vital,
            choice,
            restam: false,
        },
        Got::Wait(why) => Outcome::Wait { vital, why },
    }
}

/// A vital's percent, rounded down, and 100 with its most not known.
#[must_use]
pub fn pct((cur, most): (u32, u32)) -> u32 {
    if most == 0 {
        return 100;
    }
    u32::try_from(u64::from(cur) * 100 / u64::from(most)).unwrap_or(100)
}

/// Stamina To Health At and its stamina floor allow Stamina to Health now.
#[must_use]
pub fn stamina_to_health_allowed(s: &HealSettings, hp: u32, st: u32) -> bool {
    s.stamina_to_health_below > 0
        && hp <= s.stamina_to_health_below
        && st > s.stamina_to_health_stamina
}

/// The stamina percent to restore under now (RynthAi's StaminaLine): Re-stam At in a fight, and
/// Re-stam To through a run started under Re-stam At, which goes on after the fight and ends at
/// Re-stam To or after [`super::RESTAM_RUN`] actions. Between fights Top Off Stamina.
pub fn stamina_line(
    fight: bool,
    st: u32,
    s: &HealSettings,
    run: &mut bool,
    casts: &mut u32,
) -> u32 {
    let (at, to, top) = (s.stamina_below, s.restam_to, s.stamina_idle_below);
    if !fight {
        if *run && to > at && st < to && *casts < super::RESTAM_RUN {
            return to.max(top);
        }
        if to > at && st < at {
            *run = true;
            *casts = 0;
            return to.max(top);
        }
        *run = false;
        return top;
    }
    if to <= at {
        *run = false;
        return at;
    }
    if st < at {
        if !*run {
            *run = true;
            *casts = 0;
        }
    } else if st >= to || *casts >= super::RESTAM_RUN {
        *run = false;
    }
    if *run {
        to
    } else {
        at
    }
}

/// Health in `horizon_ms` at the rate it has fallen since its latest high among `samples` (that
/// rate over at least a second), or `cur` when it isn't falling.
#[must_use]
pub fn projected_health_pct(
    samples: &[(Duration, u32)],
    now: Duration,
    cur: u32,
    horizon_ms: u64,
) -> i64 {
    let mut peak = cur;
    let mut peak_at = now;
    for &(at, p) in samples {
        if at > now || now.saturating_sub(at) > Duration::from_millis(HEALTH_TREND_WINDOW_MS) {
            continue;
        }
        if p > peak || (p == peak && p > cur && at > peak_at) {
            peak = p;
            peak_at = at;
        }
    }
    let drop = i64::from(peak) - i64::from(cur);
    if drop <= 0 {
        return i64::from(cur);
    }
    let span = u64::try_from(now.saturating_sub(peak_at).as_millis())
        .unwrap_or(u64::MAX)
        .max(HEALTH_TREND_MIN_SPAN_MS);
    let horizon = i64::try_from(horizon_ms).unwrap_or(i64::MAX);
    let span = i64::try_from(span).unwrap_or(i64::MAX);
    // Rounded down, as RynthAi's Math.Floor: toward minus infinity.
    let fall = drop * horizon;
    let whole = fall / span + i64::from(fall % span != 0);
    i64::from(cur) - whole
}

/// Out of stamina: the server refuses every kit and a swing does next to nothing.
#[must_use]
pub const fn exhausted(c: &Character) -> bool {
    c.stamina.1 > 0 && c.stamina.0 == 0
}

/// A kit's name: used on oneself, never drunk.
#[must_use]
pub fn is_kit_name(name: &str) -> bool {
    name.trim_end().to_lowercase().ends_with(" kit")
}

/// The vital a potion or food restores, by its name as RynthAi types it (PotionType).
#[must_use]
pub fn potion_type(name: &str) -> Option<Vital> {
    let n = name.to_lowercase();
    if n.ends_with("field rations") {
        Some(Vital::Stamina)
    } else if n.contains("mana") {
        Some(Vital::Mana)
    } else if n.contains("stamina") {
        Some(Vital::Stamina)
    } else if n.contains("heal") || n.contains("health") {
        Some(Vital::Health)
    } else {
        None
    }
}

fn ends_with_ci(name: &str, suffix: &str) -> bool {
    name.to_lowercase().ends_with(&suffix.to_lowercase())
}

fn contains_ci(name: &str, part: &str) -> bool {
    name.to_lowercase().contains(&part.to_lowercase())
}

/// A healing kit's rank: the best first, Crude last.
pub fn healing_kit_rank(name: &str) -> usize {
    KIT_RANKS
        .iter()
        .position(|k| contains_ci(name, k))
        .unwrap_or_else(|| {
            if contains_ci(name, "Crude") {
                KIT_RANKS.len() + 1
            } else {
                KIT_RANKS.len()
            }
        })
}

/// A stamina kit's rank: Greater restores the most, Lesser the least.
fn stamina_kit_rank(name: &str) -> usize {
    if contains_ci(name, "Greater") {
        0
    } else if contains_ci(name, "Lesser") {
        2
    } else {
        1
    }
}

/// `kit` with its bonus to the Healing skill: its own once read, else the bonus its name has.
fn with_boost(kit: &Restorative) -> Restorative {
    let mut k = kit.clone();
    if k.boost.is_none() {
        k.boost = KIT_BOOSTS
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&k.name))
            .map(|(_, b)| *b);
    }
    k
}

/// The vital a potion or food restores: a potion's as read or named, food's only by its name.
fn potion_vital(r: &Restorative) -> Option<Vital> {
    match r.kind {
        RestorativeKind::Potion => potion_type(&r.name).or(r.vital),
        _ => potion_type(&r.name),
    }
}

fn is_potion(r: &Restorative) -> bool {
    matches!(r.kind, RestorativeKind::Potion | RestorativeKind::Food) && !is_kit_name(&r.name)
}

fn plain(s: &str) -> String {
    s.trim_end_matches('.').to_owned()
}

impl AutoHeal {
    fn say_every(&mut self, key: &'static str, now: Duration, every: Duration) -> bool {
        match self.vit.said_at.get(key) {
            Some(t) if now.saturating_sub(*t) < every => false,
            _ => {
                self.vit.said_at.insert(key, now);
                true
            }
        }
    }

    /// Why no kit may be used now: Healing untrained, or the server refused a kit for it with
    /// Healing's training unchanged since. Each change is said once.
    pub(super) fn kit_skill_block(&mut self, c: &Character) -> Option<String> {
        let trained = c.skill(HEALING).trained;
        let mut why = None;
        if let Some(at) = self.vit.kit_untrained_refusal {
            if at == trained {
                why = Some("Healing isn't trained, as the server said of a kit".to_owned());
            } else {
                self.vit.kit_untrained_refusal = None;
            }
        }
        if why.is_none() && !trained {
            why = Some("Healing isn't trained".to_owned());
        }
        let now = why.clone().unwrap_or_default();
        if now != self.vit.kit_skill_said {
            if why.is_some() {
                self.details.push(format!(
                    "No healing, stamina or mana kit is used because {now}. Spells and potions heal instead."
                ));
            } else if !self.vit.kit_skill_said.is_empty() {
                self.details
                    .push("Healing reads trained again, so kits may be used again.".to_owned());
            }
            self.vit.kit_skill_said = now;
        }
        why
    }

    fn kit_skill_blocked(&self, c: &Character) -> bool {
        let trained = c.skill(HEALING).trained;
        !trained
            || self.vit.kit_untrained_refusal == Some(trained)
            || self.vit.kit_traded
            || exhausted(c)
    }

    /// No kit works on a character with an item of its own in a trade: none goes until it closes.
    pub(super) fn kit_trade_seen(&mut self, trading: bool) {
        if self.vit.kit_traded && !trading {
            self.vit.kit_traded = false;
            self.details
                .push("Trade closed. Kits are available again.".to_owned());
        }
    }

    /// A kit the server refused [`KIT_REFUSED_STREAK_MAX`] times lately: no heal for the gate.
    fn kit_out_for_gate(&self, id: u32, now: Duration) -> bool {
        self.vit.kit_streaks.get(&id).is_some_and(|(n, _, last)| {
            *n >= KIT_REFUSED_STREAK_MAX && now.saturating_sub(*last) <= KIT_REFUSED_STREAK
        })
    }

    /// The server refused kit `id`: the next waits a moment, and a streak of them stops it
    /// counting for the gate.
    pub(super) fn kit_refused(&mut self, id: u32, now: Duration, code: Option<u32>, trained: bool) {
        self.vit.kit_refused_at = Some(now);
        self.vit
            .kit_streaks
            .retain(|_, (_, _, last)| now.saturating_sub(*last) <= KIT_REFUSED_STREAK);
        let next = match self.vit.kit_streaks.get(&id) {
            Some((n, first, _)) if now.saturating_sub(*first) <= KIT_REFUSED_STREAK => {
                (n + 1, *first, now)
            }
            _ => (1, now, now),
        };
        self.vit.kit_streaks.insert(id, next);
        if next.0 == KIT_REFUSED_STREAK_MAX {
            self.details.push(format!(
                "A kit was refused {KIT_REFUSED_STREAK_MAX} times in 10 seconds, so it no longer stops a vital spell from taking up a caster."
            ));
        }
        if code == Some(0x0453) && !self.vit.kit_traded {
            self.vit.kit_traded = true;
            self.details.push(
                "The server blocks kit use while one of your items is in the trade window. Kit use resumes when the trade closes."
                    .to_owned(),
            );
        }
        if code == Some(0x04FC) {
            self.vit.kit_untrained_refusal = Some(trained);
        }
    }

    /// The healing kit the vitals step would use: the first listed one still carried, else the
    /// best in the pack.
    fn health_kit<'a>(&self, x: &'a Ctx<'_>, gate: bool) -> Option<&'a Restorative> {
        let skip = |r: &Restorative| gate && self.kit_out_for_gate(r.id, x.now);
        for name in &x.s.items {
            if contains_ci(name, "Stamina Kit") {
                continue;
            }
            if let Some(r) = x.items.iter().find(|r| {
                r.name.eq_ignore_ascii_case(name)
                    && r.kind == RestorativeKind::Kit
                    && r.vital == Some(Vital::Health)
                    && !skip(r)
            }) {
                return Some(r);
            }
        }
        x.items
            .iter()
            .filter(|r| ends_with_ci(&r.name, "Healing Kit") && !skip(r))
            .min_by_key(|r| healing_kit_rank(&r.name))
    }

    /// The best stamina kit in the pack.
    fn stamina_kit<'a>(&self, x: &'a Ctx<'_>, gate: bool) -> Option<&'a Restorative> {
        x.items
            .iter()
            .filter(|r| {
                ends_with_ci(&r.name, "Stamina Kit")
                    && !(gate && self.kit_out_for_gate(r.id, x.now))
            })
            .min_by_key(|r| stamina_kit_rank(&r.name))
    }

    /// A vital spell now would need a caster held first: a melee or missile stance, or out of the
    /// magic stance with a caster to take up that is not in hand.
    fn spell_needs_swap(x: &Ctx<'_>) -> bool {
        match x.c.stance {
            Stance::Melee | Stance::Missile => true,
            Stance::Magic => false,
            Stance::Peace => x.c.caster.is_none() && x.hold.is_some(),
        }
    }

    /// The kit's chance in whole percent on what is missing of its vital, rounded down.
    fn kit_percent(x: &Ctx<'_>, kit: &Restorative, v: Vital) -> u32 {
        let (cur, most) = v.of(x.c);
        let peace = x.s.peace_for_kits && !x.heal_hold;
        let chance = kit_chance_in(x.c, &with_boost(kit), most.saturating_sub(cur), peace);
        // The chance is between 0 and 1.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let p = (chance * 100.0).floor() as u32;
        p.min(100)
    }

    /// Whether `kit` may be used: its least chance is 0, or its chance reaches it. A healing kit
    /// needs only [`WEAPON_OUT_KIT_MIN`] when a spell would need a caster held first.
    fn kit_chance_ok(x: &Ctx<'_>, kit: &Restorative, v: Vital, least: u32) -> (bool, u32) {
        let least = if v == Vital::Health && Self::spell_needs_swap(x) {
            least.min(WEAPON_OUT_KIT_MIN)
        } else {
            least
        };
        let p = Self::kit_percent(x, kit, v);
        (least == 0 || p >= least, p)
    }

    fn kit_choice(x: &Ctx<'_>, kit: &Restorative, v: Vital) -> Choice {
        let p = Self::kit_percent(x, kit, v);
        Choice {
            method: Method::Kits,
            what: kit.name.clone(),
            chance: f64::from(p) / 100.0,
            act: Act::Kit(kit.id),
            casts_left: None,
            swap: None,
            mana: 0,
        }
    }

    /// AttemptHealthKitUse: the healing kit, unless it waits or is too likely to fail.
    fn attempt_health_kit(&mut self, x: &Ctx<'_>, ignore_min: bool) -> Try {
        if x.magic() && !x.s.kits_in_magic {
            return Err("the character is in magic mode and Use Kits In Magic Mode is off".into());
        }
        let Some(kit) = self.health_kit(x, false).cloned() else {
            return Err("no healing kit is carried".into());
        };
        if let Some(why) = self.kit_skill_block(x.c) {
            return Err(why.into());
        }
        if self.vit.kit_traded {
            return Err("one of your items is in the trade window".into());
        }
        if exhausted(x.c) {
            return Err("kits require stamina".into());
        }
        if self
            .vit
            .kit_refused_at
            .is_some_and(|t| x.now.saturating_sub(t) < KIT_RETRY_AFTER_REFUSAL)
        {
            return Err("a kit was refused a moment ago".into());
        }
        let (ok, p) = Self::kit_chance_ok(x, &kit, Vital::Health, x.s.min_chance);
        if !ignore_min && !ok {
            return Err(Why {
                text: format!(
                    "{} works {p} percent of the time, under Kit Min Success",
                    kit.name
                ),
                under_min: true,
            });
        }
        Ok(Got::Do(Self::kit_choice(x, &kit, Vital::Health)))
    }

    /// AttemptStaminaKit: the best stamina kit, never under Stamina Kit Min Success.
    fn attempt_stamina_kit(&mut self, x: &Ctx<'_>) -> Try {
        if x.magic() && !x.s.kits_in_magic {
            return Err("the character is in magic mode and Use Kits In Magic Mode is off".into());
        }
        let Some(kit) = self.stamina_kit(x, false).cloned() else {
            return Err("no stamina kit is carried".into());
        };
        if let Some(why) = self.kit_skill_block(x.c) {
            return Err(Why {
                text: why,
                under_min: true,
            });
        }
        if self.vit.kit_traded {
            return Err("one of your items is in the trade window".into());
        }
        if exhausted(x.c) {
            return Err(Why {
                text: "kits require stamina".to_owned(),
                under_min: true,
            });
        }
        if self
            .vit
            .kit_refused_at
            .is_some_and(|t| x.now.saturating_sub(t) < KIT_RETRY_AFTER_REFUSAL)
        {
            return Err("a kit was refused a moment ago".into());
        }
        let (ok, p) = Self::kit_chance_ok(x, &kit, Vital::Stamina, x.s.stamina_kit_min_chance);
        if !ok {
            return Err(Why {
                text: format!(
                    "{} works {p} percent of the time, under Stamina Kit Min Success",
                    kit.name
                ),
                under_min: true,
            });
        }
        Ok(Got::Do(Self::kit_choice(x, &kit, Vital::Stamina)))
    }

    /// A potion for `v` the Items list names and the pack holds.
    fn listed_potion<'a>(x: &'a Ctx<'_>, v: Vital) -> Option<&'a Restorative> {
        x.s.items
            .iter()
            .filter(|n| !is_kit_name(n))
            .find_map(|name| {
                x.items.iter().find(|r| {
                    r.name.eq_ignore_ascii_case(name) && is_potion(r) && potion_vital(r) == Some(v)
                })
            })
    }

    /// A potion for `v` in the pack.
    fn pack_potion<'a>(x: &'a Ctx<'_>, v: Vital) -> Option<&'a Restorative> {
        x.items
            .iter()
            .find(|r| is_potion(r) && potion_vital(r) == Some(v))
    }

    fn has_any_potion(x: &Ctx<'_>, v: Vital) -> bool {
        x.s.use_potions
            && (Self::listed_potion(x, v).is_some() || Self::pack_potion(x, v).is_some())
    }

    /// AttemptPotion: the first potion for `v` the Items list names, else (unless `listed_only`)
    /// the first in the pack.
    fn attempt_potion(&self, x: &Ctx<'_>, listed_only: bool, v: Vital) -> Try {
        if !x.s.use_potions {
            return Err("Use Potions is off".into());
        }
        if self
            .vit
            .last_potion
            .is_some_and(|t| x.now.saturating_sub(t) < POTION_EVERY)
        {
            return Err("a potion was drunk under 2.5 seconds ago".into());
        }
        let found = Self::listed_potion(x, v)
            .or_else(|| (!listed_only).then(|| Self::pack_potion(x, v)).flatten());
        let Some(r) = found else {
            return Err(if listed_only {
                format!("no {} potion is on the Items list", v.name()).into()
            } else {
                format!("no {} potion is on the Items list or in the pack", v.name()).into()
            });
        };
        Ok(Got::Do(Choice {
            method: if r.kind == RestorativeKind::Food {
                Method::Food
            } else {
                Method::Potions
            },
            what: r.name.clone(),
            chance: 1.0,
            act: Act::Item(r.id),
            casts_left: None,
            swap: None,
            mana: 0,
        }))
    }

    /// The highest level of `fam` Life Magic allows that the character knows and has the
    /// components for, and that `skip` leaves.
    pub(super) fn tier_spell<'a>(
        &self,
        c: &'a Character,
        s: &HealSettings,
        fam: VitalFamily,
        skip: &dyn Fn(&VitalSpell) -> bool,
    ) -> Option<&'a VitalSpell> {
        let life = c.skill(School::Life.skill());
        let top = s.levels.highest(life.current);
        c.book
            .catalogue
            .vital_spells
            .values()
            .filter(|sp| {
                VitalFamily::of(sp) == Some(fam)
                    && c.book.knows(sp.id)
                    && sp.level <= top
                    && component_lacking(c, sp.id).is_none()
                    && !self.set_aside.contains_key(&sp.name)
                    && !skip(sp)
            })
            .max_by_key(|sp| (sp.level, sp.id))
    }

    /// The lowest level of `fam` above those Life Magic allows that the character knows and has
    /// the components for: a heal with none at the allowed levels.
    fn above_tier_spell<'a>(
        &self,
        c: &'a Character,
        s: &HealSettings,
        fam: VitalFamily,
    ) -> Option<&'a VitalSpell> {
        let top = s.levels.highest(c.skill(School::Life.skill()).current);
        c.book
            .catalogue
            .vital_spells
            .values()
            .filter(|sp| {
                VitalFamily::of(sp) == Some(fam)
                    && c.book.knows(sp.id)
                    && sp.level > top
                    && component_lacking(c, sp.id).is_none()
                    && !self.set_aside.contains_key(&sp.name)
            })
            .min_by_key(|sp| (sp.level, sp.id))
    }

    /// The Stamina to Mana the vitals step would cast now (RynthAi's TopStaminaToManaId).
    pub(super) fn top_s2m<'a>(&self, c: &'a Character, s: &HealSettings) -> Option<&'a VitalSpell> {
        if !c.skill(School::Life.skill()).trained {
            return None;
        }
        self.tier_spell(c, s, VitalFamily::StaminaToMana, &|_| false)
    }

    /// The mana kept for Stamina to Mana: 1.5 times its cost, never above halfway between the
    /// cost and the most mana, and none when it costs the most mana or more.
    pub(super) fn mana_reserve(&self, c: &Character, s: &HealSettings) -> u32 {
        let cost = self.top_s2m(c, s).map_or(0, |sp| sp.mana);
        let most = c.mana.1;
        if cost == 0 || most == 0 || cost >= most {
            return 0;
        }
        (cost * 3).div_ceil(2).min(cost + (most - cost) / 2)
    }

    /// Mana is under the line it is refilled at: the percent line, or the reserve.
    fn mana_under_line(&self, x: &Ctx<'_>, fight: bool) -> bool {
        let Some(fight_line) = x.s.fight_line(Vital::Mana, x.c) else {
            return false;
        };
        let line = if fight {
            fight_line
        } else {
            x.s.mana_idle_below
        };
        let (cur, most) = x.c.mana;
        if line == 0 || most == 0 {
            return false;
        }
        let reserve = self.mana_reserve(x.c, x.s);
        pct(x.c.mana) < line || (reserve > 0 && cur < reserve)
    }

    /// Mana can't pay for any Stamina to Mana: under the cost of every level it knows, or refused
    /// for mana lately when the costs are not known.
    fn mana_starved(&self, x: &Ctx<'_>) -> Option<(u32, String)> {
        let sp = self.top_s2m(x.c, x.s)?;
        if x.c.mana.1 == 0 {
            return None;
        }
        if sp.mana > 0 {
            let cur = x.c.mana.0;
            let payable = self.tier_spell(x.c, x.s, VitalFamily::StaminaToMana, &|l| l.mana > cur);
            return (cur < sp.mana && payable.is_none()).then(|| (sp.mana, sp.name.clone()));
        }
        self.vit
            .mana_refused_at
            .is_some_and(|t| x.now.saturating_sub(t) < MANA_REFUSAL_MEMORY)
            .then(|| (0, sp.name.clone()))
    }

    /// AttemptVitalCast: the family's spell at the levels allowed, unless it waits or can't go.
    fn attempt_vital_cast(&mut self, x: &Ctx<'_>, fam: VitalFamily) -> Try {
        let c = x.c;
        if !c.skill(School::Life.skill()).trained {
            return Err("Life Magic isn't trained".into());
        }
        if self.vit.busy_until.is_some_and(|t| x.now < t) {
            let retry = self
                .vit
                .last_cast
                .is_none_or(|t| x.now.saturating_sub(t) >= BUSY_HEAL_RETRY);
            if !fam.heals() || !retry {
                return Ok(Got::Wait(
                    "The game said the character is too busy, so the spell waits a moment."
                        .to_owned(),
                ));
            }
        }
        let mut sp = self.tier_spell(c, x.s, fam, &|_| false);
        if sp.is_none() && fam.heals() {
            sp = self.above_tier_spell(c, x.s, fam);
            if let Some(found) = sp {
                if self.say_every("above tier", x.now, Duration::from_secs(30)) {
                    self.details.push(format!(
                        "No {} is known at the levels Life Magic allows now, so {} is tried and may fizzle.",
                        fam.name(),
                        found.name
                    ));
                }
            }
        }
        let Some(mut sp) = sp else {
            self.note_short(x, fam, None);
            return Err(
                format!("no {} is known at the levels Life Magic allows", fam.name()).into(),
            );
        };
        if !fam.heals() && c.mana.1 > 0 && sp.mana > 0 && c.mana.0 < sp.mana {
            let cur = c.mana.0;
            match self.tier_spell(c, x.s, fam, &|l| l.mana > cur) {
                Some(p) => sp = p,
                None => {
                    return Err(format!(
                        "mana {cur} is under the {} that {} costs",
                        sp.mana, sp.name
                    )
                    .into())
                }
            }
        }
        let got = self.cast_vital(x, fam, sp);
        if matches!(got, Ok(Got::Do(_))) {
            self.note_short(x, fam, Some(sp.id));
        }
        got
    }

    /// The best level of `fam` was passed over for a component, if it was, and `cast` goes.
    fn note_short(&mut self, x: &Ctx<'_>, fam: VitalFamily, cast: Option<u32>) {
        if !x.c.components_required {
            return;
        }
        let c = components::supplied(x.c);
        let cur = c.mana.0;
        let costly = |l: &VitalSpell| !fam.heals() && c.mana.1 > 0 && l.mana > cur;
        let Some(best) = self.tier_spell(&c, x.s, fam, &costly) else {
            return;
        };
        if Some(best.id) != cast && component_lacking(x.c, best.id).is_some() {
            self.short_spells
                .note(Some(x.c), (best.id, &best.name), HEAL_INSTEAD, x.now);
        }
    }

    /// CastVital: the spell's own gates, then the cast with the caster it needs held first.
    fn cast_vital(&mut self, x: &Ctx<'_>, fam: VitalFamily, sp: &VitalSpell) -> Try {
        let c = x.c;
        if let Some((until, _)) = self.vit.parked.get(&fam).filter(|(t, _)| x.now < *t) {
            let secs = until.saturating_sub(x.now).as_secs().max(1);
            return Err(format!("{} rests {secs} more seconds after a refusal", fam.name()).into());
        }
        if let Some(t) = self.retry_wait(&sp.name, x.now) {
            let ms = t.saturating_sub(x.now).as_millis();
            return Err(format!("it is tried again after a mana refusal in {ms} ms").into());
        }
        if let Some((_, why)) = &self.hold_casting {
            return Err(plain(why).into());
        }
        if c.caster.is_none() && x.hold.is_none() {
            return Err("it needs a wand, staff or orb, and none is held or carried".into());
        }
        if let Some(why) = self.wand_gate(x, fam) {
            return Err(why.into());
        }
        if !x.magic() && self.vit.swap_blocked_until.is_some_and(|t| x.now < t) {
            return Err("the switch to a caster failed a moment ago".into());
        }
        if x.no_stance_change() {
            return Err(
                "combat has the turn because no heal landed, so a spell changes no stance".into(),
            );
        }
        let life = c.skill(School::Life.skill());
        Ok(Got::Do(Choice {
            method: Method::Spells,
            what: sp.name.clone(),
            chance: spell_chance(life.current, sp.difficulty),
            act: Act::Cast(sp.id),
            casts_left: casts_left(c, sp),
            swap: if c.caster.is_some() { None } else { x.hold },
            mana: sp.mana,
        }))
    }

    /// RynthAi's vital wand gate: out of the magic stance with no caster in hand, the spell for
    /// `fam` starts no swap while a kit or potion can do the job. Why it is refused, if it is.
    fn wand_gate(&mut self, x: &Ctx<'_>, fam: VitalFamily) -> Option<String> {
        let c = x.c;
        let label = fam.vital();
        let swapping = self
            .vit
            .swap_since
            .is_some_and(|t| x.now.saturating_sub(t) < SWAP_UNDER_WAY);
        let hp = pct(c.health);
        let refuse = if swapping || x.magic() || c.caster.is_some() {
            None
        } else if label == Vital::Mana {
            x.in_combat
                .then(|| "Stamina to Mana takes up no caster in a fight".to_owned())
        } else if (label != Vital::Stamina && hp <= x.s.health_emergency_below)
            || (fam == VitalFamily::StaminaToHealth
                && stamina_to_health_allowed(x.s, hp, pct(c.stamina)))
            || (label == Vital::Health && !x.in_combat && self.health_kit_under_min(x))
        {
            None
        } else {
            let stamina = label == Vital::Stamina;
            let kit = if stamina {
                self.has_usable_stamina_kit(x)
            } else {
                self.has_usable_health_kit(x)
            };
            let potion = !kit && Self::has_any_potion(x, label);
            if kit {
                Some("a kit is carried, so the spell takes up no caster".to_owned())
            } else if potion {
                Some("a potion is carried, so the spell takes up no caster".to_owned())
            } else {
                None
            }
        };
        match refuse {
            Some(why) => {
                if !self.vit.gate.contains_key(&label) {
                    self.details.push(format!(
                        "{} takes up no caster for now because {why}. The kit or potion goes instead.",
                        fam.name()
                    ));
                }
                self.vit.gate.insert(label, (fam.name().to_owned(), x.now));
                Some(why)
            }
            None => {
                if let Some((what, _)) = self.vit.gate.remove(&label) {
                    self.details
                        .push(format!("{what} may take up a caster again."));
                }
                None
            }
        }
    }

    /// Ends the wand gate's episodes that saw no refusal for a while.
    pub(super) fn tick_wand_gate(&mut self, now: Duration) {
        let done: Vec<Vital> = self
            .vit
            .gate
            .iter()
            .filter(|(_, (_, t))| now.saturating_sub(*t) >= WAND_GATE_QUIET)
            .map(|(v, _)| *v)
            .collect();
        for v in done {
            if let Some((what, _)) = self.vit.gate.remove(&v) {
                self.details.push(format!(
                    "{what} may take up a caster again, as nothing asked for it in 5 seconds."
                ));
            }
        }
    }

    fn has_usable_health_kit(&self, x: &Ctx<'_>) -> bool {
        !self.kit_skill_blocked(x.c) && self.health_kit(x, true).is_some()
    }

    /// The healing kit the step would use is under Kit Min Success for what is missing now.
    fn health_kit_under_min(&self, x: &Ctx<'_>) -> bool {
        if self.kit_skill_blocked(x.c) {
            return false;
        }
        self.health_kit(x, true)
            .is_some_and(|k| !Self::kit_chance_ok(x, k, Vital::Health, x.s.min_chance).0)
    }

    /// A stamina kit is carried that Stamina Kit Min Success lets through.
    fn has_usable_stamina_kit(&self, x: &Ctx<'_>) -> bool {
        if self.kit_skill_blocked(x.c) {
            return false;
        }
        self.stamina_kit(x, true).is_some_and(|k| {
            Self::kit_chance_ok(x, k, Vital::Stamina, x.s.stamina_kit_min_chance).0
        })
    }

    /// TryEmergencyVitals: under Stamina To Health At its spell, under Emergency Heal At out of the
    /// magic stance a kit or potion first. `None`: not handled, the normal chain goes.
    fn try_emergency(&mut self, x: &Ctx<'_>, hp: u32, st: u32) -> Option<Got> {
        let s = x.s;
        let emergency = s.health_emergency_below > 0 && hp <= s.health_emergency_below;
        let s2h = stamina_to_health_allowed(s, hp, st);
        if !emergency && !s2h {
            return None;
        }
        if s2h && !emergency {
            return self
                .attempt_vital_cast(x, VitalFamily::StaminaToHealth)
                .ok();
        }
        if !x.magic() {
            if let Ok(g) = self.attempt_health_kit(x, false) {
                return Some(g);
            }
            if let Ok(g) = self.attempt_potion(x, false, Vital::Health) {
                return Some(g);
            }
        }
        if s2h {
            return self
                .attempt_vital_cast(x, VitalFamily::StaminaToHealth)
                .ok();
        }
        None
    }

    /// AttemptHealChain: the kit, Heal Self and a potion (the potion before the spell with
    /// `items_first`), then the kit Kit Min Success skipped as the last resort. With nothing, why
    /// each did nothing.
    fn heal_chain(&mut self, x: &Ctx<'_>, items_first: bool) -> Result<Got, [String; 3]> {
        let kit = self.attempt_health_kit(x, false);
        let kit_why = match kit {
            Ok(g) => return Ok(g),
            Err(w) => w,
        };
        let mut potion_why = String::new();
        if items_first {
            match self.attempt_potion(x, false, Vital::Health) {
                Ok(g) => return Ok(g),
                Err(w) => potion_why = w.text,
            }
        }
        let spell_why = match self.attempt_vital_cast(x, VitalFamily::HealSelf) {
            Ok(g) => return Ok(g),
            Err(w) => w.text,
        };
        if !items_first {
            match self.attempt_potion(x, false, Vital::Health) {
                Ok(g) => return Ok(g),
                Err(w) => potion_why = w.text,
            }
        }
        if kit_why.under_min {
            if let Ok(g) = self.attempt_health_kit(x, true) {
                if self.say_every("kit under min", x.now, SAY_EVERY) {
                    self.details.push(
                        "No spell or potion could heal, so the kit goes though it is under Kit Min Success."
                            .to_owned(),
                    );
                }
                return Ok(g);
            }
        }
        Err([kit_why.text, spell_why, potion_why])
    }

    /// The heal a script that holds the heals chose, or the wait for it; `None` where Auto-Heal
    /// chooses. It goes before kits, as RynthAi's `TryScriptHeal`; the emergency heals before it.
    fn script_heal(&mut self, x: &Ctx<'_>, line: u32) -> Option<Got> {
        self.script_heal = None;
        let owner = self.scripts.owner(Kind::Heal)?;
        let ask = self
            .scripts
            .ask(Kind::Heal, Some(x.c), line, x.in_combat, x.now);
        let pick = match ask {
            Asked::Wait => {
                return Some(Got::Wait(format!(
                    "Waiting for {owner} to choose the heal."
                )));
            }
            Asked::Own { late } => {
                if late {
                    self.note_once(format!(
                        "{owner} did not choose a heal in time, so Auto-Heal chose."
                    ));
                }
                return None;
            }
            Asked::Cast(p) => p,
        };
        let target = Some(pick.target).filter(|t| *t != 0 && *t != x.c.id);
        match self.script_choice(x, pick.spell, target) {
            Ok(choice) => {
                self.script_heal = Some((pick.spell, target));
                Some(Got::Do(choice))
            }
            Err(why) => {
                self.scripts.rejected(Kind::Heal);
                self.note_once(format!(
                    "{owner}'s heal was not cast: {why}. Auto-Heal chose."
                ));
                None
            }
        }
    }

    /// The cast of a script's heal, or why it can't be cast.
    fn script_choice(
        &self,
        x: &Ctx<'_>,
        spell: u32,
        target: Option<u32>,
    ) -> Result<Choice, String> {
        let c = x.c;
        let Some((name, mana)) = self.scripts.known(spell, c) else {
            return Err(format!("spell {spell} isn't known"));
        };
        if let Some((_, why)) = self.set_aside.get(&name).or(self.hold_casting.as_ref()) {
            return Err(plain(why));
        }
        // A heal at a monster would heal the monster, unless it takes the health from it.
        if let Some(t) = target {
            if !self.scripts.drains(spell) {
                return Err(format!("{name} at a monster is not a drain"));
            }
            if !self.scripts.may_target(t) {
                return Err("its target is not a monster that may be fought, or yourself".into());
            }
        }
        if c.mana.1 > 0 && mana > c.mana.0 {
            return Err(format!("there is not enough mana for {name}"));
        }
        if c.caster.is_none() && x.hold.is_none() {
            return Err("it needs a wand, staff or orb, and none is held or carried".into());
        }
        if x.no_stance_change() {
            return Err("combat has the turn because no heal landed".into());
        }
        Ok(Choice {
            method: Method::Spells,
            what: name,
            chance: 1.0,
            act: Act::Cast(spell),
            casts_left: None,
            swap: if c.caster.is_some() { None } else { x.hold },
            mana,
        })
    }

    /// The highest heal line set: Heal At in a fight, Emergency Heal At and Stamina To Health At.
    fn heal_line_before_stamina(s: &HealSettings, in_combat: bool) -> u32 {
        (if in_combat { s.health_below } else { 0 })
            .max(s.health_emergency_below)
            .max(s.stamina_to_health_below)
    }

    /// Health falling under `line` within a cast ([`CAST_AHEAD_MS`]) heals now, before the
    /// next cast; none when nothing can heal.
    fn heal_before_cast(&mut self, x: &Ctx<'_>, hp: u32, line: u32) -> Option<Got> {
        if line == 0 || hp >= 100 {
            return None;
        }
        let projected = projected_health_pct(&self.vit.samples, x.now, hp, CAST_AHEAD_MS);
        if projected >= i64::from(line) {
            return None;
        }
        let g = self.heal_chain(x, false).ok()?;
        if self.say_every("heal before cast", x.now, SAY_EVERY) {
            self.details.push(format!(
                "Health is {hp} percent and falling to about {} percent within a cast, under the heal line of {line} percent. A heal goes before the next cast.",
                projected.max(0)
            ));
        }
        Some(g)
    }

    /// HealBeforeStaminaUse: health falling to a heal line within a stamina use heals first.
    fn heal_before_stamina(&mut self, x: &Ctx<'_>, hp: u32) -> Option<Got> {
        if self.held.contains(&Vital::Health)
            || self.vit.heal_first_unavailable.is_some_and(|t| x.now < t)
        {
            return None;
        }
        let line = Self::heal_line_before_stamina(x.s, x.in_combat);
        if line == 0 || hp >= 100 {
            return None;
        }
        let projected = projected_health_pct(&self.vit.samples, x.now, hp, STAMINA_USE_BLIND_MS);
        if projected > i64::from(line) {
            return None;
        }
        let ahead = projected.max(0);
        match self.heal_chain(x, !x.magic()) {
            Ok(g) => {
                if self.say_every("heal first", x.now, SAY_EVERY) {
                    self.details.push(format!(
                        "Health is {hp} percent and falling to about {ahead} percent within a stamina use, at or under the heal line of {line} percent. A heal goes first and the stamina after it."
                    ));
                }
                Some(g)
            }
            Err(_) => {
                self.vit.heal_first_unavailable = Some(x.now + HEAL_FIRST_UNAVAILABLE);
                if self.say_every("heal first", x.now, SAY_EVERY) {
                    self.details.push(format!(
                        "Health is {hp} percent and falling to about {ahead} percent within a stamina use, but nothing could heal first. The stamina goes."
                    ));
                }
                None
            }
        }
    }

    /// AttemptStaminaRestore: a kit, a listed potion first with `listed_first`, Revitalize (unless
    /// `allow_cast` is off and no kit was skipped for its least chance), then any potion.
    fn stamina_restore(
        &mut self,
        x: &Ctx<'_>,
        listed_first: bool,
        allow_cast: bool,
    ) -> Option<Got> {
        let under_min = match self.attempt_stamina_kit(x) {
            Ok(g) => return Some(g),
            Err(w) => w.under_min,
        };
        if listed_first {
            if let Ok(g) = self.attempt_potion(x, true, Vital::Stamina) {
                return Some(g);
            }
        }
        if allow_cast || under_min {
            if let Ok(g) = self.attempt_vital_cast(x, VitalFamily::Revitalize) {
                return Some(g);
            }
        }
        self.attempt_potion(x, false, Vital::Stamina).ok()
    }

    /// AttemptStaminaChain: out of the magic stance a listed potion before Revitalize, and none
    /// on top of one drunk a moment ago.
    fn stamina_chain(&mut self, x: &Ctx<'_>, allow_cast: bool) -> Option<Got> {
        let potion_first = !x.magic();
        let just_drunk = potion_first
            && x.s.use_potions
            && self
                .vit
                .last_potion
                .is_some_and(|t| x.now.saturating_sub(t) < POTION_EVERY)
            && Self::listed_potion(x, Vital::Stamina).is_some();
        if just_drunk {
            return None;
        }
        self.stamina_restore(x, potion_first, allow_cast)
    }

    /// AttemptManaRefill: Stamina to Mana over its stamina floor, or a mana potion. With stamina
    /// at or under the floor, stamina first. With it, whether it was stamina that was started.
    fn mana_refill(&mut self, x: &Ctx<'_>, st: u32) -> Option<(Got, bool)> {
        let floor = STAMINA_FLOOR.max(x.s.stamina_below);
        if st > floor {
            if let Ok(g) = self.attempt_vital_cast(x, VitalFamily::StaminaToMana) {
                return Some((g, false));
            }
        }
        if let Ok(g) = self.attempt_potion(x, false, Vital::Mana) {
            return Some((g, false));
        }
        if st <= floor && self.top_s2m(x.c, x.s).is_some() {
            return self.stamina_restore(x, false, true).map(|g| (g, true));
        }
        None
    }

    /// WarnNoFightHealLine: no heal line covers a fight and health is under Top Off HP in one.
    fn warn_no_fight_heal_line(&mut self, x: &Ctx<'_>, hp: u32) {
        let s = x.s;
        if s.health_below > 0 || s.health_emergency_below > 0 || s.stamina_to_health_below > 0 {
            return;
        }
        if hp == 0 || hp >= s.health_idle_below.max(1) {
            return;
        }
        if self.say_every("no fight line", x.now, Duration::from_secs(300)) {
            self.notes.push(format!(
                "Health is {hp} percent in a fight and no heal line covers fights. Heal At, Emergency Heal At and Stamina To Health At are 0, so nothing heals until the fight ends."
            ));
        }
    }

    /// RynthAi's CheckVitalsCore: what to do for the vitals now, if anything.
    pub(super) fn check_vitals(&mut self, x: &Ctx<'_>) -> Option<Outcome> {
        let c = x.c;
        let s = x.s;
        if c.health.1 == 0 {
            return None;
        }
        let hp = pct(c.health);
        let st = pct(c.stamina);
        let mp = pct(c.mana);
        let held = |me: &Self, v: Vital| {
            me.held.contains(&v) || (v != Vital::Health && me.unrecharged.contains(&v))
        };
        if !held(self, Vital::Health) {
            if let Some(g) = self.try_emergency(x, hp, st) {
                return Some(outcome(Vital::Health, g));
            }
        }
        let hp_line = if x.fight_hp_line {
            s.health_below
        } else {
            s.health_idle_below
        };
        if x.fight_hp_line {
            self.warn_no_fight_heal_line(x, hp);
        }
        let mana_line = match s.fight_line(Vital::Mana, c) {
            None => 0,
            Some(l) if x.fight_lines => l,
            Some(_) => s.mana_idle_below,
        };
        let stam_line = stamina_line(
            x.fight_lines,
            st,
            s,
            &mut self.vit.restam_run,
            &mut self.vit.restam_casts,
        );
        // Health falling under Heal At within a cast heals before the cast: one begun runs on
        // the server, and a kit asked for while it runs waits behind it.
        if !held(self, Vital::Health)
            && x.fight_hp_line
            && x.magic_fighter
            && x.monster_near
            && hp >= hp_line
        {
            if let Some(g) = self.heal_before_cast(x, hp, hp_line) {
                return Some(outcome(Vital::Health, g));
            }
        }
        if !held(self, Vital::Health) && hp < hp_line {
            if let Some(g) = self.script_heal(x, hp_line) {
                return Some(outcome(Vital::Health, g));
            }
            // In a fight with a Drain Health to cast, the drain tops health off over Heal At.
            let drains = self.drain.as_ref().is_some_and(|d| d.drains(x.now));
            if drains && hp >= s.health_below && hp > s.health_emergency_below {
                self.drain_tops_off = true;
            } else {
                match self.heal_chain(x, false) {
                    Ok(g) => return Some(outcome(Vital::Health, g)),
                    Err([kit, spell, potion]) => {
                        let line = if x.fight_hp_line {
                            "Heal At"
                        } else {
                            "Top Off HP"
                        };
                        if self.say_every("no heal", x.now, SAY_EVERY) {
                            self.details.push(format!(
                                "Health is {hp} percent, under {line} of {hp_line} percent, and nothing could heal it. The kit did nothing because {}. Heal Self did nothing because {}. No potion went because {}.",
                                plain(&kit),
                                plain(&spell),
                                plain(&potion)
                            ));
                        }
                    }
                }
            }
        } else if !x.fight_lines
            && hp < s.health_below
            && self.say_every("idle line", x.now, SAY_EVERY)
        {
            self.details.push(format!(
                "Health is {hp} percent, under Heal At of {} percent, but no monster is within Monster Range, so Top Off HP of {hp_line} percent applies.",
                s.health_below
            ));
        }
        if !held(self, Vital::Mana) {
            let needs_more = x.buff_needs.is_some_and(|n| c.mana.0 < n);
            let mana_low = mp < mana_line || self.mana_under_line(x, x.fight_lines) || needs_more;
            if mana_low {
                let floor = STAMINA_FLOOR.max(s.stamina_below);
                if st <= floor && self.top_s2m(c, s).is_some() {
                    if let Some(g) = self.heal_before_stamina(x, hp) {
                        return Some(outcome(Vital::Health, g));
                    }
                }
                if !held(self, Vital::Stamina) || st > floor {
                    if let Some((g, stamina)) = self.mana_refill(x, st) {
                        let v = if stamina { Vital::Stamina } else { Vital::Mana };
                        return Some(outcome(v, g));
                    }
                }
                if x.magic_fighter {
                    if let Some((cost, name)) = self.mana_starved(x) {
                        if !self.vit.mana_starved_said {
                            self.vit.mana_starved_said = true;
                            self.details.push(format!(
                                "Mana is {} of {}, too little for {name}, so attacks wait while it regenerates.",
                                c.mana.0, c.mana.1
                            ));
                        }
                        let why = if cost > 0 {
                            format!("Mana regenerates to the {cost} that {name} costs.")
                        } else {
                            format!("Mana regenerates until {name} can be paid for.")
                        };
                        return Some(Outcome::Wait {
                            vital: Vital::Mana,
                            why,
                        });
                    }
                }
            } else {
                self.vit.mana_starved_said = false;
            }
        }
        if !held(self, Vital::Stamina) && st < stam_line {
            let cast_needs_swap = !x.in_combat
                && !self.vit.restam_run
                && st >= s.stamina_below
                && !x.magic()
                && !x.magic_fighter;
            if let Some(g) = self.heal_before_stamina(x, hp) {
                return Some(outcome(Vital::Health, g));
            }
            if let Some(g) = self.stamina_chain(x, !cast_needs_swap) {
                let restam = self.vit.restam_run;
                return Some(match outcome(Vital::Stamina, g) {
                    Outcome::Do { vital, choice, .. } => Outcome::Do {
                        vital,
                        choice,
                        restam,
                    },
                    w @ Outcome::Wait { .. } => w,
                });
            }
            if cast_needs_swap && self.say_every("stamina no swap", x.now, Duration::from_secs(60))
            {
                self.details.push(format!(
                    "Stamina is {st} percent, under Top Off Stamina of {stam_line} percent, with no stamina kit or potion. No caster is taken up for it out of a fight, as it regenerates. Under Re-stam At of {} percent Revitalize is cast.",
                    s.stamina_below
                ));
            }
            // Out of stamina with nothing to restore it, a fighter rests to Re-stam At while
            // nothing strikes it.
            self.vit.resting |= exhausted(c);
            if self.vit.resting && x.monster_near && !x.magic_fighter && !x.struck {
                return Some(Outcome::Wait {
                    vital: Vital::Stamina,
                    why: "No stamina remains. Resting while the character is not taking hits."
                        .to_owned(),
                });
            }
        } else {
            self.vit.resting = false;
        }
        None
    }

    /// RynthAi's RechargeOnceNow: one vitals pass with the Top Off lines `x` gives.
    pub(super) fn recharge_pick(&mut self, x: &Ctx<'_>) -> Pick {
        let (c, s) = (x.c, x.s);
        let line = vitals_line(c);
        match self.check_vitals(x) {
            Some(Outcome::Do {
                vital,
                choice,
                restam,
            }) => Pick::Do {
                vital,
                choice,
                restam,
                aside: "",
            },
            Some(Outcome::Wait { .. }) => Pick::Said(format!(
                "The recharge waits because the vitals step is busy ({line})."
            )),
            None => {
                let (hp, st, mn) = (pct(c.health), pct(c.stamina), pct(c.mana));
                let (th, ts, tm) = (s.health_idle_below, s.stamina_idle_below, s.mana_idle_below);
                Pick::Said(if hp < th || st < ts || mn < tm {
                    format!("Nothing could recharge ({line}, Top Off {th}/{ts}/{tm}%).")
                } else {
                    format!("The recharge found nothing to do ({line}, all at or over Top Off {th}/{ts}/{tm}%).")
                })
            }
        }
    }

    /// RynthAi's OneTouchStepNow: the best the character has for `v` now, whatever its lines.
    pub(super) fn one_touch_pick(&mut self, x: &Ctx<'_>, v: Vital) -> Pick {
        let c = x.c;
        let line = vitals_line(c);
        let (cur, most) = v.of(c);
        if cur >= most {
            return Pick::Said(format!("{} is full ({line}).", v.title()));
        }
        let got = |g: Got, vital: Vital, aside: &'static str| match g {
            Got::Do(choice) => Pick::Do {
                vital,
                choice,
                restam: false,
                aside,
            },
            Got::Wait(why) => Pick::Wait(why),
        };
        match v {
            Vital::Health => {
                let [kit, spell, potion] = match self.heal_chain(x, !x.magic()) {
                    Ok(g) => return got(g, Vital::Health, ""),
                    Err(whys) => whys,
                };
                let st = pct(c.stamina);
                let s2h = if x.s.stamina_to_health_below == 0 {
                    "not on (Stamina To Health At is 0)".to_owned()
                } else if st > x.s.stamina_to_health_stamina {
                    match self.attempt_vital_cast(x, VitalFamily::StaminaToHealth) {
                        Ok(g) => return got(g, Vital::Health, ""),
                        Err(w) => w.text,
                    }
                } else {
                    format!(
                        "stamina {st}% is not over {}%",
                        x.s.stamina_to_health_stamina
                    )
                };
                Pick::Said(format!(
                    "Nothing could heal ({line}). The kit ({}), Heal Self ({}), potion ({}) and Stamina to Health ({}) were passed over.",
                    or_dash(&kit),
                    or_dash(&spell),
                    or_dash(&potion),
                    or_dash(&s2h)
                ))
            }
            Vital::Stamina => match self.stamina_chain(x, true) {
                Some(g) => got(g, Vital::Stamina, ""),
                None => Pick::Said(format!("Nothing could restore stamina ({line}).")),
            },
            Vital::Mana => match self.mana_refill(x, pct(c.stamina)) {
                Some((g, false)) => got(g, Vital::Mana, ""),
                Some((g, true)) => got(
                    g,
                    Vital::Stamina,
                    " to refill stamina first for Stamina to Mana",
                ),
                None => Pick::Said(format!("Nothing could restore mana ({line}).")),
            },
        }
    }

    /// ActiveHealLine: the heal line health is under now, by its name, with its value.
    pub(super) fn active_heal_line(
        s: &HealSettings,
        c: &Character,
        fight_hp_line: bool,
    ) -> Option<(&'static str, u32)> {
        if c.health.1 == 0 {
            return None;
        }
        let hp = pct(c.health);
        let st = pct(c.stamina);
        if s.health_emergency_below > 0 && hp <= s.health_emergency_below {
            return Some(("Emergency Heal At", s.health_emergency_below));
        }
        if stamina_to_health_allowed(s, hp, st) {
            return Some(("Stamina To Health At", s.stamina_to_health_below));
        }
        let (name, line) = if fight_hp_line {
            ("Heal At", s.health_below)
        } else {
            ("Top Off HP", s.health_idle_below)
        };
        (hp < line).then_some((name, line))
    }

    /// One health reading a tick: its trend, and whether it fell lately.
    pub(super) fn record_health(&mut self, c: &Character, now: Duration) {
        let (cur, most) = c.health;
        if most == 0 || cur == 0 {
            self.vit.samples.clear();
            self.vit.fell_last = None;
            return;
        }
        let p = pct(c.health);
        if self.vit.fell_last.is_some_and(|l| p < l) {
            self.vit.fell_at = Some(now);
        }
        self.vit.fell_last = Some(p);
        self.vit.samples.push((now, p));
        let window = Duration::from_millis(HEALTH_TREND_WINDOW_MS);
        self.vit
            .samples
            .retain(|(t, _)| now.saturating_sub(*t) <= window);
        if self.vit.samples.len() > 512 {
            let extra = self.vit.samples.len() - 512;
            self.vit.samples.drain(..extra);
        }
    }

    /// Health fell in the last few seconds: a fight, whatever the monsters about say.
    pub(super) fn health_fell_lately(&self, now: Duration) -> bool {
        self.vit
            .fell_at
            .is_some_and(|t| now.saturating_sub(t) < HEALTH_FELL_COUNTS)
    }

    /// The game said "You're too busy!" to a vital spell: the next waits, longer each time.
    pub(super) fn too_busy(&mut self, now: Duration) {
        self.vit.busy_streak += 1;
        let shift = (self.vit.busy_streak - 1).min(5);
        let ms = (BUSY_BACKOFF_BASE_MS << shift).min(BUSY_BACKOFF_MAX_MS);
        self.vit.busy_until = Some(now + Duration::from_millis(ms));
    }

    /// Rests `fam` for `how_long` after a refusal.
    pub(super) fn park(
        &mut self,
        fam: VitalFamily,
        now: Duration,
        how_long: Duration,
        why: String,
    ) {
        self.vit.parked.insert(fam, (now + how_long, why));
    }

    /// Every vital's list for the row: what restores it now, as the vitals step picks, and what
    /// can't and why.
    pub(super) fn display_plans(&self, x: &Ctx<'_>) -> Vec<VitalPlan> {
        let c = x.c;
        let s = x.s;
        Vital::ALL
            .iter()
            .map(|&v| {
                let watched = s.fight_line(v, c).is_some();
                let line = watched.then(|| match v {
                    Vital::Health if x.fight_hp_line => s.health_below,
                    Vital::Health => s.health_idle_below,
                    Vital::Stamina if x.fight_lines => {
                        if self.vit.restam_run {
                            s.restam_to.max(s.stamina_below)
                        } else {
                            s.stamina_below
                        }
                    }
                    Vital::Stamina => s.stamina_idle_below,
                    Vital::Mana if x.fight_lines => s.fight_line(v, c).unwrap_or(0),
                    Vital::Mana => s.mana_idle_below,
                });
                let mut usable = Vec::new();
                let mut unusable = Vec::new();
                let mut push = |m: Method, r: Result<Choice, Unusable>| match r {
                    Ok(ch) => usable.push(ch),
                    Err(u) => unusable.push((m, u)),
                };
                match v {
                    Vital::Health => {
                        push(Method::Kits, self.kit_listing(x, Vital::Health));
                        push(Method::Spells, self.spell_listing(x, VitalFamily::HealSelf));
                        push(Method::Potions, Self::potion_listing(x, v));
                    }
                    Vital::Stamina => {
                        push(Method::Kits, self.kit_listing(x, Vital::Stamina));
                        push(
                            Method::Spells,
                            self.spell_listing(x, VitalFamily::Revitalize),
                        );
                        push(Method::Potions, Self::potion_listing(x, v));
                    }
                    Vital::Mana => {
                        push(
                            Method::Spells,
                            self.spell_listing(x, VitalFamily::StaminaToMana),
                        );
                        push(Method::Potions, Self::potion_listing(x, v));
                    }
                }
                VitalPlan {
                    vital: v,
                    line,
                    emergency: v == Vital::Health
                        && s.health_emergency_below > 0
                        && pct(c.health) <= s.health_emergency_below,
                    held: self.held.contains(&v),
                    value: v.of(c),
                    usable,
                    unusable,
                }
            })
            .collect()
    }

    fn kit_listing(&self, x: &Ctx<'_>, v: Vital) -> Result<Choice, Unusable> {
        if !x.c.skill(HEALING).trained {
            return Err(Unusable::NoHealing);
        }
        if x.magic() && !x.s.kits_in_magic {
            return Err(Unusable::MagicStance);
        }
        let kit = if v == Vital::Health {
            self.health_kit(x, false)
        } else {
            self.stamina_kit(x, false)
        };
        kit.map(|k| Self::kit_choice(x, k, v))
            .ok_or(Unusable::NoKit(v))
    }

    fn spell_listing(&self, x: &Ctx<'_>, fam: VitalFamily) -> Result<Choice, Unusable> {
        let c = x.c;
        let v = fam.vital();
        if !c.skill(School::Life.skill()).trained {
            return Err(Unusable::NoLifeMagic);
        }
        let known: Vec<&VitalSpell> = c
            .book
            .catalogue
            .vital_spells
            .values()
            .filter(|sp| VitalFamily::of(sp) == Some(fam) && c.book.knows(sp.id))
            .collect();
        if known.is_empty() {
            return Err(Unusable::NoSpell(v));
        }
        if c.caster.is_none() && x.hold.is_none() {
            return Err(Unusable::NoCaster);
        }
        let sp = self.tier_spell(c, x.s, fam, &|_| false).or_else(|| {
            fam.heals()
                .then(|| self.above_tier_spell(c, x.s, fam))
                .flatten()
        });
        let Some(sp) = sp else {
            // The top level allowed, for what it lacks.
            let top = x.s.levels.highest(c.skill(School::Life.skill()).current);
            let best = known
                .iter()
                .filter(|sp| sp.level <= top)
                .max_by_key(|sp| (sp.level, sp.id))
                .or_else(|| known.iter().min_by_key(|sp| (sp.level, sp.id)))
                .copied();
            if let Some(sp) = best {
                if let Some(comp) = component_lacking(c, sp.id) {
                    return Err(Unusable::NoComponent {
                        spell: sp.name.clone(),
                        component: c.book.catalogue.component_name(comp),
                        carried: c.components.get(&comp).copied().unwrap_or(0),
                    });
                }
            }
            return Err(Unusable::NoSpell(v));
        };
        if !fam.heals() && c.mana.1 > 0 && sp.mana > c.mana.0 {
            return Err(Unusable::NoMana {
                spell: sp.name.clone(),
                needs: sp.mana,
            });
        }
        let life = c.skill(School::Life.skill());
        Ok(Choice {
            method: Method::Spells,
            what: sp.name.clone(),
            chance: spell_chance(life.current, sp.difficulty),
            act: Act::Cast(sp.id),
            casts_left: casts_left(c, sp),
            swap: if c.caster.is_some() { None } else { x.hold },
            mana: sp.mana,
        })
    }

    fn potion_listing(x: &Ctx<'_>, v: Vital) -> Result<Choice, Unusable> {
        if !x.s.use_potions {
            return Err(Unusable::PotionsOff);
        }
        Self::listed_potion(x, v)
            .or_else(|| Self::pack_potion(x, v))
            .map(|r| Choice {
                method: if r.kind == RestorativeKind::Food {
                    Method::Food
                } else {
                    Method::Potions
                },
                what: r.name.clone(),
                chance: 1.0,
                act: Act::Item(r.id),
                casts_left: None,
                swap: None,
                mana: 0,
            })
            .ok_or(Unusable::NoPotion(v))
    }

    /// TryEmergencyHealWhilePending: under Emergency Heal At while a heal spell is out, a kit or
    /// a potion.
    pub(super) fn emergency_while_pending(&mut self, x: &Ctx<'_>) -> Option<Choice> {
        let s = x.s;
        if s.health_emergency_below == 0 || pct(x.c.health) > s.health_emergency_below {
            return None;
        }
        match self.attempt_health_kit(x, false) {
            Ok(Got::Do(ch)) => return Some(ch),
            Ok(Got::Wait(_)) | Err(_) => {}
        }
        match self.attempt_potion(x, false, Vital::Health) {
            Ok(Got::Do(ch)) => Some(ch),
            _ => None,
        }
    }
}
