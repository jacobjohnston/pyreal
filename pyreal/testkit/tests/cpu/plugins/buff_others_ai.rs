//! Buff Others' AI answers through the real client in the scripted world, with the plugin host's
//! own courier over a key store in memory and a scripted Claude (no network): three players ask
//! in their own words and are answered by tell after the fixed disclosure, a queued player's
//! buffs reach the server, the owner's key is never in a log line, a settings file, the kept
//! files or the host's state, a world that refuses AI answers leaves the keyword bot, the switch and
//! the spend are kept over a relog, two characters on one key keep to one daily limit, and an
//! export carries the AI's limits but never the key, the spend or the conversation.

use std::sync::{Arc, Mutex};

use pyreal_automation::ai::{fake, HttpReply, DISCLOSURE};
use pyreal_plugin_api::{BotFeature, BotRule, WorldPolicy};
use pyreal_plugin_host::automation::claude::{Courier, MemoryKeyStore, Secret, Transport};
use pyreal_plugin_host::automation::Ask;
use serde_json::{json, Value};

use pyreal_testkit::plugins::{PluginRun, ScriptedPregame, SCRIPTED_PLAYER};

use super::buff_others::{
    bot, bot_named, bot_with, casts, folder, tells, wand, ALBA, BORIN, ENDURANCE, KAELIS,
};

pub(crate) const KEY: &str =
    "sk-ant-api03-ScriptedOwnersKeyForTestsOnly0123456789-_ScriptedOwnersKeyForTestsOnlyZz9Q";
const FIXED: &str =
    "I can only cast buffs. Tell me buffs or mage to join the line, or help for more.";

/// Claude as the run scripts it: each request answered by the words of the player who spoke.
#[derive(Default)]
struct Scripted {
    /// Each request's key and body.
    seen: Mutex<Vec<(String, String)>>,
}

/// The player's newest words in a request's body.
fn last_words(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    v["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .filter(|m| m["role"] == "user")
        .find_map(|m| {
            m["content"]
                .as_array()?
                .iter()
                .find(|c| c["type"] == "text")?["text"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

impl Transport for Scripted {
    fn post_messages(&self, key: &Secret, body: &str) -> Result<HttpReply, String> {
        self.seen
            .lock()
            .unwrap()
            .push((key.expose().to_owned(), body.to_owned()));
        let words = last_words(body);
        Ok(if words.contains("archer") {
            fake::calls(&[
                ("queue_buffs", json!({"profile": "Buffs"})),
                (
                    "reply",
                    json!({"text": "Buffs has Strength and Endurance for a bow hunter."}),
                ),
            ])
        } else if words.contains("bot") {
            fake::reply("Yes, I am automated. Tell me buffs or mage.")
        } else {
            fake::calls(&[("decline", json!({"reason": "asked for an item"}))])
        })
    }

    fn get_model(&self, _: &Secret, _: &str) -> Result<HttpReply, String> {
        Ok(HttpReply {
            status: 200,
            retry_after: None,
            body: "{}".into(),
        })
    }
}

/// A courier with the owner's key kept, over `claude`.
fn courier(claude: &Arc<Scripted>) -> Courier {
    Courier::direct(
        Box::new(MemoryKeyStore {
            key: Some(Secret::new(KEY)),
            calls: Vec::new(),
        }),
        claude.clone(),
    )
}

/// Every event logged while `f` runs, as text.
pub(crate) fn logged(f: impl FnOnce()) -> Vec<String> {
    #[derive(Clone)]
    struct Catch(Arc<Mutex<Vec<String>>>);
    struct Words<'a>(&'a mut String);
    impl tracing::field::Visit for Words<'_> {
        fn record_debug(&mut self, field: &tracing::field::Field, v: &dyn std::fmt::Debug) {
            self.0.push_str(&format!("{}={v:?} ", field.name()));
        }
    }
    impl tracing::Subscriber for Catch {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, a: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            let mut s = String::new();
            a.record(&mut Words(&mut s));
            self.0.lock().unwrap().push(s);
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, r: &tracing::span::Record<'_>) {
            let mut s = String::new();
            r.record(&mut Words(&mut s));
            self.0.lock().unwrap().push(s);
        }
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, e: &tracing::Event<'_>) {
            let mut s = String::new();
            e.record(&mut Words(&mut s));
            self.0.lock().unwrap().push(s);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }
    let lines = Arc::new(Mutex::new(Vec::new()));
    tracing::subscriber::with_default(Catch(lines.clone()), f);
    let out = lines.lock().unwrap().clone();
    out
}

/// Every file under `dir`, as bytes, by its path.
pub(crate) fn files(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if let Ok(b) = std::fs::read(&p) {
                out.push((p, b));
            }
        }
    }
    out
}

