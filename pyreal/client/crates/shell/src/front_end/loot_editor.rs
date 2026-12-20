//! The Loot Editor window's requests carried to the automation engine, and its answers and tests
//! carried back: a profile as the window holds it ([`LootDoc`]) and as the engine reads and writes
//! it ([`Utl`]) are the same lines, so either turns into the other and back unchanged.

use pyreal_horizon::runtime::HorizonFrontEnd;
use pyreal_horizon::ui::panels::loot_editor::{
    FocusLine, LootBlock, LootDoc, LootEditAnswer, LootEditRequest, LootReq, LootRule,
    LootTestView, TestedLine, Verdict,
};
use pyreal_plugin_host::automation::files::utl::{Block, Rule, Utl};
use pyreal_plugin_host::automation::loot_edit::{LootEdit, LootEdited, LootTested};
use pyreal_plugin_host::loot::Decided;
use pyreal_plugin_host::PluginHost;

/// A profile as the window holds it.
#[must_use]
pub fn doc_of(u: &Utl) -> LootDoc {
    let hours = pyreal_plugin_host::automation::files::utl::per_day_hours(u);
    LootDoc {
        version: u.version,
        rules: u
            .rules
            .iter()
            .zip(hours)
            .map(|(r, h)| LootRule {
                per_day: h,
                ..rule_of(r)
            })
            .collect(),
        // Keep # per day's block is the rules' own and is written again from them.
        blocks: u
            .blocks
            .iter()
            .filter(|b| b.name != pyreal_plugin_host::automation::files::utl::PER_DAY_BLOCK)
            .map(|b| LootBlock {
                name: b.name.clone(),
                lines: b.lines.clone(),
            })
            .collect(),
    }
}

fn rule_of(r: &Rule) -> LootRule {
    let at = |n: usize| r.head.get(n).copied().unwrap_or(0);
    LootRule {
        name: r.name.clone(),
        expr: r.expr.clone(),
        priority: at(0),
        action: at(1),
        keep_count: r.keep_count,
        per_day: None,
        reqs: r
            .reqs
            .iter()
            .enumerate()
            .map(|(n, lines)| LootReq {
                ty: at(n + 2),
                lines: lines.clone(),
            })
            .collect(),
    }
}

/// A profile as the engine writes it.
#[must_use]
pub fn utl_of(d: &LootDoc) -> Utl {
    let rules: Vec<Rule> = d
        .rules
        .iter()
        .map(|r| Rule {
            name: r.name.clone(),
            expr: r.expr.clone(),
            head: [r.priority, r.action]
                .into_iter()
                .chain(r.reqs.iter().map(|q| q.ty))
                .collect(),
            keep_count: r.keep_count,
            reqs: r.reqs.iter().map(|q| q.lines.clone()).collect(),
        })
        .collect();
    let hours: Vec<Option<u32>> = d.rules.iter().map(|r| r.per_day).collect();
    let mut blocks: Vec<Block> = d
        .blocks
        .iter()
        .map(|b| Block {
            name: b.name.clone(),
            lines: b.lines.clone(),
        })
        .collect();
    // After every other block, as RynthAi writes it.
    blocks.extend(pyreal_plugin_host::automation::files::utl::per_day_block(
        &rules, &hours,
    ));
    Utl {
        version: d.version,
        rules,
        blocks,
    }
}

fn edit_of(r: LootEditRequest) -> LootEdit {
    match r {
        LootEditRequest::Open(n) => LootEdit::Open(n),
        LootEditRequest::Save { name, doc, force } => LootEdit::Save {
            name,
            utl: utl_of(&doc),
            force,
        },
        LootEditRequest::SaveAs { name, doc, replace } => LootEdit::SaveAs {
            name,
            utl: utl_of(&doc),
            replace,
        },
        LootEditRequest::New(n) => LootEdit::New(n),
        LootEditRequest::Rename { from, to } => LootEdit::Rename { from, to },
        LootEditRequest::Delete(n) => LootEdit::Delete(n),
        LootEditRequest::Test { doc, focus } => LootEdit::Test {
            utl: utl_of(&doc),
            focus,
        },
    }
}

#[must_use]
pub fn answer_of(e: LootEdited) -> LootEditAnswer {
    LootEditAnswer {
        file: e.file.map(|f| (f.name, doc_of(&f.utl))),
        said: e.said,
        failed: e.failed,
        conflict: e.conflict,
        exists: e.exists,
        gone: e.gone,
    }
}

const fn verdict_of(d: Decided) -> Verdict {
    match d {
        Decided::Appraise => Verdict::Appraise,
        Decided::Rule(n) => Verdict::Rule(n),
        Decided::Nothing => Verdict::Nothing,
    }
}

#[must_use]
pub fn test_view(t: LootTested) -> LootTestView {
    LootTestView {
        items: t
            .items
            .into_iter()
            .map(|i| TestedLine {
                id: i.id,
                name: i.name,
                place: i.place,
                verdict: verdict_of(i.decided),
            })
            .collect(),
        focus: t.focus.map(|f| FocusLine {
            id: f.id,
            name: f.name,
            appraised: f.appraised,
            verdict: verdict_of(f.decided),
            reqs: f.reqs,
        }),
        error: t.error,
    }
}

