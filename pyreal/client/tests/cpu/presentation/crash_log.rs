//! A run of the client that goes wrong keeps a log of its own in the settings folder's
//! `crash-logs` folder: a run that panics records the panic there before it dies, and a run that
//! fails says how it ended. The command line in it has the login's values hidden.
//!
//! Fixture: the client binary itself, started with its home folder (or its settings folder, by
//! name) pointed at a scratch folder, so the log lands there and not in the settings folder of
//! whoever runs the test. The panic and the failure both come before the client reads the dats or
//! opens a window, so no dats and no device are needed. The clean run, which needs both, is in the
//! `gpu` tier's `headless_settings`.

use std::path::{Path, PathBuf};

/// Where the client puts its crash logs under a home folder of `home`, per platform: the
/// settings folder's own rule, spelled out independently so a change to it breaks this test.
fn crash_log_dir_under(home: &Path) -> PathBuf {
    let root = if cfg!(windows) {
        // `APPDATA` is set to the home folder below.
        home.join("Pyreal")
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("Pyreal")
    } else {
        // `XDG_CONFIG_HOME` is set to the same absolute folder below, and wins over `HOME`.
        home.join("pyreal")
    };
    root.join("crash-logs")
}

///
/// The run is started, panics on purpose, and dies with the panic exit code; its log, named for
/// its process id, holds the start record first and the panic with a backtrace after it.
#[test]
fn a_run_that_panics_leaves_the_panic_in_its_crash_log() {
    let home = std::env::temp_dir().join(format!("pyreal-crash-log-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch home folder");

    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_pyreal"))
        .args([
            "--no-console",
            "-a",
            "crash-log-account",
            "-v",
            "crash-log-password",
            "--crash-test",
        ])
        // The home folder is what decides here, whatever the environment running the test names.
        .env_remove("PYREAL_SETTINGS_DIR")
        .env_remove("DERETH_SETTINGS_DIR")
        .env("USERPROFILE", &home)
        .env("APPDATA", &home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &home)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the client binary starts");
    let pid = child.id();
    let status = child.wait().expect("the client runs to its end");
    let mut stderr = String::new();
    if let Some(mut s) = child.stderr.take() {
        use std::io::Read as _;
        let _ = s.read_to_string(&mut stderr);
    }

    assert_eq!(
        status.code(),
        Some(101),
        "a panic still ends the run with the panic exit code; stderr was:\n{stderr}"
    );
    let log = crash_log_dir_under(&home).join(format!("pyreal-{pid}.log"));
    let text = std::fs::read_to_string(&log).unwrap_or_else(|e| {
        panic!(
            "the run's crash log {} was not written: {e}\nstderr was:\n{stderr}",
            log.display()
        )
    });
    let start = text
        .find("[START]")
        .expect("the log opens with the start record");
    let panic = text.find("[PANIC]").expect("the panic is recorded");
    assert!(
        start < panic,
        "the start is recorded before the panic:\n{text}"
    );
    assert!(
        text.contains("--crash-test"),
        "the panic's message is recorded:\n{text}"
    );
    assert!(
        !text.contains("[EXIT]"),
        "a run that panicked did not reach the end of its main:\n{text}"
    );
    assert!(
        !text.contains("crash-log-account") && !text.contains("crash-log-password"),
        "the account and password are not in the log:\n{text}"
    );
    assert!(
        text.contains(r#""-a", "***", "-v", "***""#),
        "the switches stay and their values are hidden:\n{text}"
    );
    let _ = std::fs::remove_dir_all(&home);
}

///
/// A run that fails -- here, given a dat folder with no dats in it -- exits with code 1 and keeps
/// its log, ending in the exit record. The run's settings folder is named by
/// `PYREAL_SETTINGS_DIR`, so the log is there and nothing of the client's is written under the
/// home folder.
#[test]
fn a_run_that_fails_keeps_its_crash_log_in_the_named_settings_folder() {
    let scratch =
        std::env::temp_dir().join(format!("pyreal-crash-log-fail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let (home, settings, no_dats) = (
        scratch.join("home"),
        scratch.join("settings"),
        scratch.join("no-dats"),
    );
    for dir in [&home, &no_dats] {
        std::fs::create_dir_all(dir).expect("a scratch folder");
    }

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_pyreal"))
        .args(["--no-console", "--headless", "--dat-dir"])
        .arg(&no_dats)
        .env("PYREAL_SETTINGS_DIR", &settings)
        .env("USERPROFILE", &home)
        .env("APPDATA", &home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &home)
        .output()
        .expect("the client binary starts");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr was:\n{stderr}");

    let logs: Vec<PathBuf> = std::fs::read_dir(settings.join("crash-logs"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    assert_eq!(
        logs.len(),
        1,
        "one log, in the named folder, its last lines in it: {logs:?}"
    );
    let text = std::fs::read_to_string(&logs[0]).expect("the log reads");
    assert!(text.contains("[START]"), "{text}");
    assert!(
        text.contains("[EXIT]") && text.contains("code=1"),
        "the failure's exit is recorded:\n{text}"
    );
    let written = written_under(&home);
    assert!(
        written.is_empty(),
        "nothing was written under the home folder: {written:?}"
    );
    let _ = std::fs::remove_dir_all(&scratch);
}

/// Graphics drivers' shader caches under a home folder: AMD's Windows driver writes
/// `.cache\AMD` there in any process that loads it, Mesa and NVIDIA's Linux drivers theirs.
const DRIVER_CACHES: &[&str] = &["AMD", "mesa_shader_cache", "mesa_shader_cache_db", "nvidia"];

/// What is in `home`, but for [`DRIVER_CACHES`] in its `.cache` folder.
fn written_under(home: &Path) -> Vec<PathBuf> {
    let listed = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .expect("listed")
            .flatten()
            .map(|e| e.path())
            .collect()
    };
    let mut written = Vec::new();
    for path in listed(home) {
        if path.file_name().is_some_and(|n| n == ".cache") && path.is_dir() {
            written.extend(listed(&path).into_iter().filter(|p| {
                !p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| DRIVER_CACHES.contains(&n))
            }));
        } else {
            written.push(path);
        }
    }
    written
}