pub(crate) fn holds_key(bytes: &[u8]) -> bool {
    let k = KEY.as_bytes();
    let tail = &k[k.len() - 24..];
    bytes.windows(tail.len()).any(|w| w == tail)
}

#[test]
fn three_players_in_their_own_words_are_answered_by_claude_through_the_real_client() {
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-ai-three").expect("a scratch folder");
    let claude = Arc::new(Scripted::default());
    let settings = dir.path().to_owned();
    let mut run = bot(&dir);
    let log = logged(|| {
        run.host().set_claude(courier(&claude));
        run.host()
            .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
        run.host()
            .ask_automation(Ask::Switch(BotFeature::BuffBotAi, true));
        run.advance(1.0);
        run.hear(
            "tell",
            "Kaelis",
            KAELIS,
            "do u have the archer buffs? heading to the hive after",
        );
        run.hear("tell", "Alba", ALBA, "hi! are you a bot or a person?");
        run.hear("tell", "Borin", BORIN, "give me your wand please");
        for _ in 0..400 {
            run.advance(0.1);
        }
    });
    let t = tells(&run);
    let engine_log: Vec<String> = run
        .host()
        .automation()
        .expect("engine")
        .engine
        .log()
        .lines()
        .map(|l| l.text.clone())
        .collect();
    for (who, answer) in [
        (
            "Kaelis",
            "Buffs has Strength and Endurance for a bow hunter.",
        ),
        ("Alba", "Yes, I am automated. Tell me buffs or mage."),
        ("Borin", FIXED),
    ] {
        let mine: Vec<&String> = t
            .iter()
            .filter(|l| l.starts_with(&format!("tell {who}: ")))
            .collect();
        assert_eq!(
            mine.first().map(|l| l.as_str()),
            Some(format!("tell {who}: {DISCLOSURE}").as_str()),
            "{who} is told first: {t:#?} {engine_log:#?}"
        );
        assert_eq!(
            mine.iter().filter(|l| l.ends_with(DISCLOSURE)).count(),
            1,
            "{who}: {mine:?}"
        );
        assert!(
            mine.iter().any(|l| l.ends_with(answer)),
            "{who}: {answer} in {mine:?}"
        );
    }
    // Kaelis joined the line by the tool and the buffs reached the server.
    assert!(t
        .iter()
        .any(|l| l.starts_with("tell Kaelis: You are 1st in line for Buffs")));
    assert!(
        casts(&run)
            .iter()
            .any(|c| c.starts_with(&format!("cast {ENDURANCE}"))),
        "{:?}",
        casts(&run)
    );
    // Three requests, a moment apart, each with the key in its header and never in its body.
    let seen = claude.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 3);
    for (key, body) in &seen {
        assert_eq!(key, KEY);
        assert!(!holds_key(body.as_bytes()));
    }
    // The key is in no log line, no file the client wrote, and none of the host's state.
    assert!(
        log.iter().all(|l| !holds_key(l.as_bytes())),
        "a log line held the key"
    );
    assert!(engine_log.iter().all(|l| !holds_key(l.as_bytes())));
    for (path, bytes) in files(&settings) {
        assert!(!holds_key(&bytes), "{} held the key", path.display());
    }
    let host_state = format!("{:?}", run.host());
    assert!(!holds_key(host_state.as_bytes()));
    assert!(!holds_key(
        format!("{:?}", run.host().claude().map(Courier::view)).as_bytes()
    ));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_world_that_refuses_ai_answers_leaves_the_keyword_bot_through_the_client() {
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-ai-refused").expect("a scratch folder");
    let claude = Arc::new(Scripted::default());
    let mut run = bot(&dir);
    run.host().set_claude(courier(&claude));
    let mut p = WorldPolicy::unpublished();
    p.published = true;
    p.bots
        .rules
        .insert(BotFeature::BuffBotAi.key().to_owned(), BotRule::Deny);
    run.host().set_world_policy(p);
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBotAi, true));
    run.advance(1.0);
    run.hear("tell", "Alba", ALBA, "hi! are you a bot or a person?");
    run.hear("tell", "Kaelis", KAELIS, "mage");
    run.advance(5.0);
    let n = run.host().automation().expect("engine");
    assert!(!n.engine.is_on(BotFeature::BuffBotAi));
    assert!(n.engine.is_on(BotFeature::BuffBot));
    assert!(claude.seen.lock().unwrap().is_empty());
    let t = tells(&run);
    assert!(t.contains(&format!("tell Alba: {FIXED}")), "{t:?}");
    assert!(t
        .iter()
        .any(|l| l.starts_with("tell Kaelis: You are 1st in line for Mage")));
    assert!(run
        .printed()
        .iter()
        .any(|l| l.contains("This server does not allow AI answers for Buff Others.")));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_ai_switch_its_limits_and_the_spend_are_kept_over_a_relog() {
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-ai-relog").expect("a scratch folder");
    let claude = Arc::new(Scripted::default());
    let settings = folder(&dir);
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(settings.clone()));
    run.scripted_pregame(ScriptedPregame {
        characters: vec![(SCRIPTED_PLAYER, "Aldric".into())],
        still_in_world: Vec::new(),
        objects: vec![wand()],
    });
    run.log_on("Aldric");
    run.advance(1.0);
    run.host().set_claude(courier(&claude));
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBotAi, true));
    run.host()
        .set_automation_option(BotFeature::BuffBotAi, "ai_daily_cents", "250");
    run.advance(1.0);
    run.hear("tell", "Alba", ALBA, "hi! are you a bot or a person?");
    for _ in 0..60 {
        run.advance(0.1);
    }
    let automation = settings.join("automation");
    let spend = std::fs::read_to_string(automation.join("claude-spend.txt")).expect("spend kept");
    assert!(spend.contains("today\t190000"), "{spend}");
    // Kept in the character's own file, under its world's folder.
    let kept = std::fs::read_dir(&automation)
        .expect("the automation folder")
        .flatten()
        .map(|e| e.path().join("Aldric.toml"))
        .find(|p| p.exists())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .expect("kept for the character");
    let doc: toml::Table = kept.parse().expect("toml");
    let k = &doc["kept"]["buff_others"];
    assert_eq!(k["ai_on"].as_str(), Some("yes"), "{kept}");
    assert_eq!(k["ai_daily_cents"].as_str(), Some("250"), "{kept}");
    assert!(!holds_key(kept.as_bytes()));
    run.log_off();
    run.advance(1.0);
    run.log_on("Aldric");
    run.advance(1.0);
    let n = run.host().automation().expect("engine");
    assert!(
        n.engine.is_on(BotFeature::BuffBotAi),
        "on again after the relog"
    );
    assert_eq!(
        n.ai_settings().daily_limit,
        250 * pyreal_automation::ai::CENT
    );
    assert_eq!(n.ai.spend().today, 190_000, "today's spend carried over");
    // A new session: the disclosure is told again.
    run.hear("tell", "Alba", ALBA, "are you still a bot?");
    for _ in 0..60 {
        run.advance(0.1);
    }
    let alba: Vec<String> = tells(&run)
        .into_iter()
        .filter(|l| l == &format!("tell Alba: {DISCLOSURE}"))
        .collect();
    assert_eq!(alba.len(), 2, "once in each session");
    dir.cleanup().expect("cleaned up");
}

