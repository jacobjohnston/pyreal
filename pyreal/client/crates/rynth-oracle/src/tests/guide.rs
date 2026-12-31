use super::{held, sample_guide, Known, NOW};
use crate::flags::STALE_AFTER;
use crate::guide::{clean_stamp, stamp_from_chat, stamp_key, Guide};
use crate::progress::{flag_label, repeat_text, GuideState, KillState, StampState};

const DAY: i64 = 86_400;

fn known() -> Known {
    Known::new(held(&[
        format!(
            "TestErrandStarted - 1 solves ({})\"Started\" -1 72000",
            NOW - 3600
        ),
        format!(
            "KillTaskSampleBeasts_0101 - 12 solves ({})\"Beasts\" 50 0",
            NOW - 600
        ),
        format!(
            "KillTaskOtherThings_0202 - 3 solves ({})\"Others\" 10 0",
            NOW - 600
        ),
    ]))
}

#[test]
fn a_guide_reads_back_as_it_was_written() {
    let g = sample_guide();
    assert_eq!(Guide::parse(&g.to_json()), g);
    assert_eq!(g.society_rank(&g.quests[1]), "Initiate");
    assert!(g.is_kill_task(&g.quests[2]) && !g.is_kill_task(&g.quests[0]));
    for junk in [
        "",
        "[]",
        "not json",
        "{\"schema\":2,\"quests\":[{\"title\":\"A\"}]}",
    ] {
        assert!(Guide::parse(junk).is_empty());
    }
}

#[test]
fn stamps_are_cut_to_their_flags() {
    assert_eq!(
        clean_stamp("KillTaskFoo_0101 on first completion"),
        "KillTaskFoo_0101"
    );
    assert_eq!(clean_stamp("You've stamped Foo!"), "Foo");
    assert_eq!(
        clean_stamp("Shiny Red Stone Found"),
        "Shiny Red Stone Found"
    );
    assert_eq!(stamp_key("Shiny_Red_Stone"), stamp_key("Shiny Red Stone"));
    assert_eq!(stamp_from_chat("You say, \"hello\""), None);
}

#[test]
fn a_quest_goes_from_part_done_to_done() {
    let g = sample_guide();
    let (daily, story) = (&g.quests[0], &g.quests[1]);
    let mut k = known();
    let r = k.at(NOW).row(daily, None);
    assert_eq!((r.state, r.held, r.all), (GuideState::PartWaiting, 1, 3));
    assert_eq!(r.status, "1/3 wait 19h 00m");
    let state = |k: &Known, stamp, now| k.at(now).stamp_state(daily, stamp);
    assert_eq!(state(&k, "test errand started", NOW), StampState::Done);
    assert_eq!(
        state(&k, "TestErrandStarted", NOW + DAY),
        StampState::Earlier
    );
    assert_eq!(state(&k, "TestErrandFang", NOW), StampState::Missing);
    assert_eq!(
        k.at(NOW + DAY).row(daily, None).state,
        GuideState::PartReady
    );
    k.stamped = ["TestErrandFang", "TestErrandDone"].map(stamp_key).into();
    let full = k.at(NOW).row(daily, None);
    assert!(full.state == GuideState::Done && full.hide_when_done);
    assert_eq!(k.at(NOW).row(story, None).status, "no stamps");
    assert_eq!(k.at(NOW).row(story, Some(true)).state, GuideState::Done);
    assert_eq!(k.at(NOW).row(story, Some(false)).status, "Not done");
    assert_eq!(repeat_text(daily), "Daily (every 20h 00m)");
    assert_eq!(repeat_text(story), "One-time");
}

#[test]
fn a_kill_task_counts_from_its_flag_and_from_chat() {
    let g = sample_guide();
    let q = &g.quests[2];
    let mut k = known();
    let kill = k.at(NOW).kill(q, None);
    assert_eq!(
        (kill.state, kill.status.as_str()),
        (KillState::Counting, "12 / 50")
    );
    assert_eq!(kill.counter.as_deref(), Some("killtasksamplebeasts_0101"));
    assert!(!kill.done_before);
    let line = |n: u32| {
        format!("You have killed {n} Sample Beasts! You must kill 50 to complete your task.")
    };
    assert!(k.kills.on_chat_line(&line(13), NOW + 5));
    let kill = k.at(NOW + 5).kill(q, None);
    assert!(kill.from_chat && kill.status == "13 / 50");
    k.kills.on_chat_line(&line(50), NOW + 6);
    let kill = k.at(NOW + STALE_AFTER).kill(q, None);
    assert_eq!((kill.state, kill.kills), (KillState::TurnIn, 50));
    assert!(!k.kills.on_chat_line("You have killed a Sample Beast.", NOW));
    assert_eq!(
        flag_label("KillTaskOtherThings_0202"),
        "Kill Task Other Things 0202"
    );
}
