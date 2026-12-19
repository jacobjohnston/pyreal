//! The names, hints and .af keywords the Meta panel shares, RynthCore's `MetaVocabulary`. They
//! mirror RynthSuite's `MetaSchema`, in RynthAi's order of conditions and actions.

use std::cmp::Ordering;

use super::dto::MetaRuleDto;
use super::same_ignoring_case;

/// The names, hints and keywords of RynthAi's conditions and actions.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MetaVocabulary;

impl MetaVocabulary {
    pub(crate) const CONDITION_NAMES: [&'static str; 36] = [
        "Never",
        "Always",
        "All",
        "Any",
        "Chat Message",
        "Pack Slots <=",
        "Seconds in State >=",
        "Character Death",
        "Any Vendor Open",
        "Vendor Closed",
        "Inventory Item Count <=",
        "Inventory Item Count >=",
        "Monster Name Count Within Dist",
        "Monster Priority Count Within Dist",
        "Need To Buff",
        "No Monsters Within Dist",
        "Landblock ==",
        "Landcell ==",
        "Portalspace Entered",
        "Portalspace Exited",
        "Not",
        "Seconds in State (P) >=",
        "Time Left On Spell >=",
        "Time Left On Spell <=",
        "Burden % >=",
        "Dist Any Route PT >=",
        "Expression",
        "Chat Message Capture",
        "Navroute Empty",
        "Main Health <=",
        "Main Health % >=",
        "Main Mana <=",
        "Main Mana % >=",
        "Main Stam <=",
        "Vitae % >=",
        // RynthAi only.
        "No Kills Within Minutes",
    ];

    pub(crate) const CONDITION_HINTS: [&'static str; 36] = [
        "",
        "",
        "(sub-conditions)",
        "(sub-conditions)",
        "Regex pattern",
        "Min slots such as 5",
        "Seconds such as 10",
        "",
        "",
        "",
        "name,count such as Mana Stone,5",
        "name,count such as Mana Stone,5",
        "name regex,distance,count",
        "count,distance such as 1,20",
        "",
        "Distance such as 20",
        "Hex such as A9B40000",
        "Hex such as A9B40000",
        "",
        "",
        "(sub-conditions)",
        "Seconds such as 10",
        "spellId,seconds such as 2293,30",
        "spellId,seconds such as 2293,30",
        "Percentage such as 250",
        "Distance such as 10",
        "Expression",
        "Regex pattern",
        "",
        "",
        "",
        "",
        "",
        "",
        "Vitae % such as 5",
        "Minutes without a kill such as 5 or 2.5",
    ];

    pub(crate) const ACTION_NAMES: [&'static str; 16] = [
        "None",
        "Chat Command",
        "Set Meta State",
        "Embedded Nav Route",
        "All",
        "Call Meta State",
        "Return From Call",
        "Expression Action",
        "Chat Expression",
        "Set Watchdog",
        "Clear Watchdog",
        "Get RA Option",
        "Set RA Option",
        "Create View",
        "Destroy View",
        "Destroy All Views",
    ];

    pub(crate) const ACTION_HINTS: [&'static str; 16] = [
        "",
        "e.g. /say hello",
        "State name",
        "Route name",
        "(sub-actions)",
        "State name",
        "",
        "Expression",
        "Expression",
        "state;meters;seconds such as Default;10;60",
        "",
        "Option name",
        "OptionName;Value",
        "",
        "",
        "",
    ];

