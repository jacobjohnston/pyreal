//! The Archmage and Void / Summon class abilities (`AbilityGuide.ArchmageVoid.cs`).

use super::{add_cap, capped, custom, fixed, mult, mult_max, pick, Ability, Affinity, Class};

/// Empowered Summons' lifespan bonus in percent: +1% per 10 Loyalty (7.5 Specialized), to 100%.
fn lifespan_bonus(a: Affinity) -> f64 {
    if a.skill <= 0.0 {
        0.0
    } else {
        (a.skill / if a.specialized { 7.5 } else { 10.0 }).min(100.0)
    }
}

pub fn archmage() -> Vec<Ability> {
    vec![
        Ability {
            name: "Spell AOE",
            class: Class::Archmage,
            tier: 1,
            max_rank: 3,
            cost: &[1],
            skill: Some("Mana Conversion"),
            summary: "When one of your arc spells damages a monster, the same spell splashes onto every other hostile monster near the target, for a share of the spell's damage. Arc casts cost extra mana.",
            rows: vec![
                capped("Splash damage (of the spell's damage)", "%", 75.0, &[15.0, 30.0, 50.0]),
                fixed("Splash radius around the target", "m", &[5.0]),
                fixed("Extra mana on a qualifying arc cast", "%", &[100.0]),
            ],
            notes: &[
                "No limit on how many monsters the splash reaches. It never hits players or combat pets, and a splash cannot splash again.",
                "The skill raises the splash share, but the total is capped at 75% of the spell's damage.",
                "The mana surcharge is the same at every rank, so rank 1 pays the full +100% for the smallest splash. It adds to Overchannel's surcharge.",
            ],
        },
        Ability {
            name: "Elemental Inversion",
            class: Class::Archmage,
            tier: 1,
            max_rank: 5,
            cost: &[1],
            skill: Some("Arcane Lore"),
            summary: "Each elemental hit on a monster has a chance to treat the monster as if it had its weakest innate resistance, instead of the resistance to that hit's own type.",
            rows: vec![capped("Chance per elemental hit", "%", 100.0, &[2.0, 4.0, 6.0, 8.0, 10.0])],
            notes: &[
                "Counts war-magic spells and weapon hits of fire, cold, acid, lightning, pierce, slash and bludgeon. Nether, life, Drain and DoT ticks never roll.",
                "The hit keeps its own damage type, rends and vulnerabilities; only the innate resistance changes, so a proc can never lower damage.",
                "A monster immune to that type stays immune (no roll). Monsters only.",
            ],
        },
        Ability {
            name: "Overchannel",
            class: Class::Archmage,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Arcane Lore"),
            summary: "Your damaging projectile spells (war and void bolts, arcs and streaks) hit harder, and cost more mana to cast.",
            rows: vec![
                mult("Extra spell damage", "%", &[9.5, 19.0, 28.5]),
                fixed("Extra mana on a qualifying cast", "%", &[100.0]),
            ],
            notes: &[
                "Applies to Spell AOE splashes and Echo Cast recasts too. On an arc cast the surcharge stacks with Spell AOE's, for +200% mana.",
                "Not applied to life projectiles (Hecatomb, Raven Fury), Harm, buffs, debuffs or Drain, and those are not surcharged either.",
                "The damage bonus is monsters only. The in-game text says any damaging spell of any school; the code is narrower than that.",
            ],
        },
        Ability {
            name: "Arcane Hollow",
            class: Class::Archmage,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Magic Item Tinkering"),
            summary: "Your war-magic damage ignores part of the monster's innate resistance to that damage type.",
            rows: vec![capped("Innate resistance ignored", "%", 100.0, &[10.0, 20.0, 30.0])],
            notes: &[
                "Covers fire, cold, acid, lightning, pierce, slash and bludgeon war magic. Nether, life, Drain, DoT ticks and weapon hits are excluded.",
                "No effect on a monster that is already weak to the type or immune to it. Enchantment resistance is untouched.",
                "If Elemental Inversion procs on the same hit, the swap happens first and the ignore applies to the swapped value. Monsters only.",
            ],
        },
        Ability {
            name: "Mana Barrier",
            class: Class::Archmage,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Magic Defense"),
            summary: "A share of every hit you take is paid from your mana instead of your health, one mana for each point of health saved. While you are casting, it also shields you against physical attacks from the front.",
            rows: vec![
                capped("Share of each hit paid from mana", "%", 40.0, &[8.0, 16.0, 24.0]),
                fixed("Mana kept in reserve (never spent below this)", "", &[50.0]),
                fixed("Mana spent per point of health saved", "", &[1.0]),
                fixed("Shield level while you are casting (frontal, monsters)", "", &[100.0]),
            ],
            notes: &[
                "Covers melee, missiles, hotspots, war, void and life bolts, Harm, Drain and DoT ticks. It does not cover hazard-library hits.",
                "Direct hits are absorbed only when a monster lands them (not players, not yourself). If mana runs short, only part of the share is paid.",
                "The skill raises the share, but the total is capped at 40%.",
                "The casting shield holds from the start of a cast to the spell's release. It is the same at every rank and stops only monsters' physical attacks from the front.",
                "The share and its cap are from the patch notes of 2026-11-08. The server code's own defaults are still 6/12/18% and a 30% cap, so DreamWeave may tune them.",
            ],
        },
        Ability {
            name: "Echo Cast",
            class: Class::Archmage,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Magic Item Tinkering"),
            summary: "A harmful spell you cast, or a Heal or Revitalize, has a chance to leave an Echo Wisp beside you. For a few seconds the wisp casts the same spell again and again for free, as if you had cast it.",
            rows: vec![
                mult("Chance a cast leaves an Echo Wisp", "%", &[12.0, 24.0, 36.0]),
                fixed("Wisp lasts", "s", &[9.0]),
                fixed("Shortest wait between the wisp's casts", "s", &[2.0]),
                fixed("Longest wait between the wisp's casts", "s", &[3.0]),
                fixed("Most wisps at once", "", &[3.0]),
            ],
            notes: &[
                "One roll per harmful cast of any school, and per Heal or Revitalize on you or a fellow. The wisp's casts count as your own, with your skill, bonuses and procs, and cost no mana.",
                "A damage spell stays on its target until it dies, then moves on. A debuff moves on to enemies that lack it. A heal moves on to the most hurt member of your fellowship once its target is full.",
                "A wisp's cast never leaves another wisp, and with three wisps out a winning roll summons none. It also rolls on Spellsword procs. The skill raises the chance with no cap.",
                "The chance is from the patch notes of 2026-11-08, written before the wisp replaced the single recast on 2026-11-27. The server code's own default is still 8/16/24%, so DreamWeave may tune it.",
            ],
        },
        Ability {
            name: "Elemental Proficiency",
            class: Class::Archmage,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("War Magic"),
            summary: "Every damaging spell you land on a monster applies an effect chosen by the spell's damage type, with no roll. Fire, lightning, acid and pierce are strengthened by War Magic, to at most x1.25.",
            rows: vec![
                mult_max("Fire: extra spell damage", "%", 1.25, &[10.0, 20.0, 30.0]),
                mult_max("Lightning: extra damage the target takes from all sources", "%", 1.25, &[10.0, 20.0, 30.0]),
                fixed("Frost: target's movement slowed", "%", &[20.0, 40.0, 60.0]),
                mult_max("Acid: burn, total of the hit's damage over 6 s", "%", 1.25, &[20.0, 40.0, 60.0]),
                mult_max("Pierce: resistance ignored, or extra damage if that is more", "%", 1.25, &[10.0, 20.0, 30.0]),
                fixed("Slash: added spell crit chance (points)", "%", &[5.0, 10.0, 15.0]),
                fixed("Bludgeon: target stunned", "s", &[2.0, 3.0, 4.0]),
            ],
            notes: &[
                "The skill's multiplier on Fire, Lightning, Acid and Pierce stops at x1.25 (reached near War Magic 278 Trained or 179 Specialized). Frost, Slash and Bludgeon are never scaled.",
                "Lightning and Frost last 10 s and are refreshed by a new hit. Acid burns in 3 ticks, one every 2 s. After a stun ends the target is immune to another for 8 s.",
                "Pierce does one thing per hit, whichever gives more: ignore the resistance (it stacks with Arcane Hollow) or add the damage. Immune targets get neither.",
                "Nether and life spells do nothing. Monsters only (never players or pets). Spell AOE, Cascade and Echo children apply it too.",
            ],
        },
        Ability {
            name: "Elemental Rend",
            class: Class::Archmage,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Arcane Lore"),
            summary: "A damaging spell projectile that lands on a monster has a chance to put the matching element's Vulnerability on it, at the level of the spell that landed.",
            rows: vec![add_cap("Chance per landed spell projectile", "%", 20.0, &[10.0, 18.0, 26.0])],
            notes: &[
                "Fire, frost, acid, lightning, slash, pierce and bludgeon spells can proc it. Void and life spells cannot: they have no matching Vulnerability. Monsters only, never players.",
                "The level follows the spell: a level 8 fire bolt puts the Incantation of Fire Vulnerability on the target. The usual stacking rules for enchantments apply.",
                "The skill can add at most 20 points of chance (rank 3 reaches that around Arcane Lore 855 Trained or 549 Specialized). The Elemental Rend gear mod adds on top.",
                "It stands beside Elemental Proficiency and you can hold both. Spell AOE splashes and Echo Cast recasts can proc it too.",
            ],
        },
        Ability {
            name: "Volatile Wall",
            class: Class::Archmage,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("War Magic"),
            summary: "Within one wall spell, each projectile that lands after the first hits harder than the one before. The ramp resets with every new cast.",
            rows: vec![
                mult("Extra damage per earlier projectile that landed", "%", &[3.0, 6.0, 10.0]),
                custom("Damage of the 3rd projectile that lands (of normal)", "x", true, |r, a| {
                    1.0 + 2.0 * pick(&[3.0, 6.0, 10.0], r) / 100.0 * a.m()
                }),
            ],
            notes: &[
                "The steps add up and never compound. A resisted projectile neither counts nor is boosted.",
                "Only the wall's own projectiles count: Spell AOE splashes and Cascade re-fires neither ramp nor advance the count. An Echo Cast recast starts its own count.",
                "No cap. Monsters only.",
            ],
        },
    ]
}

