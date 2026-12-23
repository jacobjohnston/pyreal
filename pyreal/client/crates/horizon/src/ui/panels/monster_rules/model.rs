//! What the Monsters panel works out from the rules, as RynthAi's Damage panel does: which rule
//! decides a monster, the rule a change to a monster gives it, how a priority is shown and typed,
//! and the words and letters for what a rule says.
//!
//! The engine's own deciding is `pyreal_automation::MonsterRules`; the panel draws from the
//! window's [`RuleView`]s, so it decides the same way here (the shell's tests hold the two
//! together).

use super::super::automation::{RuleView, WeaponPick};

/// The highest priority a rule takes, as the engine and RynthAi do.
pub const TOP_PRIORITY: i32 = 999;

/// A debuff as the panel shows it: its key, its short name, its letter in the table and the
/// spell behind it.
pub type DebuffRow = (&'static str, &'static str, char, &'static str);

/// The debuffs of RynthAi's first group, in the order they are cast.
pub const DEBUFFS: [DebuffRow; 6] = [
    ("imperil", "Imperil", 'I', "Gossamer Flesh / Imperil Other"),
    (
        "vulnerability",
        "Vuln",
        'V',
        "Vulnerability, matched to the damage it is fought with",
    ),
    (
        "fester",
        "Fester",
        'F',
        "Decrepitude's Grasp / Fester Other",
    ),
    ("yield", "Yield", 'Y', "Magic Yield Other"),
    (
        "broadside",
        "Broadside",
        'B',
        "Broadside of a Barn / Defenselessness Other",
    ),
    (
        "gravity",
        "Gravity",
        'G',
        "Gravity Well / Vulnerability Other",
    ),
];

/// The Void Magic debuffs, in the order they are cast.
pub const VOID_DEBUFFS: [DebuffRow; 5] = [
    ("corrosion", "Corrosion", 'C', "Corrosion"),
    ("corruption", "Corruption", 'R', "Corruption"),
    ("destructive", "Destructive", 'D', "Destructive Curse"),
    ("weaken", "Weakening", 'W', "Weakening Curse"),
    ("festering", "Festering", 'H', "Festering Curse"),
];

/// The spell shapes, in RynthAi's order, with what each is.
pub const SHAPES: [(&str, &str, &str); 6] = [
    ("arc", "Arc", "Arcs fly over what a bolt would meet."),
    ("bolt", "Bolt", "The plain bolt."),
    (
        "ring",
        "Ring",
        "Cast when enough monsters stand within Ring Range.",
    ),
    ("streak", "Streak", "The quick, weaker bolt."),
    ("blast", "Blast", "The spread of bolts, for a crowd."),
    ("wall", "Wall", "Cast when enough monsters stand ahead."),
];

/// The damage types a rule can name, by key and name; the first picks.
pub const DAMAGE: [(&str, &str); 9] = [
    ("", "Auto"),
    ("slash", "Slash"),
    ("pierce", "Pierce"),
    ("bludgeon", "Bludgeon"),
    ("fire", "Fire"),
    ("cold", "Cold"),
    ("lightning", "Lightning"),
    ("acid", "Acid"),
    ("nether", "Nether"),
];

/// How a rule is fought, RynthAi's Prefer, and Pyreal's drain.
pub const PREFER: [(&str, &str); 6] = [
    ("", "Auto"),
    ("melee", "Melee"),
    ("missile", "Missile"),
    ("war", "War Magic"),
    ("void", "Void Magic"),
    ("drain", "Life beside War"),
];

/// A rule's off hand, by key and name; the first leaves it to the Default row.
pub const OFF_HANDS: [(&str, &str); 5] = [
    ("", "Default"),
    ("auto", "Auto"),
    ("shield", "Shield"),
    ("weapon", "Dual wield"),
    ("none", "None"),
];

/// A rule's attack height.
pub const HEIGHTS: [(&str, &str); 4] = [
    ("", "Default"),
    ("high", "High"),
    ("medium", "Medium"),
    ("low", "Low"),
];

/// A rule's power modes; a set percent is the box beside them.
pub const POWER_MODES: [(&str, &str); 5] = [
    ("", "Default"),
    ("high", "High"),
    ("reckless", "Reckless"),
    ("variable", "Variable"),
    ("reckless-variable", "Reckless + Variable"),
];

/// The name of `key` in `list`, or the key itself.
#[must_use]
pub fn named<'a>(list: &[(&'static str, &'static str)], key: &'a str) -> &'a str {
    list.iter().find(|(k, _)| *k == key).map_or(key, |(_, n)| n)
}

/// A rule's pull-away, by key and name; the first leaves it to the Default row.
pub const KITES: [(&str, &str); 3] = [("", "Default"), ("pull", "Pull away"), ("off", "Off")];

