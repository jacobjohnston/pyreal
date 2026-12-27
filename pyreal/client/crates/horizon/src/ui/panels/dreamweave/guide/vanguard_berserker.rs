//! The Vanguard and Berserker class abilities (`AbilityGuide.VanguardBerserker.cs`).

use super::{add_cap, capped, custom, fixed, mult, Ability, Affinity, Class};

/// Thorns' Shield-skill rider in points: skill / 50 Trained, skill / 36 Specialized.
fn thorns_rider(a: Affinity) -> f64 {
    if a.skill <= 0.0 {
        0.0
    } else {
        a.skill / if a.specialized { 36.0 } else { 50.0 }
    }
}

/// Bloodlust's own multiplier: 1 + skill / 100 x 0.12, Trained and Specialized alike.
fn bloodlust_m(a: Affinity) -> f64 {
    if a.skill <= 0.0 {
        1.0
    } else {
        1.0 + a.skill / 100.0 * 0.12
    }
}

/// Heavy Blows: the damage gain in percent of a swing at `power` (0 to 1).
fn heavy_blows_gain(rank: u32, m: f64, power: f64) -> f64 {
    let retail = 0.5 + power;
    let stretched = 0.5 + power * (1.0 + 0.25 * f64::from(rank) * m);
    (stretched / retail - 1.0) * 100.0
}

/// Frenzy's stack cap at `rank`.
fn frenzy_cap(rank: u32) -> f64 {
    match rank {
        1 => 6.0,
        2 => 12.0,
        _ => 20.0,
    }
}