    /// The .af file's structural keywords, each written with a colon after it.
    pub(crate) const STRUCT_KEYWORDS: [&'static str; 4] = ["STATE", "IF", "DO", "NAV"];

    /// The conditions as the .af file writes them, in RynthAi's order.
    pub(crate) const CONDITION_KEYWORDS: [&'static str; 36] = [
        "Never",
        "Always",
        "All",
        "Any",
        "ChatMatch",
        "MainSlotsLE",
        "SecsInStateGE",
        "Death",
        "VendorOpen",
        "VendorClosed",
        "ItemCountLE",
        "ItemCountGE",
        "MobsInDist_Name",
        "MobsInDist_Priority",
        "NeedToBuff",
        "NoMobsInDist",
        "BlockE",
        "CellE",
        "IntoPortal",
        "ExitPortal",
        "Not",
        "PSecsInStateGE",
        "SecsOnSpellGE",
        "SecsOnSpellLE",
        "BuPercentGE",
        "DistToRteGE",
        "Expr",
        "ChatCapture",
        "NavEmpty",
        "MainHealthLE",
        "MainHealthPHE",
        "MainManaLE",
        "MainManaPHE",
        "MainStamLE",
        "VitaePHE",
        "NoKillsInMins",
    ];

    /// The actions as the .af file writes them, in RynthAi's order.
    pub(crate) const ACTION_KEYWORDS: [&'static str; 16] = [
        "None",
        "Chat",
        "SetState",
        "EmbedNav",
        "DoAll",
        "CallState",
        "Return",
        "DoExpr",
        "ChatExpr",
        "SetWatchdog",
        "ClearWatchdog",
        "GetOpt",
        "SetOpt",
        "CreateView",
        "DestroyView",
        "DestroyAllViews",
    ];

    /// Sub-conditions nest this deep, a Not, All or Any under another.
    pub(crate) const MAX_SUB_CONDITION_DEPTH: usize = 4;

    /// The Embedded Nav Route that is RynthAi's dungeon patrol when the meta and NavProfiles have no
    /// route of that name.
    pub(crate) const PATROL_ROUTE: &'static str = "Patrol";

    /// All, Any and Not hold sub-conditions.
    #[must_use]
    pub(crate) fn is_composite_condition(idx: i32) -> bool {
        matches!(idx, 2 | 3 | 20)
    }

    /// All, the Do All, holds sub-actions.
    #[must_use]
    pub(crate) fn is_all_action(idx: i32) -> bool {
        idx == 4
    }

    #[must_use]
    pub(crate) fn condition_name(idx: i32) -> String {
        usize::try_from(idx)
            .ok()
            .and_then(|i| Self::CONDITION_NAMES.get(i))
            .map_or_else(|| format!("Cond({idx})"), |n| (*n).to_owned())
    }

    #[must_use]
    pub(crate) fn action_name(idx: i32) -> String {
        usize::try_from(idx)
            .ok()
            .and_then(|i| Self::ACTION_NAMES.get(i))
            .map_or_else(|| format!("Act({idx})"), |n| (*n).to_owned())
    }

    #[must_use]
    pub(crate) fn condition_hint(idx: i32) -> &'static str {
        usize::try_from(idx)
            .ok()
            .and_then(|i| Self::CONDITION_HINTS.get(i))
            .copied()
            .unwrap_or("")
    }

