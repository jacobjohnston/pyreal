//! The Archer and Rogue class abilities (`AbilityGuide.ArcherRogue.cs`).

use super::{add_cap, capped, custom, fixed, mult, Ability, Class};

pub fn archer() -> Vec<Ability> {
    vec![
        Ability {
            name: "Hunter's Mark",
            class: Class::Archer,
            tier: 1,
            max_rank: 5,
            cost: &[1],
            skill: Some("Assess Creature"),
            summary: "Any weapon hit you land marks the target, and a marked creature takes extra damage from every source for a short while: you, your fellows and your pets.",
            rows: vec![
                mult("Extra damage a marked target takes", "%", &[2.0, 4.0, 6.0, 8.0, 10.0]),
                fixed("Mark lasts (refreshed by each hit)", "s", &[10.0]),
            ],
            notes: &[
                "Any damage type marks; the mark counts for every damage source, not just yours. It stacks with Vulnerability, Imperil and rending.",
                "Several archers on one target: the strongest mark applies, they do not add. A refresh takes the caster's current rank and skill.",
                "Monsters only; Drain does not mark. No cap on the skill's bonus.",
            ],
        },
        Ability {
            name: "Multishot",
            class: Class::Archer,
            tier: 1,
            max_rank: 3,
            cost: &[1],
            skill: Some("Assess Creature"),
            summary: "Each rank adds one extra arrow to your missile attacks, aimed at nearby targets. Rank buys more arrows, not harder-hitting ones; the skill makes each extra arrow hit harder.",
            rows: vec![
                fixed("Extra arrows per attack", "", &[1.0, 2.0, 3.0]),
                capped("Damage of each extra arrow (of a normal arrow)", "%", 100.0, &[60.0]),
                custom(
                    "Damage of a leftover arrow (no spare target, hits yours)",
                    "%",
                    true,
                    |_, a| (60.0 * a.m()).min(100.0) / 3.0,
                ),
            ],
            notes: &[
                "Arrows with no second target fall back on your own target at a third of the arrow's damage (lost if it is out of line of sight).",
                "The skill's gain stops at 100% of a normal arrow; it reaches that only at about Assess Creature 741 Trained or 476 Specialized.",
                "Stacks with a multishot weapon: the extra arrows are added together.",
            ],
        },
        Ability {
            name: "Deadeye",
            class: Class::Archer,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Fletching"),
            summary: "A flat boost to the damage of your missile hits. The skill multiplies the boost.",
            rows: vec![mult("Missile damage bonus", "%", &[9.5, 19.0, 28.5])],
            notes: &[
                "Missile weapon hits only, and only against monsters. The skill's gain has no cap.",
                "A Deadeye gear mod adds on top and is not multiplied by the skill.",
            ],
        },
        Ability {
            name: "Fast Aim",
            class: Class::Archer,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Run"),
            summary: "Raises the weak end of your missile accuracy so quick shots land nearly as well as careful ones. Accuracy at full aim does not change.",
            rows: vec![
                capped("Lift to the low end of the accuracy multiplier", "%", 100.0, &[10.0, 20.0, 30.0]),
                custom(
                    "Accuracy multiplier on the fastest shot (1.6x at full aim)",
                    "x",
                    true,
                    |r, a| 0.6 + (f64::from(r) * 0.10 * a.m()).min(1.0),
                ),
            ],
            notes: &[
                "Without it the fastest shot has a 0.6x accuracy multiplier. Full aim stays at 1.6x either way.",
                "Missile weapons only. The lift is clamped to +100 points, which only a very high Run reaches.",
                "A repurposed Eagle Eye gear mod adds to the lift before that clamp, and works even with no rank.",
            ],
        },
        Ability {
            name: "Pinning Shot",
            class: Class::Archer,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Assess Creature"),
            summary: "Missile volleys and spell hits have a chance to pin a monster in place for a few seconds. It can still attack and cast, and is slowed after the pin ends.",
            rows: vec![
                add_cap("Chance to pin (once per volley)", "%", 20.0, &[10.0, 20.0, 30.0]),
                fixed("Pin holds the target", "s", &[5.0]),
                fixed("Immune to another pin for", "s", &[8.0]),
                fixed("Then movement speed is cut to (of normal)", "%", &[20.0]),
                fixed("Slow lasts", "s", &[10.0]),
            ],
            notes: &[
                "One roll per missile volley: every arrow of a winning volley pins. Each damaging spell projectile rolls on its own.",
                "The skill can add at most 20 points of chance (rank 3 reaches that around Assess Creature 476 Specialized or 741 Trained).",
                "Monsters only. The 8 s immunity and the 10 s slow start when the pin ends. The slow is not in the in-game description.",
            ],
        },
        Ability {
            name: "Long Draw",
            class: Class::Archer,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Missile Weapons"),
            summary: "Missile damage grows with distance: nothing at close range, the full bonus at long range.",
            rows: vec![
                mult("Bonus at full range (peak)", "%", &[10.0, 20.0, 30.0]),
                custom("Bonus half way, at 32.5 m", "%", true, |r, a| {
                    f64::from(r) * 10.0 * a.m() / 2.0
                }),
                fixed("No bonus at or below", "m", &[15.0]),
                fixed("Full bonus at or beyond", "m", &[50.0]),
            ],
            notes: &[
                "The bonus rises in a straight line between 15 m and 50 m. The in-game text says only 'up to +10% per rank at long range'.",
                "Missile hits against monsters only. A Long Draw gear mod adds to the peak and is not multiplied by the skill. The skill's gain has no cap.",
            ],
        },
        Ability {
            name: "Double Volley",
            class: Class::Archer,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Run"),
            summary: "Each missile volley has a chance to fire a free second volley at the same targets, with no ammo and no stamina.",
            rows: vec![mult("Chance of a free second volley", "%", &[10.0, 20.0, 30.0])],
            notes: &[
                "Unlike most proc chances, the skill's gain here is NOT capped at +20 points, so the chance can run past the usual limit.",
                "The second volley is a full volley, with Multishot arrows too. A Double Volley gear mod adds points on top.",
            ],
        },
    ]
}

