//! The loot editor's files: a profile read, edited and written back keeps every rule it did not
//! touch, in the text it was read in; saves, Save As, New, Rename and Move to Deleted, and Auto-Loot
//! following the profile in use.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use super::{decode, file_name, fit_version, Encoding, LootEdit, DELETED};
use crate::automation::files::named::Kind;
use crate::automation::files::utl::{self, Utl};
use crate::automation::{LootChange, Native};

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-loot-edit-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("RynthSuite/Thistledown/Loot")).expect("scratch folder");
        Self(p)
    }

    fn loot(&self) -> PathBuf {
        self.0.join("RynthSuite/Thistledown/Loot")
    }

    fn native(&self) -> Native {
        Native::open(Some(&self.0), "Thistledown", "Mira")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("tests/fixtures/loot"))
        .expect("fixtures")
        .flatten()
    {
        let p = e.path();
        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("utl")) {
            let name = p.file_name().expect("name").to_string_lossy().into_owned();
            out.push((name, std::fs::read(&p).expect("fixture")));
        }
    }
    out.push((
        "Level 45 Learner.utl".into(),
        std::fs::read(root.join("../../docs/examples/loot/Level 45 Learner.utl")).expect("example"),
    ));
    assert!(out.len() >= 6, "the shared profiles are there");
    out
}

/// A rule keeping items of value at least `value`.
fn valuable(name: &str, value: i64) -> utl::Rule {
    utl::Rule {
        name: name.into(),
        expr: Some(String::new()),
        head: vec![0, 1, 3],
        keep_count: None,
        reqs: vec![vec![value.to_string(), "19".into()]],
    }
}

fn profile(rules: Vec<utl::Rule>) -> Utl {
    Utl {
        version: 1,
        rules,
        blocks: Vec::new(),
    }
}

#[test]
fn an_edited_profile_written_back_keeps_every_rule_it_did_not_touch() {
    let mut tried = 0;
    for (name, bytes) in fixtures() {
        let s = Scratch::new("fidelity");
        std::fs::write(s.loot().join(&name), &bytes).expect("profile");
        let mut n = s.native();
        let opened = n.loot_edit(LootEdit::Open(name.clone()));
        let u = opened.file.expect("opens").utl;
        if u.rules.len() < 6 {
            continue;
        }
        tried += 1;
        // The edits a player makes: a rule renamed, one's number changed, one added, one
        // removed, two swapped.
        let mut edited = u.clone();
        edited.rules[0].name = format!("{} (edited)", edited.rules[0].name);
        let changed_req = edited.rules[1]
            .head
            .iter()
            .skip(2)
            .position(|t| matches!(t, 2 | 3 | 12 | 13));
        if let Some(i) = changed_req {
            edited.rules[1].reqs[i][0] = "12345".into();
        }
        edited
            .rules
            .insert(2, valuable("Added in the editor", 7000));
        let last = edited.rules.len() - 1;
        let gone = edited.rules.remove(last);
        edited.rules.swap(3, 4);
        let saved = n.loot_edit(LootEdit::Save {
            name: name.clone(),
            utl: edited.clone(),
            force: false,
        });
        assert!(!saved.failed, "{name}: {}", saved.said);
        let back_bytes = std::fs::read(s.loot().join(&name)).expect("written");
        let (back_text, enc) = decode(&back_bytes);
        assert_eq!(enc, decode(&bytes).1, "{name} keeps its text");
        let back = utl::read(&back_text).expect("reads back");
        // Every rule the editor did not touch is as it was, line for line; the blocks too.
        assert_eq!(back.rules.len(), u.rules.len());
        assert_eq!(back.rules[1].name, u.rules[1].name);
        assert_eq!(back.rules[1].head, u.rules[1].head);
        for (i, r) in back.rules.iter().enumerate() {
            let was = match i {
                0..=2 => continue,
                3 => &u.rules[3],
                4 => &u.rules[2],
                i => &u.rules[i - 1],
            };
            assert_eq!(r, was, "{name}: rule {i} is as it was");
        }
        assert_eq!(gone, u.rules[u.rules.len() - 1]);
        assert_eq!(back.blocks, u.blocks, "{name}: its blocks are kept");
        assert_eq!(back, edited, "{name}: what was saved is what reads back");
        // Auto-Loot reads it as before, the edits aside.
        let a = crate::loot::Profile::read(&decode(&bytes).0).expect("reads");
        let b = crate::loot::Profile::read(&back_text).expect("reads after the edit");
        assert_eq!(b.rules.len(), a.rules.len());
        assert_eq!(b.rules[5].conditions(), a.rules[4].conditions());
        assert_eq!(a.salvage_combine, b.salvage_combine);
        // The file it replaced is kept beside it.
        assert_eq!(
            std::fs::read(s.loot().join(format!("{name}.bak"))).expect("backup"),
            bytes
        );
    }
    assert!(tried >= 3, "the large shared profiles were edited");
}

