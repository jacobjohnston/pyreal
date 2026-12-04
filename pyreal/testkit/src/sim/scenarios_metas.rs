//! The Metas tab and what a switch keeps on: a meta from the metas folder follows automation's
//! pause, Auto-Combat keeps Auto-Heal and Auto-Buff on, a meta's option lines rest features, a
//! chain is as strict as its strictest part, and `/vt meta load` chooses from the folder.

use pyreal_plugin_api::{BotFeature, BotRule, PolicyOrigin, PolicySource, WorldPolicy};
use pyreal_plugin_host::automation::metas::MetaAsk;
use pyreal_plugin_host::automation::Ask;

use super::kit::{drudge, fighter, ring};
use super::scenario::{Activity, Pace, Scenario};
use super::{Report, Sim, Spec};

use Activity as A;
use BotFeature as F;

/// The metas scenarios.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "metas-follow-the-pause",
        about: "A meta from the metas folder says a line every 5 s: lines go out while it runs, none while automation is paused, again after the resume with its state's clock counted from the resume, and Stop All turns its switch off.",
        features: &[F::Combat],
        activities: &[A::Metas],
        rows: &["session:155"],
        gap: None,
        run: metas_follow_the_pause,
    },
    Scenario {
        name: "combat-keeps-heal-and-buff-on",
        about: "Auto-Combat turns Auto-Heal and Auto-Buff on and keeps them on while it fights; turning it off puts back only what it turned on.",
        features: &[F::Combat, F::Vitals, F::SelfBuff],
        activities: &[A::AutoHeal, A::AutoBuff],
        rows: &[],
        gap: None,
        run: combat_keeps_heal_and_buff_on,
    },
    Scenario {
        name: "meta-rests-combat-while-selling",
        about: "A meta's state Sell sets EnableCombat off: Auto-Combat rests with its switch on and attacks nothing beside a drudge, then fights again when the state Hunt sets it on.",
        features: &[F::Combat],
        activities: &[A::Metas],
        rows: &[],
        gap: None,
        run: meta_rests_combat_while_selling,
    },
    Scenario {
        name: "combat-refused-where-heal-is-not-allowed",
        about: "On a world that denies Auto-Heal, neither Auto-Combat nor a meta turns on, and both say why.",
        features: &[F::Combat, F::Vitals],
        activities: &[A::Metas],
        rows: &[],
        gap: None,
        run: combat_refused_where_heal_is_not_allowed,
    },
    Scenario {
        name: "metas-load-from-the-folder",
        about: "Choosing a meta from the folder reads it and shows its report, and nothing runs until its switch is on.",
        features: &[F::Combat],
        activities: &[A::Metas],
        rows: &[],
        gap: None,
        run: metas_load_from_the_folder,
    },
    Scenario {
        name: "vt-meta-load",
        about: "/vt meta load chooses a meta from the folder by name and turns it on, a name it can't find lists the metas there are, and /vt setmetastate moves it.",
        features: &[F::Combat],
        activities: &[A::Metas],
        rows: &[],
        gap: None,
        run: vt_meta_load,
    },
];

/// Two states that hand over every 5 s, each saying a line as it goes.
const TICKER: &str = "STATE: {Default}\n\
\tIF:\tSecsInStateGE 5\n\
\t\tDO:\tDoAll\n\
\t\t\tChat {tick}\n\
\t\t\tSetState {Other}\n\
STATE: {Other}\n\
\tIF:\tSecsInStateGE 5\n\
\t\tDO:\tDoAll\n\
\t\t\tChat {tock}\n\
\t\t\tSetState {Default}\n";

/// Sell first, resting Auto-Combat for 15 s, then Hunt.
const SELLER: &str = "STATE: {Default}\n\
\tIF:\tAlways\n\
\t\tDO:\tSetState {Sell}\n\
STATE: {Sell}\n\
\tIF:\tAlways\n\
\t\tDO:\tSetOpt {EnableCombat} {False}\n\
\tIF:\tSecsInStateGE 15\n\
\t\tDO:\tSetState {Hunt}\n\
STATE: {Hunt}\n\
\tIF:\tAlways\n\
\t\tDO:\tSetOpt {EnableCombat} {True}\n";

fn with_metas(mut spec: Spec, metas: &[(&str, &str)]) -> Spec {
    for (file, text) in metas {
        spec.files
            .push((format!("metas/{file}"), (*text).to_owned()));
    }
    spec
}

/// The lines the character said, with their times.
fn said(sim: &Sim) -> Vec<f64> {
    sim.sent_at
        .iter()
        .filter(|(_, l)| l == "say tick" || l == "say tock")
        .map(|(t, _)| *t)
        .collect()
}