    #[must_use]
    pub(crate) fn action_hint(idx: i32) -> &'static str {
        usize::try_from(idx)
            .ok()
            .and_then(|i| Self::ACTION_HINTS.get(i))
            .copied()
            .unwrap_or("")
    }

    /// One condition as text with its nested ones, such as "Not No Monsters Within Dist: 5" or
    /// "Any(Chat Message: …, Navroute Empty)". Call it with a depth of 0.
    #[must_use]
    pub(crate) fn cond_text(c: &MetaRuleDto, depth: usize) -> String {
        let name = Self::condition_name(c.condition);
        if Self::is_composite_condition(c.condition)
            && !c.children.is_empty()
            && depth < Self::MAX_SUB_CONDITION_DEPTH
        {
            if c.condition == 20 {
                return format!("Not {}", Self::cond_text(&c.children[0], depth + 1));
            }
            let parts: Vec<String> = c
                .children
                .iter()
                .map(|k| Self::cond_text(k, depth + 1))
                .collect();
            return format!("{name}({})", parts.join(", "));
        }
        if c.condition_data.is_empty() {
            name
        } else {
            format!("{name}: {}", c.condition_data)
        }
    }

    #[must_use]
    pub(crate) fn act_text(a: &MetaRuleDto) -> String {
        let name = Self::action_name(a.action);
        if a.action_data.is_empty() {
            name
        } else {
            format!("{name}: {}", a.action_data)
        }
    }

    /// A rule row's condition column. An All, Any or Not shows its first part and how many more.
    #[must_use]
    pub(crate) fn row_condition_text(rule: &MetaRuleDto) -> String {
        let name = Self::condition_name(rule.condition);
        if Self::is_composite_condition(rule.condition) && !rule.children.is_empty() {
            let first = Self::cond_text(&rule.children[0], 0);
            return if rule.children.len() > 1 {
                format!("{name}: {first}  (+{})", rule.children.len() - 1)
            } else {
                format!("{name}: {first}")
            };
        }
        if rule.condition_data.is_empty() {
            name
        } else {
            format!("{name}: {}", rule.condition_data)
        }
    }

    /// A rule row's action column. A Do All shows its first step and how many more.
    #[must_use]
    pub(crate) fn row_action_text(rule: &MetaRuleDto) -> String {
        let name = Self::action_name(rule.action);
        if Self::is_all_action(rule.action) && !rule.action_children.is_empty() {
            let first = Self::act_text(&rule.action_children[0]);
            return if rule.action_children.len() > 1 {
                format!("{name}: {first}  (+{})", rule.action_children.len() - 1)
            } else {
                format!("{name}: {first}")
            };
        }
        if rule.action_data.is_empty() {
            name
        } else {
            format!("{name}: {}", rule.action_data)
        }
    }

    /// The state picker's list. It is the meta's states, with Default put first when it is missing.
    #[must_use]
    pub(crate) fn state_picks(states: &[String]) -> Vec<String> {
        let mut picks = states.to_vec();
        if !picks.iter().any(|s| s == "Default") {
            picks.insert(0, "Default".to_owned());
        }
        picks
    }

    /// Whether the meta or NavProfiles has a route called `name`, in any case.
    #[must_use]
    pub(crate) fn has_route(
        nav_files: &[String],
        embedded_nav_keys: &[String],
        name: &str,
    ) -> bool {
        nav_files
            .iter()
            .chain(embedded_nav_keys)
            .any(|n| same_ignoring_case(n, name))
    }

    /// The Embedded Nav Route picker's labels and the values a rule stores. Patrol comes first
    /// unless a route has that name, then the nav files, then the meta's own routes as "\[emb\] key".
    #[must_use]
    pub(crate) fn route_picks(
        nav_files: &[String],
        embedded_nav_keys: &[String],
    ) -> (Vec<String>, Vec<String>) {
        let mut labels = Vec::new();
        let mut values: Vec<String> = Vec::new();
        if !Self::has_route(nav_files, embedded_nav_keys, Self::PATROL_ROUTE) {
            labels.push(format!(
                "{}  (dungeon patrol, no nav file)",
                Self::PATROL_ROUTE
            ));
            values.push(Self::PATROL_ROUTE.to_owned());
        }
        for n in nav_files {
            if n == "None" {
                continue;
            }
            labels.push(n.clone());
            values.push(n.clone());
        }
        for k in embedded_nav_keys {
            if values.contains(k) {
                continue;
            }
            labels.push(format!("[emb] {k}"));
            values.push(k.clone());
        }
        (labels, values)
    }

    /// The route names the Source view completes, Patrol and the nav files and the meta's own
    /// routes, each once.
    #[must_use]
    pub(crate) fn completion_navs(
        nav_files: &[String],
        embedded_nav_keys: &[String],
    ) -> Vec<String> {
        let mut combined = Vec::with_capacity(nav_files.len() + embedded_nav_keys.len() + 1);
        if !Self::has_route(nav_files, embedded_nav_keys, Self::PATROL_ROUTE) {
            combined.push(Self::PATROL_ROUTE.to_owned());
        }
        combined.extend(nav_files.iter().cloned());
        for n in embedded_nav_keys {
            if !combined.contains(n) {
                combined.push(n.clone());
            }
        }
        combined
    }

    /// The rules grouped by state, the states sorted by name and each group's rules in list order.
    /// That is the order RynthAi's move up and move down swap rules in.
    #[must_use]
    pub(crate) fn group_by_state(rules: &[MetaRuleDto]) -> Vec<(String, Vec<usize>)> {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, r) in rules.iter().enumerate() {
            match groups.iter_mut().find(|(s, _)| *s == r.state) {
                Some((_, list)) => list.push(i),
                None => groups.push((r.state.clone(), vec![i])),
            }
        }
        groups.sort_by(|a, b| culture_order(&a.0, &b.0));
        groups
    }

    /// The rule that move up (a direction of -1) or move down (+1) swaps `index` with. It is the
    /// next rule of the same state that way, or none at the end of the state's rules.
    #[must_use]
    pub(crate) fn swap_partner(
        rules: &[MetaRuleDto],
        index: usize,
        direction: isize,
    ) -> Option<usize> {
        let state = &rules.get(index)?.state;
        let mut j = index.checked_add_signed(direction)?;
        while j < rules.len() {
            if rules[j].state == *state {
                return Some(j);
            }
            j = j.checked_add_signed(direction)?;
        }
        None
    }
}

