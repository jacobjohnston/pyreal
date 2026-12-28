//! A device loss kept in the settings folder: the next start reports it once, and Direct3D's
//! removal record stays on for a week after it.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use pyreal_engine::gpu_reset::{decide, Start, FRESH, SEEN, WATCH};

/// An empty folder of its own for `name`.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-gpu-reset-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_start_with_no_loss_kept_changes_nothing() {
    let dir = folder("none");
    assert_eq!(decide(&dir, SystemTime::now()), Start::default());
}

#[test]
fn a_kept_loss_is_reported_to_the_next_start_only() {
    let dir = folder("once");
    std::fs::write(dir.join(FRESH), "lost").unwrap();
    let now = SystemTime::now();
    let first = decide(&dir, now);
    assert_eq!(
        first,
        Start {
            last_lost: true,
            watching: true
        }
    );
    assert!(!dir.join(FRESH).exists());
    assert_eq!(std::fs::read_to_string(dir.join(SEEN)).unwrap(), "lost");
    // The start after that has no loss to report, and the record still on.
    assert_eq!(
        decide(&dir, now),
        Start {
            last_lost: false,
            watching: true
        }
    );
}

#[test]
fn the_removal_record_stops_a_week_after_the_loss() {
    let dir = folder("week");
    std::fs::write(dir.join(SEEN), "lost").unwrap();
    let later = SystemTime::now() + WATCH + Duration::from_secs(60);
    assert_eq!(decide(&dir, later), Start::default());
}

#[test]
fn diagnose_txt_names_vapour_kinds_and_switches_and_skips_other_words() {
    use pyreal_engine::diagnose::Diagnose;
    use pyreal_engine::puffs::{GAS, SMOKE, STEAM};
    let d = Diagnose::parse("Steam\n gas  half\nlamps\nlabels\nnonsense\n");
    assert!(d.left_out(STEAM) && d.left_out(GAS));
    assert!(!d.left_out(SMOKE));
    assert!(d.no_half && d.no_lamps && d.labels);
    assert_eq!(d.words(), ["steam", "gas", "half", "lamps", "labels"]);
    let d = Diagnose::parse("dustsummed dustcards");
    assert!(d.dust_summed && d.dust_cards);
    assert_eq!(d.words(), ["dustsummed", "dustcards"]);
    assert_eq!(Diagnose::parse(""), Diagnose::default());
    assert!(!Diagnose::default().left_out(u8::MAX));
    let cards = Diagnose::parse("acidcards acid");
    assert!(cards.acid_cards && cards.words() == ["acid", "acidcards"]);
}
