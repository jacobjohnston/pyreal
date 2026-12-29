//! What plugins got with API 0.17 beside RynthSuite's own paths: its automation's actions, and its
//! metas' runner, plan, wait, fail and are timed as they were before it.

use super::*;
use crate::actions::{plan, plan_for};
use crate::automation::metas::RUNNER;
use crate::automation::NATIVE;
use crate::slot::Status;
use pyreal_client_contract::UiRequest;
use pyreal_client_model::combat::CombatMode;
use pyreal_client_model::Weenie;
use pyreal_protocol::types::appraisal::{AppraisalProfile, CreatureAppraisalProfile};

const PLUGIN: &str = "test.plugin";
const SHOP: ObjectId = ObjectId(0x8000_0300);
const BREAD: ObjectId = ObjectId(0x8000_0302);
const MINE: ObjectId = ObjectId(0x8000_0010);
const DRUDGE: ObjectId = ObjectId(0x8000_0F02);

/// `main` run as `id`, the runner loaded as the client loads it, in a world that allows it all.
fn running(id: &str, main: &str) -> Harness {
    let mut package = package(
        id,
        main,
        "[permissions]\n\"auto.combat\" = \"t\"\n\"auto.vendor\" = \"t\"\n\"auto.loot\" = \"t\"\n",
    );
    if id == RUNNER {
        package = crate::automation::metas::runner_package();
        package
            .files
            .insert("main.lua".into(), main.as_bytes().to_vec());
    }
    let mut h = Harness::new(Vec::new());
    h.host.set_world_policy(
        crate::policy_doc::parse("policy_version = 1\n[automation]\ndefault = \"allow\"\n")
            .expect("a policy"),
    );
    h.world.player = Some(ObjectId(0x5000_0001));
    for (id, name) in [(DRUDGE, "Drudge"), (MINE, "Dagger")] {
        let mut w = Weenie::new(id);
        w.pwd.name = name.into();
        w.valid = true;
        h.world.tables.weenies.insert(id, w);
    }
    h.world.shop.vendor_id = Some(SHOP);
    h.login();
    let loaded = h.host.load_as(package, None, None, id == RUNNER);
    assert!(loaded.is_some(), "{:?}", h.printed_text());
    h
}

/// The requests of the first frame of `n` that asked for any.
fn asked(h: &mut Harness, n: u32) -> Vec<UiRequest> {
    for _ in 0..n {
        h.frame();
        if !h.requests.is_empty() {
            return h.requests.iter().map(|(r, _)| r.clone()).collect();
        }
    }
    Vec::new()
}

fn with_frame<T>(h: &Harness, f: impl FnOnce(&HookFrame<'_>) -> T) -> T {
    f(&HookFrame::new(
        &h.view,
        &h.world,
        &h.table,
        h.time,
        h.time,
        &[],
        &[],
    ))
}

const BUY: &str = "task.after(10, function() task.spawn(function()
    print(pawait(vendor.buy({{ id = 0x80000302, count = 3 }})))
end) end)";

fn bread(split: i32) -> UiRequest {
    UiRequest::VendorAddToBuyList { item: BREAD, split }
}

#[test]
fn a_plugins_order_clears_its_cart_and_the_runners_is_sent_as_before() {
    let order = asked(&mut running(RUNNER, BUY), 10);
    assert_eq!(order, [bread(3), UiRequest::VendorBuyAll]);
    let order = asked(&mut running(PLUGIN, BUY), 10);
    let clear = UiRequest::VendorClearList {
        sell: false,
        item: None,
    };
    assert_eq!(order, [bread(3), UiRequest::VendorBuyAll, clear]);
}

/// A meta's house and permit lines go out unasked, as RynthAi's do; another plugin's are refused.
#[test]
fn the_runners_house_and_permit_lines_are_sent_as_before_and_a_plugins_are_not() {
    for line in ["/house open", "/permit add Bob"] {
        let say = format!("task.after(1, function() print(pcall(chat.say, '{line}')) end)");
        let order = asked(&mut running(RUNNER, &say), 40);
        assert!(
            matches!(&order[..], [UiRequest::ChatLineOnBehalf { text, .. }] if text == line),
            "{order:?}"
        );
        let mut h = running(PLUGIN, &say);
        assert_eq!(asked(&mut h, 40), []);
        let said = h.console(PLUGIN);
        assert!(
            said.len() == 1 && said[0].contains("player's click or command"),
            "{said:?}"
        );
    }
}

