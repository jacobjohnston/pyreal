//! The power crate against the running system: this process's own reading, and the hold on sleep
//! as the system's own assertion list shows it.

use std::time::Instant;

/// What a turn's calls leave autoreleased is gone at the end of the turn.
#[cfg(target_os = "macos")]
#[test]
fn a_turn_gives_back_what_the_system_left_in_it() {
    use objc2::rc::{Retained, Weak};
    let left = pyreal_power::turn(|| {
        let o = objc2_foundation::NSObject::new();
        let weak = Weak::from_retained(&o);
        let _ = Retained::autorelease_ptr(o);
        assert!(weak.load().is_some(), "held to the end of the turn");
        weak
    });
    assert!(left.load().is_none(), "given back");
}

/// The kinds of memory tell a heap block of the process's own, agree with its total, and are
/// cheap to read.
#[cfg(target_os = "macos")]
#[test]
fn the_kinds_of_memory_follow_what_the_process_takes() {
    const TAKEN: u64 = 64 << 20;
    let read = || pyreal_power::memory_kinds().expect("the kinds");
    let before = read();
    let held = std::hint::black_box(vec![1_u8; usize::try_from(TAKEN).unwrap()]);
    let after = read();
    let total = pyreal_power::usage().expect("a reading").memory_bytes;
    assert!(after.heap_used >= before.heap_used + TAKEN, "{after:?}");
    assert!(after.total >= before.total + TAKEN / 2, "{after:?}");
    assert!(
        after.peak >= after.total && after.heap_blocks > 0,
        "{after:?}"
    );
    assert!(after.total.abs_diff(total) < 16 << 20, "{total} {after:?}");
    drop(held);
    let t = Instant::now();
    for _ in 0..100 {
        std::hint::black_box(read());
    }
    assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
}

/// A process reads its own CPU time, memory and (on a Mac with Apple silicon) energy with no
/// permission asked, each count grows with work, and a reading costs well under the monitor's
/// budget of one a second.
#[test]
fn reading_this_process_needs_no_permission_and_costs_little() {
    let before = pyreal_power::usage().expect("a reading");
    // Work until this process has used 0.3 s of CPU, so a busy machine slows the loop and not
    // the count; the wall-clock limit only stops a reading that never grows.
    let t = Instant::now();
    let mut x = 0.0_f64;
    let mut used = 0.0;
    while used < 0.3 && t.elapsed().as_secs() < 20 {
        for _ in 0..100_000 {
            x = std::hint::black_box(x + 1.0);
        }
        used = pyreal_power::usage().expect("a reading").cpu_secs - before.cpu_secs;
    }
    let after = pyreal_power::usage().expect("a reading");
    let used = after.cpu_secs - before.cpu_secs;
    assert!(
        (0.3..0.6).contains(&used),
        "about 0.3 s of work reads as about 0.3 s of CPU: {used}"
    );
    assert!(after.memory_bytes > 1 << 20, "{after:?}");
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        let (a, b) = (
            before.energy_joules.expect("energy"),
            after.energy_joules.expect("energy"),
        );
        assert!(b > a, "work costs energy: {a} then {b}");
        assert!(
            b - a < 20.0,
            "a core for 300 ms is well under 20 J: {}",
            b - a
        );
    }

    let t = Instant::now();
    for _ in 0..1_000 {
        std::hint::black_box(pyreal_power::usage());
    }
    let each = t.elapsed() / 1_000;
    assert!(
        each.as_micros() < 200,
        "one reading costs {each:?}, against a budget of one a second"
    );
}

/// The hold takes the Mac's activity and, on mains power, an assertion against idle system sleep
/// that `pmset -g assertions` lists; released, both are gone. The display is never kept awake.
#[test]
fn the_hold_is_taken_and_given_back() {
    let mut hold = pyreal_power::SleepHold::default();
    assert_eq!(hold.holding(), pyreal_power::Holding::default());
    hold.hold();
    let held = hold.holding();
    if cfg!(target_os = "macos") {
        assert!(held.activity);
        let mains = pyreal_power::on_mains_power().expect("the Mac says its power source");
        assert_eq!(held.idle_sleep_assertion, mains, "{held:?}");
        let listed = assertions();
        assert_eq!(
            mine(&listed).contains("Pyreal automation is running"),
            mains,
            "{listed}"
        );
        assert!(
            !mine(&listed).contains("PreventUserIdleDisplaySleep"),
            "the display may sleep: {listed}"
        );
    }
    hold.hold();
    assert_eq!(hold.holding(), held, "taken once");
    hold.release();
    assert_eq!(hold.holding(), pyreal_power::Holding::default());
    if cfg!(target_os = "macos") {
        assert!(
            !mine(&assertions()).contains("Pyreal automation is running"),
            "given back"
        );
    }
}

/// The system's assertion list, which needs no permission to read.
fn assertions() -> String {
    std::process::Command::new("pmset")
        .args(["-g", "assertions"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// This process's lines of the list.
fn mine(listed: &str) -> String {
    let pid = format!("pid {}(", std::process::id());
    listed
        .lines()
        .filter(|l| l.contains(&pid))
        .collect::<Vec<_>>()
        .join("\n")
}