#[test]
fn a_profile_saved_unedited_comes_back_as_it_was_read() {
    for (name, bytes) in fixtures() {
        let (text, _) = decode(&bytes);
        if !text.contains("\r\n") {
            continue;
        }
        let s = Scratch::new("unedited");
        std::fs::write(s.loot().join(&name), &bytes).expect("profile");
        let mut n = s.native();
        let u = n
            .loot_edit(LootEdit::Open(name.clone()))
            .file
            .expect("opens")
            .utl;
        let saved = n.loot_edit(LootEdit::Save {
            name: name.clone(),
            utl: u,
            force: false,
        });
        assert!(!saved.failed, "{}", saved.said);
        let back = std::fs::read(s.loot().join(&name)).expect("written");
        assert_eq!(
            String::from_utf8_lossy(&back).trim_end(),
            String::from_utf8_lossy(&bytes).trim_end(),
            "{name}"
        );
    }
}

#[test]
fn a_profile_keeps_its_latin_1_text_or_its_byte_order_mark() {
    let s = Scratch::new("text");
    let latin: Vec<u8> =
        b"UTL\r\n1\r\n1\r\nCaf\xE9 rule\r\n\r\n0;1;3\r\n10\r\n5000\r\n19\r\n".to_vec();
    std::fs::write(s.loot().join("Old.utl"), &latin).expect("profile");
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend_from_slice(b"UTL\r\n1\r\n0\r\n");
    std::fs::write(s.loot().join("Bom.utl"), &bom).expect("profile");
    let mut n = s.native();
    let mut u = n
        .loot_edit(LootEdit::Open("Old.utl".into()))
        .file
        .expect("a Latin-1 profile opens")
        .utl;
    assert_eq!(u.rules[0].name, "Caf\u{e9} rule");
    u.rules.push(valuable("Second", 100));
    let r = n.loot_edit(LootEdit::Save {
        name: "Old.utl".into(),
        utl: u,
        force: false,
    });
    assert!(!r.failed, "{}", r.said);
    let back = std::fs::read(s.loot().join("Old.utl")).expect("written");
    assert!(
        back.starts_with(b"UTL\r\n1\r\n2\r\nCaf\xE9 rule\r\n"),
        "{back:?}"
    );
    assert_eq!(decode(&back).1, Encoding::Latin1);

    let mut u = n
        .loot_edit(LootEdit::Open("Bom.utl".into()))
        .file
        .expect("opens")
        .utl;
    u.rules.push(valuable("First", 100));
    assert!(
        !n.loot_edit(LootEdit::Save {
            name: "Bom.utl".into(),
            utl: u,
            force: false,
        })
        .failed
    );
    let back = std::fs::read(s.loot().join("Bom.utl")).expect("written");
    assert!(back.starts_with(b"\xEF\xBB\xBFUTL\r\n1\r\n1\r\nFirst\r\n"));
}