fn attacks_between(sim: &Sim, from: f64, to: f64) -> usize {
    sim.sent_at
        .iter()
        .filter(|(t, l)| *t >= from && *t < to && l.starts_with("melee_attack"))
        .count()
}

fn meta_on(sim: &mut Sim) -> bool {
    sim.run
        .host()
        .automation()
        .is_some_and(|n| n.engine.meta().is_some())
}

/// Choose `file` and turn it on, as the Metas tab does.
fn choose_and_turn_on(sim: &mut Sim, file: &str) {
    let r = sim.run.host().meta_ask(MetaAsk::Choose(file.to_owned()));
    sim.check("the meta is chosen", r.is_ok(), format!("{r:?}"));
    sim.run_for(1.0);
    let r = sim.run.host().meta_ask(MetaAsk::Switch(true));
    sim.check("the meta's switch goes on", r.is_ok(), format!("{r:?}"));
    sim.run_for(1.0);
}

fn feature(sim: &mut Sim, f: BotFeature) -> Option<pyreal_automation::FeatureStatus> {
    sim.run
        .host()
        .automation()
        .and_then(|n| n.engine.status().feature(f).cloned())
}

fn metas_follow_the_pause(pace: &Pace) -> Report {
    let spec = with_metas(
        Spec::new("metas-follow-the-pause"),
        &[("Ticker.af", TICKER)],
    );
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    choose_and_turn_on(&mut sim, "Ticker.af");
    sim.run_for(21.0);
    let running = said(&sim).len();
    sim.check(
        "lines go out while it runs",
        running >= 3,
        format!("{running} lines: {}", sim.log_tail(6)),
    );
    sim.run.host().ask_automation(Ask::Pause);
    sim.run_for(0.5);
    let at_pause = said(&sim).len();
    sim.run_for(30.0);
    let paused = said(&sim).len() - at_pause;
    sim.check("none while paused", paused == 0, format!("{paused} lines"));
    sim.run.host().ask_automation(Ask::Resume);
    sim.run_for(0.1);
    let resumed_at = sim.run.now();
    sim.run_for(16.0);
    let after: Vec<f64> = said(&sim)
        .into_iter()
        .filter(|t| *t >= resumed_at)
        .collect();
    sim.check(
        "lines again after the resume",
        after.len() >= 2,
        format!("{after:?}"),
    );
    let first = after.first().map_or(f64::MAX, |t| t - resumed_at);
    sim.check(
        "the state's clock counts from the resume",
        (4.5..=6.0).contains(&first),
        format!("first line {first:.1} s after the resume"),
    );
    let changes = sim
        .metrics
        .log
        .iter()
        .filter(|l| l.text.starts_with("Meta: Went to state"))
        .count();
    sim.check(
        "the log says each change of state",
        changes >= 4,
        sim.log_tail(6),
    );
    sim.run.host().ask_automation(Ask::StopAll);
    sim.run_for(0.5);
    let off = !meta_on(&mut sim);
    sim.check("Stop All turns its switch off", off, sim.log_tail(4));
    let at_stop = said(&sim).len();
    sim.run_for(15.0);
    let stopped = said(&sim).len() - at_stop;
    sim.check(
        "none after Stop All",
        stopped == 0,
        format!("{stopped} lines"),
    );
    sim.finish()
}