/// Names in about the order .NET's current-culture comparison gives in English. Case is set aside
/// first, then a lower-case letter comes before its capital, and the rest falls back to the
/// characters' order.
fn culture_order(a: &str, b: &str) -> Ordering {
    let lower = |s: &str| -> Vec<char> {
        s.chars()
            .map(|c| {
                let mut l = c.to_lowercase();
                match (l.next(), l.next()) {
                    (Some(x), None) => x,
                    _ => c,
                }
            })
            .collect()
    };
    lower(a)
        .cmp(&lower(b))
        .then_with(|| {
            for (x, y) in a.chars().zip(b.chars()) {
                if x != y {
                    return if x.is_lowercase() && y.is_uppercase() {
                        Ordering::Less
                    } else if x.is_uppercase() && y.is_lowercase() {
                        Ordering::Greater
                    } else {
                        x.cmp(&y)
                    };
                }
            }
            Ordering::Equal
        })
        .then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(state: &str, condition: i32, data: &str) -> MetaRuleDto {
        MetaRuleDto {
            state: state.to_owned(),
            condition,
            condition_data: data.to_owned(),
            ..MetaRuleDto::default()
        }
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_lists_follow_rynthai_order() {
        assert_eq!(MetaVocabulary::condition_name(5), "Pack Slots <=");
        assert_eq!(
            MetaVocabulary::condition_name(35),
            "No Kills Within Minutes"
        );
        assert_eq!(MetaVocabulary::condition_name(36), "Cond(36)");
        assert_eq!(MetaVocabulary::condition_name(-1), "Cond(-1)");
        assert_eq!(MetaVocabulary::action_name(9), "Set Watchdog");
        assert_eq!(MetaVocabulary::action_name(16), "Act(16)");
        assert_eq!(MetaVocabulary::CONDITION_KEYWORDS[12], "MobsInDist_Name");
        assert_eq!(MetaVocabulary::ACTION_KEYWORDS[11], "GetOpt");
        assert_eq!(
            MetaVocabulary::condition_hint(13),
            "count,distance such as 1,20"
        );
        assert_eq!(MetaVocabulary::action_hint(99), "");
    }

    #[test]
    fn a_composite_reads_its_parts_and_a_row_counts_the_rest() {
        let mut any = rule("Default", 3, "");
        any.children.push(rule("Default", 4, "hello"));
        any.children.push(rule("Default", 28, ""));
        assert_eq!(
            MetaVocabulary::cond_text(&any, 0),
            "Any(Chat Message: hello, Navroute Empty)"
        );
        assert_eq!(
            MetaVocabulary::row_condition_text(&any),
            "Any: Chat Message: hello  (+1)"
        );
        let mut not = rule("Default", 20, "");
        not.children.push(rule("Default", 15, "5"));
        assert_eq!(
            MetaVocabulary::cond_text(&not, 0),
            "Not No Monsters Within Dist: 5"
        );
        let mut all = rule("Default", 0, "");
        all.action = 4;
        all.action_children.push(MetaRuleDto {
            action: 1,
            action_data: "/say hi".to_owned(),
            ..MetaRuleDto::default()
        });
        assert_eq!(
            MetaVocabulary::row_action_text(&all),
            "All: Chat Command: /say hi"
        );
    }

    #[test]
    fn the_route_picker_puts_patrol_first_unless_a_route_has_its_name() {
        let navs = strings(&["None", "Loop"]);
        let emb = strings(&["Loop", "Inner"]);
        let (labels, values) = MetaVocabulary::route_picks(&navs, &emb);
        assert_eq!(
            labels,
            strings(&[
                "Patrol  (dungeon patrol, no nav file)",
                "Loop",
                "[emb] Inner"
            ])
        );
        assert_eq!(values, strings(&["Patrol", "Loop", "Inner"]));
        let (_, values) = MetaVocabulary::route_picks(&strings(&["patrol"]), &[]);
        assert_eq!(values, strings(&["patrol"]));
        assert_eq!(
            MetaVocabulary::completion_navs(&navs, &emb),
            strings(&["Patrol", "None", "Loop", "Inner"])
        );
    }

    #[test]
    fn the_state_picker_adds_default_when_it_is_missing() {
        assert_eq!(
            MetaVocabulary::state_picks(&strings(&["Hunt"])),
            strings(&["Default", "Hunt"])
        );
        assert_eq!(
            MetaVocabulary::state_picks(&strings(&["Hunt", "Default"])),
            strings(&["Hunt", "Default"])
        );
    }

    #[test]
    fn rules_group_by_state_and_swap_within_it() {
        let rules = vec![
            rule("Sell", 1, ""),
            rule("Hunt", 1, ""),
            rule("Sell", 0, ""),
            rule("hunt", 1, ""),
        ];
        let groups = MetaVocabulary::group_by_state(&rules);
        let names: Vec<&str> = groups.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(names, ["hunt", "Hunt", "Sell"]);
        assert_eq!(groups[2].1, [0, 2]);
        assert_eq!(MetaVocabulary::swap_partner(&rules, 0, 1), Some(2));
        assert_eq!(MetaVocabulary::swap_partner(&rules, 2, -1), Some(0));
        assert_eq!(MetaVocabulary::swap_partner(&rules, 0, -1), None);
        assert_eq!(MetaVocabulary::swap_partner(&rules, 1, 1), None);
        assert_eq!(MetaVocabulary::swap_partner(&rules, 9, 1), None);
    }
}