pub fn void_summon() -> Vec<Ability> {
    vec![
        Ability {
            name: "Mana Rush",
            class: Class::VoidSummon,
            tier: 1,
            max_rank: 3,
            cost: &[1],
            skill: Some("Loyalty"),
            summary: "Every spell you cast, of any school, builds a stack that speeds up your following casts. Stacks fade if you stop casting.",
            rows: vec![
                mult("Cast speed per stack", "%", &[5.0, 10.0, 15.0]),
                mult("Cap on the total cast speed bonus", "%", &[50.0, 50.0, 50.0]),
                custom("Peak at 5 stacks (after the cap)", "%", true, |r, a| {
                    (5.0 * 5.0 * f64::from(r) * a.m()).min(50.0 * a.m())
                }),
                fixed("Most stacks", "", &[5.0]),
                fixed("Stacks reset after no casting for", "s", &[20.0]),
            ],
            notes: &[
                "A cast uses the stacks built before it, so the first cast gets nothing.",
                "Loyalty raises both the per-stack bonus and the cap. Without it, rank 3 is held at +50% (reached on the 4th stack); rank 2 just reaches 50% at 5 stacks; rank 1 peaks at 25%.",
                "Monsters only: a harmful spell at another player neither benefits nor builds stacks.",
            ],
        },
        Ability {
            name: "Umbral Siphon",
            class: Class::VoidSummon,
            tier: 1,
            max_rank: 5,
            cost: &[1],
            skill: Some("Loyalty"),
            summary: "Every hit one of your combat pets lands heals that pet for a share of the damage it dealt.",
            rows: vec![mult("Pet healed (of the damage it deals)", "%", &[2.0, 4.0, 6.0, 8.0, 10.0])],
            notes: &[
                "Heals the pet, never you. Works on melee, missile, spell, Boost/Harm and Transfer/Drain hits by the pet.",
                "Monsters only. No cap.",
            ],
        },
        Ability {
            name: "Void Damage",
            class: Class::VoidSummon,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: Some("Void Magic"),
            summary: "Your void spell projectiles deal extra damage.",
            rows: vec![mult("Extra void spell damage", "%", &[8.0, 16.0, 24.0])],
            notes: &[
                "Void damage-over-time ticks are not affected; that is Withering.",
                "No cap on the skill's bonus.",
            ],
        },
        Ability {
            name: "Empowered Summons",
            class: Class::VoidSummon,
            tier: 2,
            max_rank: 3,
            cost: &[2],
            skill: Some("Leadership"),
            summary: "Your combat pets are summoned stronger, with a leech that heals them, and last longer. Leadership strengthens the pet; Loyalty (not Leadership) stretches how long it lasts.",
            rows: vec![
                mult("Pet stats (health, armor, ratings, resists, skills)", "%", &[8.33, 16.66, 24.99]),
                mult("Pet leech (of the damage it lands, heals the pet)", "%", &[3.0, 6.0, 9.0]),
                custom(
                    "Pet lifespan bonus (+1% per 10 Loyalty, per 7.5 if Specialized)",
                    "%",
                    true,
                    |_, a| lifespan_bonus(a),
                )
                .with_skill("Loyalty"),
                custom("Pet lifespan (a 43 s base)", "s", true, |_, a| {
                    43.0 * (1.0 + lifespan_bonus(a) / 100.0)
                })
                .with_skill("Loyalty"),
            ],
            notes: &[
                "Set once when the pet is summoned (the leech is read live on each hit). A pet keeps the numbers it was summoned with.",
                "The lifespan bonus is the same at every rank: rank only unlocks it. It caps at +100%, which takes Loyalty 1000 Trained or 750 Specialized.",
                "Leadership multiplies the stats and the leech with no cap. The in-game text does not mention the armor, resists or leech.",
            ],
        },
        Ability {
            name: "Nether Bloom",
            class: Class::VoidSummon,
            tier: 2,
            max_rank: 3,
            cost: &[1],
            skill: None,
            summary: "When you kill a monster that carries one of your void damage-over-time spells, the strongest one spreads to the nearest other monsters.",
            rows: vec![
                fixed("Other enemies the DoT spreads to", "", &[1.0, 2.0, 3.0]),
                fixed("Spread radius around where the victim fell", "m", &[10.0]),
                fixed("Remaining DoT duration each copy keeps", "%", &[100.0]),
            ],
            notes: &[
                "Each copy keeps the source's per-tick damage. A copy cannot bloom again.",
                "Needs the killing blow to be yours, on a non-player, non-pet creature that has a live void DoT of yours on it.",
                "No skill scaling: the power knob is the number of enemies it reaches.",
            ],
        },
        Ability {
            name: "Withering",
            class: Class::VoidSummon,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Leadership"),
            summary: "Your void damage-over-time spells tick harder.",
            rows: vec![mult("Extra damage per void DoT tick", "%", &[9.5, 19.0, 28.5])],
            notes: &[
                "Only void DoTs you cast (Corruption, Corrosion and the like). Direct void bolts are not affected; that is Void Damage.",
                "No cap on the skill's bonus.",
            ],
        },
        Ability {
            name: "Soul Jump",
            class: Class::VoidSummon,
            tier: 3,
            max_rank: 3,
            cost: &[2],
            skill: Some("Jump"),
            summary: "When a monster's blow would kill you and a combat pet is alive, the pet dies in your place and you are left at a share of your maximum health, safe from monsters for a few seconds. It can fire only once per cooldown.",
            rows: vec![
                capped("Health you are left with (of maximum)", "%", 100.0, &[20.0, 40.0, 60.0]),
                fixed("Cooldown between saves", "s", &[360.0, 240.0, 120.0]),
                fixed("Monsters cannot hurt you after a save for", "s", &[5.0]),
            ],
            notes: &[
                "Rank buys a bigger restore and a shorter cooldown (6, 4 and 2 minutes). Jump raises the restore only, up to your full health; it never shortens the cooldown.",
                "The 5 seconds of safety stop monsters' damage only. Hazards and other players can still hurt you.",
                "With no live pet there is no save. If your health is already above the restore line, the hit is simply reduced to leave you there.",
                "Costs 2 points per rank (6 in all).",
            ],
        },
        Ability {
            name: "Soul Tether",
            class: Class::VoidSummon,
            tier: 3,
            max_rank: 3,
            cost: &[1],
            skill: Some("Loyalty"),
            summary: "Your combat pets take less damage, and when a pet dies you can re-summon without waiting for the summoning device's cooldown.",
            rows: vec![capped("Damage your combat pets take is cut by", "%", 50.0, &[10.5, 19.0, 27.5])],
            notes: &[
                "Read live on every hit to the pet. The skill multiplies the rank value, and the total is capped at 50% (rank 3 reaches it near Loyalty 584 Specialized).",
                "The re-summon skips the device's use cooldown only when the previous pet died.",
            ],
        },
        Ability {
            name: "Summon 2x",
            class: Class::VoidSummon,
            tier: 3,
            max_rank: 1,
            cost: &[3],
            skill: None,
            summary: "One use of a summoning essence summons two combat pets instead of one, for one charge and one cooldown.",
            rows: vec![fixed("Combat pets per essence use", "", &[2.0])],
            notes: &[
                "Only when the first summon is a combat pet (a passive pet gives no second). The cap is two pets, never three.",
                "If the second summon fails you keep the first for the one charge. No skill scaling and no other numbers.",
                "Costs 3 points for its single rank.",
            ],
        },
    ]
}