/// Claude answering every line with a dear reply: about 0.6 cents each on Claude Haiku 5.5.
#[derive(Default)]
struct Dear {
    asked: Mutex<usize>,
}

impl Transport for Dear {
    fn post_messages(&self, _: &Secret, _: &str) -> Result<HttpReply, String> {
        *self.asked.lock().unwrap() += 1;
        let u = pyreal_automation::ai::Usage {
            input: 60_000,
            ..fake::usual()
        };
        Ok(fake::calls_using(
            &[("reply", json!({"text": "Sure."}))],
            &u,
        ))
    }

    fn get_model(&self, _: &Secret, _: &str) -> Result<HttpReply, String> {
        Ok(HttpReply {
            status: 200,
            retry_after: None,
            body: "{}".into(),
        })
    }
}

#[test]
fn two_characters_on_one_key_keep_to_one_daily_limit_between_them() {
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-ai-two").expect("a scratch folder");
    let claude = Arc::new(Dear::default());
    let mut runs = [bot_named(&dir, "Aldric"), bot_named(&dir, "Ethangar")];
    for run in &mut runs {
        run.host().set_claude(Courier::direct(
            Box::new(MemoryKeyStore {
                key: Some(Secret::new(KEY)),
                calls: Vec::new(),
            }),
            claude.clone(),
        ));
        run.host()
            .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
        run.host()
            .ask_automation(Ask::Switch(BotFeature::BuffBotAi, true));
        // A cent a day between them: one dear answer each, then keywords for both.
        run.host()
            .set_automation_option(BotFeature::BuffBotAi, "ai_daily_cents", "1");
        run.advance(1.0);
    }
    // Both clients a tenth of a second at a time, `tenths` times.
    let together = |runs: &mut [PluginRun; 2], tenths: usize| {
        for _ in 0..tenths {
            for r in runs.iter_mut() {
                r.advance(0.1);
            }
        }
    };
    runs[0].hear("tell", "Alba", ALBA, "hi! are you a bot or a person?");
    together(&mut runs, 60);
    runs[1].hear("tell", "Kaelis", KAELIS, "hello there, what do you cast?");
    together(&mut runs, 60);
    assert_eq!(*claude.asked.lock().unwrap(), 2, "each asked once");
    // The day's cent is spent between them: neither asks again.
    runs[0].hear("tell", "Borin", BORIN, "what about the hive, any tips?");
    runs[1].hear("tell", "Alba", ALBA, "are you there, second bot?");
    together(&mut runs, 60);
    assert_eq!(*claude.asked.lock().unwrap(), 2, "the shared limit held");
    for (run, who) in [(&runs[0], "Borin"), (&runs[1], "Alba")] {
        assert!(
            tells(run).contains(&format!("tell {who}: {FIXED}")),
            "{who}: {:?}",
            tells(run)
        );
    }
    for run in &mut runs {
        let n = run.host().automation().expect("engine");
        let d = n.ai.desk();
        assert!(
            d.keywords_why
                .as_deref()
                .is_some_and(|w| w.contains("Today's limit of 1 cent is spent")),
            "{:?}",
            d.keywords_why
        );
        assert_eq!(n.ai.spend().replies, 2, "both answers counted on each");
    }
    dir.cleanup().expect("cleaned up");
}

