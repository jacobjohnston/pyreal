//! Which essence is summoned first for a monster, as RynthAi's `PetChoice.Order`. It goes by a
//! pick of its own (the Damage panel's, which Pyreal has no window for yet), else the element its Monsters
//! rule asks for, the Pet element setting, the rule for anything else, then the element the
//! weakness tables say it takes most from. With none of those the Items list's order stands. The
//! order is stable, so essences of the same fit keep the list's order.

use pyreal_plugin_api::combat::DamageType;

use super::{PetDevice, PetPick};
use crate::weakness::choose;

/// What the choice for one monster reads.
#[derive(Debug, Clone, Copy, Default)]
pub struct Choice<'a> {
    /// The pick kept for its kind, if any.
    pub pick: Option<&'a PetPick>,
    /// Its own Monsters rule's pet damage, else that rule's damage type.
    pub rule: Option<DamageType>,
    /// The Pet element setting.
    pub setting: Option<DamageType>,
    /// The pet damage of the rule for anything else.
    pub default: Option<DamageType>,
}

/// `devices` in the order they are tried for the monster, and why, in a phrase for the log.
#[must_use]
pub fn order(
    devices: &[PetDevice],
    choice: &Choice<'_>,
    share: &dyn Fn(DamageType) -> Option<f32>,
) -> (Vec<u32>, String) {
    let ids = |l: &[&PetDevice]| l.iter().map(|d| d.id).collect::<Vec<u32>>();
    let all: Vec<&PetDevice> = devices.iter().collect();
    let by = |e: DamageType| {
        let mut l = all.clone();
        l.sort_by_key(|d| d.element != Some(e));
        ids(&l)
    };
    match choice.pick {
        Some(PetPick::Essence(name)) => {
            if let Some(i) = all
                .iter()
                .position(|d| d.name.eq_ignore_ascii_case(name.trim()))
            {
                let mut l = all.clone();
                let picked = l.remove(i);
                l.insert(0, picked);
                return (ids(&l), format!("the {} is picked for it", picked.name));
            }
        }
        Some(PetPick::Element(e)) => {
            let fits = all.iter().any(|d| d.element == Some(*e));
            let why = if fits {
                format!("{} is picked for it", e.name())
            } else {
                format!(
                    "{} is picked for it, but no {} essence is carried, so the first listed goes",
                    e.name(),
                    e.name()
                )
            };
            return (by(*e), why);
        }
        None => {}
    }
    let mut have: Vec<DamageType> = Vec::new();
    for d in &all {
        if let Some(e) = d.element.filter(|e| !have.contains(e)) {
            have.push(e);
        }
    }
    let owned = |e: Option<DamageType>| e.filter(|e| have.contains(e));
    let mut note = String::new();
    let mut chosen: Option<(DamageType, String)> = None;
    if let Some(e) = owned(choice.rule) {
        chosen = Some((e, format!("its Monsters rule asks for {}", e.name())));
    }
    if chosen.is_none() {
        if let Some(e) = choice.setting {
            if have.contains(&e) {
                chosen = Some((e, format!("the Pet element setting asks for {}", e.name())));
            } else {
                note = format!(
                    "the Pet element setting asks for {} but no {} essence is carried, and ",
                    e.name(),
                    e.name()
                );
            }
        }
    }
    if chosen.is_none() {
        if let Some(e) = owned(choice.default) {
            chosen = Some((
                e,
                format!("the rule for anything else asks for {}", e.name()),
            ));
        }
    }
    if chosen.is_none() {
        if let Some(p) = choose::best_type(&have, share, &choose::fixed_order(false)) {
            chosen = Some((
                p.damage,
                format!(
                    "it takes the most from {}, {:.2} of a blow by the weakness tables",
                    p.damage.name(),
                    p.share
                ),
            ));
        }
    }
    match chosen {
        Some((e, why)) => (by(e), format!("{note}{why}")),
        None => (
            ids(&all),
            format!("{note}nothing is known of its weaknesses, so the Items order stands"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::PetKind;

    fn essence(id: u32, name: &str, e: DamageType) -> PetDevice {
        PetDevice {
            id,
            name: name.into(),
            charges: Some(10),
            kind: PetKind::Combat,
            element: Some(e),
            ..PetDevice::default()
        }
    }

    fn list() -> Vec<PetDevice> {
        vec![
            essence(1, "Fire K'nath Essence (50)", DamageType::Fire),
            essence(2, "Frost K'nath Essence (50)", DamageType::Cold),
            essence(3, "Acid K'nath Essence (50)", DamageType::Acid),
        ]
    }

    fn none(_: DamageType) -> Option<f32> {
        None
    }

    #[test]
    fn the_rule_comes_before_the_setting_the_default_and_the_weakness() {
        let weak = |t: DamageType| Some(if t == DamageType::Acid { 1.5 } else { 1.0 });
        let all = Choice {
            rule: Some(DamageType::Cold),
            setting: Some(DamageType::Fire),
            default: Some(DamageType::Acid),
            pick: None,
        };
        let (ids, why) = order(&list(), &all, &weak);
        assert_eq!(ids, vec![2, 1, 3]);
        assert_eq!(why, "its Monsters rule asks for Cold");

        let (ids, why) = order(&list(), &Choice { rule: None, ..all }, &weak);
        assert_eq!(ids[0], 1);
        assert_eq!(why, "the Pet element setting asks for Fire");

        let (ids, why) = order(
            &list(),
            &Choice {
                rule: None,
                setting: Some(DamageType::Nether),
                default: Some(DamageType::Cold),
                pick: None,
            },
            &weak,
        );
        assert_eq!(ids[0], 2);
        assert_eq!(
            why,
            "the Pet element setting asks for Nether but no Nether essence is carried, and \
             the rule for anything else asks for Cold"
        );

        let (ids, why) = order(&list(), &Choice::default(), &weak);
        assert_eq!(ids, vec![3, 1, 2]);
        assert!(why.starts_with("it takes the most from Acid"), "{why}");

        let (ids, why) = order(&list(), &Choice::default(), &none);
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(
            why,
            "nothing is known of its weaknesses, so the Items order stands"
        );
    }

    #[test]
    fn a_rule_for_an_element_none_deals_falls_through() {
        let c = Choice {
            rule: Some(DamageType::Lightning),
            ..Choice::default()
        };
        let (ids, _) = order(&list(), &c, &none);
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn a_pick_of_an_essence_or_an_element_goes_first() {
        let pick = PetPick::Essence("acid k'nath essence (50)".into());
        let c = Choice {
            pick: Some(&pick),
            rule: Some(DamageType::Cold),
            ..Choice::default()
        };
        let (ids, why) = order(&list(), &c, &none);
        assert_eq!(ids, vec![3, 1, 2]);
        assert_eq!(why, "the Acid K'nath Essence (50) is picked for it");

        let gone = PetPick::Essence("Lightning Essence".into());
        let c = Choice {
            pick: Some(&gone),
            rule: Some(DamageType::Cold),
            ..Choice::default()
        };
        assert_eq!(order(&list(), &c, &none).0[0], 2, "the pick is gone: Auto");

        let el = PetPick::Element(DamageType::Lightning);
        let c = Choice {
            pick: Some(&el),
            ..Choice::default()
        };
        let (ids, why) = order(&list(), &c, &none);
        assert_eq!(ids, vec![1, 2, 3]);
        assert!(why.contains("no Lightning essence is carried"), "{why}");
    }
}