/// The window's requests to the engine, the answers back, and the test once carried out.
pub fn carry(host: &mut PluginHost, ui: &mut HorizonFrontEnd) {
    for r in ui.take_loot_editor_requests() {
        let test = matches!(r, LootEditRequest::Test { .. });
        let answer = host.loot_edit(edit_of(r));
        // A test's answer comes later, once the world has been looked at.
        if !test || answer.failed {
            if test {
                ui.set_loot_tested(LootTestView {
                    error: Some(answer.said),
                    ..LootTestView::default()
                });
            } else {
                ui.loot_editor_answer(answer_of(answer));
            }
        }
    }
    if let Some(t) = host.take_loot_tested() {
        ui.set_loot_tested(test_view(t));
    }
}

/// With no engine there is nothing to edit: the window is told so.
pub fn refuse(ui: &mut HorizonFrontEnd) {
    let mut told = false;
    for r in ui.take_loot_editor_requests() {
        if matches!(r, LootEditRequest::Test { .. }) || told {
            continue;
        }
        told = true;
        ui.loot_editor_answer(LootEditAnswer {
            said: "Loot profiles are edited once you are in the world.".into(),
            failed: true,
            ..LootEditAnswer::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_plugin_host::automation::files::utl;
    use pyreal_plugin_host::automation::loot_edit::decode;

    fn profiles() -> Vec<(String, String)> {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../..");
        let mut out = Vec::new();
        for dir in [
            "core/plugin-host/tests/fixtures/loot",
            "docs/examples/loot",
            "docs/plugins/conformance/core/loot-by-hand",
            "docs/plugins/conformance/core/trade-and-salvage",
        ] {
            let dir = std::path::Path::new(root).join(dir);
            for e in std::fs::read_dir(&dir).expect("the profiles' folder") {
                let path = e.expect("a file").path();
                if path
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("utl"))
                {
                    let bytes = std::fs::read(&path).expect("reads");
                    out.push((path.display().to_string(), decode(&bytes).0));
                }
            }
        }
        out
    }

    #[test]
    fn every_shared_profile_goes_through_the_window_and_back_unchanged() {
        let all = profiles();
        assert!(
            all.len() >= 8,
            "the shared profiles are found: {}",
            all.len()
        );
        for (name, text) in all {
            let u = utl::read(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let doc = doc_of(&u);
            assert_eq!(doc.rules.len(), u.rules.len(), "{name}");
            let back = utl_of(&doc);
            assert_eq!(back, u, "{name}: the profile is as it was");
            assert_eq!(utl::write(&back), utl::write(&u), "{name}: written alike");
        }
    }

    #[test]
    fn a_keep_per_day_window_opens_with_its_rule_and_saves_as_rynthais_block() {
        let rules =
            "UTL\r\n1\r\n2\r\nGold\r\n\r\n0;1;7\r\n3\r\n1\r\nMaps\r\n\r\n0;10;7\r\n2\r\n3\r\n1\r\n";
        let body = "1\r\n1\r\n1\r\nMaps\r\n48\r\n";
        let text = format!("{rules}RynthKeepPerDay\r\n{}\r\n{body}", body.len());
        let u = utl::read(&text).expect("reads");
        let mut doc = doc_of(&u);
        assert_eq!(
            (doc.rules[0].per_day, doc.rules[1].per_day),
            (None, Some(48))
        );
        assert!(doc.blocks.is_empty(), "the block is the rules' own");
        assert_eq!(utl::write(&utl_of(&doc)), text, "written back the same");
        // Moved first, the rule's entry follows it; off, the block goes.
        doc.rules.swap(0, 1);
        let moved = utl_of(&doc);
        assert_eq!(utl::per_day_hours(&moved), [Some(48), None]);
        doc.rules[0].per_day = None;
        assert!(utl_of(&doc).blocks.is_empty());
    }

    #[test]
    fn the_window_names_every_object_class_as_the_engine_does() {
        use pyreal_horizon::ui::panels::loot_editor::vocab::CLASSES;
        // The window spells a name out ("Wand, Staff or Orb" for WandStaffOrb).
        let plain = |s: &str| -> String {
            s.replace(" or ", " ")
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_ascii_lowercase()
        };
        for (n, shown) in CLASSES.iter().enumerate() {
            let n = u32::try_from(n).expect("a class");
            let engine = pyreal_plugin_host::reads::class_name(n).expect("the engine names it");
            assert_eq!(plain(shown), plain(engine), "class {n}");
        }
        assert!(pyreal_plugin_host::reads::class_name(43).is_none());
    }

    #[test]
    fn the_engines_verdicts_and_answers_reach_the_window() {
        use pyreal_plugin_host::automation::loot_edit::{FocusTest, Loaded, TestedItem};
        let t = LootTested {
            items: vec![TestedItem {
                id: 7,
                name: "Iron Sword".into(),
                place: "Main pack".into(),
                decided: Decided::Rule(2),
            }],
            focus: Some(FocusTest {
                id: 7,
                name: "Iron Sword".into(),
                appraised: false,
                decided: Decided::Appraise,
                reqs: vec![vec![Some(true), None]],
            }),
            error: None,
        };
        let v = test_view(t);
        assert_eq!(v.items[0].verdict, Verdict::Rule(2));
        assert_eq!(v.focus.as_ref().map(|f| f.verdict), Some(Verdict::Appraise));
        assert_eq!(v.focus.map(|f| f.reqs), Some(vec![vec![Some(true), None]]));
        let a = answer_of(LootEdited {
            file: Some(Loaded {
                name: "Mine.utl".into(),
                utl: Utl::default(),
            }),
            said: "Saved.".into(),
            conflict: true,
            ..LootEdited::default()
        });
        assert_eq!(a.file.map(|f| f.0), Some("Mine.utl".to_owned()));
        assert!(a.conflict);
    }
}