#[test]
fn a_file_changed_on_disk_since_it_was_opened_is_not_written_over_without_asking() {
    let s = Scratch::new("conflict");
    let path = s.loot().join("Loot.utl");
    std::fs::write(&path, utl::write(&profile(vec![valuable("A", 1)]))).expect("profile");
    let mut n = s.native();
    let u = n
        .loot_edit(LootEdit::Open("Loot.utl".into()))
        .file
        .expect("opens")
        .utl;
    let other = utl::write(&profile(vec![valuable("Written elsewhere", 2)]));
    std::fs::write(&path, &other).expect("another tool writes it");
    let r = n.loot_edit(LootEdit::Save {
        name: "Loot.utl".into(),
        utl: u.clone(),
        force: false,
    });
    assert!(r.failed && r.conflict, "{r:?}");
    assert_eq!(std::fs::read_to_string(&path).expect("file"), other);
    let r = n.loot_edit(LootEdit::Save {
        name: "Loot.utl".into(),
        utl: u.clone(),
        force: true,
    });
    assert!(!r.failed, "{}", r.said);
    assert_eq!(
        std::fs::read_to_string(&path).expect("file"),
        utl::write(&u)
    );
    assert_eq!(
        std::fs::read_to_string(s.loot().join("Loot.utl.bak")).expect("backup"),
        other
    );
    // Saved again with nothing changed under it, it asks nothing.
    let r = n.loot_edit(LootEdit::Save {
        name: "Loot.utl".into(),
        utl: u,
        force: false,
    });
    assert!(!r.failed, "{}", r.said);
}

#[test]
fn a_profile_that_would_not_read_back_is_not_written() {
    let s = Scratch::new("unreadable");
    let path = s.loot().join("Loot.utl");
    let good = utl::write(&profile(vec![valuable("A", 1)]));
    std::fs::write(&path, &good).expect("profile");
    let mut n = s.native();
    let mut u = n
        .loot_edit(LootEdit::Open("Loot.utl".into()))
        .file
        .expect("opens")
        .utl;
    u.rules[0].reqs[0][0] = "lots".into();
    let r = n.loot_edit(LootEdit::Save {
        name: "Loot.utl".into(),
        utl: u,
        force: false,
    });
    assert!(r.failed, "{r:?}");
    assert!(r.said.contains("wasn't written"), "{}", r.said);
    assert_eq!(std::fs::read_to_string(&path).expect("file"), good);
}

/// A downloaded profile put in the folder Open Loot Folder opens is listed, opened and used, under
/// the name it came with.
#[test]
fn a_profile_put_in_the_opened_loot_folder_is_listed_opened_and_used() {
    let s = Scratch::new("downloaded");
    let mut n = s.native();
    let dir = n.named_folder(Kind::Loot).expect("the loot folder");
    assert_eq!(dir, s.loot(), "the folder of the character's server");
    let other = Native::open(Some(&s.0), "Frostfell", "Mira");
    assert_ne!(other.named_folder(Kind::Loot), Some(dir.clone()));
    // Taken away while the game runs, it is made again as the click does.
    std::fs::remove_dir_all(&dir).expect("removed");
    assert!(n.loot_profiles().is_empty());
    std::fs::create_dir_all(&dir).expect("made");
    let name = "Legendary+ (v2.1).UTL";
    let (_, bytes) = fixtures().pop().expect("a profile");
    std::fs::write(dir.join(name), bytes).expect("put in");
    assert_eq!(n.loot_profiles(), [name]);
    assert!(other.loot_profiles().is_empty());
    let r = n.loot_edit(LootEdit::Open(name.into()));
    assert!(!r.failed, "{}", r.said);
    n.set_loot(LootChange::Profile(Some(name.into())))
        .expect("taken");
    assert_eq!(n.looting.profile_name(), Some(name));
    assert!(!n.loot_rules().is_empty());
}

