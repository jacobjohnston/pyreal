//! The level VIII spell scrolls (Ancient Powers, 2008): each is made from one quill, one Mana
//! Scarab, one ink and one glyph. The scarab is bought, so only the other three are listed.
//!
//! Facts from the Asheron's Call Community Wiki's "VIII Creature Scrolls", "VIII Item Scrolls",
//! "VIII Life Scrolls", "VIII Void Scrolls" and "VIII War Scrolls" tables, each scroll's spell from
//! its own page's Spell field (an "Inscription of X" teaches "Incantation of X"). ACE's source
//! carries no world data, so none came from it. Only End of Retail has these.

/// One level VIII spell and the quill, ink and glyph its scroll is made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipe {
    pub spell: &'static str,
    pub quill: &'static str,
    pub ink: &'static str,
    pub glyph: &'static str,
}

/// Whether `name` is a level VIII scroll component: a quill, an ink or a glyph.
#[must_use]
pub fn is_component(name: &str) -> bool {
    RECIPES
        .iter()
        .any(|r| r.quill == name || r.ink == name || r.glyph == name)
}

macro_rules! recipes {
    ($(($s:literal, $q:literal, $i:literal, $g:literal),)*) => {
        /// Every level VIII scroll the wiki lists, by its spell.
        pub const RECIPES: &[Recipe] = &[$(Recipe { spell: $s, quill: $q, ink: $i, glyph: $g },)*];
    };
}

