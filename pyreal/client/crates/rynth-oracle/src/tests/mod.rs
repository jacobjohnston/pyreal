//! RynthOracle's own offline tests, brought over with its rules.

mod ask;
mod guide;
mod lists;
mod notes;
mod quests;
mod wiki;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::flags::FlagStore;
use crate::guide::{Contract, Guide, GuideQuest, Step};

/// 13 October 2026, noon UTC.
const NOW: i64 = 1_791_892_800;

/// A store that has read these lines.
fn held(lines: &[String]) -> FlagStore {
    let mut s = FlagStore::default();
    for l in lines {
        s.on_chat_line(l, 1000);
    }
    s.tick(5000, NOW);
    s
}

fn strings(all: &[&str]) -> Vec<String> {
    all.iter().map(|s| (*s).to_owned()).collect()
}

/// An empty folder of this test's own.
fn folder(name: &str) -> PathBuf {
    let at = std::env::temp_dir().join(format!("rynth-oracle-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&at);
    at
}

/// A made-up guide: a daily with steps and stamps, a story quest, a kill task and a contract.
fn sample_guide() -> Guide {
    let step = |text: &str, coords: &[&str], items: &[&str], stamp: &str| Step {
        text: text.into(),
        coords: strings(coords),
        items: strings(items),
        stamps: strings(&[stamp]),
        ..Step::default()
    };
    let mut g = Guide {
        source: "test wiki".into(),
        updated: Some(NOW),
        ..Guide::default()
    };
    g.quests.push(GuideQuest {
        title: "Test Daily Errand".into(),
        url: "https://wiki.example/Test_Daily_Errand".into(),
        rev: 11,
        level: "50+".into(),
        repeat: "20 Hours".into(),
        repeat_secs: 20 * 3600,
        starts_with: "Sample Questgiver".into(),
        starts_at: "Sampletown".into(),
        steps: vec![
            step(
                "Talk to Sample Questgiver",
                &["12.3N, 45.6E"],
                &[],
                "TestErrandStarted",
            ),
            step(
                "Kill the Sample Beast and loot its Sample Fang",
                &[],
                &["Sample Fang"],
                "TestErrandFang",
            ),
            step("Hand the fang in", &[], &[], "TestErrandDone"),
        ],
        loot: strings(&["Sample Fang"]),
        rewards: strings(&["Luminance: 1,000"]),
        ..GuideQuest::default()
    });
    g.quests.push(GuideQuest {
        title: "Test Story Quest".into(),
        overview: "A one-time quest.".into(),
        ..GuideQuest::default()
    });
    g.quests.push(GuideQuest {
        title: "Sample Beast Kill Task".into(),
        kill_task: "Yes".into(),
        repeat: "20 hours".into(),
        repeat_secs: 20 * 3600,
        steps: vec![step(
            "Kill 50 Sample Beasts",
            &[],
            &[],
            "KillTaskSampleBeasts_0101",
        )],
        ..GuideQuest::default()
    });
    g.kill_tasks = strings(&["Sample Beast Kill Task"]);
    g.society.insert(
        "test story quest".into(),
        ("Test Story Quest".into(), "Initiate".into()),
    );
    g.contracts.push(Contract {
        title: "Contract for Test Daily Errand".into(),
        name: "Contract for Test Daily Errand".into(),
        source: "Purchased from Sample Barkeep".into(),
        npc: "Sample Barkeep".into(),
        quests: strings(&["Test Daily Errand"]),
        ..Contract::default()
    });
    g
}

/// What [`crate::progress::Progress`] borrows.
struct Known {
    flags: FlagStore,
    stamped: HashSet<String>,
    kills: crate::progress::KillChat,
    by_stamp: HashMap<String, String>,
}

impl Known {
    fn new(flags: FlagStore) -> Self {
        Self {
            by_stamp: crate::progress::flags_by_stamp(&flags),
            flags,
            stamped: HashSet::new(),
            kills: crate::progress::KillChat::default(),
        }
    }

    fn at(&self, now: i64) -> crate::progress::Progress<'_> {
        crate::progress::Progress {
            flags: &self.flags,
            stamped: &self.stamped,
            kills: &self.kills,
            by_stamp: &self.by_stamp,
            now,
        }
    }
}
