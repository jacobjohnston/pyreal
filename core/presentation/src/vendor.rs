//! Vendor quantity, price and purse lines.

use pyreal_client_contract::view::ShopCurrency;

/// An amount of money: `1,234p` in pyreals, or `10 Ancient Mhoire Coins` in a vendor's currency.
#[must_use]
pub fn amount(value: i32, currency: Option<&ShopCurrency>) -> String {
    let n = crate::appraisal::insert_commas(value);
    let Some(c) = currency else {
        return format!("{n}p");
    };
    let name = match &c.name {
        Some(one) if value == 1 => one.as_str(),
        _ if c.plural_name.is_empty() => "of the shop's currency",
        _ => c.plural_name.as_str(),
    };
    format!("{n} {name}")
}

#[must_use]
pub fn transaction_line(
    verb: &str,
    items: i32,
    value: i32,
    currency: Option<&ShopCurrency>,
) -> String {
    let noun = if items == 1 { "item" } else { "items" };
    format!("{verb} {items} {noun} worth {}", amount(value, currency))
}

#[must_use]
pub fn purse_line(total_value: i32, currency: Option<&ShopCurrency>) -> String {
    format!("You have {}", amount(total_value, currency))
}

#[must_use]
pub fn item_name_line(name: &str, plural: Option<&str>, split_size: u32) -> String {
    if split_size > 1 {
        format!("{split_size} {}", plural.unwrap_or(name))
    } else {
        name.to_string()
    }
}

#[must_use]
pub fn item_cost_line(
    price: i32,
    total_value: i32,
    split_size: u32,
    currency: Option<&ShopCurrency>,
) -> String {
    let verb = if split_size > 1 { "cost" } else { "costs" };
    format!(
        "{verb} {} (you have {})",
        amount(price, currency),
        amount(total_value, currency)
    )
}

/// A vendor's rate as a share of an item's value: `140%`.
fn rate(bits: u32) -> String {
    format!("{:.0}%", f64::from(f32::from_bits(bits)) * 100.0)
}

/// `Weapons`, `Weapons and Armor`, `Weapons, Armor and Gems`.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The Vendor window's line of the vendor's terms: what it charges on the Buy tab, what it pays
/// for on the Sell tab.
#[must_use]
pub fn terms_line(shop: &pyreal_client_contract::view::ShopView, selling: bool) -> String {
    if !selling {
        return format!("Sells at {} of value", rate(shop.sell_rate_bits));
    }
    let what = if shop.buys.is_empty() {
        "Buys nothing".to_owned()
    } else {
        format!("Buys {}", listed(&shop.buys))
    };
    match shop.buy_max_value {
        Some(most) => format!(
            "{what} up to {}p at {} of value",
            crate::appraisal::insert_commas(i32::try_from(most).unwrap_or(i32::MAX)),
            rate(shop.buy_rate_bits)
        ),
        None => format!("{what} at {} of value", rate(shop.buy_rate_bits)),
    }
}

/// The lines of the tooltip over [`terms_line`]: everything the vendor's terms say.
#[must_use]
pub fn terms_tip(shop: &pyreal_client_contract::view::ShopView) -> Vec<String> {
    let mut lines = vec![
        format!(
            "Sells items at {} of their value.",
            rate(shop.sell_rate_bits)
        ),
        format!("Buys items at {} of their value.", rate(shop.buy_rate_bits)),
    ];
    if !shop.buys.is_empty() {
        lines.push(format!("Buys {}.", listed(&shop.buys)));
    }
    lines.push(match shop.buy_max_value {
        Some(most) => format!(
            "Buys items worth up to {}p.",
            crate::appraisal::insert_commas(i32::try_from(most).unwrap_or(i32::MAX))
        ),
        None => "Buys items with no limit on their value.".to_owned(),
    });
    lines.push(if shop.buys_magic {
        "Buys magic items.".to_owned()
    } else {
        "Doesn't buy magic items.".to_owned()
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weapons_vendor() -> pyreal_client_contract::view::ShopView {
        pyreal_client_contract::view::ShopView {
            sell_rate_bits: 1.4f32.to_bits(),
            buy_rate_bits: 1.0f32.to_bits(),
            buy_max_value: Some(1_000_000),
            buys: vec!["Weapons"],
            buys_magic: true,
            ..Default::default()
        }
    }

    #[test]
    fn the_terms_line_says_what_the_vendor_charges_and_pays() {
        let mut shop = weapons_vendor();
        assert_eq!(terms_line(&shop, false), "Sells at 140% of value");
        assert_eq!(
            terms_line(&shop, true),
            "Buys Weapons up to 1,000,000p at 100% of value"
        );
        shop.buys = vec!["Armor", "Clothing", "Jewelry"];
        shop.buy_max_value = None;
        assert_eq!(
            terms_line(&shop, true),
            "Buys Armor, Clothing and Jewelry at 100% of value"
        );
        shop.buys.clear();
        assert_eq!(terms_line(&shop, true), "Buys nothing at 100% of value");
    }

    #[test]
    fn the_terms_tip_names_the_rates_the_kinds_the_limit_and_magic() {
        let mut shop = weapons_vendor();
        assert_eq!(
            terms_tip(&shop),
            [
                "Sells items at 140% of their value.",
                "Buys items at 100% of their value.",
                "Buys Weapons.",
                "Buys items worth up to 1,000,000p.",
                "Buys magic items.",
            ]
        );
        shop.buys = vec!["Gems", "Jewelry"];
        shop.buy_max_value = None;
        shop.buys_magic = false;
        let tip = terms_tip(&shop);
        assert_eq!(tip[2], "Buys Gems and Jewelry.");
        assert_eq!(tip[3], "Buys items with no limit on their value.");
        assert_eq!(tip[4], "Doesn't buy magic items.");
    }

    fn coins(held: i32, name: Option<&str>) -> ShopCurrency {
        ShopCurrency {
            wcid: 23_400,
            name: name.map(str::to_owned),
            plural_name: "Ancient Mhoire Coins".into(),
            held,
        }
    }

    #[test]
    fn a_pyreal_shop_s_lines_count_pyreals() {
        assert_eq!(purse_line(1_033_306, None), "You have 1,033,306p");
        assert_eq!(
            item_cost_line(10, 1_033_306, 1, None),
            "costs 10p (you have 1,033,306p)"
        );
        assert_eq!(
            transaction_line("Buying", 2, 1_500, None),
            "Buying 2 items worth 1,500p"
        );
    }

    #[test]
    fn an_alternate_currency_shop_s_lines_name_its_currency() {
        let c = coins(12, Some("Ancient Mhoire Coin"));
        assert_eq!(
            purse_line(c.held, Some(&c)),
            "You have 12 Ancient Mhoire Coins"
        );
        assert_eq!(
            item_cost_line(10, c.held, 1, Some(&c)),
            "costs 10 Ancient Mhoire Coins (you have 12 Ancient Mhoire Coins)"
        );
        assert_eq!(
            transaction_line("Buying", 1, 1, Some(&c)),
            "Buying 1 item worth 1 Ancient Mhoire Coin"
        );
        assert_eq!(amount(1_500, Some(&c)), "1,500 Ancient Mhoire Coins");
    }

    #[test]
    fn one_of_a_currency_the_player_has_none_of_keeps_the_server_s_name() {
        let c = coins(0, None);
        assert_eq!(amount(1, Some(&c)), "1 Ancient Mhoire Coins");
        let unnamed = ShopCurrency {
            plural_name: String::new(),
            ..c
        };
        assert_eq!(amount(3, Some(&unnamed)), "3 of the shop's currency");
    }
}
