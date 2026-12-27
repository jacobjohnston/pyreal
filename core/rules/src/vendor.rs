//! Vendors: `VendorProfile`, the exact price formulas and the acceptability test.
//!
//! Three things matter for fidelity in the price formulas:
//!
//! 1. the stored `f32` rate is widened before multiplication; the arithmetic uses **`f64`**
//!    through `floor`/`ceil`, then truncates to an integer;
//! 2. the `± 0.1` fudge is applied **inside** the rounding, not outside;
//! 3. trade notes ignore the vendor's rate entirely — bought at face value, sold at **1.15×**.
//!
//! This module holds the two price formulas; the vendor profile, the shop and the window's
//! requests stay in `pyreal-client-model`.

use crate::weenie::item_type;
use pyreal_primitives::num::to_i32_f64;

/// Behavior: what the **vendor pays you**.
#[must_use]
pub fn buy_price(unit_value: i32, obj_type: u32, mut rate: f32, count: i32) -> i32 {
    if obj_type == item_type::PROMISSORY_NOTE {
        rate = 1.0;
    }
    // **f64, not f32, and the constant is a true `0.1`.** Retail loads the `f32` rate, then does
    // two *integer* multiplies straight into extended precision, with no f32 round-trip for
    // either operand -- then adds the `double` 0.1. The session runs with the FPU at 53-bit precision
    // (`D3DCREATE_FPU_PRESERVE`), so every intermediate is exactly an `f64` and `f64` reproduces the
    // chain step for step. Computing the product in `f32` rounds three times where the client
    // rounds at 53 bits, and `f64::from(0.1f32)` is 0.100000001490116..., not the `double` 0.1 the
    // client adds. Either mistake moves prices at the boundary.
    let product = f64::from(rate) * f64::from(unit_value) * f64::from(count);
    // The +0.1 fudge is inside the rounding.
    let p = to_i32_f64((product + 0.1).floor());
    if p == 0 {
        return 1;
    }
    if p < 0 {
        return -1;
    }
    p
}

/// Behavior: what **you pay the vendor**.
///
/// Note the asymmetry with [`buy_price`]: the zero-check is `p == 0 → 1` but the negative check is
/// `p < 1 → -1`, so a price of exactly 0 cannot reach the second arm. Transcribed as written.
#[must_use]
pub fn sell_price(unit_value: i32, obj_type: u32, mut rate: f32, count: i32) -> i32 {
    if obj_type == item_type::PROMISSORY_NOTE {
        rate = 1.15;
    }
    // f64 throughout, and a true `0.1` -- see [`buy_price`].
    let product = f64::from(rate) * f64::from(unit_value) * f64::from(count);
    let p = to_i32_f64((product - 0.1).ceil());
    if p == 0 {
        return 1;
    }
    if p < 1 {
        return -1;
    }
    p
}

/// What **you pay a vendor** that rounds each one up before counting them, as DreamWeave's do:
/// 100 of an item worth 3 at a rate of 1.2 cost 400, where [`sell_price`] says 360.
///
/// The server's product of rate and value is an `f32`, and one costs at least 1. A rate of 0 or
/// less is priced by [`sell_price`]: a vendor that sends one charges by its own rule.
#[must_use]
pub fn sell_price_per_unit(unit_value: i32, obj_type: u32, mut rate: f32, count: i32) -> i32 {
    if rate <= 0.0 {
        return sell_price(unit_value, obj_type, rate, count);
    }
    if obj_type == item_type::PROMISSORY_NOTE {
        rate = 1.15;
    }
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: the server multiplies in f32 too.
    let product = f64::from(rate * unit_value as f32);
    let unit = to_i32_f64((product - 0.1).ceil()).max(1);
    unit.saturating_mul(count.max(1))
}

/// What a trade note sells for, over its value, on a world whose notes know their issuer.
pub const EARLY_NOTE_SELL_RATE: f32 = 1.1;
/// What a vendor pays for a trade note it issued, over its value, on such a world.
pub const EARLY_NOTE_ISSUER_BUY_RATE: f32 = 1.0;
/// What a vendor pays for a trade note it did not issue, over its value, on such a world.
pub const EARLY_NOTE_FOREIGN_BUY_RATE: f32 = 0.8;

/// What `count` trade notes of `unit_value` cost on a world whose notes know their issuer. Both
/// the client's window and the server's charge are this number.
#[must_use]
pub fn early_note_sell_price(unit_value: i32, count: i32) -> i32 {
    sell_price(unit_value, 0, EARLY_NOTE_SELL_RATE, count)
}

/// What a vendor pays for `count` trade notes of `unit_value` on a world whose notes know their
/// issuer, whether or not it issued them.
#[must_use]
pub fn early_note_buy_price(unit_value: i32, count: i32, issued_here: bool) -> i32 {
    let rate = if issued_here {
        EARLY_NOTE_ISSUER_BUY_RATE
    } else {
        EARLY_NOTE_FOREIGN_BUY_RATE
    };
    buy_price(unit_value, 0, rate, count)
}

