use std::sync::{Arc, Mutex};

use tracing_subscriber::layer::SubscriberExt as _;

use super::*;
use crate::calls::{COMMANDS_MAX, DATA_FOLDER_MAX, HELP_CHARS};
use crate::slot::{LogShare, SlotState, LOG_BYTES, LOG_LINES};
use crate::storage::{FolderLimit, MemoryFiles, PluginFiles as _};

/// The client's log, in memory.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Log {
    /// What is logged from here to the guard's end, at the client's own level.
    fn hear(&self) -> tracing::subscriber::DefaultGuard {
        let to = self.clone();
        tracing::subscriber::set_default(
            tracing_subscriber::registry()
                .with(tracing_subscriber::filter::LevelFilter::INFO)
                .with(tracing_subscriber::fmt::layer().with_writer(move || to.clone())),
        )
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// A plugin that runs to its end however busy the computer is.
fn with_plugin(main: &str, files: MemoryFiles) -> Harness {
    let mut h = Harness::new(Vec::new());
    let mut config = HostConfig::new(
        "dereth-test",
        vec![HostCapability::Core, HostCapability::UiWindow],
    );
    config.limits.call_budget_ms = 60_000.0;
    config.limits.stop_ms = 0.0;
    h.host = PluginHost::new(
        config,
        Box::new(LuauEngine),
        Box::new(StaticSource {
            packages: vec![package("test.writer", main, "")],
        }),
        Box::new(MemoryStorage::default()),
    )
    .with_files(Box::new(files));
    h.host.load_all();
    h.frame();
    h
}

/// Behaviour: none (a plugin that writes until it is refused leaves its folder within the total)
#[test]
fn a_plugin_writes_until_its_data_folder_is_full() {
    let room = 6 << 20;
    let mut files = MemoryFiles::default();
    let held = vec![0; usize::try_from(DATA_FOLDER_MAX).unwrap() - room];
    files
        .files
        .insert(("test.writer".into(), "the player's.utl".into()), held);
    let main = r#"
        local text = string.rep("x", bit32.lshift(1, 20))
        local n = 0
        while true do
            local ok, why = pcall(files.save_data, "file" .. n, text)
            if not ok then print(n, why) break end
            n += 1
        end
        print("grown", (pcall(files.save_data, "file0", text .. "x")))
        print("replaced", (pcall(files.save_data, "file0", text)))
        print("published", (pcall(files.publish_data, "status", "x")))
        print("smaller", (pcall(files.save_data, "file0", "short")))
        print("published", (pcall(files.publish_data, "status", "x")))
    "#;
    let h = with_plugin(main, files);
    let said = h.console("test.writer");
    assert_eq!(said.len(), 6, "{said:?}");
    assert!(
        said[0].starts_with("6\t") && said[0].contains("at most 256 MiB together"),
        "{said:?}"
    );
    assert_eq!(
        said[1..],
        [
            "grown\tfalse",
            "replaced\ttrue",
            "published\tfalse",
            "smaller\ttrue",
            "published\ttrue"
        ]
    );
}

/// Behaviour: none (a folder the player filled past its total still takes a file that grows no
/// larger)
#[test]
fn a_folder_past_its_total_takes_only_what_grows_no_file() {
    let mut files = MemoryFiles::default();
    files.write("a", "big", &[0; 100]).unwrap();
    let limit = FolderLimit {
        files: 2,
        bytes: Some(50),
    };
    assert!(files.check_room("a", "big", 100, limit).is_ok());
    assert!(files.check_room("a", "big", 40, limit).is_ok());
    assert!(files.check_room("a", "big", 101, limit).is_err());
    assert!(files.check_room("a", "new", 1, limit).is_err());
    assert!(files.check_room("b", "new", 50, limit).is_ok());
    let any = FolderLimit {
        files: 1,
        bytes: None,
    };
    assert!(files.check_room("a", "big", 1000, any).is_ok());
    assert!(files.check_room("a", "new", 1, any).is_err());
}

/// Behaviour: none (a flood of lines in one turn leaves the log within the plugin's share, and
/// one line says how many were left out)
#[test]
fn a_flood_of_lines_stays_within_the_plugins_share_of_the_log() {
    for (text, lines) in [("short", 20_000), (&*"x".repeat(4000), 2_000)] {
        let log = Log::default();
        let heard = log.hear();
        let mut h = with_plugin(
            &format!("for i = 1, {lines} do print(\"{text}\") end"),
            MemoryFiles::default(),
        );
        let flood = log.text();
        let kept = flood.lines().filter(|l| l.contains(text)).count();
        assert!(kept > 0 && kept <= LOG_LINES, "{kept}");
        // Each line's own words beside its text: the level, the target and the plugin's id.
        assert!(
            flood.len() <= LOG_BYTES + LOG_LINES * 128,
            "{}",
            flood.len()
        );
        assert!(!flood.contains("left out"));
        h.time += 61.0;
        h.frame();
        h.frame();
        drop(heard);
        let all = log.text();
        let told: Vec<&str> = all.lines().filter(|l| l.contains("left out")).collect();
        let left_out = lines - kept - crate::calls::PRINTS_PER_FRAME;
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].contains(&format!("test.writer: {left_out} more lines")),
            "{told:?}"
        );
    }
}

