//! The owner's spend on their Claude key, shared by every Pyreal on this computer: one file in the
//! settings' `automation` folder, changed only under a lock. Each client adds what it spent since
//! it last looked and takes back everyone's total, so the daily limit holds across characters.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

use pyreal_automation::ai::{Spend, SpendKeeper};

/// The file that keeps the spend, and the file its lock is taken on.
pub const FILE: &str = "claude-spend.txt";
pub const LOCK: &str = "claude-spend.lock";
/// Seconds between looks at the file when this client spent nothing.
pub const LOOK_EVERY: f64 = 1.0;

/// One client's share of the spend file.
#[derive(Debug)]
pub struct SharedSpend {
    file: PathBuf,
    lock: PathBuf,
    /// The spend last handed to the bridge, so what it spent since is told apart.
    seen: Spend,
    looked_at: Option<f64>,
}

/// `a` less `b`, field by field, never below zero.
fn less(a: &Spend, b: &Spend) -> Spend {
    Spend {
        day: a.day,
        today: a.today.saturating_sub(b.today),
        month: a.month.saturating_sub(b.month),
        replies: a.replies.saturating_sub(b.replies),
        usage: pyreal_automation::ai::Usage::default(),
    }
}

impl SharedSpend {
    /// The file in `dir` (the settings' `automation` folder), its total handed to `ai`.
    #[must_use]
    pub fn open(dir: &Path, ai: &dyn SpendKeeper) -> Self {
        let mut s = Self {
            file: dir.join(FILE),
            lock: dir.join(LOCK),
            seen: Spend::default(),
            looked_at: None,
        };
        let total = s.locked(|_| None).unwrap_or_default();
        ai.restore_spend(total);
        s.seen = ai.spend();
        s
    }