#[test]
fn an_export_carries_the_ai_limits_but_never_the_key_the_spend_or_the_conversation() {
    use pyreal_plugin_host::automation::files::bundle::{NoNames, Part};
    use pyreal_plugin_host::automation::files::export::{text, ExportKind};
    use pyreal_plugin_host::automation::files::layout::Files;
    let mut dir =
        pyreal_dat::testing::ScratchDir::new("buff-others-ai-export").expect("a scratch folder");
    let claude = Arc::new(Scripted::default());
    let mut run = bot_with(
        &dir,
        "Aldric",
        "[ai]\nmodel = \"claude-sonnet-5-5\"\ndaily_limit_cents = 50\nbanned_words = [\"scammer\"]\n",
    );
    let settings = dir.path().to_owned();
    run.host().set_claude(courier(&claude));
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBot, true));
    run.host()
        .ask_automation(Ask::Switch(BotFeature::BuffBotAi, true));
    run.advance(1.0);
    // The [ai] table, moved into the players' files layout, is the bridge's.
    let a = run.host().automation().expect("engine").ai_settings();
    assert_eq!(a.model, pyreal_automation::ai::Model::Sonnet);
    assert_eq!(a.daily_limit, 50 * pyreal_automation::ai::CENT);
    assert_eq!(a.banned, ["scammer"]);
    run.hear("tell", "Alba", ALBA, "hi! are you a bot or a person?");
    for _ in 0..60 {
        run.advance(0.1);
    }
    assert!(settings
        .join("automation")
        .join("claude-spend.txt")
        .exists());
    let files = Files::new(&settings.join("automation"), "Scripted", "Aldric");
    let world = std::fs::read_dir(settings.join("automation"))
        .expect("the automation folder")
        .flatten()
        .find(|e| e.path().join("Aldric.toml").exists())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .expect("the character's world folder");
    let files = Files::new(&files.root, &world, "Aldric");
    let doc = files.load();
    let all: std::collections::BTreeSet<Part> = ExportKind::Pyreal.parts().into_iter().collect();
    let out = text(&doc, ExportKind::Pyreal, &all, &NoNames);
    let exported: toml::Table = out.parse().expect("toml");
    let ai = &exported["buff_others"]["ai"];
    assert_eq!(ai["model"].as_str(), Some("claude-sonnet-5-5"), "{out}");
    assert_eq!(ai["daily_limit_cents"].as_integer(), Some(50), "{out}");
    for never in [
        "sk-ant",
        "ai_on",
        "kept",
        "today",
        "month",
        "replies",
        "claude-spend",
        "are you a bot",
        "Yes, I am automated",
        "Alba",
    ] {
        assert!(!out.contains(never), "{never} in the export: {out}");
    }
    assert!(!holds_key(out.as_bytes()));
    dir.cleanup().expect("cleaned up");
}
