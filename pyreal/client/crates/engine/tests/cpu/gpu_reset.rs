//! A device loss kept in the settings folder: the next start leaves ray queries off once, and
//! Direct3D's removal record stays on for a week after it.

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
fn a_kept_loss_turns_ray_queries_off_for_the_next_start_only() {
    let dir = folder("once");
    std::fs::write(dir.join(FRESH), "lost").unwrap();
    let now = SystemTime::now();
    let first = decide(&dir, now);
    assert_eq!(
        first,
        Start {
            rays_off: true,
            watching: true
        }
    );
    assert!(!dir.join(FRESH).exists());
    assert_eq!(std::fs::read_to_string(dir.join(SEEN)).unwrap(), "lost");
    // The start after that has ray queries again, and the record still on.
    assert_eq!(
        decide(&dir, now),
        Start {
            rays_off: false,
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