    /// The file's spend under the lock, changed by `f` and written when it says so.
    fn locked(&self, f: impl FnOnce(&mut Spend) -> Option<()>) -> Result<Spend, String> {
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let lock: File = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&self.lock)
            .map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        let mut sp = std::fs::read_to_string(&self.file)
            .map(|t| Spend::read(&t))
            .unwrap_or_default();
        let written = f(&mut sp).map_or(Ok(()), |()| {
            std::fs::write(&self.file, sp.write()).map_err(|e| e.to_string())
        });
        let _ = lock.unlock();
        written.map(|()| sp)
    }

    /// Each step at `now` (seconds of the frame clock): what `ai` spent since the last sync is
    /// added to the file, and the file's total, other clients' spend with it, is handed back.
    ///
    /// # Errors
    /// The file or its lock could not be used; the bridge keeps its own count meanwhile.
    pub fn sync(&mut self, ai: &dyn SpendKeeper, now: f64) -> Result<(), String> {
        let local = ai.spend();
        let mut seen = self.seen;
        seen.roll(local.day);
        let mine = less(&local, &seen);
        let spent = mine.today > 0 || mine.month > 0 || mine.replies > 0;
        let due = self.looked_at.is_none_or(|t| now - t >= LOOK_EVERY);
        if !spent && !due {
            return Ok(());
        }
        self.looked_at = Some(now);
        let total = self.locked(|sp| {
            sp.roll(local.day);
            if !spent {
                return None;
            }
            sp.today += mine.today;
            sp.month += mine.month;
            sp.replies += mine.replies;
            Some(())
        })?;
        if total != local {
            ai.restore_spend(total);
        }
        self.seen = ai.spend();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pyreal_automation::buff_others::AiHandle;
    use pyreal_automation::{Clock, Command, FakeClock, WallTime};

    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pyreal-spend-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// A client's AI handle on `clock`.
    fn client(clock: &Arc<FakeClock>) -> AiHandle {
        let c: Arc<dyn Clock> = clock.clone();
        pyreal_automation::buff_others::buff_others_with::<Command>(
            pyreal_automation::BuffOthersSettings::default(),
            pyreal_automation::ai::AiSettings::default(),
            c,
        )
        .1
    }

    /// `ai` spends `n` billionths of a dollar and gives one answer, as a response would count it.
    fn spends(ai: &AiHandle, n: u64) {
        let mut s = ai.spend();
        s.today += n;
        s.month += n;
        s.replies += 1;
        ai.restore_spend(s);
    }

    #[test]
    fn two_clients_on_one_key_share_one_days_spend_and_each_sees_the_total() {
        let d = dir("two");
        // 2026-11-15, noon UTC.
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_794_744_000_000,
            utc_offset_secs: 0,
        }));
        let (a, b) = (client(&clock), client(&clock));
        let mut sa = SharedSpend::open(&d, &a);
        let mut sb = SharedSpend::open(&d, &b);
        spends(&a, 30);
        sa.sync(&a, 0.0).expect("synced");
        sb.sync(&b, 0.0).expect("synced");
        assert_eq!(b.spend().today, 30, "b sees a's spend");
        // Both spend before either looks again: neither's is lost.
        spends(&a, 10);
        spends(&b, 20);
        sb.sync(&b, 0.5).expect("synced");
        sa.sync(&a, 0.5).expect("synced");
        assert_eq!(a.spend().today, 60);
        // b looks again a second later and has a's too.
        sb.sync(&b, 1.5).expect("synced");
        assert_eq!(b.spend().today, 60);
        assert_eq!((b.spend().month, b.spend().replies), (60, 3));
        let file = Spend::read(&std::fs::read_to_string(d.join(FILE)).expect("file"));
        assert_eq!(file.today, 60);
        // A new day starts today's count again and keeps the month.
        clock.advance(std::time::Duration::from_secs(86_400));
        spends(&a, 5);
        sa.sync(&a, 2.0).expect("synced");
        sb.sync(&b, 3.0).expect("synced");
        assert_eq!((b.spend().today, b.spend().month), (5, 65));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_shops_ai_and_buff_others_share_the_days_spend() {
        let d = dir("shop");
        let clock = Arc::new(FakeClock::new(WallTime {
            unix_ms: 1_794_744_000_000,
            utc_offset_secs: 0,
        }));
        let buff = client(&clock);
        let c: Arc<dyn Clock> = clock.clone();
        let shop = pyreal_automation::shop_with::<Command>(
            pyreal_automation::ShopSettings::default(),
            pyreal_automation::ai::AiSettings::default(),
            c,
        )
        .1;
        let mut sb = SharedSpend::open(&d, &buff);
        let mut ss = SharedSpend::open(&d, &shop);
        spends(&buff, 40);
        sb.sync(&buff, 0.0).expect("synced");
        ss.sync(&shop, 0.0).expect("synced");
        assert_eq!(shop.spend().today, 40, "the Shop sees Buff Others' spend");
        let mut s = shop.spend();
        s.today += 25;
        s.month += 25;
        s.replies += 1;
        shop.restore_spend(s);
        ss.sync(&shop, 0.5).expect("synced");
        sb.sync(&buff, 1.5).expect("synced");
        assert_eq!(buff.spend().today, 65, "and Buff Others the Shop's");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_lock_keeps_every_clients_addition_when_they_write_at_once() {
        let d = dir("lock");
        std::fs::create_dir_all(&d).expect("dir");
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let d = d.clone();
                std::thread::spawn(move || {
                    let s = SharedSpend {
                        file: d.join(FILE),
                        lock: d.join(LOCK),
                        seen: Spend::default(),
                        looked_at: None,
                    };
                    for _ in 0..100 {
                        s.locked(|sp| {
                            sp.today += 1;
                            Some(())
                        })
                        .expect("written");
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().expect("joined");
        }
        let file = Spend::read(&std::fs::read_to_string(d.join(FILE)).expect("file"));
        assert_eq!(file.today, 400);
        let _ = std::fs::remove_dir_all(&d);
    }
}