/// Whether `rule` is the rule for anything else: no name and no expression.
#[must_use]
pub fn is_default(rule: &RuleView) -> bool {
    rule.name.trim().is_empty() && rule.expression.trim().is_empty()
}

/// Whether `rule` matches by an expression, which only the engine can weigh.
#[must_use]
pub fn by_expression(rule: &RuleView) -> bool {
    !rule.expression.trim().is_empty()
}

/// A rule's kite as its key in [`KITES`].
#[must_use]
pub fn kite_key(kite: Option<bool>) -> &'static str {
    match kite {
        None => "",
        Some(true) => "pull",
        Some(false) => "off",
    }
}

/// A rule's kite for a key of [`KITES`].
#[must_use]
pub fn kite_of(key: &str) -> Option<bool> {
    match key {
        "pull" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// A rule's off hand in words: the item it names, else its kind.
#[must_use]
pub fn off_hand_words(rule: &RuleView) -> String {
    rule.off_hand_item
        .clone()
        .unwrap_or_else(|| named(&OFF_HANDS, rule.off_hand.as_deref().unwrap_or("")).to_owned())
}

/// A rule's own debuffs as typed: their names, comma separated.
#[must_use]
pub fn own_debuffs_typed(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in text
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(name)) {
            out.push(name.to_owned());
        }
    }
    out
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn holds(name: &str, part: &str) -> bool {
    let part = part.trim().as_bytes();
    !part.is_empty()
        && name
            .trim()
            .as_bytes()
            .windows(part.len())
            .any(|w| w.eq_ignore_ascii_case(part))
}

/// The place of the rule for anything else.
#[must_use]
pub fn default_at(rules: &[RuleView]) -> Option<usize> {
    rules.iter().position(is_default)
}

/// The place of the rule deciding a monster of `name`: the first for that one monster, else the
/// first for a part of a name that it holds, else the one for anything else. A rule with an
/// expression is passed over: whether it holds the engine alone can tell.
#[must_use]
pub fn deciding(rules: &[RuleView], name: &str) -> Option<usize> {
    let named = |r: &RuleView| !is_default(r) && !by_expression(r);
    rules
        .iter()
        .position(|r| named(r) && !r.part && same(&r.name, name))
        .or_else(|| {
            rules
                .iter()
                .position(|r| named(r) && r.part && holds(name, &r.name))
        })
        .or_else(|| default_at(rules))
}

/// The place of the monster's own rule: the one deciding it, when it is under its very name.
#[must_use]
pub fn own(rules: &[RuleView], name: &str) -> Option<usize> {
    deciding(rules, name).filter(|i| !is_default(&rules[*i]) && same(&rules[*i].name, name))
}

/// The rule a change to a monster without one of its own gives it, as RynthAi does: a copy of
/// the name rule covering it, or of the rule for anything else, under the monster's own name.
/// What that rule leaves unsaid stays unsaid, so the Default row still decides it.
#[must_use]
pub fn copy_for(rules: &[RuleView], name: &str) -> RuleView {
    let covering = deciding(rules, name).map(|i| &rules[i]);
    let mut r = covering.cloned().unwrap_or_default();
    if covering.is_none_or(is_default) {
        r.weapon = WeaponPick::Default;
        r.off_hand = None;
        r.off_hand_item = None;
        r.kite = None;
        r.pet_damage = None;
        r.power.clear();
        r.style.clear();
    }
    r.expression.clear();
    name.trim().clone_into(&mut r.name);
    r.part = false;
    r
}

/// The monster's rule with what it leaves unsaid filled in from the rule for anything else, as
/// it is fought: for what the table shows dim.
#[must_use]
pub fn fought(rules: &[RuleView], name: &str) -> RuleView {
    let Some(at) = deciding(rules, name) else {
        return RuleView::default();
    };
    let mut r = rules[at].clone();
    if is_default(&r) {
        return r;
    }
    if let Some(any) = default_at(rules).map(|i| &rules[i]) {
        let names = matches!(r.weapon, WeaponPick::Named(_));
        if r.weapon == WeaponPick::Default {
            r.weapon = any.weapon.clone();
        }
        if r.off_hand.is_none() && r.off_hand_item.is_none() {
            r.off_hand.clone_from(&any.off_hand);
            r.off_hand_item.clone_from(&any.off_hand_item);
        }
        if r.kite.is_none() {
            r.kite = any.kite;
        }
        if r.pet_damage.is_none() {
            r.pet_damage.clone_from(&any.pet_damage);
        }
        if r.style.is_empty() && !names {
            r.style.clone_from(&any.style);
        }
    }
    r
}

/// Puts `rule` into `rules` at `at`, or as a new one, where the engine puts it: a rule for a
/// part of a name after the others, one monster's before the rule for anything else.
pub fn put(rules: &mut Vec<RuleView>, at: Option<usize>, rule: RuleView) {
    match at.filter(|i| *i < rules.len()) {
        Some(i) => rules[i] = rule,
        None if rule.part => rules.push(rule),
        None => {
            let at = default_at(rules).unwrap_or(rules.len());
            rules.insert(at, rule);
        }
    }
}

/// A priority as its box shows it. RynthAi's 0, never attacked, is the engine's -1; the
/// engine's 0 is fought after every other.
#[must_use]
pub fn priority_shown(priority: i32) -> String {
    match priority {
        p if p < 0 => "0".to_owned(),
        0 => "last".to_owned(),
        p => p.to_string(),
    }
}

/// The priority typed as `text`: 0 or less never attacks it, and the most is
/// [`TOP_PRIORITY`]. `None` for what is no number.
#[must_use]
pub fn priority_typed(text: &str) -> Option<i32> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("last") {
        return Some(0);
    }
    let n = t.parse::<i64>().ok()?;
    Some(if n <= 0 {
        -1
    } else {
        i32::try_from(n.min(i64::from(TOP_PRIORITY))).unwrap_or(TOP_PRIORITY)
    })
}

