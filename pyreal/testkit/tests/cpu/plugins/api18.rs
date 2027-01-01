//! What a plugin that declares API 0.18 gets: a notice on the character screen with a log-out.
//! Plugins written for 0.17, and RynthSuite's own log-out words, leave none. Ported from Dereth
//! 3a0517e7c.

use pyreal_dat::testing::ScratchDir;
use pyreal_plugin_api::capability::HostCapability;
use pyreal_plugin_host::Package;
use pyreal_testkit::plugins::PluginRun;

const ID: &str = "test.leaver";

/// A plugin that declares `api` and runs `leave` at its command, in a world of its own.
fn run(mut run: PluginRun, api: &str, leave: &str) -> PluginRun {
    let manifest = format!(
        "id = \"{ID}\"\nname = \"Leaver\"\nversion = \"1.0.0\"\napi = \"{api}\"\n\
         [permissions]\n\"session.control\" = \"t\"\n"
    );
    let main = format!(
        "print(host.api, host.has(\"session.notice\"))\n\
         commands.add(\"farewell\", \"\", function() {leave} end)\n"
    );
    run.load(Package {
        origin: "leaver".into(),
        files: [
            ("plugin.toml".to_owned(), manifest.into_bytes()),
            ("main.lua".to_owned(), main.into_bytes()),
        ]
        .into(),
    });
    run.scripted_world("Tester", Vec::new());
    run.advance(0.5);
    run.type_line("/farewell");
    run.advance(0.5);
    run
}

/// What the run asked of the session, in order.
fn left(run: &PluginRun) -> Vec<String> {
    let mut moves = run.moves();
    moves.retain(|m| m == "log_off" || m.starts_with("notice "));
    moves
}

const SAYS: &str = "session.logout({ notice = \"Out of arrows\" })";

#[test]
fn a_plugin_for_0_18_loads_and_its_notice_goes_with_the_log_out() {
    let run = run(PluginRun::new(), "0.18", SAYS);
    assert_eq!(run.console(ID), ["0.18\ttrue"]);
    assert_eq!(left(&run), ["log_off", "notice Leaver: Out of arrows"]);
}

/// However a plugin for 0.17 called it: with nothing, or with something that is no table.
#[test]
fn a_plugin_for_0_17_logs_out_as_before_and_leaves_no_notice() {
    for leave in [
        "session.logout()",
        "session.logout(5)",
        "session.logout({})",
    ] {
        let run = run(PluginRun::new(), "0.17", leave);
        assert_eq!(run.console(ID), ["0.18\ttrue"], "{leave}");
        assert_eq!(left(&run), ["log_off"], "{leave}");
    }
}

#[test]
fn a_host_without_the_capability_logs_out_without_the_notice() {
    let host = PluginRun::with_config(|c| {
        c.capabilities
            .retain(|c| *c != HostCapability::SessionNotice);
    });
    let run = run(host, "0.18", SAYS);
    assert_eq!(run.console(ID), ["0.18\tfalse"]);
    assert_eq!(left(&run), ["log_off"]);
}

/// The automation's own `/mt logout` and a meta's are this one line.
#[test]
fn rynthsuites_log_out_word_leaves_no_notice() {
    let mut dir = ScratchDir::new("api18-mt-logout").expect("a scratch folder");
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world("Alba", Vec::new());
    run.advance(1.0);
    run.type_line("/mt logout");
    run.advance(1.0);
    assert_eq!(left(&run), ["log_off"], "{:?}", run.printed());
    dir.cleanup().expect("cleaned up");
}
