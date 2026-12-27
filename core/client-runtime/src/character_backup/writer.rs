//! The thread records are made and written on, in the order they were taken, so the newest is the
//! one left.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use pyreal_client_model::World;

use super::gather::Parts;
use super::{record, record_path, zip, Occasion, Target};
use crate::platform::files;

/// How long the thread rests, and after how many steps of its work (an item, a chunk packed), so
/// a computer with few cores has them for the game.
const REST: std::time::Duration = std::time::Duration::from_millis(1);
const STEPS: u32 = 8;

/// One record to make and write: the copy it is made from and what it says of itself.
#[derive(Debug)]
pub struct Job {
    pub target: Target,
    pub world: World,
    pub parts: Parts,
    pub occasion: Occasion,
    /// Unix seconds, and the client's clock, when it was taken.
    pub wall: u64,
    pub now: f64,
}

/// The thread's work on each record.
pub fn work() -> impl FnMut(Job, &AtomicUsize) + Send {
    let mut last = None;
    move |job, waiting| {
        let leaving = matches!(job.occasion, Occasion::LogOut(_));
        let mut steps = 0;
        // A character leaving, or a record behind this one, is not kept waiting.
        let mut rest = || {
            steps += 1;
            if steps % STEPS == 0 && !leaving && waiting.load(Ordering::Acquire) < 2 {
                std::thread::sleep(REST);
            }
        };
        save(job, &mut last, &mut rest);
    }
}

/// Make one record and write it, zipped, over the character's last. A periodic one that would say
/// what `last`, the last written and its [`fingerprint`], does is left out.
fn save(job: Job, last: &mut Option<(PathBuf, u64)>, rest: &mut dyn FnMut()) {
    let Job {
        target,
        world,
        parts,
        occasion,
        wall,
        now,
    } = job;
    let path = record_path(&target.folder, &target.file);
    let Some(mut value) = record::record(&world, &target.about, occasion, wall, now, rest) else {
        return;
    };
    record::add_parts(&mut value, &world, &parts, rest);
    drop((world, parts));
    let written = serde_json::to_vec_pretty(&value)
        .map_err(std::io::Error::other)
        .and_then(|json| {
            drop(value);
            let print = fingerprint(&json);
            let kept = last
                .as_ref()
                .is_some_and(|(p, f)| *p == path && *f == print);
            if occasion == Occasion::Periodic && kept && files::exists(&path) {
                return Ok(false);
            }
            let bytes = zip::one_file(&format!("{}.json", target.file), &json, wall, rest)?;
            files::make_dirs(&target.folder)?;
            files::write(&path, bytes)?;
            *last = Some((path.clone(), print));
            Ok(true)
        });
    match written {
        Ok(true) => tracing::info!("character backup written: {}", path.display()),
        Ok(false) => tracing::debug!("character backup unchanged: {}", path.display()),
        Err(error) => tracing::warn!(%error, "the character backup could not be written"),
    }
}

/// What a pretty-printed record says, but for when and why it was made and what only counts down.
fn fingerprint(json: &[u8]) -> u64 {
    use std::hash::Hasher;
    const PASSING: [&str; 5] = [
        "\"written_at\":",
        "\"written_at_unix\":",
        "\"utc_offset_seconds\":",
        "\"kind\":",
        "\"seconds_remaining\":",
    ];
    let mut hash = std::hash::DefaultHasher::new();
    for line in json.split(|b| *b == b'\n') {
        let says = line.trim_ascii_start();
        if !PASSING.iter().any(|p| says.starts_with(p.as_bytes())) {
            hash.write(says);
        }
    }
    hash.finish()
}
