//! The DreamWeave mule kept between logins: what it holds, its room, setting, sharing, activity
//! and form, kept per account, drawn at once with how old it is, replaced by what DreamWeave shows,
//! sent to the character's backup, and nothing of it with Show DreamWeave Interface off.

use std::path::{Path, PathBuf};

use pyreal_client_contract::view::{ShopRow, ShopView};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::game::{CharacterEntry, ChatLine, GameState};
use pyreal_horizon::ui::panels::dreamweave::cache::{file_name, mule_file_name, BACKUP_PART};
use pyreal_horizon::ui::panels::dreamweave::native::MULE_PAGE;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::{DataId, ObjectId};

use crate::Harness;

const ADDRESS: &str = "play.acdreamweave.com:9000";
const ACCOUNT: &str = "larkacct";
const VAULT: u32 = 0x800D_A672;
const WALL: u64 = 1_797_610_000;
const NOTE: &str = "Larkbow's Vault[0x800DA672]: BuyRate: 0% SellRate: 0% MaxValue: 2,147,483,647 Buy: Disabled Sell: Disabled";
const ROOM: &str = "Vault: 72 of 1000 entries. A whole stack of one item counts as a single entry, however many units it holds.";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-mule-cache-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the settings folder");
    dir
}

/// `name` of the account, in the world on DreamWeave at `wall`.
fn on(name: &str, account: &str, wall: u64) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: name.into(),
        account: account.into(),
        characters: ["Larkbow", "Larkcook"]
            .iter()
            .enumerate()
            .map(|(i, n)| CharacterEntry {
                id: ObjectId(0x5000_0001 + u32::try_from(i).unwrap_or(0)),
                name: (*n).into(),
                delete_seconds: 0,
            })
            .collect(),
        host: "play.acdreamweave.com".into(),
        address: ADDRESS.into(),
        world: Some("DreamWeave".into()),
        server_id: Some("dreamweave".into()),
        wall,
        ..GameState::default()
    }
}

fn says(state: &GameState, lines: &[&str]) -> GameState {
    let mut s = state.clone();
    s.new_chat = lines
        .iter()
        .map(|t| ChatLine {
            chat_type: 0,
            text: (*t).into(),
            window: 0,
        })
        .collect();
    s
}

fn row(id: u32, name: &str, amount: i32) -> ShopRow {
    ShopRow {
        item: ObjectId(id),
        name: name.into(),
        plural_name: format!("{name}s"),
        icon: Some(DataId(0x0600_1234)),
        amount,
        obj_type: 0x80,
        ..ShopRow::default()
    }
}

/// The mule's storage open as a vendor, showing `rows`.
fn vault(state: &GameState, rows: Vec<ShopRow>) -> GameState {
    let mut s = state.clone();
    s.shop = Some(ShopView {
        open: true,
        vendor: Some(ObjectId(VAULT)),
        stock: rows,
        ..ShopView::default()
    });
    s
}

fn stock() -> Vec<ShopRow> {
    vec![
        row(0x8000_0101, "Shadow Pearl", 20),
        row(0x8000_0102, "Infused Amber Shard", 2),
    ]
}

/// The window open on the Mule page, its settings folder `dir`.
fn harness(dir: &Path, interfaces: bool) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.to_path_buf());
    // As the client starts with the setting.
    h.ui.options.server_interfaces = interfaces;
    h.ui.windows.server_interfaces = interfaces;
    h.ui.windows.dreamweave.page = MULE_PAGE;
    h
}

/// Hold the storage's rows long enough to be kept.
const HOLD: usize = 40;

/// Frames of `state`, and what they asked the server and gave the backup.
fn frames(h: &mut Harness, state: &GameState, n: usize) -> (Vec<String>, Vec<String>) {
    let (mut sent, mut parts) = (Vec::new(), Vec::new());
    for i in 0..n {
        let s = if i == 0 {
            state.clone()
        } else {
            let mut q = state.clone();
            q.new_chat.clear();
            q
        };
        let out = h.frame(&s);
        take(&out, &mut sent, &mut parts);
        // The window opened once the character is in the world.
        if i == 0 && h.ui.windows.server_interfaces {
            h.ui.windows.open(WindowId::DreamWeave, 0.0);
        }
    }
    (sent, parts)
}

