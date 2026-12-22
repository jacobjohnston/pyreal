//! Several clients at once as real processes: two clients started headless at their front doors
//! with one settings folder find each other on the local peers, and a third, started as Play
//! Several starts one for a character whose account has no kept password, says so and shows on
//! the others' Clients lists as refused. No server is started and no password is read: the third
//! client is refused by its own front door before the secret store is asked.
//!
//! Headless frames are not paced, so a frame count is no measure of time: each client runs until
//! the test has read what it waits for in the logs, and is then stopped.
//!
//! Fixture: the client binary, the retail dats and a graphics device.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use pyreal_dat::testing::ScratchDir as Scratch;

/// How long the clients get to start and hear each other.
const PATIENCE: Duration = Duration::from_secs(90);

/// Frames enough to outlast [`PATIENCE`] on any machine; the test stops the clients before then.
const FRAMES: u32 = 1_000_000;

/// A client started headless at its front door in `settings`, its log in `log`.
fn client(settings: &Path, home: &Path, log: &Path, extra: &[&str]) -> Child {
    let exe = env!("CARGO_BIN_EXE_pyreal");
    Command::new(exe)
        .args([
            "--no-console",
            "--headless",
            "--front-door",
            "--no-sound",
            "--frames",
            &FRAMES.to_string(),
        ])
        .arg("--prefs")
        .arg(settings.join("UserPreferences.ini"))
        .arg("--dat-dir")
        .arg(pyreal_dat::testing::dat_dir())
        .args(extra)
        .env_remove("PYREAL_SETTINGS_DIR")
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("APPDATA", home)
        .env("XDG_CONFIG_HOME", home)
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(log).expect("a log"))
        .stderr(std::fs::File::create(log.with_extension("err")).expect("a log"))
        .spawn()
        .unwrap_or_else(|e| panic!("spawning {exe}: {e}"))
}

/// The running clients, stopped when the test ends however it ends.
struct Clients(Vec<(&'static str, Child)>);

impl Clients {
    /// Panics if a client has ended on its own: each runs until the test stops it.
    fn all_running(&mut self) {
        for (name, child) in &mut self.0 {
            if let Some(status) = child.try_wait().expect("its status") {
                panic!("client {name} ended with {status:?} before the test was done");
            }
        }
    }
}

impl Drop for Clients {
    fn drop(&mut self) {
        for (_, child) in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn lines(log: &Path) -> Vec<String> {
    let mut all = std::fs::read_to_string(log).unwrap_or_default();
    all.push_str(&std::fs::read_to_string(log.with_extension("err")).unwrap_or_default());
    all.lines()
        .filter(|l| {
            l.contains("the Clients list:") || l.contains("No saved password for this account")
        })
        .map(str::to_owned)
        .collect()
}

fn heard(l: &[String], pid: u32, what: &str) -> bool {
    l.iter().any(|s| s.contains(&format!("{pid} {what}")))
}

/// Wait until `done` holds for the logs as they are, or fail with `what` and the logs.
fn wait_for(
    clients: &mut Clients,
    logs: &[&Path],
    what: &str,
    done: impl Fn(&[Vec<String>]) -> bool,
) {
    let start = Instant::now();
    loop {
        let read: Vec<Vec<String>> = logs.iter().map(|l| lines(l)).collect();
        if done(&read) {
            return;
        }
        assert!(
            start.elapsed() < PATIENCE,
            "{what}, not seen in {PATIENCE:?}: {read:?}"
        );
        clients.all_running();
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn two_headless_clients_find_each_other_and_a_refused_one_shows_on_their_lists() {
    let scratch = Scratch::new("several-clients").expect("a scratch folder");
    let settings = scratch.path().join("settings");
    let home = scratch.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let (a_log, b_log, c_log) = (
        scratch.path().join("a.log"),
        scratch.path().join("b.log"),
        scratch.path().join("c.log"),
    );
    let mut clients = Clients(Vec::new());
    clients.0.push(("a", client(&settings, &home, &a_log, &[])));
    clients.0.push(("b", client(&settings, &home, &b_log, &[])));
    let (a_pid, b_pid) = (clients.0[0].1.id(), clients.0[1].1.id());
    wait_for(
        &mut clients,
        &[&a_log, &b_log],
        "a and b hear each other at the server list",
        |l| {
            heard(&l[0], b_pid, "a client at the server list")
                && heard(&l[1], a_pid, "a client at the server list")
        },
    );
    clients.0.push((
        "c",
        client(
            &settings,
            &home,
            &c_log,
            &[
                "--play-world",
                "custom-1",
                "--play-account",
                "acct",
                "--play-character",
                "Aldric",
            ],
        ),
    ));
    let c_pid = clients.0[2].1.id();
    wait_for(
        &mut clients,
        &[&a_log, &b_log, &c_log],
        "the third hears both, says why it can't sign in, and both show it refused",
        |l| {
            heard(&l[2], a_pid, "a client")
                && heard(&l[2], b_pid, "a client")
                && l[2]
                    .iter()
                    .any(|s| s.contains("No saved password for this account"))
                && heard(&l[0], c_pid, "Aldric refused")
                && heard(&l[1], c_pid, "Aldric refused")
        },
    );
    clients.all_running();
    drop(clients);
    // The third saved nothing over the player's worlds: no account was added for it.
    let worlds = std::fs::read_to_string(settings.join("worlds.json")).unwrap_or_default();
    assert!(!worlds.contains("\"acct\""), "{worlds}");
}