pub fn vanguard() -> Vec<Ability> {
    vec![
        Ability {
            name: "Thorns",
            class: Class::Vanguard,
            tier: 1,
            max_rank: 3,
            cost: &[1],
            skill: Some("Shield"),
            summary: "While you wear a shield, a monster that hits you from close range takes damage reflected back, a share of your shield's armor level. A better shield and a higher Shield skill both make it hit harder. The reflect is an attack made with your shield. It uses your Damage Rating and can crit.",
            rows: vec![
                fixed("Damage reflected (of your shield's armor level)", "%", &[5.0, 10.0, 15.0]),
                custom("Shield-skill bonus on top (same at every rank)", "%", true, |_, a| {
                    thorns_rider(a)
                })
                .with_skill("Shield"),
                custom("Total reflected (of your shield's armor level)", "%", true, |r, a| {
                    f64::from(r) * 5.0 + thorns_rider(a)
                })
                .with_skill("Shield"),
                fixed("Reflects only when the attacker is within", "m", &[8.0]),
                fixed("Chance of a critical reflect, before Critical Strike and Crit Rating", "%", &[10.0]),
                fixed("Critical reflect (more with Crippling Blow on the shield)", "x", &[2.0]),
                fixed("Armor level a standing Runic Ward or Sanguine Ward adds", "", &[100.0]),
            ],
            notes: &[
                "Needs an equipped shield. Melee, missile, direct spell hits and blocked hits all reflect; DoT ticks, other players and procs do not. The patch notes of 2026-12-18 add parried hits; the code snapshot is older than that.",
                "The Shield-skill bonus is added, not multiplied: +1 point per 50 skill Trained or per 36 Specialized, with no cap.",
                "It fires even when the hit is mitigated to 0. Reflected damage is credited to you. The in-game text omits the skill bonus.",
                "Your Damage Rating multiplies the reflect. It crits like a weapon hit with the shield as the weapon: Critical Strike and Crit Rating raise the chance, Crippling Blow the damage, and on a crit your Crit Damage Rating adds to your Damage Rating.",
                "The shield's weapon mods apply, and Heft adds flat damage before the multipliers. The Damage Resist Rating ability multiplies the reflect by 1 + 0.5/1/1.5% (by its rank) per point of your Damage Resist Rating.",
                "A standing ward adds its shield level from any direction; with both wards up the larger counts, never the sum. Cloaked in Power makes your reflects crits for a moment after your cloak procs.",
            ],
        },
        Ability {
            name: "Rallying Presence",
            class: Class::Vanguard,
            tier: 1,
            max_rank: 5,
            cost: &[1],
            skill: Some("Assess Person"),
            summary: "Fellows and combat pets near you take less damage from monsters. You get half of that reduction yourself.",
            rows: vec![
                capped("Damage cut for fellows and pets", "%", 100.0, &[1.0, 2.0, 3.0, 4.0, 5.0]),
                capped("Damage cut for you (half share)", "%", 100.0, &[0.5, 1.0, 1.5, 2.0, 2.5]),
                fixed("Radius around you", "m", &[15.0]),
            ],
            notes: &[
                "Several Vanguards do not stack: the best single reduction wins.",
                "Monsters only (PvE). The skill multiplies the whole reduction; nothing caps it below 100%.",
            ],
        },
        Ability {
            name: "Kinetic Charge",
            class: Class::Vanguard,
            tier: 1,
            max_rank: 3,
            cost: &[1],
            skill: Some("Armor Tinkering"),
            summary: "Every attack that reaches you builds a charge. At 5 charges your next melee, missile or multishot attack spends them all for bonus damage.",
            rows: vec![
                mult("Bonus damage on the spending attack", "%", &[20.0, 40.0, 60.0]),
                fixed("Hits taken to fill the charge", "", &[5.0]),
                fixed("Charges fade after this long without a hit", "s", &[10.0]),
                fixed("Extra enemies a melee spend also cleaves", "", &[2.0]),
            ],
            notes: &[
                "Blocked and parried attacks count; DoT ticks and players do not. Spells neither spend nor are boosted.",
                "A melee spend cleaves two extra targets even on a non-cleaving weapon, and each takes the same bonus.",
                "A missed primary attack spends nothing. Monsters only (PvE).",
            ],
        },
        Ability {
            name: "Shield Block",
            class: Class::Vanguard,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Armor Tinkering"),
            summary: "While a shield is equipped, a share of incoming monster hits is blocked outright and reduced to nothing.",
            rows: vec![
                add_cap("Chance to block a hit", "%", 20.0, &[8.0, 16.0, 24.0]),
                fixed("Block plus Parry together cannot exceed", "%", &[50.0]),
            ],
            notes: &[
                "The skill can add at most +20 points of chance; that bites for rank 3 only at about skill 926 Trained or 595 Specialized.",
                "A blocked hit still triggers Thorns at full strength and Pocket Sand. Monsters only (PvE).",
                "Shares the 50% avoidance cap with Parry. A Shield Wall gear mod is added outside the skill cap.",
            ],
        },
        Ability {
            name: "Taunt",
            class: Class::Vanguard,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: None,
            summary: "When an equipped Aetheria surges or your cloak's spell proc rolls, nearby monsters are forced to attack you for a while. Rank buys a wider radius. A monster you hit is also held on you, and a taunted monster casts less often.",
            rows: vec![
                fixed("Taunt radius", "m", &[15.0, 30.0, 65.0]),
                fixed("Monsters held on you for", "s", &[11.0]),
                fixed("A monster you hit is held on you for (any rank)", "s", &[15.0]),
                fixed("A taunted monster's chance to cast a spell (of normal)", "%", &[50.0]),
            ],
            notes: &[
                "An Aetheria surge or a cloak spell-proc roll triggers the area taunt (the roll counts even if the spell then resists). A hit you land with a weapon or a damaging spell projectile also taunts that monster, whatever your rank.",
                "No cooldown of its own: it follows the proc source, for example a cloak's 5 second cooldown.",
                "Monsters in direct line of sight only. At rank 3 it also wakes idle monsters and their friends.",
                "Bellow and Provoke gear mods add radius and hold time to the area taunt, not to the taunt on a hit. The skill does not scale it.",
                "The taunt on a hit never shortens a longer hold and sends no chat line. A monster held by one taunter, player or summon, cannot be pulled away by another while the hold lasts.",
            ],
        },
        Ability {
            name: "Cloaked in Power",
            class: Class::Vanguard,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Armor Tinkering"),
            summary: "Gives your cloak's spell proc a minimum chance, so it keeps firing on small hits. Your cloak must be a leveled one. When the cloak procs, your Thorns reflects are critical hits for a moment. Rank buys a longer moment.",
            rows: vec![
                add_cap("Minimum cloak spell-proc chance (same at every rank)", "%", 20.0, &[10.0]),
                fixed("Thorns reflects are critical after a cloak proc for", "s", &[0.5, 1.0, 1.5]),
            ],
            notes: &[
                "It only ever raises a chance: the cloak's normal chance still applies when it is higher.",
                "Keeps the cloak's 5 second cooldown and its item-level 1 requirement (an unleveled cloak never procs).",
                "Does not apply to the cloak's damage-reduction roll or to DoT ticks.",
                "The critical window covers the reflect for the hit that set it off. A proc inside an open window restarts it; windows never add up. It does nothing without Thorns and a shield.",
                "Ranks 2 and 3 lengthen the window only. The minimum chance and the skill's gain on it (at most +20 points) are the same at every rank.",
            ],
        },
        Ability {
            name: "Battle Hardened",
            class: Class::Vanguard,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: None,
            summary: "Quietly cuts all damage you take, a little for every point of your current Strength. Rank raises the amount per point. It has no skill bonus.",
            rows: vec![
                fixed("Less damage taken, per 100 points of Strength", "%", &[2.5, 5.0, 7.5]),
                fixed("Less damage taken at 300 Strength", "%", &[7.5, 15.0, 22.5]),
                fixed("Less damage taken at 600 Strength", "%", &[15.0, 30.0, 45.0]),
                fixed("Less damage taken at 1000 Strength", "%", &[25.0, 50.0, 50.0]),
                fixed("Most it can cut (cap)", "%", &[50.0]),
            ],
            notes: &[
                "Uses your current, buffed Strength. Covers melee, missile, spells and DoT, from monsters and unattributed sources.",
                "Players are excluded (PvE only). The Bulwark gear mod adds to it; the sum is capped at 50% together.",
                "A rank is worth 0.025% per point of Strength, so rank 2 reaches the cap at 1000 Strength and rank 3 at 667.",
            ],
        },
        Ability {
            name: "Reflect",
            class: Class::Vanguard,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Magic Defense"),
            summary: "Incoming missile and magic projectiles may bounce back at whoever fired them. After a monster's spell hurts you, you are briefly immune to its spell damage.",
            rows: vec![
                add_cap("Chance to bounce a projectile back", "%", 20.0, &[6.0, 12.0, 18.0]),
                mult("Spell-damage immunity after a monster spell hits you", "s", &[0.15, 0.30, 0.45]),
            ],
            notes: &[
                "A bounced projectile does nothing to you. Thorns still answers a bounced direct hit. Monsters only, not players.",
                "The skill can add at most +20 points of bounce chance. The immunity window has no cap.",
                "The hit that starts the immunity window is not itself blocked.",
            ],
        },
    ]
}