pub fn rogue() -> Vec<Ability> {
    vec![
        Ability {
            name: "Poison Weapon",
            class: Class::Rogue,
            tier: 1,
            max_rank: 3,
            cost: &[1],
            skill: Some("Alchemy"),
            summary: "Every weapon hit on a monster adds a separate tick of flat poison damage a moment after the strike.",
            rows: vec![mult("Flat poison damage per hit", "", &[12.0, 24.0, 36.0])],
            notes: &[
                "The tick is multiplied by the strike's own multiplier (damage and crit ratings, resistance, crit damage, Killer Instinct). Extra Multishot arrows and Riposte counters carry less.",
                "Acid Proc, if you own it, multiplies this figure by up to +75% (plus its skill rider), and each acid tick is this flat figure too.",
                "A Venom gear mod adds to the flat amount before the strike multiplier. Monsters only; the skill's gain has no cap.",
            ],
        },
        Ability {
            name: "Opportunist",
            class: Class::Rogue,
            tier: 1,
            max_rank: 5,
            cost: &[1],
            skill: Some("Sneak Attack"),
            summary: "You and your fellowship deal extra damage to a target carrying a debuff or crowd-control effect that one of you applied.",
            rows: vec![mult("Extra damage against a debuffed target", "%", &[2.0, 4.0, 6.0, 8.0, 10.0])],
            notes: &[
                "Counts Weakened Blood, a taunt, Pocket Sand blindness, Hunter's Mark, Imperil and any elemental Vulnerability.",
                "The debuff can be yours or a fellowship member's. Monsters only; no cap on the skill's gain.",
            ],
        },
        Ability {
            name: "Parry",
            class: Class::Rogue,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Deception"),
            summary: "A chance to fully negate an incoming melee hit. A parry skips the evade roll and sets up Riposte and Pocket Sand.",
            rows: vec![
                mult("Chance to negate a melee hit (before pooling)", "%", &[8.0, 16.0, 24.0]),
                fixed("Cap on Parry + Shield Block together", "%", &[50.0]),
            ],
            notes: &[
                "Melee only, and only against monsters. A parry does not trigger Thorns.",
                "Pooled with Shield Block: if the two together pass 50%, both are scaled down in proportion until they total 50%.",
                "The skill's gain on Parry has no cap of its own; the pooled 50% is the only ceiling.",
            ],
        },
        Ability {
            name: "Riposte",
            class: Class::Rogue,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: None,
            summary: "After you parry a melee attack you counter with a free strike of your melee weapon a moment later.",
            rows: vec![fixed("Counter damage (of a normal weapon hit)", "%", &[40.0, 70.0, 100.0])],
            notes: &[
                "Only a parry triggers it, not a block or an evade, so it is useless without Parry. Monsters only.",
                "The counter is a real hit: Poison Weapon and Acid Proc apply (Poison Weapon at a reduced amount). It does not change your current target.",
                "No affinity skill: the numbers are the same at any skill.",
            ],
        },
        Ability {
            name: "Acid Proc",
            class: Class::Rogue,
            tier: 2,
            max_rank: 3,
            cost: &[2],
            skill: Some("Alchemy"),
            summary: "Weapon hits can start an acid damage-over-time, and every rank raises all of your poison damage. Needs Poison Weapon.",
            rows: vec![
                fixed("Chance per hit to start the acid DoT (any rank)", "%", &[30.0]),
                fixed("Acid ticks (one every 4 s)", "", &[3.0]),
                fixed("Each tick (of your Poison Weapon flat damage)", "%", &[100.0]),
                add_cap("Bonus to ALL your poison damage", "%", 20.0, &[25.0, 50.0, 75.0]),
            ],
            notes: &[
                "Rank does not change the 30% proc chance; it raises the poison bonus. A new proc refreshes the DoT to three full ticks, no stacking.",
                "The skill can add at most 20 points to the poison bonus (rank 3 hits that around Alchemy 297 Trained or 191 Specialized). The in-game text does not say so.",
                "The bonus applies to Poison Weapon hits and to the acid ticks. An Acid Proc gear mod adds to the proc chance.",
            ],
        },
        Ability {
            name: "Attack Speed",
            class: Class::Rogue,
            tier: 3,
            max_rank: 3,
            cost: &[2],
            skill: Some("Lockpick"),
            summary: "A permanent boost to your attack speed with any weapon.",
            rows: vec![mult("Attack speed bonus", "%", &[6.0, 12.0, 18.0])],
            notes: &[
                "Combines multiplicatively with Frenzy, and the combined animation speed is clipped at 4.5.",
                "The skill's gain has no cap. An Attack Speed gear mod adds on top and is not multiplied by the skill.",
            ],
        },
        Ability {
            name: "Killer Instinct",
            class: Class::Rogue,
            tier: 3,
            max_rank: 3,
            cost: &[2],
            skill: Some("Sneak Attack"),
            summary: "Critical hits, and landed Sneak Attacks, build Openings. Each Opening makes your critical hits hit harder and crit more often.",
            rows: vec![
                mult("Crit damage per Opening", "%", &[4.0, 7.0, 10.0]),
                mult("Crit damage at 3 Openings", "%", &[12.0, 21.0, 30.0]),
                fixed("Crit chance per Opening (not scaled)", "%", &[2.0]),
                fixed("Most Openings held", "", &[3.0]),
                fixed("Openings last (one shared timer)", "s", &[8.0]),
            ],
            notes: &[
                "The skill multiplies the crit damage only; the +2% crit chance per Opening is the same at every rank and skill.",
                "A crit uses the Openings you held BEFORE that hit, then adds one. Any new Opening refreshes the whole pool's 8 s.",
                "Monsters only; no cap on the skill's gain.",
            ],
        },
        Ability {
            name: "Pocket Sand",
            class: Class::Rogue,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Deception"),
            summary: "When you avoid a monster's attack, you may fling sand in its eyes, lowering all of its attack skills for a while.",
            rows: vec![
                add_cap("Chance when you avoid an attack", "%", 20.0, &[15.0, 30.0, 45.0]),
                fixed("All of its attack skills drop by", "", &[40.0]),
                fixed("Blind lasts", "s", &[20.0]),
            ],
            notes: &[
                "Triggers on an evade, a parry, a block or a resisted spell. Monsters only. A re-proc refreshes the timer and does not stack.",
                "The skill can add at most 20 points to the chance, so rank 3 tops out at 65% (reached at about Deception 317 Specialized).",
                "A blinded monster counts as attacked from behind for Sneak Attack, and Opportunist counts the blind as a debuff.",
            ],
        },
    ]
}