/// A row of a player's own storage says how many it holds in its name: `Eggnog (12 in vault)` is
/// `Eggnog` and 12. `None` for any other name.
#[must_use]
pub fn split_vault_count(name: &str) -> Option<(&str, i64)> {
    let (base, count) = name.strip_suffix(" in vault)")?.rsplit_once(" (")?;
    let count = count.replace(',', "").parse().ok()?;
    Some((base, count))
}

/// `base` named as a row that holds `count`, in the server's own words.
#[must_use]
pub fn with_vault_count(base: &str, count: i64) -> String {
    let digits = count.max(0).to_string();
    let mut grouped = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(d);
    }
    format!("{base} ({grouped} in vault)")
}

/// [`buy_price`] on a world whose trade notes do or do not cash anywhere. Without it only the
/// vendor that issued a note pays its face value. Nothing tells the client who issued one, so a
/// note is priced at what any vendor pays; its issuer pays more.
#[must_use]
pub fn buy_price_on_world(
    notes_cash_anywhere: bool,
    unit_value: i32,
    obj_type: u32,
    rate: f32,
    count: i32,
) -> i32 {
    if !notes_cash_anywhere && obj_type == item_type::PROMISSORY_NOTE {
        return early_note_buy_price(unit_value, count, false);
    }
    buy_price(unit_value, obj_type, rate, count)
}

/// [`sell_price`] on a world whose trade notes do or do not cash anywhere.
#[must_use]
pub fn sell_price_on_world(
    notes_cash_anywhere: bool,
    unit_value: i32,
    obj_type: u32,
    rate: f32,
    count: i32,
) -> i32 {
    if !notes_cash_anywhere && obj_type == item_type::PROMISSORY_NOTE {
        return early_note_sell_price(unit_value, count);
    }
    sell_price(unit_value, obj_type, rate, count)
}