#[test]
fn a_cart_with_something_in_it_stops_a_plugins_order_and_not_the_runners() {
    let mut own = running(RUNNER, BUY);
    own.world.shop.buy_list.push((MINE, 1));
    assert_eq!(asked(&mut own, 10), [bread(3), UiRequest::VendorBuyAll]);
    let mut h = running(PLUGIN, BUY);
    h.world.shop.buy_list.push((MINE, 1));
    assert_eq!(asked(&mut h, 10), []);
    assert_eq!(h.console(PLUGIN), ["false\tvendor has a pending cart"]);
}

#[test]
fn rynthsuite_plans_its_vendor_actions_and_wields_as_every_action_was_planned() {
    let h = running(PLUGIN, "");
    let ids = Value::map().with("ids", Value::List(vec![Value::from(i64::from(MINE.0))]));
    let items = Value::map().with(
        "items",
        Value::List(vec![Value::map()
            .with("id", i64::from(BREAD.0))
            .with("count", 2)]),
    );
    let wield = Value::map()
        .with("id", i64::from(MINE.0))
        .with("offhand", true);
    with_frame(&h, |f| {
        // As API 0.16 planned them, for every plugin.
        for (name, args, before) in [
            ("vendor.buy", &items, "VendorBuy [VendorAddToBuyList { item: ObjectId(0x80000302), split: 2 }, VendorBuyAll]"),
            ("vendor.sell", &ids, "VendorSell [VendorAddToSell { item: ObjectId(0x80000010) }, VendorSellAll]"),
            ("vendor.close", &Value::map(), "VendorClose [VendorClose]"),
            ("items.wield", &wield, "Wield(ObjectId(0x80000010)) [Inventory(Wield { item: ObjectId(0x80000010), wear_armor: true })]"),
        ] {
            for own in [NATIVE, RUNNER] {
                let p = plan_for(own, name, args, f).expect("planned");
                let planned = format!("{:?} {:?}", p.kind, p.requests);
                assert_eq!(planned, before, "{own} {name}");
            }
            let other =
                plan_for(PLUGIN, name, args, f).map(|p| format!("{:?} {:?}", p.kind, p.requests));
            assert_ne!(other.unwrap_or_default(), before, "a plugin's {name}");
        }
    });
}

const SHOOT: &str = "task.after(10, function() task.spawn(function()
    print(pawait(combat.attack(0x80000F02)))
end) end)";

/// A character with a launcher whose stance is still settling.
fn drawing(id: &str) -> Harness {
    let mut h = running(id, SHOOT);
    h.world.combat.combat_mode = CombatMode::Missile;
    h.attack_ready = Some(false);
    h
}

#[test]
fn a_shot_waits_for_the_stance_whoever_asks_for_it() {
    // Frames after which a stance that never settles is given up on.
    for (id, longest) in [(PLUGIN, 14), (RUNNER, 60)] {
        let mut h = drawing(id);
        assert_eq!(asked(&mut h, 5), [], "{id}");
        h.attack_ready = Some(true);
        assert!(
            !asked(&mut h, 1).is_empty(),
            "{id}: sent once it has settled"
        );
        let mut h = drawing(id);
        assert_eq!(asked(&mut h, longest), [], "{id}");
        assert_eq!(h.console(id), ["false\trefused by the client"]);
    }
}

#[test]
fn a_plugins_waiting_shot_never_holds_back_the_automations_attack() {
    let mut h = drawing(PLUGIN);
    assert_eq!(asked(&mut h, 2), []);
    let attack = with_frame(&h, |f| {
        plan(
            "combat.attack",
            &Value::map().with("target", i64::from(DRUDGE.0)),
            f,
        )
    })
    .expect("planned");
    let requests = attack.requests.clone();
    h.host
        .shared
        .actions
        .push(NATIVE, attack, h.time)
        .expect("queued");
    assert_eq!(asked(&mut h, 1), [], "it waits for the stance too");
    h.attack_ready = Some(true);
    assert_eq!(asked(&mut h, 1), requests);
}

/// A plugin past its share waits; the runner of the metas is suspended for it, as before.
#[test]
fn the_runner_past_its_share_of_frame_after_frame_is_suspended_as_before() {
    let greedy = "for i = 1, 150 do task.every(50, function() end) end";
    let (host, readings) = stepped_host(Vec::new());
    let mut package = crate::automation::metas::runner_package();
    package
        .files
        .insert("main.lua".into(), greedy.as_bytes().to_vec());
    let mut h = Harness::new(Vec::new());
    h.host = host;
    h.login();
    assert!(h.host.load_as(package, None, None, true).is_some());
    let mut entries = Vec::new();
    let runner = h.host.index(RUNNER).expect("the runner");
    while h.host.plugins[runner].state.status == Status::Running && entries.len() < 100 {
        let before = readings.get();
        h.frame();
        entries.push((readings.get() - before) / 2);
    }
    assert_eq!(entries, [STEPPED_SHARE; 30]);
    assert_ne!(h.host.plugins[runner].state.status, Status::Running);
}