/// The priority one step up or down from `priority`.
#[must_use]
pub fn priority_step(priority: i32, up: bool) -> i32 {
    if up {
        (priority.max(0) + 1).min(TOP_PRIORITY)
    } else if priority <= 1 {
        -1
    } else {
        priority - 1
    }
}

/// The letters the table shows for a rule's debuffs, in the order they are cast; `X` for the
/// extra vulnerability.
#[must_use]
pub fn letters(rule: &RuleView) -> String {
    let mut s: String = DEBUFFS
        .iter()
        .chain(VOID_DEBUFFS.iter())
        .filter(|(k, ..)| rule.debuffs.iter().any(|d| d == k))
        .map(|d| d.2)
        .collect();
    if rule.second_vulnerability.is_some() {
        s.push('X');
    }
    s
}

/// Turns the debuff `key` on or off, a new one placed as RynthAi casts them among those there.
pub fn flip_debuff(rule: &mut RuleView, key: &str) {
    if rule.debuffs.iter().any(|d| d == key) {
        rule.debuffs.retain(|d| d != key);
        return;
    }
    let rank = |k: &str| {
        DEBUFFS
            .iter()
            .chain(VOID_DEBUFFS.iter())
            .position(|d| d.0 == k)
            .unwrap_or(usize::MAX)
    };
    let at = rule
        .debuffs
        .iter()
        .position(|d| rank(d) > rank(key))
        .unwrap_or(rule.debuffs.len());
    rule.debuffs.insert(at, key.to_owned());
}

/// Turns the spell shape `key` on or off. With none on, bolts are cast, and rings, walls and
/// blasts where their ranges are set.
pub fn flip_shape(rule: &mut RuleView, key: &str) {
    if rule.shapes.iter().any(|s| s == key) {
        rule.shapes.retain(|s| s != key);
    } else {
        rule.shapes.push(key.to_owned());
    }
}

/// What a rule's shapes cast, in a line.
#[must_use]
pub fn casts_line(rule: &RuleView) -> String {
    if !rule.attack {
        return "Only debuffed: it is not attacked.".to_owned();
    }
    if rule.shapes.is_empty() && !rule.spells {
        return "No shape chosen: a caster only debuffs it, and a weapon still attacks it."
            .to_owned();
    }
    if rule.shapes.is_empty() {
        return "With no shape chosen, bolts go, and rings, walls and blasts where their ranges are set.".to_owned();
    }
    let on = |k: &str| rule.shapes.iter().any(|s| s == k);
    let names = |keys: &[&str]| -> Vec<&'static str> {
        SHAPES
            .iter()
            .filter(|(k, ..)| keys.contains(k) && on(k))
            .map(|(_, n, _)| *n)
            .collect()
    };
    let base = names(&["arc", "streak", "bolt", "blast"]);
    let crowd = names(&["ring", "wall"]);
    let mut s = if base.is_empty() {
        "Casts".to_owned()
    } else {
        format!("Casts {}", base.join(", "))
    };
    if !crowd.is_empty() {
        if !base.is_empty() {
            s.push(',');
        }
        s.push_str(&format!(" {} when enough are near", crowd.join(" and ")));
    }
    s.push('.');
    s
}

/// A rule's weapon as the panel words it, for the rule for anything else or for another.
#[must_use]
pub fn weapon_words(pick: &WeaponPick, anything: bool, fight: Option<&str>) -> String {
    match pick {
        WeaponPick::Default if anything => {
            fight.map_or_else(|| "What you hold".to_owned(), |w| format!("As set: {w}"))
        }
        WeaponPick::Default => "Default".to_owned(),
        WeaponPick::Auto if anything => "Auto (per monster)".to_owned(),
        WeaponPick::Auto => "Auto: best".to_owned(),
        WeaponPick::Named(n) => n.clone(),
    }
}