/// [`sell_price_on_world`], with each one rounded up before counting where `per_unit` says the
/// vendor does ([`sell_price_per_unit`]).
#[must_use]
pub fn sell_price_rounded(
    per_unit: bool,
    notes_cash_anywhere: bool,
    unit_value: i32,
    obj_type: u32,
    rate: f32,
    count: i32,
) -> i32 {
    if per_unit && (notes_cash_anywhere || obj_type != item_type::PROMISSORY_NOTE) {
        return sell_price_per_unit(unit_value, obj_type, rate, count);
    }
    sell_price_on_world(notes_cash_anywhere, unit_value, obj_type, rate, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vendor that rounds each one up charges more for a stack whose unit price has a fraction,
    /// and the same where it has none. The stack rule is unchanged.
    #[test]
    fn a_stack_priced_per_unit_rounds_each_one_up_before_counting() {
        let note = item_type::PROMISSORY_NOTE;
        // 1.2 x 3 = 3.6: one costs 4, so 100 cost 400 and not ceil(360 - 0.1).
        assert_eq!(sell_price(3, 0, 1.2, 100), 360);
        assert_eq!(sell_price_per_unit(3, 0, 1.2, 100), 400);
        assert_eq!(sell_price_per_unit(3, 0, 1.2, 1), 4);
        // 1.25 x 1 = 1.25: one costs 2.
        assert_eq!(sell_price_per_unit(1, 0, 1.25, 1000), 2000);
        // A whole unit price is the same by either rule.
        assert_eq!(
            sell_price_per_unit(100, 0, 1.5, 7),
            sell_price(100, 0, 1.5, 7)
        );
        // An item with no value costs 1 each, and a note is 1.15 times its value each.
        assert_eq!(sell_price_per_unit(0, 0, 1.4, 25), 25);
        assert_eq!(sell_price_per_unit(1000, note, 9.0, 3), 3450);
        assert_eq!(sell_price_per_unit(5, note, 9.0, 10), 60);
        // A rate of 0 keeps the stack rule, and a huge stack stops at the top.
        assert_eq!(
            sell_price_per_unit(50, 0, 0.0, 10),
            sell_price(50, 0, 0.0, 10)
        );
        assert_eq!(sell_price_per_unit(i32::MAX, 0, 2.0, i32::MAX), i32::MAX);
        // The caller chooses the rule; a world whose notes know their issuer keeps its own.
        assert_eq!(sell_price_rounded(true, true, 3, 0, 1.2, 100), 400);
        assert_eq!(sell_price_rounded(false, true, 3, 0, 1.2, 100), 360);
        assert_eq!(sell_price_rounded(true, false, 1000, note, 1.5, 1), 1100);
    }

    /// A world whose notes know their issuer sells one at 1.1 times its value and pays 0.8 for it;
    /// a later world's notes are 1.15 and face value, whatever the vendor's rates.
    #[test]
    fn trade_notes_price_by_the_worlds_rule() {
        let note = item_type::PROMISSORY_NOTE;
        assert_eq!(sell_price_on_world(true, 1000, note, 1.5, 1), 1150);
        assert_eq!(buy_price_on_world(true, 1000, note, 0.5, 1), 1000);
        assert_eq!(sell_price_on_world(false, 1000, note, 1.5, 1), 1100);
        assert_eq!(buy_price_on_world(false, 1000, note, 0.5, 1), 800);
        // Anything else is priced at the vendor's rates on either world.
        for cash_anywhere in [true, false] {
            assert_eq!(sell_price_on_world(cash_anywhere, 1000, 0, 1.5, 1), 1500);
            assert_eq!(buy_price_on_world(cash_anywhere, 1000, 0, 0.5, 1), 500);
        }
    }

    /// The price chain is **f64**, and the fudge constant is a true `0.1`.
    ///
    /// Oracle: the client's form — the `f32` rate, two integer multiplies
    /// (no f32 round-trip), plus the `double` 0.1, `floor`, truncate — with the
    /// FPU at 53-bit precision for the whole session, so every intermediate is an `f64`.
    ///
    /// This case is why it matters rather than being a purist point. A vendor whose buy rate is
    /// `0.9` (which is `0.899999976158…` as an `f32`) buying an item worth 81:
    ///
    /// * f64: `0.899999976158… × 81 = 72.8999980688…`, `+ 0.1 → 72.9999980688…`, floor **72**
    /// * f32: the product rounds to `72.9000015…`, and `f64::from(0.1f32)` adds
    ///   `0.100000001490…`, giving `73.0000030…`, floor **73**
    ///
    /// One pyreal, on an ordinary sale, from two rounding slips that cancel in most cases and not
    /// in this one. Both slips were once present here.
    #[test]
    fn the_price_chain_is_f64_and_the_fudge_is_a_true_tenth() {
        let rate = 0.9f32;
        assert_eq!(
            buy_price(81, 0, rate, 1),
            72,
            "an f32 product rounds this up to 73"
        );
        assert_eq!(buy_price(91, 0, rate, 1), 81);
        assert_eq!(buy_price(1141, 0, rate, 1), 1026);

        // The fudge is inside the rounding, so an exact integer price is unmoved by it.
        assert_eq!(buy_price(100, 0, 1.0, 1), 100);
        assert_eq!(sell_price(100, 0, 1.0, 1), 100);
    }

    /// Evaluate both price formulas with the adjustment inside the rounding.
    /// The widened rate and all arithmetic intermediates use `f64`.
    #[test]
    fn the_two_price_formulas_round_the_way_the_client_does() {
        // 0.5 * 100 * 1 = 50.0; floor(50.1) = 50.
        assert_eq!(buy_price(100, item_type::MISC, 0.5, 1), 50);
        // 1.5 * 100 * 1 = 150.0; ceil(149.9) = 150.
        assert_eq!(sell_price(100, item_type::MISC, 1.5, 1), 150);

        // The fudge is what decides the boundary: 0.5 * 1 = 0.5; floor(0.6) = 0.
        assert_eq!(
            buy_price(1, item_type::MISC, 0.5, 1),
            1,
            "a zero price becomes 1"
        );
        // 0.5 * 3 = 1.5; floor(1.6) = 1.
        assert_eq!(buy_price(3, item_type::MISC, 0.5, 1), 1);
        // 1.5 * 1 = 1.5; ceil(1.4) = 2.
        assert_eq!(sell_price(1, item_type::MISC, 1.5, 1), 2);

        // A negative rate: buy floors below zero and clamps to -1.
        assert_eq!(buy_price(100, item_type::MISC, -1.0, 1), -1);
        assert_eq!(sell_price(100, item_type::MISC, -1.0, 1), -1);
    }

    #[test]
    fn a_vault_row_s_count_is_read_from_its_name_and_written_back() {
        for (name, base, count) in [
            ("Eggnog (1 in vault)", "Eggnog", 1),
            ("Prismatic Taper (8,993 in vault)", "Prismatic Taper", 8_993),
            (
                "Salvage (73) (1,000,000 in vault)",
                "Salvage (73)",
                1_000_000,
            ),
        ] {
            assert_eq!(split_vault_count(name), Some((base, count)));
            assert_eq!(with_vault_count(base, count), name);
        }
        for name in ["Eggnog", "Salvage (73)", "Eggnog (many in vault)"] {
            assert_eq!(split_vault_count(name), None);
        }
    }

    /// Trade notes ignore the vendor's rate entirely.
    #[test]
    fn trade_notes_ignore_the_vendors_rate() {
        // Whatever the rate, a note is bought at face value and sold at 1.15x.
        assert_eq!(buy_price(1000, item_type::PROMISSORY_NOTE, 0.1, 1), 1000);
        assert_eq!(buy_price(1000, item_type::PROMISSORY_NOTE, 9.0, 1), 1000);
        // ceil(1.15 * 1000 - 0.1) = ceil(1149.9) = 1150.
        assert_eq!(sell_price(1000, item_type::PROMISSORY_NOTE, 0.1, 1), 1150);
    }
}