#[test]
fn a_creatures_most_health_is_told_a_plugin_beside_its_bar_and_the_runner_reads_as_before() {
    let main = "task.after(10, function()
        local h = game.world:get(0x80000F02):health()
        print(h.max, h.fraction)
    end)";
    for (id, max) in [(RUNNER, "nil"), (PLUGIN, "80")] {
        let mut h = running(id, main);
        h.world.selected = Some(DRUDGE);
        h.view.selected_health = Some(0.5);
        let told = AppraisalProfile {
            creature_profile: Some(CreatureAppraisalProfile {
                health: 40,
                max_health: 80,
                ..CreatureAppraisalProfile::default()
            }),
            ..AppraisalProfile::default()
        };
        h.world.appraisal.set(DRUDGE, told);
        h.frame();
        h.frame();
        assert_eq!(h.console(id), [format!("{max}\t0.5")], "{id}");
    }
}

#[test]
fn a_plugin_reads_the_health_the_world_sends_over_an_older_appraisal_and_the_runner_as_before() {
    let main = "task.after(10, function()
        local h = game.world:get(0x80000F02):health()
        print(h.current, h.max, h.fraction)
    end)";
    for (id, told) in [(RUNNER, "80\t80\t1"), (PLUGIN, "20\t80\t0.25")] {
        let mut h = running(id, main);
        let full = AppraisalProfile {
            creature_profile: Some(CreatureAppraisalProfile {
                health: 80,
                max_health: 80,
                ..CreatureAppraisalProfile::default()
            }),
            ..AppraisalProfile::default()
        };
        h.world.appraisal.set(DRUDGE, full);
        h.world.healths.set_sent(true);
        h.world.healths.note(DRUDGE, 0.25);
        h.frame();
        h.frame();
        assert_eq!(h.console(id), [told], "{id}");
    }
}

/// DreamWeave's health of creatures comes before an older appraisal, for the runner's metas and for
/// a plugin: the share sent, and full for a monster never named. Nothing else is taken as full.
#[test]
fn the_runner_and_a_plugin_read_the_health_dreamweave_sends_over_an_older_appraisal() {
    use pyreal_rules::weenie::{bitfield, item_type};
    let main = "task.after(10, function()
        local h = game.world:get(0x80000F02):health()
        print(h.current, h.max, h.fraction)
    end)";
    // The feed's entries, whether the Drudge is a monster, and what is read.
    let hurt: &[u8] = &[1, 0, 0, 0, 2, 0x0F, 0, 0x80, 25];
    let none: &[u8] = &[0, 0, 0, 0];
    for (sent, monster, told) in [
        (hurt, true, "20\t80\t0.25"),
        (none, true, "80\t80\t1"),
        (none, false, "40\t80\t0.5"),
    ] {
        for id in [RUNNER, PLUGIN] {
            let mut h = running(id, main);
            let half = AppraisalProfile {
                creature_profile: Some(CreatureAppraisalProfile {
                    health: 40,
                    max_health: 80,
                    ..CreatureAppraisalProfile::default()
                }),
                ..AppraisalProfile::default()
            };
            h.world.appraisal.set(DRUDGE, half);
            if let Some(w) = h.world.tables.weenies.get_mut(DRUDGE).filter(|_| monster) {
                w.pwd.obj_type = item_type::CREATURE;
                w.pwd.bitfield = bitfield::ATTACKABLE;
            }
            let snapshot = [&[1, 0, 0, 0, 0, 0, 0, 0], sent].concat();
            assert!(h.world.server_feed.healths.receive_dreamweave(&snapshot));
            h.frame();
            h.frame();
            assert_eq!(h.console(id), [told], "{id}");
        }
    }
}

/// Looks at the dagger after a selection the client never makes, which stays in flight.
const LOOK: &str = "task.after(10, function()
    act.select(0x80000F02)
    task.spawn(function() print(pcall(await, act.appraise(0x80000010))) end)
end)";

fn queued(h: &mut Harness, owner: &str, action: &str, id: ObjectId) {
    let args = Value::map().with("id", i64::from(id.0));
    let p = with_frame(h, |f| plan_for(owner, action, &args, f)).expect("planned");
    let actions = &mut h.host.shared.actions;
    actions.push(owner, p, h.time).expect("queued");
}

/// The requests of the next frame.
fn next(h: &mut Harness) -> Vec<UiRequest> {
    asked(h, 1)
}

