use super::*;
#[test]
fn fractional_vitae_uses_variant_rounding_without_narrowing() {
    for (m, classic, modern) in [
        (1.0, 0, 0),
        (0.999, 1, 0),
        (0.986, 1, 1),
        (0.984, 2, 2),
        (0.995, 1, 0),
        (0.985, 1, 1),
    ] {
        let d = VitaeDisplay {
            multiplier: m,
            cp_pool: 12,
            threshold: 10,
        };
        assert_eq!(
            vitae_content(d, DisplayVariant::Classic),
            VitaeContent {
                penalty: classic,
                experience: -2
            }
        );
        assert_eq!(vitae_content(d, DisplayVariant::Modern).penalty, modern);
    }
    for (m, expected) in [
        (f32::from_bits(0.985f32.to_bits() - 1), 2),
        (f32::from_bits(0.985f32.to_bits() + 1), 1),
    ] {
        let d = VitaeDisplay {
            multiplier: m,
            cp_pool: 0,
            threshold: 1,
        };
        for v in [DisplayVariant::Classic, DisplayVariant::Modern] {
            assert_eq!(vitae_content(d, v).penalty, expected);
        }
    }
    assert!(VitaeContent {
        penalty: 1,
        experience: 1
    }
    .classic_text()
    .ends_with("1 more experience point.\n"));
    assert!(VitaeContent {
        penalty: 1,
        experience: -2
    }
    .classic_text()
    .ends_with("-2 more experience points.\n"));
}
#[test]
fn the_classic_meter_ratio_is_clamped_to_one() {
    assert_eq!(classic_meter_ratio(2, 1), 1.0);
}

/// Formulas name the attributes as the game shows them; a skill no attribute adds to has none.
#[test]
fn a_skill_formula_names_its_attributes_and_divisor() {
    use pyreal_client_contract::SkillBaseFormula;
    let f = |attr1, mult1, attr2, mult2, add, divisor| SkillBaseFormula {
        attr1,
        attr2,
        mult1,
        mult2,
        add,
        divisor,
    };
    for (formula, words) in [
        (f(1, 1, 4, 1, 0, 3), Some("(Strength + Coordination) / 3")),
        (f(6, 1, 5, 1, 0, 7), Some("(Self + Focus) / 7")),
        (
            f(4, 1, 4, 1, 0, 3),
            Some("(Coordination + Coordination) / 3"),
        ),
        (f(5, 1, 0, 0, 0, 3), Some("Focus / 3")),
        (f(3, 1, 0, 0, 0, 1), Some("Quickness")),
        (f(2, 2, 0, 0, 0, 1), Some("2 times Endurance")),
        (f(2, 2, 0, 0, 0, 4), Some("(2 times Endurance) / 4")),
        (f(5, 1, 0, 0, 10, 2), Some("(Focus + 10) / 2")),
        (f(5, 0, 0, 0, 0, 1), None),
        (f(0, 1, 0, 1, 0, 1), None),
        (f(1, 1, 4, 1, 0, 0), None),
    ] {
        assert_eq!(skill_formula(&formula).as_deref(), words, "{formula:?}");
    }
}