recipes! {
    ("Aura of Incantation of Blood Drinker", "Quill of Introspection", "Ink of Objectification", "Glyph of Strength"),
    ("Aura of Incantation of Blood Drinker Other", "Quill of Benevolence", "Ink of Objectification", "Glyph of Strength"),
    ("Aura of Incantation of Defender", "Quill of Introspection", "Ink of Objectification", "Glyph of Melee Defense"),
    ("Aura of Incantation of Defender Other", "Quill of Benevolence", "Ink of Objectification", "Glyph of Melee Defense"),
    ("Aura of Incantation of Heart Seeker", "Quill of Introspection", "Ink of Objectification", "Glyph of Coordination"),
    ("Aura of Incantation of Heart Seeker Other", "Quill of Benevolence", "Ink of Objectification", "Glyph of Coordination"),
    ("Aura of Incantation of Hermetic Link", "Quill of Introspection", "Ink of Objectification", "Glyph of Mana Conversion"),
    ("Aura of Incantation of Hermetic Link Other", "Quill of Benevolence", "Ink of Objectification", "Glyph of Mana Conversion"),
    ("Aura of Incantation of Spirit Drinker", "Quill of Introspection", "Ink of Objectification", "Glyph of Focus"),
    ("Aura of Incantation of Spirit Drinker Other", "Quill of Benevolence", "Ink of Objectification", "Glyph of Focus"),
    ("Aura of Incantation of Swift Killer", "Quill of Introspection", "Ink of Objectification", "Glyph of Quickness"),
    ("Aura of Incantation of Swift Killer Other", "Quill of Benevolence", "Ink of Objectification", "Glyph of Quickness"),
    ("Incantation of Acid Arc", "Quill of Infliction", "Parabolic Ink", "Glyph of Corrosion"),
    ("Incantation of Acid Bane", "Quill of Benevolence", "Ink of Objectification", "Glyph of Corrosion"),
    ("Incantation of Acid Blast", "Quill of Infliction", "Ink of Partition", "Glyph of Corrosion"),
    ("Incantation of Acid Lure", "Quill of Infliction", "Ink of Objectification", "Glyph of Corrosion"),
    ("Incantation of Acid Protection Self", "Quill of Introspection", "Ink of Formation", "Glyph of Corrosion"),
    ("Incantation of Acid Streak", "Quill of Infliction", "Alacritous Ink", "Glyph of Corrosion"),
    ("Incantation of Acid Stream", "Quill of Infliction", "Ink of Direction", "Glyph of Corrosion"),
    ("Incantation of Acid Volley", "Quill of Infliction", "Ink of Separation", "Glyph of Corrosion"),
    ("Incantation of Acid Vulnerability Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Corrosion"),
    ("Incantation of Alchemy Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Alchemy"),
    ("Incantation of Alchemy Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Alchemy"),
    ("Incantation of Arcane Benightedness Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Arcane Lore"),
    ("Incantation of Arcane Enlightenment Self", "Quill of Introspection", "Ink of Formation", "Glyph of Arcane Lore"),
    ("Incantation of Arcanum Salvaging Self", "Quill of Introspection", "Ink of Formation", "Glyph of Salvaging"),
    ("Incantation of Armor Self", "Quill of Introspection", "Ink of Formation", "Glyph of Armor"),
    ("Incantation of Armor Tinkering Expertise Self", "Quill of Introspection", "Ink of Formation", "Glyph of Armor Tinkering"),
    ("Incantation of Armor Tinkering Ignorance Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Armor Tinkering"),
    ("Incantation of Bafflement Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Focus"),
    ("Incantation of Blade Arc", "Quill of Infliction", "Parabolic Ink", "Glyph of Slashing"),
    ("Incantation of Blade Bane", "Quill of Benevolence", "Ink of Objectification", "Glyph of Slashing"),
    ("Incantation of Blade Blast", "Quill of Infliction", "Ink of Partition", "Glyph of Slashing"),
    ("Incantation of Blade Lure", "Quill of Infliction", "Ink of Objectification", "Glyph of Slashing"),
    ("Incantation of Blade Protection Self", "Quill of Introspection", "Ink of Formation", "Glyph of Slashing"),
    ("Incantation of Blade Volley", "Quill of Infliction", "Ink of Separation", "Glyph of Slashing"),
    ("Incantation of Blade Vulnerability Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Slashing"),
    ("Incantation of Blood Drinker", "Quill of Benevolence", "Ink of Objectification", "Glyph of Strength"),
    ("Incantation of Blood Loather", "Quill of Infliction", "Ink of Objectification", "Glyph of Strength"),
    ("Incantation of Bludgeon Bane", "Quill of Benevolence", "Ink of Objectification", "Glyph of Bludgeoning"),
    ("Incantation of Bludgeon Lure", "Quill of Infliction", "Ink of Objectification", "Glyph of Bludgeoning"),
    ("Incantation of Bludgeoning Protection Self", "Quill of Introspection", "Ink of Formation", "Glyph of Bludgeoning"),
    ("Incantation of Bludgeoning Volley", "Quill of Infliction", "Ink of Separation", "Glyph of Bludgeoning"),
    ("Incantation of Bludgeoning Vulnerability Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Bludgeoning"),
    ("Incantation of Brittlemail", "Quill of Infliction", "Ink of Objectification", "Glyph of Armor"),
    ("Incantation of Clumsiness Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Coordination"),
    ("Incantation of Cold Protection Self", "Quill of Introspection", "Ink of Formation", "Glyph of Frost"),
    ("Incantation of Cold Vulnerability Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Frost"),
    ("Incantation of Cooking Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Cooking"),
    ("Incantation of Cooking Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Cooking"),
    ("Incantation of Coordination Self", "Quill of Introspection", "Ink of Formation", "Glyph of Coordination"),
    ("Incantation of Corrosion", "Quill of Extraction", "Ink of Direction", "Glyph of Nether"),
    ("Incantation of Corruption", "Quill of Extraction", "Ink of Partition", "Glyph of Nether"),
    ("Incantation of Creature Enchantment Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Creature Enchantment"),
    ("Incantation of Creature Enchantment Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Creature Enchantment"),
    ("Incantation of Deception Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Deception"),
    ("Incantation of Deception Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Deception"),
    ("Incantation of Defender", "Quill of Benevolence", "Ink of Objectification", "Glyph of Melee Defense"),
    ("Incantation of Defenselessness Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Missile Defense"),
    ("Incantation of Destructive Curse", "Quill of Extraction", "Ink of Conveyance", "Glyph of Nether"),
    ("Incantation of Dirty Fighting Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Dirty Fighting"),
    ("Incantation of Dirty Fighting Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Dirty Fighting"),
    ("Incantation of Drain Health Other", "Quill of Extraction", "Ink of Conveyance", "Glyph of Health"),
    ("Incantation of Drain Mana Other", "Quill of Extraction", "Ink of Conveyance", "Glyph of Mana"),
    ("Incantation of Drain Stamina Other", "Quill of Extraction", "Ink of Conveyance", "Glyph of Stamina"),
    ("Incantation of Dual Wield Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Dual Wield"),
    ("Incantation of Dual Wield Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Dual Wield"),
    ("Incantation of Endurance Self", "Quill of Introspection", "Ink of Formation", "Glyph of Endurance"),
    ("Incantation of Enfeeble Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Stamina"),
    ("Incantation of Exhaustion Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Stamina Regeneration"),
    ("Incantation of Faithlessness Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Loyalty"),
    ("Incantation of Fealty Self", "Quill of Introspection", "Ink of Formation", "Glyph of Loyalty"),
    ("Incantation of Feeblemind Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Self"),
    ("Incantation of Fester Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Health Regeneration"),
    ("Incantation of Festering Curse", "Quill of Extraction", "Ink of Nullification", "Glyph of Healing"),
    ("Incantation of Finesse Weapon Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Finesse Weapons"),
    ("Incantation of Finesse Weapon Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Finesse Weapons"),
    ("Incantation of Fire Protection Self", "Quill of Introspection", "Ink of Formation", "Glyph of Flame"),
    ("Incantation of Fire Vulnerability Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Flame"),
    ("Incantation of Flame Arc", "Quill of Infliction", "Parabolic Ink", "Glyph of Flame"),
    ("Incantation of Flame Bane", "Quill of Benevolence", "Ink of Objectification", "Glyph of Flame"),
    ("Incantation of Flame Blast", "Quill of Infliction", "Ink of Partition", "Glyph of Flame"),
    ("Incantation of Flame Bolt", "Quill of Infliction", "Ink of Direction", "Glyph of Flame"),
    ("Incantation of Flame Lure", "Quill of Infliction", "Ink of Objectification", "Glyph of Flame"),
    ("Incantation of Flame Streak", "Quill of Infliction", "Alacritous Ink", "Glyph of Flame"),
    ("Incantation of Flame Volley", "Quill of Infliction", "Ink of Separation", "Glyph of Flame"),
    ("Incantation of Fletching Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Fletching"),
    ("Incantation of Fletching Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Fletching"),
    ("Incantation of Focus Self", "Quill of Introspection", "Ink of Formation", "Glyph of Focus"),
    ("Incantation of Force Arc", "Quill of Infliction", "Parabolic Ink", "Glyph of Piercing"),
    ("Incantation of Force Blast", "Quill of Infliction", "Ink of Partition", "Glyph of Piercing"),
    ("Incantation of Force Bolt", "Quill of Infliction", "Ink of Direction", "Glyph of Piercing"),
    ("Incantation of Force Streak", "Quill of Infliction", "Alacritous Ink", "Glyph of Piercing"),
    ("Incantation of Force Volley", "Quill of Infliction", "Ink of Separation", "Glyph of Piercing"),
    ("Incantation of Frailty Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Endurance"),
    ("Incantation of Frost Arc", "Quill of Infliction", "Parabolic Ink", "Glyph of Frost"),
    ("Incantation of Frost Bane", "Quill of Benevolence", "Ink of Objectification", "Glyph of Frost"),
    ("Incantation of Frost Blast", "Quill of Infliction", "Ink of Partition", "Glyph of Frost"),
    ("Incantation of Frost Bolt", "Quill of Infliction", "Ink of Direction", "Glyph of Frost"),
    ("Incantation of Frost Lure", "Quill of Infliction", "Ink of Objectification", "Glyph of Frost"),
    ("Incantation of Frost Streak", "Quill of Infliction", "Alacritous Ink", "Glyph of Frost"),
    ("Incantation of Frost Volley", "Quill of Infliction", "Ink of Separation", "Glyph of Frost"),
    ("Incantation of Harm Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Health"),
    ("Incantation of Heal Other", "Quill of Benevolence", "Ink of Conveyance", "Glyph of Health"),
    ("Incantation of Heal Self", "Quill of Introspection", "Ink of Formation", "Glyph of Health"),
    ("Incantation of Healing Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Healing"),
    ("Incantation of Healing Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Healing"),
    ("Incantation of Heart Seeker", "Quill of Benevolence", "Ink of Objectification", "Glyph of Coordination"),
    ("Incantation of Heavy Weapon Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Heavy Weapons"),
    ("Incantation of Heavy Weapon Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Heavy Weapons"),
    ("Incantation of Hermetic Link", "Quill of Benevolence", "Ink of Objectification", "Glyph of Mana Conversion"),
    ("Incantation of Hermetic Void", "Quill of Infliction", "Ink of Objectification", "Glyph of Mana Conversion"),
    ("Incantation of Impenetrability", "Quill of Benevolence", "Ink of Objectification", "Glyph of Armor"),
    ("Incantation of Impregnability Self", "Quill of Introspection", "Ink of Formation", "Glyph of Missile Defense"),
    ("Incantation of Invulnerability Self", "Quill of Introspection", "Ink of Formation", "Glyph of Melee Defense"),
    ("Incantation of Item Enchantment Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Item Enchantment"),
    ("Incantation of Item Enchantment Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Item Enchantment"),
    ("Incantation of Item Tinkering Expertise Self", "Quill of Introspection", "Ink of Formation", "Glyph of Item Tinkering"),
    ("Incantation of Item Tinkering Ignorance Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Item Tinkering"),
    ("Incantation of Jumping Ineptitude Self", "Quill of Infliction", "Ink of Conveyance", "Glyph of Jump"),
    ("Incantation of Jumping Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Jump"),
    ("Incantation of Leaden Feet Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Run"),
    ("Incantation of Leaden Weapon", "Quill of Infliction", "Ink of Objectification", "Glyph of Quickness"),
    ("Incantation of Leadership Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Leadership"),
    ("Incantation of Leadership Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Leadership"),
    ("Incantation of Life Magic Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Life Magic"),
    ("Incantation of Life Magic Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Life Magic"),
    ("Incantation of Light Weapon Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Light Weapons"),
    ("Incantation of Light Weapon Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Light Weapons"),
    ("Incantation of Lightning Arc", "Quill of Infliction", "Parabolic Ink", "Glyph of Lightning"),
    ("Incantation of Lightning Bane", "Quill of Benevolence", "Ink of Objectification", "Glyph of Lightning"),
    ("Incantation of Lightning Blast", "Quill of Infliction", "Ink of Partition", "Glyph of Lightning"),
    ("Incantation of Lightning Bolt", "Quill of Infliction", "Ink of Direction", "Glyph of Lightning"),
    ("Incantation of Lightning Lure", "Quill of Infliction", "Ink of Objectification", "Glyph of Lightning"),
    ("Incantation of Lightning Protection Self", "Quill of Introspection", "Ink of Formation", "Glyph of Lightning"),
    ("Incantation of Lightning Streak", "Quill of Infliction", "Alacritous Ink", "Glyph of Lightning"),
    ("Incantation of Lightning Volley", "Quill of Infliction", "Ink of Separation", "Glyph of Lightning"),
    ("Incantation of Lightning Vulnerability Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Lightning"),
    ("Incantation of Lockpick Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Lockpick"),
    ("Incantation of Lockpick Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Lockpick"),
    ("Incantation of Lure Blade", "Quill of Infliction", "Ink of Objectification", "Glyph of Melee Defense"),
    ("Incantation of Magic Item Tinkering Expertise Self", "Quill of Introspection", "Ink of Formation", "Glyph of Magic Item Tinkering"),
    ("Incantation of Magic Item Tinkering Ignorance Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Magic Item Tinkering"),
    ("Incantation of Magic Resistance Self", "Quill of Introspection", "Ink of Formation", "Glyph of Magic Defense"),
    ("Incantation of Magic Yield Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Magic Defense"),
    ("Incantation of Mana Conversion Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Mana Conversion"),
    ("Incantation of Mana Conversion Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Mana Conversion"),
    ("Incantation of Mana Depletion Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Mana Regeneration"),
    ("Incantation of Mana Drain Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Mana"),
    ("Incantation of Mana Renewal Self", "Quill of Introspection", "Ink of Formation", "Glyph of Mana Regeneration"),
    ("Incantation of Missile Weapon Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Missile Weapons"),
    ("Incantation of Missile Weapon Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Missile Weapons"),
    ("Incantation of Monster Attunement Self", "Quill of Introspection", "Ink of Formation", "Glyph of Monster Appraisal"),
    ("Incantation of Monster Unfamiliarity Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Monster Appraisal"),
    ("Incantation of Nether Arc", "Quill of Infliction", "Parabolic Ink", "Glyph of Nether"),
    ("Incantation of Nether Blast", "Quill of Infliction", "Ink of Partition", "Glyph of Nether"),
    ("Incantation of Nether Bolt", "Quill of Infliction", "Ink of Direction", "Glyph of Nether"),
    ("Incantation of Nether Streak", "Quill of Infliction", "Alacritous Ink", "Glyph of Nether"),
    ("Incantation of Nullify Creature Magic Other", "Quill of Benevolence", "Ink of Nullification", "Glyph of Creature Enchantment"),
    ("Incantation of Nullify Creature Magic Self", "Quill of Introspection", "Ink of Nullification", "Glyph of Creature Enchantment"),
    ("Incantation of Nullify Item Magic", "Quill of Introspection", "Ink of Nullification", "Glyph of Item Enchantment"),
    ("Incantation of Nullify Life Magic Other", "Quill of Benevolence", "Ink of Nullification", "Glyph of Life Magic"),
    ("Incantation of Nullify Life Magic Self", "Quill of Introspection", "Ink of Nullification", "Glyph of Life Magic"),
    ("Incantation of Person Attunement Self", "Quill of Introspection", "Ink of Formation", "Glyph of Person Appraisal"),
    ("Incantation of Person Unfamiliarity Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Person Appraisal"),
    ("Incantation of Piercing Bane", "Quill of Benevolence", "Ink of Objectification", "Glyph of Piercing"),
    ("Incantation of Piercing Lure", "Quill of Infliction", "Ink of Objectification", "Glyph of Piercing"),
    ("Incantation of Piercing Protection Self", "Quill of Introspection", "Ink of Formation", "Glyph of Piercing"),
    ("Incantation of Piercing Vulnerability Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Piercing"),
    ("Incantation of Quickness Self", "Quill of Introspection", "Ink of Formation", "Glyph of Quickness"),
    ("Incantation of Recklessness Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Recklessness"),
    ("Incantation of Recklessness Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Recklessness"),
    ("Incantation of Regeneration Self", "Quill of Introspection", "Ink of Formation", "Glyph of Regeneration"),
    ("Incantation of Rejuvenation Self", "Quill of Introspection", "Ink of Formation", "Glyph of Stamina Regeneration"),
    ("Incantation of Revitalize Other", "Quill of Benevolence", "Ink of Conveyance", "Glyph of Stamina"),
    ("Incantation of Revitalize Self", "Quill of Introspection", "Ink of Formation", "Glyph of Stamina"),
    ("Incantation of Shield Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Shield"),
    ("Incantation of Shield Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Shield"),
    ("Incantation of Shock Arc", "Quill of Infliction", "Parabolic Ink", "Glyph of Bludgeoning"),
    ("Incantation of Shock Blast", "Quill of Infliction", "Ink of Partition", "Glyph of Bludgeoning"),
    ("Incantation of Shock Wave", "Quill of Infliction", "Ink of Direction", "Glyph of Bludgeoning"),
    ("Incantation of Shock Wave Streak", "Quill of Infliction", "Alacritous Ink", "Glyph of Bludgeoning"),
    ("Incantation of Slowness Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Quickness"),
    ("Incantation of Sneak Attack Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Sneak Attack"),
    ("Incantation of Sneak Attack Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Sneak Attack"),
    ("Incantation of Spirit Drinker", "Quill of Infliction", "Ink of Objectification", "Glyph of Focus"),
    ("Incantation of Sprint Self", "Quill of Introspection", "Ink of Formation", "Glyph of Run"),
    ("Incantation of Strength Self", "Quill of Introspection", "Ink of Formation", "Glyph of Strength"),
    ("Incantation of Strengthen Lock", "Quill of Benevolence", "Ink of Objectification", "Glyph of Lockpick"),
    ("Incantation of Summoning Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Summoning"),
    ("Incantation of Summoning Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Summoning"),
    ("Incantation of Swift Killer", "Quill of Benevolence", "Ink of Objectification", "Glyph of Quickness"),
    ("Incantation of Turn Blade", "Quill of Infliction", "Ink of Objectification", "Glyph of Coordination"),
    ("Incantation of Void Magic Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Void Magic"),
    ("Incantation of Void Magic Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of Void Magic"),
    ("Incantation of Vulnerability Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Melee Defense"),
    ("Incantation of War Magic Ineptitude Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of War Magic"),
    ("Incantation of War Magic Mastery Self", "Quill of Introspection", "Ink of Formation", "Glyph of War Magic"),
    ("Incantation of Weaken Lock", "Quill of Infliction", "Ink of Objectification", "Glyph of Lockpick"),
    ("Incantation of Weakening Curse", "Quill of Extraction", "Ink of Nullification", "Glyph of Damage"),
    ("Incantation of Weakness Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Strength"),
    ("Incantation of Weapon Tinkering Expertise Self", "Quill of Introspection", "Ink of Formation", "Glyph of Weapon Tinkering"),
    ("Incantation of Weapon Tinkering Ignorance Other", "Quill of Infliction", "Ink of Conveyance", "Glyph of Weapon Tinkering"),
    ("Incantation of Whirling Blade", "Quill of Infliction", "Ink of Direction", "Glyph of Slashing"),
    ("Incantation of Whirling Blade Streak", "Quill of Infliction", "Alacritous Ink", "Glyph of Slashing"),
    ("Incantation of Willpower Self", "Quill of Introspection", "Ink of Formation", "Glyph of Self"),
    ("Two Handed Weapon Ineptitude Other VIII", "Quill of Infliction", "Ink of Conveyance", "Glyph of Two Handed Combat"),
    ("Two Handed Weapon Mastery Self VIII", "Quill of Introspection", "Ink of Formation", "Glyph of Two Handed Combat"),
}

#[cfg(test)]
mod tests {
    use super::{is_component, RECIPES};

    #[test]
    fn each_level_viii_spell_has_a_quill_an_ink_and_a_glyph() {
        assert!(RECIPES.len() > 200, "{}", RECIPES.len());
        for r in RECIPES {
            assert!(r.quill.starts_with("Quill of"), "{r:?}");
            assert!(r.ink.contains("Ink"), "{r:?}");
            assert!(r.glyph.starts_with("Glyph of"), "{r:?}");
        }
        let quills: std::collections::BTreeSet<_> = RECIPES.iter().map(|r| r.quill).collect();
        assert_eq!(
            quills.into_iter().collect::<Vec<_>>(),
            [
                "Quill of Benevolence",
                "Quill of Extraction",
                "Quill of Infliction",
                "Quill of Introspection"
            ]
        );
        assert!(RECIPES.iter().any(|r| r.spell == "Incantation of Acid Arc"
            && r.quill == "Quill of Infliction"
            && r.ink == "Parabolic Ink"
            && r.glyph == "Glyph of Corrosion"));
        assert!(is_component("Glyph of Corrosion") && !is_component("Mana Scarab"));
    }
}
