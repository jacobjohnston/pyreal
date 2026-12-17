//! AutoVendor through the real client over a scripted vendor: off until asked, Test Mode sending
//! nothing, a run that buys what a Keep # rule wants and sells what a Sell rule takes but never
//! what Auto-Sell keeps, part stacks merged and split down to what the pyreals fit, and Auto-Sell's
//! own trip left to itself.

use std::collections::BTreeMap;

use pyreal_automation::Mark;
use pyreal_plugin_api::BotFeature;
use pyreal_plugin_host::automation::Ask;
use pyreal_rules::weenie::item_type;
use pyreal_testkit::plugins::{PluginRun, ScriptedObject, ScriptedVendor, SCRIPTED_PLAYER};

const HERE: (f64, f64) = (42.10, 33.60);
const VENDOR: u32 = 0x8000_0901;
const WARE: u32 = 0x7000_0001;
const SOLD: u32 = 0x5000_0601;
const KEPT: u32 = 0x5000_0602;
const RARE: u32 = 0x5000_0603;
const NOTE: u32 = 0x5000_0604;
const NAME: &str = "Thomas the Shopkeeper";

fn item(id: u32, name: &str, value: u32, obj_type: u32) -> ScriptedObject {
    ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        container: Some(SCRIPTED_PLAYER),
        value,
        class: id & 0xFFFF,
        burden: Some(50),
        ..ScriptedObject::default()
    }
}

/// A vendor selling Mana Charges; a bracelet to sell, a Keep-marked one, a rare and a trade note.
fn objects() -> Vec<ScriptedObject> {
    let vendor = ScriptedObject {
        id: VENDOR,
        name: NAME.into(),
        obj_type: item_type::CREATURE,
        place: Some((HERE.0 + 0.01, HERE.1)),
        vendor: Some(ScriptedVendor {
            buys: u32::MAX,
            ..ScriptedVendor::default()
        }),
        ..ScriptedObject::default()
    };
    let ware = ScriptedObject {
        id: WARE,
        name: "Mana Charge".into(),
        obj_type: item_type::MISC,
        container: Some(VENDOR),
        value: 40,
        max_stack: Some(100),
        stack: Some(1),
        ..ScriptedObject::default()
    };
    let mut rare = item(RARE, "Rare Bracelet", 1500, item_type::JEWELRY);
    rare.icon_underlay = Some(0x0600_5B0C);
    vec![
        vendor,
        ware,
        item(SOLD, "Gold Bracelet", 1500, item_type::JEWELRY),
        item(KEPT, "Silver Bracelet", 1500, item_type::JEWELRY),
        rare,
        item(NOTE, "Trade Note", 5000, item_type::PROMISSORY_NOTE),
    ]
}

/// A version-1 profile: Keep up to 3 Mana Charges, and sell what is worth 1,000 or more.
fn profile() -> String {
    let rule = |name: &str, action: &str, ty: i32, lines: &[&str]| {
        let body: String = lines.iter().map(|l| format!("{l}\r\n")).collect();
        format!("{name}\r\n\r\n0;{action}\r\n{}\r\n{body}", body.len()).replacen(
            ";?",
            &format!(";{ty}"),
            1,
        )
    };
    format!(
        "UTL\r\n1\r\n2\r\n{}{}",
        rule("Charges", "10;?\r\n3", 1, &["^Mana Charge$", "1"]),
        rule("Sales", "3;?", 3, &["1000", "19"]),
    )
}

/// A character by the vendor, its profile in the server's `AutoVendor/`.
fn rig(name: &str) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    rig_with(name, objects())
}

fn rig_with(
    name: &str,
    objects: Vec<ScriptedObject>,
) -> (PluginRun, pyreal_dat::testing::ScratchDir) {
    let dir = pyreal_dat::testing::ScratchDir::new(name).expect("a scratch folder");
    let mut run = PluginRun::new();
    run.host().set_automation_dir(Some(dir.path().to_owned()));
    run.scripted_world("Alba", objects);
    run.place_player(HERE.0, HERE.1);
    run.advance(0.5);
    let vendors = run
        .host()
        .automation()
        .and_then(|n| n.files())
        .expect("the character's files")
        .vendor_dir();
    std::fs::create_dir_all(&vendors).expect("the vendor folder");
    std::fs::write(vendors.join("default.utl"), profile()).expect("the profile");
    run.host()
        .set_automation_marks(BTreeMap::from([(KEPT, Mark::Keep)]));
    run.set_coins(1000);
    (run, dir)
}

fn typed(run: &mut PluginRun, line: &str, secs: f64) {
    run.type_line(line);
    run.advance(secs);
}

/// What the client sent that asks anything of a vendor or of anyone.
fn trades(run: &PluginRun) -> Vec<String> {
    run.sent()
        .into_iter()
        .filter(|s| {
            ["vendor_", "appraise ", "tell ", "put_item", "stackable_"]
                .iter()
                .any(|p| s.starts_with(p))
        })
        .collect()
}

