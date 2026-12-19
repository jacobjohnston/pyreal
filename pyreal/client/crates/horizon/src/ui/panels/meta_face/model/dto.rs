//! One meta rule as the Meta panel sees it, RynthCore's `MetaRuleDto`. The condition and action are
//! RynthAi's enum numbers, and an All, Any or Not keeps its parts in `children` while a Do All keeps
//! its steps in `action_children`.

pub(crate) use crate::ui::panels::automation::metas::MetaRuleDto;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_rule_is_in_default_turned_on_and_never_fired() {
        let r = MetaRuleDto::default();
        assert_eq!(r.state, "Default");
        assert!(r.enabled);
        assert_eq!(r.last_fired_ms, 99999);
        assert_eq!((r.condition, r.action), (0, 0));
        assert!(r.name.is_empty() && r.children.is_empty() && r.action_children.is_empty());
    }

    #[test]
    fn a_clone_copies_the_parts_and_steps_deeply() {
        let mut r = MetaRuleDto {
            condition: 2,
            ..MetaRuleDto::default()
        };
        r.children.push(MetaRuleDto {
            condition: 5,
            condition_data: "3".to_owned(),
            ..MetaRuleDto::default()
        });
        let mut c = r.clone();
        c.children[0].condition_data = "4".to_owned();
        assert_eq!(r.children[0].condition_data, "3");
    }
}