/// Behaviour: none (one error's text cannot fill the log)
#[test]
fn a_huge_error_is_cut_in_the_log() {
    let log = Log::default();
    let heard = log.hear();
    let _h = with_plugin(
        "task.spawn(function() error(string.rep('x', 8000000)) end)",
        MemoryFiles::default(),
    );
    drop(heard);
    let len = log.text().len();
    assert!((1000..64 << 10).contains(&len), "{len}");
}

/// Behaviour: none (the client's own meta runner writes as it always has)
#[test]
fn the_meta_runner_is_held_to_no_share_of_the_log_and_no_folder_total() {
    let written = |id: &str, builtin: bool| {
        let log = Log::default();
        let heard = log.hear();
        let package = package(id, "", "");
        let manifest = package.host_manifest().expect("a manifest");
        let mut slot = SlotState::new(manifest, package, 0.0);
        slot.builtin = builtin;
        for _ in 0..LOG_LINES * 2 {
            slot.write_log(tracing::Level::WARN, "line");
        }
        slot.turn_log(61.0, false);
        drop(heard);
        (log.text().lines().count(), slot.folder_limit().bytes)
    };
    let runner = crate::automation::metas::RUNNER;
    assert_eq!(written(runner, true), (LOG_LINES * 2, None));
    assert_eq!(
        written("test.writer", false),
        (LOG_LINES + 1, Some(DATA_FOLDER_MAX))
    );
}

#[test]
fn a_share_of_the_log_begins_again_each_minute() {
    let mut share = LogShare::new(2, 10, 5.0);
    assert!(share.take(4) && !share.take(7) && share.take(6));
    assert!(!share.take(0));
    assert_eq!(share.turn(64.9), 0);
    assert!(!share.take(0));
    assert_eq!(share.turn(65.0), 3);
    assert!(share.take(10));
    assert_eq!(share.turn(125.0), 0);
}

/// Behaviour: none (a plugin adds commands until it is refused, and their help is cut)
#[test]
fn a_plugin_adds_commands_until_it_is_refused() {
    let main = r#"
        local help = string.rep("é", 100000)
        local n = 0
        while true do
            local ok, why = pcall(commands.add, "test" .. n, help, function() end)
            if not ok then print(n, why) break end
            n += 1
        end
        print("again", (pcall(commands.add, "test0", "short", function() end)))
        commands.remove("test1")
        print("room", (pcall(commands.add, "other", "short", function() end)))
    "#;
    let h = with_plugin(main, MemoryFiles::default());
    let said = h.console("test.writer");
    assert!(
        said[0].starts_with(&format!("{COMMANDS_MAX}\t"))
            && said[0].contains("at most 64 commands"),
        "{said:?}"
    );
    assert_eq!(said[1..], ["again\ttrue", "room\ttrue"]);
    let commands = h.host.commands();
    assert_eq!(commands.len(), COMMANDS_MAX);
    let longest = commands.iter().map(|c| c.help.chars().count()).max();
    assert_eq!(longest, Some(HELP_CHARS));
}
