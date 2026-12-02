//! Linux's reading, from `/proc/self`: no system call of its own.

use crate::Usage;

/// The kernel's clock ticks a second, `sysconf(_SC_CLK_TCK)`, which is 100 on every Linux
/// architecture the client is built for.
const TICKS_PER_SEC: f64 = 100.0;

pub fn usage() -> Option<Usage> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    Some(Usage {
        cpu_secs: cpu_secs(&stat)?,
        memory_bytes: resident_bytes(&status)?,
        energy_joules: None,
    })
}

/// User and system time from `/proc/self/stat`, fields 14 and 15, counted after the name's
/// closing bracket because a name may hold spaces.
fn cpu_secs(stat: &str) -> Option<f64> {
    let after = stat.rsplit_once(')')?.1;
    let mut f = after.split_whitespace().skip(11);
    let user: u64 = f.next()?.parse().ok()?;
    let system: u64 = f.next()?.parse().ok()?;
    #[allow(clippy::cast_precision_loss)] // seconds
    Some((user + system) as f64 / TICKS_PER_SEC)
}

/// `VmRSS` from `/proc/self/status`, in bytes.
fn resident_bytes(status: &str) -> Option<u64> {
    let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_proc_files_read_as_seconds_and_bytes() {
        let stat = "1234 (my (odd) name) S 1 2 3 4 5 6 7 8 9 10 250 75 0 0";
        assert_eq!(super::cpu_secs(stat), Some(3.25));
        let status = "Name:\tpyreal\nVmRSS:\t  610000 kB\n";
        assert_eq!(super::resident_bytes(status), Some(610_000 * 1024));
    }
}
