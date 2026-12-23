use super::*;

/// Each line as the server writes it.
#[test]
fn a_line_names_the_item_it_says_was_changed() {
    let named = |name| Some(Told::Named(name));
    for (line, expected) in [
        (
            "The spell Impenetrability VI on Silver Breastplate has expired.",
            named("Silver Breastplate"),
        ),
        (
            "Your Silver Breastplate is low on Mana.",
            named("Silver Breastplate"),
        ),
        ("Your Ring is out of Mana.", named("Ring")),
        (
            "Your Hooded Cloak has increased in power to level 3!",
            named("Hooded Cloak"),
        ),
        (
            "The Mana Stone gives 3,502 points of mana to the Focusing Stone.",
            named("Focusing Stone"),
        ),
        (
            "The Mana Stone gives 1,921 points of mana to the following items: Girth, Ring.",
            Some(Told::WornWithMana),
        ),
        ("You cast Blade Bane VI on Girth", named("Girth")),
        (
            "You cast Blade Bane VI on Girth, refreshing Blade Bane VI",
            named("Girth"),
        ),
        (
            "You cast Blade Bane V on Girth, but it is surpassed by Blade Bane VI",
            named("Girth"),
        ),
        (
            "Drudge Sneaker cast Blade Lure II on your Girth, surpassing Blade Lure I",
            named("Girth"),
        ),
        // Not about an item.
        (
            "Drudge Sneaker cast Imperil II on you, surpassing Imperil I",
            None,
        ),
        ("You cast Strength Self VI on yourself", None),
        ("The spell Strength Self VI has expired.", None),
        ("Your items are fully charged.", None),
        ("You have no items equipped that need mana.", None),
    ] {
        assert_eq!(told(line), expected, "{line}");
    }
}