#[test]
fn a_plugins_appraisal_passes_the_action_in_flight_and_the_runners_waits_its_turn() {
    let select = UiRequest::Select(DRUDGE);
    let look = UiRequest::Appraise(MINE);
    let mut own = running(RUNNER, LOOK);
    assert_eq!(asked(&mut own, 3), std::slice::from_ref(&select));
    assert_eq!(asked(&mut own, 10), []);
    let mut h = running(PLUGIN, LOOK);
    assert_eq!(asked(&mut h, 3), [select, look]);
    h.world.appraisal.set(MINE, AppraisalProfile::default());
    h.frame();
    h.frame();
    assert_eq!(
        h.console(PLUGIN).len(),
        1,
        "answered with the selection out"
    );
    assert!(h.console(PLUGIN)[0].starts_with("true"));
}

#[test]
fn a_plugins_appraisal_neither_waits_for_the_automation_nor_holds_it_back() {
    let mut h = running(PLUGIN, "");
    queued(&mut h, NATIVE, "act.appraise", MINE);
    assert_eq!(next(&mut h), [UiRequest::Appraise(MINE)]);
    queued(&mut h, NATIVE, "act.appraise", BREAD);
    queued(&mut h, PLUGIN, "act.appraise", MINE);
    queued(&mut h, PLUGIN, "act.appraise", DRUDGE);
    // The dagger is being looked at already, and one answer would settle both.
    assert_eq!(next(&mut h), [UiRequest::Appraise(DRUDGE)]);
    assert_eq!(next(&mut h), []);
    h.world.appraisal.set(MINE, AppraisalProfile::default());
    assert_eq!(
        next(&mut h),
        [UiRequest::Appraise(BREAD), UiRequest::Appraise(MINE)]
    );
}

/// The answers are not waited for, and no rate holds a corpse's items back.
#[test]
fn the_automations_appraisals_asked_at_once_go_in_one_frame_and_hold_nothing_back() {
    let mut h = running(PLUGIN, "");
    let ids: Vec<u32> = (0..12).map(|i| 0x8000_1000 + i).collect();
    let all = crate::actions::appraise_all(&ids);
    let now = h.time;
    let actions = &mut h.host.shared.actions;
    actions.push(NATIVE, all, now).expect("queued");
    queued(&mut h, NATIVE, "act.select", DRUDGE);
    let looks: Vec<UiRequest> = ids
        .iter()
        .map(|i| UiRequest::Appraise(ObjectId(*i)))
        .collect();
    assert_eq!(next(&mut h), looks);
    assert_eq!(asked(&mut h, 2), [UiRequest::Select(DRUDGE)]);
}

#[test]
fn a_plugins_appraisals_past_its_rate_wait_and_other_actions_go_on() {
    let mut h = running(PLUGIN, "");
    let ids: Vec<ObjectId> = (0..7).map(|i| ObjectId(0x8000_1000 + i)).collect();
    for id in &ids {
        queued(&mut h, PLUGIN, "act.appraise", *id);
    }
    queued(&mut h, NATIVE, "act.select", DRUDGE);
    let looks = |ids: &[ObjectId]| ids.iter().map(|i| UiRequest::Appraise(*i)).collect();
    let mut first: Vec<UiRequest> = looks(&ids[..5]);
    first.push(UiRequest::Select(DRUDGE));
    assert_eq!(next(&mut h), first);
    let later: Vec<UiRequest> = looks(&ids[5..]);
    let at = h.time;
    assert_eq!(asked(&mut h, 60), later);
    assert!(h.time - at >= 0.9, "{}", h.time - at);
}

#[test]
fn a_plugins_appraisals_in_flight_are_stopped_dropped_and_forgotten_with_it() {
    let mut h = running(PLUGIN, "");
    queued(&mut h, PLUGIN, "act.appraise", MINE);
    queued(&mut h, PLUGIN, "act.appraise", DRUDGE);
    assert_eq!(next(&mut h).len(), 2);
    let mut stopped = std::mem::take(&mut h.host.shared.actions);
    let (ended, _) = stopped.stop_all(PLUGIN);
    assert_eq!(ended.len(), 2);
    assert!(ended.iter().all(|s| s.result == Err("stopped".into())));
    assert!(stopped.is_idle());

    queued(&mut h, PLUGIN, "act.appraise", MINE);
    queued(&mut h, PLUGIN, "act.appraise", DRUDGE);
    assert_eq!(next(&mut h).len(), 2);
    let actions = &mut h.host.shared.actions;
    assert!((0..100).any(|id| actions.drop_action(PLUGIN, id)));
    assert!(!actions.is_idle());
    actions.forget(PLUGIN);
    assert!(actions.is_idle());
}