fn combat_keeps_heal_and_buff_on(pace: &Pace) -> Report {
    let mut sim = Sim::new(pace, fighter("combat-keeps-heal-and-buff-on"));
    let ids = ring(&mut sim, &drudge(), 2, 14.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_for(1.0);
    let heal = sim.is_on(F::Vitals);
    let buff = sim.is_on(F::SelfBuff);
    sim.check(
        "Auto-Heal and Auto-Buff come on with Auto-Combat",
        heal && buff,
        sim.log_tail(4),
    );
    let kept = feature(&mut sim, F::Vitals).and_then(|f| f.kept_for);
    sim.check(
        "Auto-Heal says it is kept on for Auto-Combat",
        kept.as_deref() == Some("Auto-Combat"),
        format!("{kept:?}"),
    );
    sim.switch(F::Vitals, false);
    sim.run_for(0.5);
    let still = sim.is_on(F::Vitals);
    sim.check(
        "Auto-Heal can't be turned off while Auto-Combat runs",
        still,
        format!("{:?}", sim.run.printed()),
    );
    let all_dead = sim.run_until(120.0, |s| {
        ids.iter().all(|id| !s.world.mobs.contains_key(id))
    });
    sim.check("the fight goes on", all_dead, sim.log_tail(6));
    sim.switch(F::Combat, false);
    sim.run_for(0.5);
    let gone = !sim.is_on(F::Vitals) && !sim.is_on(F::SelfBuff);
    sim.check(
        "turning Auto-Combat off turns off what it turned on",
        gone,
        sim.log_tail(4),
    );
    // Auto-Heal switched on by the player stays on after Auto-Combat goes off.
    sim.switch(F::Vitals, true);
    sim.switch(F::Combat, true);
    sim.run_for(0.5);
    sim.switch(F::Combat, false);
    sim.run_for(0.5);
    let kept = sim.is_on(F::Vitals) && !sim.is_on(F::SelfBuff);
    sim.check("the player's own Auto-Heal stays on", kept, sim.log_tail(4));
    sim.finish()
}

fn meta_rests_combat_while_selling(pace: &Pace) -> Report {
    let spec = with_metas(
        fighter("meta-rests-combat-while-selling"),
        &[("Seller.af", SELLER)],
    );
    let mut sim = Sim::new(pace, spec);
    ring(&mut sim, &drudge(), 1, 6.0);
    sim.run_for(0.5);
    choose_and_turn_on(&mut sim, "Seller.af");
    sim.run_for(1.0);
    let start = sim.run.now();
    sim.run_for(2.0);
    let on = sim.is_on(F::Combat);
    let resting = feature(&mut sim, F::Combat).and_then(|f| f.resting);
    sim.check(
        "Auto-Combat rests with its switch on",
        on && resting.as_deref() == Some("Resting: the meta's state Sell turned fighting off."),
        format!("on {on}, {resting:?}: {}", sim.log_tail(6)),
    );
    sim.run_for(9.0);
    let sell_end = sim.run.now();
    let attacked = attacks_between(&sim, start, sell_end);
    sim.check(
        "nothing is attacked while it rests",
        attacked == 0,
        format!("{attacked} attacks"),
    );
    sim.run_for(25.0);
    let resting = feature(&mut sim, F::Combat).and_then(|f| f.resting);
    let fought = attacks_between(&sim, sell_end, sim.run.now());
    sim.check(
        "Auto-Combat fights again in the state Hunt",
        resting.is_none() && fought > 0,
        format!("{resting:?}, {fought} attacks: {}", sim.log_tail(6)),
    );
    sim.finish()
}

fn combat_refused_where_heal_is_not_allowed(pace: &Pace) -> Report {
    let spec = with_metas(
        fighter("combat-refused-where-heal-is-not-allowed"),
        &[("Ticker.af", TICKER)],
    );
    let mut sim = Sim::new(pace, spec);
    let mut p = WorldPolicy::unpublished();
    p.published = true;
    p.default = pyreal_plugin_api::DomainRule::Allow;
    p.bots
        .rules
        .insert(F::Vitals.key().to_owned(), BotRule::Deny);
    sim.run
        .host()
        .set_world_policy_from(p, PolicyOrigin::new(PolicySource::Server, None, Some(1)));
    ring(&mut sim, &drudge(), 1, 8.0);
    sim.run_for(0.5);
    sim.switch(F::Combat, true);
    sim.run_for(1.0);
    let said_why = sim
        .metrics
        .log
        .iter()
        .any(|l| l.text == "Auto-Combat was not turned on. Auto-Combat needs Auto-Heal, which this server doesn't allow.");
    let refused = !sim.is_on(F::Combat) && said_why;
    let tail = sim.log_tail(4);
    sim.check("Auto-Combat isn't turned on, and says why", refused, tail);
    let _ = sim.run.host().meta_ask(MetaAsk::Choose("Ticker.af".into()));
    sim.run_for(1.0);
    let r = sim.run.host().meta_ask(MetaAsk::Switch(true));
    sim.check(
        "the meta isn't turned on, and says why",
        r.as_ref().err().map(String::as_str)
            == Some("The meta needs Auto-Combat, which needs Auto-Heal. This server doesn't allow Auto-Heal."),
        format!("{r:?}"),
    );
    let report = sim
        .run
        .host()
        .meta_view()
        .map(|v| v.report)
        .unwrap_or_default();
    sim.check(
        "the meta's report says this world limits it",
        report
            .iter()
            .any(|l| l == "On this server it can't run, because Auto-Heal isn't allowed."),
        format!("{report:?}"),
    );
    sim.run_for(10.0);
    let attacks = attacks_between(&sim, 0.0, sim.run.now());
    sim.check("nothing is attacked", attacks == 0, format!("{attacks}"));
    sim.finish()
}

fn metas_load_from_the_folder(pace: &Pace) -> Report {
    let spec = with_metas(
        Spec::new("metas-load-from-the-folder"),
        &[("Ticker.af", TICKER), ("Seller.af", SELLER)],
    );
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    let files: Vec<String> = sim
        .run
        .host()
        .meta_view()
        .map(|v| v.files.into_iter().map(|f| f.name).collect())
        .unwrap_or_default();
    sim.check(
        "the folder's metas are listed by name",
        files == ["Seller", "Ticker"],
        format!("{files:?}"),
    );
    let r = sim.run.host().meta_ask(MetaAsk::Choose("Ticker.af".into()));
    sim.check("it is chosen", r.is_ok(), format!("{r:?}"));
    sim.run_for(10.0);
    let view = sim.run.host().meta_view().unwrap_or_default();
    sim.check(
        "its report shows, and nothing runs until it is turned on",
        view.report.first().map(String::as_str) == Some("Read Ticker.af")
            && view.report.last().map(String::as_str) == Some("Nothing runs until you turn it on.")
            && !view.on,
        format!("{:?}", view.report),
    );
    let quiet = said(&sim).is_empty() && !sim.is_on(F::Combat);
    let console = format!(
        "{:?} {:?}",
        sim.run.console("pyreal.metas"),
        sim.run.printed()
    );
    sim.check("nothing ran", quiet, console);
    let r = sim.run.host().meta_ask(MetaAsk::Switch(true));
    sim.check("its switch goes on", r.is_ok(), format!("{r:?}"));
    sim.run_for(12.0);
    let on = sim.is_on(F::Combat) && !said(&sim).is_empty();
    sim.check(
        "turned on, it keeps Auto-Combat on and runs",
        on,
        sim.log_tail(4),
    );
    let view = sim.run.host().meta_view().unwrap_or_default();
    let states: Vec<&str> = view.states.iter().map(|s| s.name.as_str()).collect();
    sim.check(
        "its states and the current state's rules show",
        states == ["Default", "Other"] && view.waiting.len() == 1,
        format!("{states:?} {:?}", view.waiting),
    );
    sim.finish()
}

fn vt_meta_load(pace: &Pace) -> Report {
    let spec = with_metas(Spec::new("vt-meta-load"), &[("Ticker.af", TICKER)]);
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    sim.run.type_line("/vt meta load Tickr");
    sim.run_for(0.5);
    let printed = sim.run.printed();
    sim.check(
        "a name it can't find lists the metas there are",
        printed
            .iter()
            .any(|l| l.contains("No meta called Tickr. Your metas: Ticker.")),
        format!("{printed:?}"),
    );
    sim.run.type_line("/vt meta load ticker");
    sim.run_for(12.0);
    let on = meta_on(&mut sim) && sim.is_on(F::Combat);
    sim.check("it is chosen and turned on", on, sim.log_tail(4));
    let lines = said(&sim).len();
    sim.check("it runs", lines >= 1, format!("{lines} lines"));
    sim.run.type_line("/vt setmetastate Other");
    sim.run_for(1.0);
    let state = sim.run.host().meta_view().and_then(|v| v.state);
    sim.check(
        "/vt setmetastate moves it",
        state.as_deref() == Some("Other"),
        format!("{state:?}"),
    );
    sim.finish()
}

/// Repeating commands keeps its own meaning: it neither starts nor stops a meta.
pub(super) fn repeating_commands_keep_their_own_meaning(pace: &Pace) -> Report {
    let spec = with_metas(
        Spec::new("repeating-commands-keep-their-own-meaning"),
        &[("Ticker.af", TICKER)],
    );
    let mut sim = Sim::new(pace, spec);
    sim.run_for(0.5);
    let _ = sim.run.host().meta_ask(MetaAsk::Choose("Ticker.af".into()));
    sim.switch(F::Macros, true);
    sim.run_for(12.0);
    let quiet = said(&sim).is_empty() && !meta_on(&mut sim);
    sim.check(
        "turning Repeating commands on starts no meta",
        quiet,
        sim.log_tail(4),
    );
    let _ = sim.run.host().meta_ask(MetaAsk::Switch(true));
    sim.run_for(1.0);
    sim.switch(F::Macros, false);
    sim.run_for(0.5);
    let at = said(&sim).len();
    sim.run_for(12.0);
    let more = said(&sim).len() - at;
    let running = meta_on(&mut sim) && more >= 1;
    let tail = format!("{more} lines: {}", sim.log_tail(4));
    sim.check("turning it off leaves the meta running", running, tail);
    sim.finish()
}