fn take(out: &Outcome, sent: &mut Vec<String>, parts: &mut Vec<String>) {
    for r in &out.requests {
        match r {
            UiRequest::ChatLine { text, .. } => sent.push(text.clone()),
            UiRequest::CharacterBackupPart { name, json } if name == BACKUP_PART => {
                parts.push(json.clone());
            }
            _ => {}
        }
    }
    sent.extend(out.chat.iter().cloned());
}

fn kept(dir: &Path, account: &str) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(dir.join(mule_file_name(ADDRESS, account))).ok()?;
    serde_json::from_str(&text).ok()
}

fn names(v: &serde_json::Value) -> Vec<String> {
    v["items"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|i| i["name"].as_str().unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Larkbow opens the account's mule once: its room and what it holds are kept.
fn first_visit(dir: &Path) {
    let mut h = harness(dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    frames(&mut h, &state, 3);
    frames(&mut h, &vault(&says(&state, &[ROOM, NOTE]), stock()), HOLD);
    // Logged off.
    let mut gone = state.clone();
    gone.in_world = false;
    frames(&mut h, &gone, 2);
}

#[test]
fn a_mule_never_seen_shows_that_it_is_not_known_and_keeps_nothing() {
    let dir = folder("cold");
    let mut h = harness(&dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    let (_, parts) = frames(&mut h, &state, 30);
    let m = &h.ui.windows.dreamweave.mule;
    assert_eq!(m.items, None);
    assert_eq!(m.header, "Summon your mule to see how full it is.");
    assert!(kept(&dir, ACCOUNT).is_none(), "nothing written");
    assert!(parts.is_empty(), "nothing for the backup");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_kept_mule_is_drawn_at_once_with_how_old_it_is_and_asks_nothing_new() {
    let dir = folder("warm");
    first_visit(&dir);
    let file = kept(&dir, ACCOUNT).expect("the mule kept");
    assert_eq!(names(&file), ["Shadow Pearl", "Infused Amber Shard"]);
    assert_eq!(
        (file["used"].as_u64(), file["cap"].as_u64()),
        (Some(72), Some(1000))
    );
    assert_eq!(file["seen_at"].as_u64(), Some(WALL));

    // Two hours later: the first frame draws it, with its age.
    let later = on("Larkbow", ACCOUNT, WALL + 2 * 3600 + 60);
    let mut h = harness(&dir, true);
    let (warm_sent, parts) = frames(&mut h, &later, 2);
    let m = &h.ui.windows.dreamweave.mule;
    assert_eq!(m.items.as_ref().map(Vec::len), Some(2));
    assert!(!m.live);
    assert_eq!(m.header, "72 of 1,000 slots  ·  Last seen 2 hours ago.");
    // It goes to the character's backup at once.
    let part: serde_json::Value = serde_json::from_str(&parts[0]).unwrap();
    assert_eq!(names(&part), ["Shadow Pearl", "Infused Amber Shard"]);
    assert_eq!(part["character"], "Larkbow");

    // Nothing more is asked of DreamWeave than a cold start asks.
    let (mut warm, _) = frames(&mut h, &later, 1200);
    warm.splice(0..0, warm_sent);
    let cold_dir = folder("warm-cold");
    let mut cold_h = harness(&cold_dir, true);
    let (mut cold, _) = frames(&mut cold_h, &later, 1202);
    warm.sort();
    cold.sort();
    assert_eq!(warm, cold);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&cold_dir);
}

#[test]
fn a_stale_mule_is_replaced_by_what_its_storage_shows() {
    let dir = folder("stale");
    first_visit(&dir);
    let next = on("Larkbow", ACCOUNT, WALL + 3 * 86_400);
    let mut h = harness(&dir, true);
    frames(&mut h, &next, 2);
    assert_eq!(
        h.ui.windows.dreamweave.mule.header,
        "72 of 1,000 slots  ·  Last seen 3 days ago."
    );
    let now = vec![row(0x8000_0201, "Mana Scarab", 100)];
    let (_, parts) = frames(&mut h, &vault(&says(&next, &[NOTE]), now), HOLD + 2);
    let m = &h.ui.windows.dreamweave.mule;
    assert!(m.live);
    assert_eq!(
        m.items.as_ref().map(|i| i[0].name.as_str()),
        Some("Mana Scarab")
    );
    assert_eq!(m.header, "72 of 1,000 slots  ·  Open now");
    let file = kept(&dir, ACCOUNT).unwrap();
    assert_eq!(names(&file), ["Mana Scarab"]);
    assert_eq!(file["seen_at"].as_u64(), Some(WALL + 3 * 86_400));
    assert!(parts.iter().any(|p| p.contains("Mana Scarab")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_deposit_or_a_withdrawal_is_kept_at_once_and_a_filter_changes_nothing() {
    let dir = folder("deposit");
    let mut h = harness(&dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    frames(&mut h, &state, 2);
    frames(&mut h, &vault(&says(&state, &[ROOM, NOTE]), stock()), HOLD);
    // Deposit: a row more is a slot more, and the file has it as soon as the rows hold.
    let mut more = stock();
    more.push(row(0x8000_0103, "Ancient Armoredillo Hide", 3));
    frames(&mut h, &vault(&state, more), HOLD);
    assert_eq!(h.ui.windows.dreamweave.mule.used, Some(73));
    let file = kept(&dir, ACCOUNT).unwrap();
    assert_eq!(names(&file).len(), 3);
    assert_eq!(file["used"].as_u64(), Some(73));
    // Withdrawal of a whole stack and part of another.
    let fewer = vec![row(0x8000_0101, "Shadow Pearl", 14)];
    frames(&mut h, &vault(&state, fewer), HOLD);
    let m = &h.ui.windows.dreamweave.mule;
    assert_eq!(m.used, Some(71));
    let file = kept(&dir, ACCOUNT).unwrap();
    assert_eq!(names(&file), ["Shadow Pearl"]);
    assert_eq!(file["items"][0]["count"].as_u64(), Some(14));
    // A filter shows part of the mule, its line just after the rows: what is kept stays whole.
    h.frame(&vault(&state, Vec::new()));
    let filtered = says(&state, &["Vault filter \"sword\": 0 of 71 entries shown."]);
    frames(&mut h, &vault(&filtered, Vec::new()), HOLD);
    assert_eq!(names(&kept(&dir, ACCOUNT).unwrap()), ["Shadow Pearl"]);
    // Buying slots, kept within seconds.
    let bought = says(
        &state,
        &["[MULE] Upgrade #2 purchased. Your account vault now holds up to 1,100 entries. Next upgrade: 30 MMD."],
    );
    h.frame(&bought);
    assert_eq!(h.ui.windows.dreamweave.mule.cap, Some(1100));
    let mut later = state.clone();
    later.wall += 6;
    h.frame(&later);
    assert_eq!(kept(&dir, ACCOUNT).unwrap()["cap"].as_u64(), Some(1100));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_characters_of_one_account_share_the_mule_and_keep_their_own_shared_mules() {
    let dir = folder("account");
    let mut h = harness(&dir, true);
    let bow = on("Larkbow", ACCOUNT, WALL);
    frames(&mut h, &bow, 2);
    let lines = [
        ROOM,
        NOTE,
        "Borin has shared their vault with you - use /mule Borin to open it. You may deposit only.",
    ];
    frames(&mut h, &vault(&says(&bow, &lines), stock()), 6 * 60);
    let mut gone = bow.clone();
    gone.in_world = false;
    frames(&mut h, &gone, 2);

    // Larkcook, the same account: the mule is there; Borin shared his with Larkbow only.
    let cook = on("Larkcook", ACCOUNT, WALL + 600);
    frames(&mut h, &cook, 2);
    let m = &h.ui.windows.dreamweave.mule;
    assert_eq!(m.items.as_ref().map(Vec::len), Some(2));
    assert_eq!(m.used, Some(72));
    assert!(m.shared.is_empty());
    assert_eq!(m.header, "72 of 1,000 slots  ·  Last seen 10 minutes ago.");
    // Larkcook opens Larkbow's storage, the account's own: it is kept for both.
    let rows = vec![row(0x8000_0101, "Shadow Pearl", 20)];
    frames(&mut h, &vault(&says(&cook, &[NOTE]), rows), HOLD);
    assert_eq!(names(&kept(&dir, ACCOUNT).unwrap()), ["Shadow Pearl"]);
    // Larkbow still has Borin's in its own file.
    let bow_file = std::fs::read_to_string(dir.join(file_name(ADDRESS, "Larkbow"))).unwrap();
    assert!(bow_file.contains("Borin"));

    // Another account's character sees none of it, and a vault of another account is not kept.
    let mut other = on("Dark Ivy", "otheracct", WALL + 900);
    other.characters.clear();
    frames(&mut h, &cook_left(&cook), 2);
    frames(&mut h, &other, 2);
    assert_eq!(h.ui.windows.dreamweave.mule.items, None);
    frames(&mut h, &vault(&says(&other, &[NOTE]), stock()), HOLD);
    assert_eq!(h.ui.windows.dreamweave.mule.items, None);
    assert!(kept(&dir, "otheracct").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_form_view_reads_the_mule_s_level_once_a_login_and_shows_it_kept_from_the_last() {
    const STATUS: [&str; 3] = [
        "Your Mule Vendor mule is level 10 (32134 XP to level 11).",
        "Mule bonus for your account: +45 vault entries, +9 market listings (highest mule level 10).",
        "Monster kills: 0. Mule duel wins: 0.",
    ];
    let dir = folder("status");
    let mut h = harness(&dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    frames(&mut h, &says(&state, &[ROOM]), 2);
    // The Form view shown: `/mule status` goes once.
    h.ui.windows.dreamweave.mule.view = 0;
    h.ui.windows.dreamweave.mule_shown();
    h.ui.windows.dreamweave.mule.view = 4;
    h.ui.windows.dreamweave.mule_shown();
    let (sent, _) = frames(&mut h, &state, 60 * 20);
    assert_eq!(sent.iter().filter(|c| *c == "/mule status").count(), 1);
    let mut said = says(&state, &STATUS);
    said.wall += 10;
    frames(&mut h, &said, 2);
    let m = &h.ui.windows.dreamweave.mule;
    assert_eq!(m.status.as_ref().map(|s| s.level), Some(10));
    assert_eq!(m.header, "72 of 1,000 slots  ·  Level 10");
    // Shown again this login, it is not asked again.
    h.ui.windows.dreamweave.mule_shown();
    let (sent, _) = frames(&mut h, &state, 60 * 20);
    assert!(!sent.iter().any(|c| c == "/mule status"));
    let mut gone = said.clone();
    gone.in_world = false;
    frames(&mut h, &gone, 2);
    // Larkcook, the same account, has it at once, and reads it again once on the Form view.
    let cook = on("Larkcook", ACCOUNT, WALL + 600);
    frames(&mut h, &cook, 2);
    let m = &h.ui.windows.dreamweave.mule;
    assert_eq!(
        m.status.as_ref().map(|s| (s.level, s.bonus_slots)),
        Some((10, Some(45)))
    );
    assert!(!m.status_live);
    assert_eq!(m.header, "72 of 1,000 slots  ·  Level 10");
    let file = kept(&dir, ACCOUNT).unwrap();
    assert_eq!(file["status"]["kills"].as_u64(), Some(0));
    assert_eq!(file["status_seen"].as_u64(), Some(WALL + 10));
    h.ui.windows.dreamweave.mule.view = 4;
    h.ui.windows.dreamweave.mule_shown();
    let (sent, _) = frames(&mut h, &cook, 60 * 20);
    assert_eq!(sent.iter().filter(|c| *c == "/mule status").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lost_duel_is_kept_for_the_account_and_not_in_the_backup() {
    let dir = folder("duels");
    let mut h = harness(&dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    frames(&mut h, &state, 2);
    let lost = "Your mule was slain by another player's mule. Mule kill is OFF for 1 hour: your mule will not fight other players' mules. Type /mk on to fight again sooner.";
    let (_, mut parts) = frames(&mut h, &says(&state, &[lost]), 2);
    let mut gone = state.clone();
    gone.in_world = false;
    parts.extend(frames(&mut h, &gone, 2).1);
    // Another character of the account, ten minutes on.
    let cook = on("Larkcook", ACCOUNT, WALL + 600);
    parts.extend(frames(&mut h, &cook, 2).1);
    let duels = h.ui.windows.dreamweave.mule.duels.expect("kept");
    assert_eq!(duels.off_for(WALL + 600), Some(3000));
    assert!(!parts.is_empty());
    assert!(!format!("{parts:?}").contains("duels"), "{parts:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_storage_s_assessments_are_kept_for_the_account_and_refreshed_once_a_login() {
    use pyreal_horizon::ui::game::Item;
    let told = |out: &Outcome| -> Vec<(bool, Option<ObjectId>)> {
        out.requests
            .iter()
            .filter_map(|r| match r {
                UiRequest::AccountStorage { kept, open } => Some((*kept, *open)),
                _ => None,
            })
            .collect()
    };
    let asked = |out: &Outcome| -> Vec<ObjectId> {
        out.requests
            .iter()
            .filter_map(|r| match r {
                UiRequest::Appraise(id) => Some(*id),
                _ => None,
            })
            .collect()
    };
    let dir = folder("assess");
    let mut h = harness(&dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    let out = h.frame(&state);
    assert_eq!(told(&out), [(true, None)], "kept while on DreamWeave");
    frames(&mut h, &state, 2);
    // The account's storage opens: the runtime is told, and each row is asked about once,
    // spaced out.
    let mut open = vault(&says(&state, &[ROOM, NOTE]), stock());
    open.looks = stock()
        .iter()
        .map(|r| Item {
            id: r.item,
            name: r.name.clone(),
            ..Item::default()
        })
        .collect();
    let (mut storage, mut ids, mut when) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..120 {
        let mut s = open.clone();
        if i > 0 {
            s.new_chat.clear();
        }
        let out = h.frame(&s);
        storage.extend(told(&out));
        for id in asked(&out) {
            ids.push(id);
            when.push(i);
        }
    }
    assert_eq!(storage, [(true, Some(ObjectId(VAULT)))]);
    assert_eq!(ids, [ObjectId(0x8000_0101), ObjectId(0x8000_0102)]);
    assert!(when[1] - when[0] >= 18, "0.3 seconds apart");
    // Closed and opened again this login: nothing more is asked.
    let mut closed = state.clone();
    closed.new_chat.clear();
    let out = h.frame(&closed);
    assert_eq!(told(&out), [(true, None)]);
    let mut again = open.clone();
    again.new_chat = says(&state, &[NOTE]).new_chat;
    let mut more = Vec::new();
    for i in 0..120 {
        let mut s = again.clone();
        if i > 0 {
            s.new_chat.clear();
        }
        more.extend(asked(&h.frame(&s)));
    }
    assert!(more.is_empty());

    // With Show DreamWeave Interface off, nothing is told or asked.
    let mut h = harness(&dir, false);
    let (mut storage, mut ids) = (Vec::new(), Vec::new());
    for i in 0..120 {
        let mut s = open.clone();
        if i > 0 {
            s.new_chat.clear();
        }
        let out = h.frame(&s);
        storage.extend(told(&out));
        ids.extend(asked(&out));
    }
    assert!(storage.is_empty() && ids.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_row_s_assessment_is_kept_and_shown_on_the_mule_inventory_while_the_mule_is_closed() {
    use pyreal_horizon::ui::appraisals::Appraised;
    use pyreal_horizon::ui::game::Examined;
    let pearl = ObjectId(0x8000_0101);
    let dir = folder("details");
    let mut h = harness(&dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    frames(&mut h, &state, 2);
    // Open, the pearl's assessment comes: what its details show is kept.
    let mut open = vault(&says(&state, &[ROOM, NOTE]), stock());
    open.appraised = vec![Appraised {
        id: pearl,
        delivery: 1,
        success: true,
        detail: Examined {
            id: pearl,
            title: "Shadow Pearl".into(),
            runs: vec![
                ("Value: 2,000".into(), false, 0),
                ("Burden: 5".into(), false, 0),
            ],
            ..Examined::default()
        },
        ..Appraised::default()
    }];
    frames(&mut h, &open, HOLD);
    let mut later = state.clone();
    later.wall += 10;
    frames(&mut h, &later, 2);
    let file = kept(&dir, ACCOUNT).unwrap();
    let kept_lines = &file["details"][pearl.0.to_string()]["lines"];
    assert_eq!(kept_lines[0][0], "Value: 2,000");
    // The backup keeps the assessments whole, not these lines.
    let mut gone = later.clone();
    gone.in_world = false;
    frames(&mut h, &gone, 2);

    // The next login, closed: the list says when it was updated, and the pearl's row shows its
    // details as an item's.
    let next = on("Larkbow", ACCOUNT, WALL + 3600);
    let mut h = harness(&dir, true);
    frames(&mut h, &next, 3);
    assert_eq!(
        h.ui.windows.dreamweave.mule.updated,
        "Last updated today at 4:06 PM."
    );
    let r = control_of(&h, &format!("Item {}", pearl.0));
    h.move_to(r.x + 20.0, r.y + r.h / 2.0);
    frames(&mut h, &next, 3);
    let shown = h.ui.windows.item_details();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].title, "Shadow Pearl");
    assert!(shown[0].lines[0].0.starts_with("Assessed today at "));
    assert!(shown[0].lines.iter().any(|(l, _)| l == "Value: 2,000"));
    // A row with none says so.
    let r = control_of(&h, &format!("Item {}", 0x8000_0102_u32));
    h.move_to(r.x + 20.0, r.y + r.h / 2.0);
    frames(&mut h, &next, 3);
    assert!(h.ui.windows.item_details().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_row_counted_down_by_a_purchase_is_kept_with_its_new_count_and_its_assessment() {
    use pyreal_horizon::ui::appraisals::Appraised;
    let eggnog = 0x8000_0101;
    let dir = folder("counted-down");
    let mut h = harness(&dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    frames(&mut h, &state, 2);
    let held = |n: i32| vec![row(eggnog, &format!("Eggnog ({n} in vault)"), n)];
    let mut open = vault(&says(&state, &[ROOM, NOTE]), held(12));
    open.appraised = vec![Appraised {
        id: ObjectId(eggnog),
        delivery: 1,
        success: true,
        ..Appraised::default()
    }];
    frames(&mut h, &open, HOLD);
    assert!(h.ui.windows.dreamweave.mule.detail(eggnog).is_some());
    frames(&mut h, &vault(&state, held(9)), HOLD);
    let file = kept(&dir, ACCOUNT).unwrap();
    assert_eq!(names(&file), ["Eggnog (9 in vault)"]);
    assert_eq!(file["items"][0]["count"], 9);
    assert!(h.ui.windows.dreamweave.mule.detail(eggnog).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

fn control_of(h: &Harness, key: &str) -> pyreal_horizon::draw::Rect {
    let c = &h.ui.windows.dreamweave.mule.controls;
    c.iter()
        .find(|(k, _)| k == key)
        .unwrap_or_else(|| panic!("no {key:?}"))
        .1
}

fn cook_left(cook: &GameState) -> GameState {
    let mut s = cook.clone();
    s.in_world = false;
    s
}

#[test]
fn with_server_specific_interfaces_off_the_mule_is_not_read_kept_or_shown() {
    let dir = folder("off");
    first_visit(&dir);
    let before = std::fs::read(dir.join(mule_file_name(ADDRESS, ACCOUNT))).unwrap();
    let mut h = harness(&dir, false);
    let state = on("Larkbow", ACCOUNT, WALL + 60);
    let mut more = stock();
    more.push(row(0x8000_0103, "Ancient Armoredillo Hide", 3));
    let (sent, parts) = frames(&mut h, &vault(&says(&state, &[ROOM, NOTE]), more), 6 * 60);
    assert_eq!(h.ui.windows.dreamweave.mule.items, None, "not read");
    assert!(!h.ui.windows.is_open(WindowId::DreamWeave), "not shown");
    assert!(parts.is_empty(), "nothing for the backup");
    assert!(sent.iter().all(|c| !c.starts_with("/mule")));
    let after = std::fs::read(dir.join(mule_file_name(ADDRESS, ACCOUNT))).unwrap();
    assert_eq!(before, after, "not written");

    // Turned off after it went to the backup, it is taken out again.
    let mut h = harness(&dir, true);
    let (_, parts) = frames(&mut h, &state, 2);
    assert!(parts.iter().any(|p| !p.is_empty()));
    h.ui.options.server_interfaces = false;
    let (_, parts) = frames(&mut h, &state, 2);
    assert_eq!(parts, [String::new()]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Not a claim: the Mule page two hours after its storage was last open, drawn from its file at
/// sign-in, into `<PYREAL_UI_SHOTS>/dreamweave-mule-warm-*.png`. Item pictures come from the data
/// under `PYREAL_TEST_DAT_DIR` when it is there.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_mule_page_warm_from_its_file_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    let Some(shots) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let shots = PathBuf::from(shots);
    std::fs::create_dir_all(&shots).expect("the pictures' folder");
    let dir = folder("shots");
    let item = |n: u32, name: &str, icon: u32, amount: i32| ShopRow {
        icon: Some(DataId(icon)),
        ..row(0x8000_0300 + n, name, amount)
    };
    let held = vec![
        item(1, "Ivory Long Sword", 0x0600_1355, 1),
        item(2, "Yew Longbow", 0x0600_1036, 1),
        item(3, "Bronze Helm", 0x0600_1393, 1),
        item(4, "Chainmail Gauntlets", 0x0600_1031, 1),
        item(5, "Leather Boots", 0x0600_1043, 1),
        item(6, "Copper Ring", 0x0600_10B2, 1),
        item(7, "Healing Kit", 0x0600_2209, 20),
        item(8, "Health Potion", 0x0600_32D5, 15),
        item(9, "Mana Stone", 0x0600_32D0, 12),
        item(10, "Black Opal", 0x0600_10E6, 6),
        item(11, "Sapphire", 0x0600_2C9B, 4),
        item(12, "Emerald", 0x0600_2CAB, 3),
        item(13, "Ruby", 0x0600_2C9A, 2),
        item(14, "Salvaged Iron", 0x0600_33A4, 1),
    ];
    // The storage open once, its room, setting, sharing and activity read, a form worn.
    let mut h = harness(&dir, true);
    let state = on("Larkbow", ACCOUNT, WALL);
    frames(&mut h, &state, 2);
    let lines = [
        "Vault: 14 of 1215 entries. A whole stack of one item counts as a single entry, however many units it holds.",
        NOTE,
        "Auto-combine of partial salvage is ON for your vault.",
        "Borin has shared their vault with you - use /mule Borin to open it. You may deposit only.",
        "Your vault is shared with:",
        "  Larkgar (deposit and withdraw)",
        "  Larkcook (deposit and withdraw)",
        "Your Bokrok Lugian mule is level 23 (4,180 XP to level 24).",
        "Mule bonus for your account: +115 vault entries, +23 market listings (highest mule level 23).",
        "Monster kills: 412. Mule duel wins: 3.",
        "Recent vault activity:",
        "  2026-12-18 15:44:50Z Larkbow Withdraw Pyreal Mote x6",
        "  2026-12-18 15:26:01Z Larkbow Deposit Salvaged Iron x1",
        "  2026-12-18 10:14:59Z Larkgar Deposit Healing Kit x20",
        "  2026-12-17 22:10:00Z Larkbow Grant Larkcook (deposit and withdraw)",
    ];
    let mut open = vault(&says(&state, &lines), held);
    let sword = ObjectId(0x8000_0301);
    let run = |t: &str| (t.to_owned(), false, 0u8);
    open.appraised = vec![pyreal_horizon::ui::appraisals::Appraised {
        id: sword,
        delivery: 1,
        success: true,
        detail: pyreal_horizon::ui::game::Examined {
            id: sword,
            title: "Ivory Long Sword".into(),
            runs: vec![
                run("Value: 12,000\nBurden: 250"),
                run("Skill: Heavy Weapons\nDamage: 18 - 36, Slashing\nSpeed: Average (35)\nBonus to Attack Skill: +12%\nBonus to Melee Defense: +8%"),
                run("Spells: Blood Drinker VI, Heart Seeker VI, Defender VI"),
                run("Wield requires Heavy Weapons 300"),
            ],
            ..pyreal_horizon::ui::game::Examined::default()
        },
        ..pyreal_horizon::ui::appraisals::Appraised::default()
    }];
    frames(&mut h, &open, HOLD);
    let mut tick = state.clone();
    tick.wall += 10;
    frames(&mut h, &tick, 2);
    let mut gone = state.clone();
    gone.in_world = false;
    frames(&mut h, &gone, 2);

    // Two hours later, a new run: drawn from the file before anything is read.
    let mut h = harness(&dir, true);
    if let Some(dats) = std::env::var_os("PYREAL_TEST_DAT_DIR") {
        pyreal_client_contract::options::store::init();
        let store =
            pyreal_dat::RetailDatStore::open_dir(Path::new(&dats)).expect("the data files open");
        h.ui.art.set_ac_store(std::sync::Arc::new(store));
    }
    let mut later = on("Larkbow", ACCOUNT, WALL + 2 * 3600 + 300);
    later.level = 180;
    later.utc_offset = -8 * 3600;
    frames(&mut h, &later, 2);
    for (view, name) in [(0, "items"), (2, "sharing"), (3, "activity"), (4, "form")] {
        h.ui.windows.dreamweave.mule.view = view;
        for _ in 0..30 {
            h.frame(&later);
            h.ui.windows.dreamweave.wanted.clear();
        }
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(id, _)| *id == WindowId::DreamWeave)
                .map(|(_, r)| r);
        crate::ui_shots::write_part(
            &shots.join(format!("dreamweave-mule-warm-{name}.png")),
            &h,
            &h.ui.art.clone(),
            r,
        );
    }
    // The sword's row hovered: its kept details, as an item's.
    h.ui.windows.dreamweave.mule.view = 0;
    for _ in 0..3 {
        h.frame(&later);
    }
    let r = control_of(&h, "Item 2147484417");
    h.move_to(r.x + 40.0, r.y + r.h / 2.0);
    for _ in 0..30 {
        h.frame(&later);
        h.ui.windows.dreamweave.wanted.clear();
    }
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::DreamWeave)
            .map(|(_, r)| pyreal_horizon::draw::Rect::new(r.x, r.y, r.w, r.h + 80.0));
    crate::ui_shots::write_part(
        &shots.join("dreamweave-mule-warm-items-hover.png"),
        &h,
        &h.ui.art.clone(),
        r,
    );
    let _ = std::fs::remove_dir_all(&dir);
}