#[test]
fn new_save_as_rename_and_move_to_deleted_keep_auto_loot_on_the_profile_in_use() {
    let s = Scratch::new("files");
    let mut n = s.native();
    let r = n.loot_edit(LootEdit::New("Rares".into()));
    assert!(!r.failed, "{}", r.said);
    assert_eq!(r.file.as_ref().map(|f| f.name.as_str()), Some("Rares.utl"));
    assert_eq!(n.loot_profiles(), ["Rares.utl"]);
    assert!(
        n.loot_edit(LootEdit::New("Rares.utl".into())).failed,
        "taken"
    );
    // Its rules saved, then Auto-Loot uses it.
    let rules = profile(vec![valuable("Valuable", 5000)]);
    assert!(
        !n.loot_edit(LootEdit::Save {
            name: "Rares.utl".into(),
            utl: rules.clone(),
            force: false,
        })
        .failed
    );
    n.set_loot(LootChange::Profile(Some("Rares.utl".into())))
        .expect("taken");
    assert_eq!(n.loot_rules().len(), 1);
    // A save of the profile in use is in force at once.
    let mut more = rules.clone();
    more.rules.push(valuable("Also", 10));
    let r = n.loot_edit(LootEdit::Save {
        name: "Rares.utl".into(),
        utl: more.clone(),
        force: false,
    });
    assert!(r.said.contains("Auto-Loot uses it now"), "{}", r.said);
    assert_eq!(n.loot_rules().len(), 2);
    // Renamed, Auto-Loot follows it.
    let r = n.loot_edit(LootEdit::Rename {
        from: "Rares.utl".into(),
        to: "Rare Things".into(),
    });
    assert!(!r.failed, "{}", r.said);
    assert_eq!(r.gone.as_deref(), Some("Rares.utl"));
    assert_eq!(n.loot_profiles(), ["Rare Things.utl"]);
    assert_eq!(n.loot_profile().as_deref(), Some("Rare Things.utl"));
    assert_eq!(n.looting.profile_name(), Some("Rare Things.utl"));
    assert_eq!(n.loot_rules().len(), 2);
    // Save As a copy; again over it asks first and keeps the old one in Deleted.
    let r = n.loot_edit(LootEdit::SaveAs {
        name: "Copy".into(),
        utl: rules.clone(),
        replace: false,
    });
    assert!(!r.failed, "{}", r.said);
    let r = n.loot_edit(LootEdit::SaveAs {
        name: "Copy".into(),
        utl: more.clone(),
        replace: false,
    });
    assert!(r.failed && r.exists, "{r:?}");
    let r = n.loot_edit(LootEdit::SaveAs {
        name: "Copy".into(),
        utl: more,
        replace: true,
    });
    assert!(!r.failed, "{}", r.said);
    assert!(s.loot().join(DELETED).join("Copy.utl").exists());
    // Moved to Deleted, the profile in use leaves Auto-Loot on the Keep marks.
    let r = n.loot_edit(LootEdit::Delete("Rare Things.utl".into()));
    assert!(!r.failed, "{}", r.said);
    assert!(s.loot().join(DELETED).join("Rare Things.utl").exists());
    assert_eq!(n.loot_profiles(), ["Copy.utl"]);
    assert_eq!(n.loot_profile(), None);
    assert_eq!(n.looting.profile_name(), None);
    // A second of the same name in Deleted is numbered.
    assert!(!n.loot_edit(LootEdit::Delete("Copy.utl".into())).failed);
    assert!(s.loot().join(DELETED).join("Copy (2).utl").exists());
    // A name with no letters, or one naming another folder, is refused.
    assert!(n.loot_edit(LootEdit::New("  ".into())).failed);
    assert!(
        n.loot_edit(LootEdit::Open("../auto-loot.toml".into()))
            .failed
    );
}

#[test]
fn names_typed_become_safe_file_names() {
    assert_eq!(file_name("Rares").as_deref(), Ok("Rares.utl"));
    assert_eq!(file_name(" Rares.UTL ").as_deref(), Ok("Rares.utl"));
    assert_eq!(file_name("a/b").as_deref(), Ok("a_b.utl"));
    assert!(file_name("???").is_err());
    assert!(file_name("").is_err());
}