fn said(run: &PluginRun, part: &str) -> bool {
    run.printed().iter().any(|l| l.contains(part))
}

#[test]
fn autovendor_is_off_until_it_is_turned_on() {
    let (mut run, mut dir) = rig("auto-vendor-off");
    typed(&mut run, "/ub vendor open Thomas the Shopkeeper", 5.0);
    assert!(
        said(
            &run,
            "BuyRate: 100% SellRate: 100% MaxValue: none Buy: Disabled Sell: Disabled"
        ),
        "{:#?}",
        run.printed()
    );
    assert_eq!(trades(&run), Vec::<String>::new());
    assert!(!said(&run, "test mode"));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn test_mode_says_what_it_would_do_and_sends_nothing() {
    let (mut run, mut dir) = rig("auto-vendor-test-mode");
    typed(&mut run, "/ub opt set AutoVendor.Enabled true", 0.2);
    typed(&mut run, "/ub opt set AutoVendor.Think true", 0.2);
    typed(&mut run, "/ub vendor open", 8.0);
    typed(&mut run, "/ub vendor addbuy 2 Mana Charge", 0.5);
    typed(&mut run, "/ub vendor buyall", 0.5);
    typed(&mut run, "/ub vendor addsell Gold Bracelet", 8.0);
    typed(&mut run, "/ub vendor sellall", 2.0);
    for line in [
        "AutoVendor test mode",
        "Mana Charge * 3 - Charges",
        "nothing was bought or sold",
        "nothing was bought (",
        "not selling Gold Bracelet: not identified (TestMode is on",
        "sell list is empty",
    ] {
        assert!(said(&run, line), "{line}: {:#?}", run.printed());
    }
    assert_eq!(trades(&run), Vec::<String>::new());
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_run_buys_and_sells_but_never_what_auto_sell_keeps() {
    let (mut run, mut dir) = rig("auto-vendor-run");
    typed(&mut run, "/ub opt set AutoVendor.Enabled true", 0.2);
    typed(&mut run, "/ub opt set AutoVendor.TestMode false", 0.2);
    typed(&mut run, "/ub vendor open selected", 0.2);
    typed(&mut run, "/ub vendor open Thomas the Shopkeeper", 30.0);
    let sent = run.sent();
    let bought: Vec<&String> = sent
        .iter()
        .filter(|s| s.starts_with("vendor_buy"))
        .collect();
    assert_eq!(
        bought,
        [&format!("vendor_buy {VENDOR:#x} {WARE:#x}x3")],
        "{sent:#?}\n{:#?}",
        run.printed()
    );
    let sold: Vec<&String> = sent
        .iter()
        .filter(|s| s.starts_with("vendor_sell"))
        .collect();
    assert_eq!(
        sold,
        [&format!("vendor_sell {VENDOR:#x} {SOLD:#x}")],
        "{sent:#?}\n{:#?}",
        run.printed()
    );
    let held = |id: u32| run.held_items().iter().any(|(i, _, _)| *i == id);
    assert!(!held(SOLD) && held(KEPT) && held(RARE) && held(NOTE));
    assert!(
        said(&run, "AutoVendor finished: Thomas the Shopkeeper"),
        "{:#?}",
        run.printed()
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn the_marks_outlive_the_settings_read_again() {
    let (mut run, mut dir) = rig("auto-vendor-reload");
    run.host().reload_automation();
    run.advance(0.2);
    typed(&mut run, "/ub opt set AutoVendor.Enabled true", 0.2);
    typed(&mut run, "/ub opt set AutoVendor.TestMode false", 0.2);
    typed(&mut run, "/ub vendor open Thomas the Shopkeeper", 30.0);
    let sent = run.sent();
    let sold: Vec<&String> = sent
        .iter()
        .filter(|s| s.starts_with("vendor_sell"))
        .collect();
    assert_eq!(
        sold,
        [&format!("vendor_sell {VENDOR:#x} {SOLD:#x}")],
        "{sent:#?}\n{:#?}",
        run.printed()
    );
    assert!(run.held_items().iter().any(|(i, _, _)| *i == KEPT));
    dir.cleanup().expect("cleaned up");
}

#[test]
fn auto_sells_own_trip_is_left_to_auto_sell() {
    // The main pack holds 102, so these leave the two free slots that call for Auto-Sell.
    let mut full = objects();
    full.extend((0..96).map(|n| item(0x5000_0700 + n, "Pebble", 1, item_type::MISC)));
    let (mut run, mut dir) = rig_with("auto-vendor-and-auto-sell", full);
    typed(&mut run, "/ub opt set AutoVendor.Enabled true", 0.2);
    typed(&mut run, "/ub opt set AutoVendor.TestMode false", 0.2);
    run.host()
        .set_automation_marks(BTreeMap::from([(SOLD, Mark::Junk), (KEPT, Mark::Keep)]));
    run.host()
        .ask_automation(Ask::Switch(BotFeature::VendorTrip, true));
    run.advance(40.0);
    assert!(
        said(&run, "Auto-Sell is trading here on its own trip"),
        "{:#?}\n{:#?}",
        run.printed(),
        run.sent()
    );
    let sent = run.sent();
    assert_eq!(
        sent.iter().filter(|s| s.starts_with("vendor_sell")).count(),
        1,
        "{sent:#?}"
    );
    assert!(
        !sent.iter().any(|s| s.starts_with("vendor_buy")),
        "AutoVendor bought nothing: {sent:#?}"
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn a_run_goes_with_the_bot_stopped() {
    let (mut run, mut dir) = rig("auto-vendor-stopped");
    typed(&mut run, "/ub opt set AutoVendor.Enabled true", 0.2);
    typed(&mut run, "/ub opt set AutoVendor.TestMode false", 0.2);
    typed(&mut run, "/ra stop", 0.2);
    typed(&mut run, "/ub vendor open selected", 0.2);
    typed(&mut run, "/ub vendor open Thomas the Shopkeeper", 30.0);
    let sent = run.sent();
    let sold: Vec<&String> = sent
        .iter()
        .filter(|s| s.starts_with("vendor_sell"))
        .collect();
    assert_eq!(
        sold,
        [&format!("vendor_sell {VENDOR:#x} {SOLD:#x}")],
        "{sent:#?}
{:#?}",
        run.printed()
    );
    assert!(
        said(&run, "AutoVendor finished: Thomas the Shopkeeper"),
        "{:#?}",
        run.printed()
    );
    dir.cleanup().expect("cleaned up");
}

#[test]
fn stop_all_ends_a_run_at_once() {
    let (mut run, mut dir) = rig("auto-vendor-stop");
    typed(&mut run, "/ub opt set AutoVendor.Enabled true", 0.2);
    typed(&mut run, "/ub opt set AutoVendor.TestMode false", 0.2);
    run.type_line("/ub vendor open");
    // The vendor is used about a quarter of a second after the word.
    run.advance(0.4);
    run.host().ask_automation(Ask::StopAll);
    run.advance(10.0);
    let sent = run.sent();
    assert!(
        !sent
            .iter()
            .any(|s| s.starts_with("vendor_buy") || s.starts_with("vendor_sell")),
        "{sent:#?}"
    );
    dir.cleanup().expect("cleaned up");
}

/// A version-1 profile that sells what is worth 1,000 or more.
fn sales_profile() -> String {
    let body = "1000\r\n19\r\n";
    format!(
        "UTL\r\n1\r\n1\r\nSales\r\n\r\n0;3;3\r\n{}\r\n{body}",
        body.len()
    )
}

#[test]
fn part_stacks_are_merged_and_split_down_to_what_the_pyreals_fit() {
    let pea = |id: u32, stack: u16| ScriptedObject {
        stack: Some(stack),
        max_stack: Some(100),
        class: 0x0777,
        ..item(id, "Gold Pea", 10_000 * u32::from(stack), item_type::GEM)
    };
    let mut objects: Vec<ScriptedObject> = objects()
        .into_iter()
        .filter(|o| o.container != Some(SCRIPTED_PLAYER))
        .collect();
    objects.push(pea(0x5000_0801, 30));
    objects.push(pea(0x5000_0802, 20));
    // The main pack holds 102, so four slots are free: the pyreals of 7 peas fit, of 20 not.
    objects.extend((0..96).map(|n| item(0x5000_0700 + n, "Pebble", 1, item_type::MISC)));
    let (mut run, mut dir) = rig_with("auto-vendor-part-stacks", objects);
    let vendors = run
        .host()
        .automation()
        .and_then(|n| n.files())
        .expect("the character's files")
        .vendor_dir();
    std::fs::write(vendors.join("default.utl"), sales_profile()).expect("the profile");
    typed(&mut run, "/ub opt set AutoVendor.Enabled true", 0.2);
    typed(&mut run, "/ub opt set AutoVendor.TestMode false", 0.2);
    typed(&mut run, "/ub vendor open Thomas the Shopkeeper", 90.0);
    let sent = run.sent();
    // The two part stacks are merged first, then split from one stack, seven at a time.
    let at = |what: &str| -> Vec<usize> { (0..sent.len()).filter(|i| sent[*i] == what).collect() };
    let (merges, splits) = (at("StackableMerge"), at("StackableSplitToContainer"));
    assert!(
        merges.len() == 1 && splits.len() == 6 && merges[0] < splits[0],
        "{sent:#?}\n{:#?}",
        run.printed()
    );
    assert_eq!(
        sent.iter().filter(|s| s.starts_with("vendor_sell")).count(),
        7,
        "{sent:#?}"
    );
    assert!(
        !run.held_items()
            .iter()
            .any(|(_, name, _)| name == "Gold Pea"),
        "{:#?}\n{sent:#?}\n{:#?}",
        run.held_items(),
        run.printed()
    );
    assert!(said(&run, "AutoVendor finished: Thomas the Shopkeeper"));
    dir.cleanup().expect("cleaned up");
}