pub fn berserker() -> Vec<Ability> {
    vec![
        Ability {
            name: "Frenzy",
            class: Class::Berserker,
            tier: 1,
            max_rank: 3,
            cost: &[1],
            skill: Some("Recklessness"),
            summary: "Each melee hit you land on a monster adds a stack of attack speed. Rank raises how many stacks you can hold; the stacks reset if you stop hitting.",
            rows: vec![
                mult("Attack speed per stack (same at every rank)", "%", &[2.5]),
                fixed("Stack cap", "", &[6.0, 12.0, 20.0]),
                custom("Attack speed at the stack cap", "%", true, |r, a| {
                    frenzy_cap(r) * 2.5 * a.m()
                })
                .with_skill("Recklessness"),
                fixed("Stacks reset after this long without a landed hit", "s", &[15.0]),
            ],
            notes: &[
                "Melee only (any melee stance, unarmed too); not missile, magic or players. Holding a missile or magic stance pauses the stacks.",
                "Stacks multiply with Attack Speed and weapon mods, and the result is bounded by the attack-speed ceiling of 4.5.",
                "Frenzied Pace gear is added per stack, outside the skill multiplier.",
            ],
        },
        Ability {
            name: "Bloodlust",
            class: Class::Berserker,
            tier: 1,
            max_rank: 3,
            cost: &[1],
            skill: Some("Salvaging"),
            summary: "Your melee hits heal you for a share of the damage they deal.",
            rows: vec![custom("Melee damage returned as health", "%", true, |r, a| {
                3.0 * f64::from(r) * bloodlust_m(a)
            })
            .with_skill("Salvaging")],
            notes: &[
                "Uses its own skill rate, 0.12 per 100 Salvaging for Trained and Specialized alike (the usual rates are 0.09 and 0.14). No cap.",
                "Monsters only (PvE); healing is rounded per hit and cannot pass your maximum health.",
                "A Bloodlust gear mod is a separate, additive lifesteal.",
            ],
        },
        Ability {
            name: "Adrenaline",
            class: Class::Berserker,
            tier: 1,
            max_rank: 5,
            cost: &[1],
            skill: None,
            summary: "Taking damage from a monster arms your next strike. The next weapon hit or damaging war or void spell within a few seconds deals extra damage.",
            rows: vec![
                fixed("Extra damage on the next hit or spell", "%", &[4.0, 8.0, 12.0, 16.0, 20.0]),
                fixed("Window after taking damage", "s", &[6.0]),
            ],
            notes: &[
                "Armed only by a live monster attacker; DoT ticks, players and your own damage do not arm it.",
                "The first qualifying strike spends it; on a multi-bolt cast only the first bolt gets the bonus.",
                "Applies to monsters only. No skill bonus.",
            ],
        },
        Ability {
            name: "Executioner",
            class: Class::Berserker,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Recklessness"),
            summary: "Your melee hits deal extra damage to a monster that is nearly dead.",
            rows: vec![
                mult("Extra melee damage", "%", &[7.0, 14.0, 21.0]),
                fixed("Applies while the target's health is below (of its maximum)", "%", &[25.0]),
            ],
            notes: &[
                "Melee only, monsters only. The target must be strictly below 25% of its maximum health.",
                "The Executioner gear mod is added outside the skill multiplier, and works even at rank 0.",
                "The class text in the source says +4/8/12%; the server's actual numbers are 7/14/21%.",
            ],
        },
        Ability {
            name: "Break Armor",
            class: Class::Berserker,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Weapon Tinkering"),
            summary: "A landed melee or missile hit may Imperil the target, with no resist check. Rank raises the strength of the Imperil, not the chance.",
            rows: vec![
                fixed("Imperil level applied", "", &[3.0, 5.0, 7.0]),
                add_cap("Chance per landed hit", "%", 20.0, &[15.0]),
            ],
            notes: &[
                "Melee and missile hits only, not spells. Refreshes an equal or weaker Imperil; it never overrides a stronger one.",
                "The skill can add at most +20 points of chance; that needs about skill 1478 Trained or 951 Specialized. The BreakArmor gear mod adds on top.",
                "Monsters only (PvE).",
            ],
        },
        Ability {
            name: "Heavy Blows",
            class: Class::Berserker,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Weapon Tinkering"),
            summary: "Stretches your melee power bar, so a strong swing hits harder than the retail bar allows. The gain is biggest at full power and shrinks as the bar drops.",
            rows: vec![
                mult("Power-bar stretch", "%", &[25.0, 50.0, 75.0]),
                custom("Damage gain at full power", "%", true, |r, a| {
                    heavy_blows_gain(r, a.m(), 1.0)
                })
                .with_skill("Weapon Tinkering"),
                custom("Damage gain at half power", "%", true, |r, a| {
                    heavy_blows_gain(r, a.m(), 0.5)
                })
                .with_skill("Weapon Tinkering"),
            ],
            notes: &[
                "The skill multiplies the stretch, not the final percentage. A zero-power swing is unchanged. No cap.",
                "Melee only, monsters only. The Savage Blows gear mod multiplies on top of the result, outside the skill.",
            ],
        },
        Ability {
            name: "Intimidate",
            class: Class::Berserker,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Recklessness"),
            summary: "While you swing reckless (a power or accuracy bar between 10% and 90%), the monster's defense is cut for that one swing's evade roll, so you hit it more often.",
            rows: vec![mult("Monster defense skill removed for that roll", "", &[15.0, 30.0, 45.0])],
            notes: &[
                "Needs Recklessness Trained or Specialized, and a melee or missile attack with the bar between 10% and 90%.",
                "Monsters only; the reduction cannot take the defense below 0. No cap on the skill bonus.",
            ],
        },
        Ability {
            name: "Whirlwind",
            class: Class::Berserker,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: None,
            summary: "Your melee swings in any stance become a full 360 degree arc that also strikes extra targets, at the price of extra stamina per swing. No damage bonus.",
            rows: vec![
                fixed("Extra targets struck (on top of the weapon's cleave)", "", &[1.0, 2.0, 3.0]),
                fixed("Extra stamina per swing (of its base cost)", "%", &[35.0, 75.0, 100.0]),
            ],
            notes: &[
                "Works with any weapon, even one with no cleave, and unarmed.",
                "If you lack the stamina for base plus surcharge the swing falls back to a normal one: no arc, no extra targets.",
                "No skill bonus. The surcharge is a per-swing cost, not a cooldown.",
            ],
        },
        Ability {
            name: "Berserk Rage",
            class: Class::Berserker,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: None,
            summary: "A death save: a blow that would kill you leaves you at 1 health instead, and you rage, immune to damage and hitting harder for a few seconds.",
            rows: vec![
                fixed("Immune to all incoming damage for", "s", &[5.0]),
                fixed("Damage dealt while raging", "x", &[1.5]),
                fixed("Cooldown before it can save you again", "s", &[135.0, 90.0, 45.0]),
            ],
            notes: &[
                "Triggers on enemy attacks, spells and enemy DoT. Hazards neither trigger it nor are blocked by it.",
                "The cooldown survives relog but not a server restart. A Soul Jump save is used first and prevents this one.",
                "Monsters only (PvE). Rank changes only the cooldown; no skill bonus.",
            ],
        },
    ]
}