#[test]
fn a_version_0_profile_given_a_requirement_only_version_1_holds_becomes_version_1() {
    let mut u = Utl {
        version: 0,
        rules: vec![utl::Rule {
            name: "Old".into(),
            expr: None,
            head: vec![0, 1, 7],
            keep_count: None,
            reqs: vec![vec!["1".into()]],
        }],
        blocks: Vec::new(),
    };
    fit_version(&mut u);
    assert_eq!(u.version, 0, "nothing it can't hold");
    u.rules[0].head.push(2000);
    u.rules[0].reqs.push(vec!["10".into()]);
    fit_version(&mut u);
    assert_eq!(u.version, 1);
    assert_eq!(u.rules[0].expr.as_deref(), Some(""));
    let text = super::text_of(&u).expect("reads back");
    assert!(text.starts_with("UTL\r\n1\r\n"));
}

#[test]
fn a_replace_that_would_not_read_back_leaves_the_old_profile_where_it_is() {
    let s = Scratch::new("replacebad");
    let path = s.loot().join("Loot.utl");
    let good = utl::write(&profile(vec![valuable("A", 1)]));
    std::fs::write(&path, &good).expect("profile");
    let mut n = s.native();
    let mut bad = profile(vec![valuable("B", 1)]);
    bad.rules[0].reqs[0][0] = "lots".into();
    let r = n.loot_edit(LootEdit::SaveAs {
        name: "Loot".into(),
        utl: bad,
        replace: true,
    });
    assert!(r.failed, "{r:?}");
    assert_eq!(std::fs::read_to_string(&path).expect("file"), good);
}

/// A profile whose file no longer reads keeps its name, so the window's profile is still its own.
#[test]
fn a_rename_of_a_file_that_does_not_read_changes_nothing() {
    let s = Scratch::new("rename-damaged");
    let file = s.loot().join("Mine.utl");
    std::fs::write(&file, utl::write(&profile(vec![valuable("Dear", 5)]))).expect("profile");
    let mut n = s.native();
    assert!(!n.loot_edit(LootEdit::Open("Mine.utl".into())).failed);
    std::fs::write(&file, "UTL\n1\n5\nDear\n").expect("damaged");
    let e = n.loot_edit(LootEdit::Rename {
        from: "Mine.utl".into(),
        to: "Yours".into(),
    });
    assert!(e.failed);
    assert!(file.exists() && !s.loot().join("Yours.utl").exists());
}

/// Seeded edits to the shared profiles: what is written reads back as the rules and blocks the
/// window holds, their Keep # per day windows included.
#[test]
fn seeded_edits_write_back_every_rule_and_block() {
    let mut seed = 5u64;
    let mut rnd = |n: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from((seed >> 33) % n.max(1) as u64).unwrap_or(0)
    };
    for (name, bytes) in fixtures() {
        let mut u = utl::read(&decode(&bytes).0).expect("reads");
        for turn in 0..60 {
            let n = u.rules.len();
            match rnd(8) {
                0 if n > 1 => {
                    u.rules.remove(rnd(n));
                }
                1 if n > 1 => u.rules.swap(rnd(n), rnd(n)),
                2 if n > 0 => {
                    let r = u.rules[rnd(n)].clone();
                    u.rules.insert(rnd(n), r);
                }
                3 => u.rules.push(valuable(
                    ["", "0;1;7", "SalvageCombine", "\u{e9}t\u{e9}", "UTL", "5"][rnd(6)],
                    -1,
                )),
                4 if n > 0 => {
                    let r = &mut u.rules[rnd(n)];
                    r.head = vec![0, 10, 7];
                    r.keep_count = Some([0, 1, i64::from(i32::MAX)][rnd(3)]);
                    r.reqs = vec![vec!["15".into()]];
                }
                5 => {
                    let hours: Vec<Option<u32>> = (0..n).map(|i| [None, Some(24)][i % 2]).collect();
                    u.blocks.retain(|b| b.name != utl::PER_DAY_BLOCK);
                    u.blocks.extend(utl::per_day_block(&u.rules, &hours));
                }
                _ => {}
            }
            let mut fitted = u.clone();
            fit_version(&mut fitted);
            let text = super::text_of(&u).unwrap_or_else(|e| panic!("{name} turn {turn}: {e}"));
            let back = utl::read(&text).expect("reads back");
            assert_eq!(back, fitted, "{name} turn {turn}");
            assert_eq!(utl::per_day_hours(&back), utl::per_day_hours(&u));
        }
    }
}
