//! What type of crafting an item is used in, told as a rumor: `Locals say this item is good for
//! cooking.` The item's class picks who is telling it and how it is put, so an item always says the
//! same.

use super::joined;

/// Who is telling it; the rest of the sentence follows.
const TELLERS: [&str; 12] = [
    "Rumor has it",
    "Locals say",
    "Word around town is that",
    "Travelers say",
    "Tavern talk has it that",
    "The old folks say",
    "They say",
    "It is said that",
    "Folks in these parts say",
    "A passing trader swears that",
    "Legend has it that",
    "Innkeepers will tell you that",
];

/// The class spread out, so items numbered one after another do not take turns.
const fn spread(class: u32) -> usize {
    let h = class.wrapping_mul(0x9E37_79B1);
    ((h ^ (h >> 15)).wrapping_mul(0x85EB_CA77) >> 12) as usize
}

/// Who does crafting of `kind`, when it is a single type with a name for them.
fn crafter(kind: &str) -> Option<String> {
    Some(match kind {
        "cooking" => "cook".to_owned(),
        "alchemy" => "alchemist".to_owned(),
        "fletching" => "fletcher".to_owned(),
        one if !one.contains('|') => format!("{}tinkerer", one.strip_suffix("tinkering")?),
        _ => return None,
    })
}

/// The rumor of the item of `class`, from its types of crafting in the list, `cooking|alchemy`;
/// `crafting` for one of no type.
#[must_use]
pub(super) fn rumor(class: u32, types: &str) -> String {
    let kinds = joined(types, "and");
    let mut ways = vec![
        format!("this item is good for {kinds}"),
        format!("this is used in {kinds}"),
        format!("this comes in handy for {kinds}"),
    ];
    if let Some(who) = crafter(types) {
        let a = if who.starts_with(['a', 'i']) {
            "an"
        } else {
            "a"
        };
        ways.push(format!("{who}s look for this"));
        ways.push(format!("{a} {who} can put this to good use"));
    } else if types == "crafting" {
        ways.push("you can make something with this".to_owned());
    }
    let pick = spread(class);
    let teller = TELLERS[pick % TELLERS.len()];
    let way = &ways[pick / TELLERS.len() % ways.len()];
    format!("{teller} {way}.")
}
