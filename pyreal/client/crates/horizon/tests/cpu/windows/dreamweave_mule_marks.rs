//! Keep and Junk marks on what the account's mule holds, put on in the Shop window or by an
//! outside tool: kept in one file, shown on the account's own mule alone, doing nothing there,
//! and going on with an item bought.

use std::path::{Path, PathBuf};

use pyreal_client_contract::actions::pyreal::{MARK_JUNK, MARK_KEEP};
use pyreal_client_contract::view::{SellSafety, ShopRow, ShopView};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::appraisals::Appraised;
use pyreal_horizon::ui::game::{CharacterEntry, ChatLine, Examined, GameState, Item, Target};
use pyreal_horizon::ui::panels::dreamweave::cache::mule_file_name;
use pyreal_horizon::ui::panels::dreamweave::mule_marks::{file_name, parse, MOST_BYTES};
use pyreal_horizon::ui::panels::dreamweave::native::MULE_PAGE;
use pyreal_horizon::ui::panels::marks::{carried, Mark};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::{DataId, ObjectId};

use crate::Harness;

const ADDRESS: &str = "play.acdreamweave.com:9000";
const ACCOUNT: &str = "larkacct";
const VAULT: u32 = 0x800D_A672;
const WALL: u64 = 1_797_610_000;
const BOOTS: u32 = 0x8000_0101;
const OTHER_BOOTS: u32 = 0x8000_0102;
const SALVAGE: u32 = 0x8000_0103;
const BOUGHT: u32 = 0x8000_0901;
/// The storage's rows are taken once they have held this many frames.
const HOLD: usize = 40;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pyreal-mule-marks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the settings folder");
    dir
}

fn on(name: &str, wall: u64) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: name.into(),
        account: ACCOUNT.into(),
        characters: ["Larkbow", "Larkcook"]
            .iter()
            .map(|n| CharacterEntry {
                id: ObjectId(0x5000_0001),
                name: (*n).into(),
                delete_seconds: 0,
            })
            .collect(),
        player_id: Some(ObjectId(0x5000_0001)),
        address: ADDRESS.into(),
        server_id: Some("dreamweave".into()),
        wall,
        ..GameState::default()
    }
}

struct Held {
    id: u32,
    wcid: u32,
    name: &'static str,
    amount: i32,
    /// What its assessment says.
    says: &'static str,
}

const fn held(id: u32, wcid: u32, name: &'static str, amount: i32, says: &'static str) -> Held {
    Held {
        id,
        wcid,
        name,
        amount,
        says,
    }
}

/// Two pairs of boots that only their assessments tell apart, and three bags of salvage.
fn holds() -> Vec<Held> {
    vec![
        held(BOOTS, 7897, "Steel Toe Boots", 1, "Armor Level: 90"),
        held(OTHER_BOOTS, 7897, "Steel Toe Boots", 1, "Armor Level: 240"),
        held(
            SALVAGE,
            20983,
            "Salvage (73) (3 in vault)",
            3,
            "Workmanship: 4",
        ),
    ]
}

fn item(id: u32, wcid: u32, name: &str) -> Item {
    Item {
        id: ObjectId(id),
        wcid,
        name: name.into(),
        safety: SellSafety {
            appraised: true,
            value: Some(100),
            ..SellSafety::default()
        },
        ..Item::default()
    }
}

/// `owner`'s mule open with `rows`, each assessed when `assessed`.
fn vault(state: &GameState, owner: &str, rows: &[Held], assessed: bool) -> GameState {
    let mut s = state.clone();
    s.new_chat = vec![ChatLine {
        chat_type: 0,
        text: format!("{owner}'s Vault[0x{VAULT:08X}]: BuyRate: 0% SellRate: 0% MaxValue: 1 Buy: Disabled Sell: Disabled"),
        window: 0,
    }];
    s.shop = Some(ShopView {
        open: true,
        vendor: Some(ObjectId(VAULT)),
        stock: rows
            .iter()
            .map(|r| ShopRow {
                item: ObjectId(r.id),
                name: r.name.into(),
                icon: Some(DataId(0x0600_1234)),
                amount: r.amount,
                obj_type: 0x80,
                ..ShopRow::default()
            })
            .collect(),
        ..ShopView::default()
    });
    s.looks = rows.iter().map(|r| item(r.id, r.wcid, r.name)).collect();
    if assessed {
        s.appraised = rows
            .iter()
            .map(|r| Appraised {
                id: ObjectId(r.id),
                delivery: 1,
                success: true,
                detail: Examined {
                    id: ObjectId(r.id),
                    title: r.name.into(),
                    runs: vec![
                        (format!("Value: {}", r.amount * 100), false, 0),
                        (r.says.into(), false, 0),
                    ],
                    ..Examined::default()
                },
                ..Appraised::default()
            })
            .collect();
    }
    s
}

fn harness(dir: &Path) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.hud.settings_dir = Some(dir.to_path_buf());
    h.ui.options.server_interfaces = true;
    h.ui.windows.server_interfaces = true;
    h
}

fn run(h: &mut Harness, state: &GameState, n: usize) -> Vec<UiRequest> {
    let mut s = state.clone();
    let mut asked = Vec::new();
    for _ in 0..n {
        asked.extend(h.frame(&s).requests);
        s.new_chat.clear();
    }
    asked
}

fn write(dir: &Path, text: &str) {
    std::fs::write(dir.join(file_name(ADDRESS, ACCOUNT)), text).expect("the tool's file");
}

fn mule_mark(h: &Harness, id: u32) -> Option<Mark> {
    h.ui.windows.dreamweave.mule.marks.get(ObjectId(id))
}

fn junk(h: &Harness, id: u32) -> bool {
    mule_mark(h, id) == Some(Mark::Junk)
}

/// The rows of `holds` marked.
fn marked(h: &Harness) -> [bool; 3] {
    [BOOTS, OTHER_BOOTS, SALVAGE].map(|id| junk(h, id))
}

/// The red of the trash can, and how many of them the window `id` shows, one to a row.
const RED: u32 = 0xFFE8_4040;
fn cans(h: &Harness, id: WindowId) -> usize {
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == id)
            .map_or(Rect::default(), |(_, r)| r);
    let mut tops: Vec<f32> = h
        .list
        .quads
        .iter()
        .filter(|q| q.tex.is_none() && q.colour == RED && r.contains(q.dst.x, q.dst.y))
        .filter(|q| !mark_buttons(h).iter().any(|b| b.contains(q.dst.x, q.dst.y)))
        .map(|q| q.dst.y)
        .collect();
    tops.sort_by(f32::total_cmp);
    tops.dedup_by(|b, a| {
        let same = *b - *a < 4.0;
        *a = *b;
        same
    });
    tops.len()
}

const BOOTS_LINE: &str = "junk 80000101 7897 Steel Toe Boots\n";
const SALVAGE_LINE: &str = "junk 80000103 20983 Salvage (73)\n";

#[test]
fn a_tools_marks_show_in_the_shop_and_on_the_mule_page_for_each_character_of_the_account() {
    let dir = folder("shows");
    write(
        &dir,
        &format!("# from the tool\n\n{BOOTS_LINE}{SALVAGE_LINE}"),
    );
    for name in ["Larkbow", "Larkcook"] {
        let mut h = harness(&dir);
        let state = on(name, WALL);
        run(&mut h, &state, 2);
        run(&mut h, &vault(&state, "Larkbow", &holds(), true), HOLD);
        assert_eq!(marked(&h), [true, false, true], "{name}");
        assert_eq!(cans(&h, WindowId::Vendor), 2, "{name}");
        // On the Mule page too.
        h.ui.windows.close(WindowId::Vendor);
        h.ui.windows.dreamweave.page = MULE_PAGE;
        h.ui.windows.open(WindowId::DreamWeave, 0.0);
        run(&mut h, &state, 30);
        assert_eq!(cans(&h, WindowId::DreamWeave), 2, "{name}: the Mule page");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn another_players_mule_and_an_ordinary_vendor_show_no_marks() {
    let dir = folder("others");
    write(&dir, BOOTS_LINE);
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    // Seen on the account's own mule first, so the same ids would be known.
    run(&mut h, &vault(&state, "Larkbow", &holds(), true), HOLD);
    assert_eq!(cans(&h, WindowId::Vendor), 1);
    run(&mut h, &state, 2);
    run(&mut h, &vault(&state, "Borin", &holds(), true), HOLD);
    assert!(h.ui.windows.is_open(WindowId::Vendor));
    assert_eq!(cans(&h, WindowId::Vendor), 0, "a mule shared by another");
    run(&mut h, &state, 2);
    let mut shop = vault(&state, "Larkbow", &holds(), true);
    shop.new_chat.clear();
    run(&mut h, &shop, HOLD);
    assert_eq!(cans(&h, WindowId::Vendor), 0, "a vendor");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edit_shows_within_seconds_and_the_file_is_left_alone_without_a_press() {
    let dir = folder("edits");
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let mut open = vault(&state, "Larkbow", &holds(), true);
    run(&mut h, &open, HOLD);
    assert_eq!(marked(&h), [false; 3], "no file yet");
    write(&dir, BOOTS_LINE);
    run(&mut h, &open, 2);
    assert_eq!(marked(&h), [false; 3], "not looked at every frame");
    open.wall += 2;
    run(&mut h, &open, 1);
    assert_eq!(marked(&h), [true, false, false]);
    // Pyreal keeps its own file and leaves the tool's alone.
    open.wall += 10;
    run(&mut h, &open, 2);
    let path = dir.join(file_name(ADDRESS, ACCOUNT));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), BOOTS_LINE);
    // The marks taken out, and the file taken away.
    write(&dir, SALVAGE_LINE);
    open.wall += 2;
    run(&mut h, &open, 1);
    assert_eq!(marked(&h), [false, false, true]);
    std::fs::remove_file(&path).unwrap();
    open.wall += 2;
    run(&mut h, &open, 1);
    assert_eq!(marked(&h), [false; 3]);
    assert!(!path.exists(), "not made again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mark_holds_only_for_its_id_class_and_name_whatever_the_count() {
    let dir = folder("fits");
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let mut open = vault(&state, "Larkbow", &holds(), true);
    for (text, want) in [
        ("junk 80000101 7898 Steel Toe Boots", [false; 3]),
        ("junk 80000101 7897 Leather Boots", [false; 3]),
        ("junk 80000101", [false; 3]),
        ("sell 80000101 7897 Steel Toe Boots", [false; 3]),
        ("junk 80000999 7897 Steel Toe Boots", [false; 3]),
        (
            "junk 80000103 20983 Salvage (73) (9 in vault)",
            [false, false, true],
        ),
        (
            "\u{feff}junk 80000101 7897 Steel Toe Boots\r\n",
            [true, false, false],
        ),
    ] {
        write(&dir, text);
        open.wall += 2;
        run(&mut h, &open, 1);
        run(&mut h, &open, HOLD);
        assert_eq!(marked(&h), want, "{text:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_marked_item_is_known_again_under_a_new_id_by_its_assessment() {
    let dir = folder("renewed");
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    run(&mut h, &vault(&state, "Larkbow", &holds(), true), HOLD);
    let mut gone = state.clone();
    gone.in_world = false;
    run(&mut h, &gone, 2);
    // The tool judges the closed game's file and marks one pair of boots and the salvage.
    write(&dir, &format!("{BOOTS_LINE}{SALVAGE_LINE}"));
    // Each login after, the mule's rows have new ids and another order; some salvage is gone.
    for login in 1..=3 {
        let mut h = harness(&dir);
        let state = on("Larkcook", WALL + login * 3600);
        run(&mut h, &state, 2);
        let n = u32::try_from(login).unwrap() * 0x100;
        let rows = [
            held(BOOTS + n, 7897, "Steel Toe Boots", 1, "Armor Level: 240"),
            held(
                SALVAGE + n,
                20983,
                "Salvage (73) (2 in vault)",
                2,
                "Workmanship: 4",
            ),
            held(
                OTHER_BOOTS + n,
                7897,
                "Steel Toe Boots",
                1,
                "Armor Level: 90",
            ),
        ];
        run(&mut h, &vault(&state, "Larkbow", &rows, false), HOLD);
        assert_eq!(
            rows.each_ref().map(|r| junk(&h, r.id)),
            [false; 3],
            "not assessed yet"
        );
        run(&mut h, &vault(&state, "Larkbow", &rows, true), HOLD);
        assert_eq!(
            rows.each_ref().map(|r| junk(&h, r.id)),
            [false, true, true],
            "login {login}"
        );
        run(&mut h, &gone, 2);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_cannot_be_read_changes_nothing() {
    let dir = folder("broken");
    write(&dir, BOOTS_LINE);
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let mut open = vault(&state, "Larkbow", &holds(), true);
    run(&mut h, &open, HOLD);
    let path = dir.join(file_name(ADDRESS, ACCOUNT));
    let again = |h: &mut Harness, open: &mut GameState| {
        open.wall += 2;
        run(h, open, 1);
        marked(h)
    };
    // Far too large: the marks read before stay.
    std::fs::write(&path, vec![b'x'; usize::try_from(MOST_BYTES).unwrap() + 1]).unwrap();
    assert_eq!(again(&mut h, &mut open), [true, false, false]);
    // A folder in its place.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(again(&mut h, &mut open), [true, false, false]);
    std::fs::remove_dir(&path).unwrap();
    // Cut off in a line, and bytes that are no text: the lines that read still count.
    write(&dir, &format!("{SALVAGE_LINE}junk 80000101 7897 Steel To"));
    assert_eq!(again(&mut h, &mut open), [false, false, true]);
    let mut bytes = vec![0xFF, 0xFE, 0x00, b'\n'];
    bytes.extend_from_slice(BOOTS_LINE.as_bytes());
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(again(&mut h, &mut open), [true, false, false]);
    // The mule's own file is whole through it all.
    run(&mut h, &on("Larkbow", WALL + 100), 2);
    let own = std::fs::read_to_string(dir.join(mule_file_name(ADDRESS, ACCOUNT))).unwrap();
    let own: serde_json::Value = serde_json::from_str(&own).unwrap();
    assert_eq!(own["items"].as_array().unwrap().len(), 3);
    assert_eq!(parse("junk\n\0\njunk zz 1 A\n").1, 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mark_on_the_mules_item_makes_nothing_happen() {
    // The same visit with and without the tool's file asks the same of the game.
    let visit = |marks: bool| {
        let dir = folder(if marks { "acts-marked" } else { "acts-plain" });
        if marks {
            write(&dir, &format!("{BOOTS_LINE}{SALVAGE_LINE}"));
        }
        let mut h = harness(&dir);
        let mut state = on("Larkbow", WALL);
        state.pack = vec![item(0x8000_0800, 7897, "Steel Toe Boots")];
        let mut asked = run(&mut h, &state, 2);
        let open = vault(&state, "Larkbow", &holds(), true);
        asked.extend(run(&mut h, &open, HOLD));
        assert_eq!(marked(&h), [marks, false, marks]);
        let w = &mut h.ui.windows;
        assert!(w.add_junk(&open).is_empty(), "Add Junk");
        assert!(w.automation_marks.1.is_empty(), "Auto-Sell and RynthSuite");
        assert!(w.marks.all().is_empty(), "the character's own marks");
        // The visit goes on, on the Sell tab too, where Junk items carried are appraised.
        let mut selling = open.clone();
        selling.shop.as_mut().expect("open").sell_mode = true;
        asked.extend(run(&mut h, &state, 2));
        asked.extend(run(&mut h, &selling, HOLD));
        let _ = std::fs::remove_dir_all(&dir);
        // The backup names the time; what it holds is the mule's own.
        asked.retain(|r| !matches!(r, UiRequest::CharacterBackupPart { .. }));
        asked
    };
    assert_eq!(visit(true), visit(false));
}

/// The character's mark on the item `id` it carries.
fn mark_of(h: &Harness, state: &GameState, id: u32) -> Option<Mark> {
    let it = carried(state).find(|i| i.id == ObjectId(id))?;
    h.ui.windows.marks.get(it)
}

#[test]
fn an_item_bought_from_a_marked_row_is_marked_junk_in_the_pack() {
    let dir = folder("bought");
    write(&dir, &format!("{BOOTS_LINE}{SALVAGE_LINE}"));
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    run(&mut h, &vault(&state, "Larkbow", &holds(), true), HOLD);
    // Both pairs of boots and one bag are bought. The list comes back without the boots first.
    let left = [held(
        SALVAGE,
        20983,
        "Salvage (73) (2 in vault)",
        2,
        "Workmanship: 4",
    )];
    let mut open = vault(&state, "Larkbow", &left, true);
    run(&mut h, &open, HOLD);
    let ids = [BOUGHT, BOUGHT + 1, BOUGHT + 2];
    open.bought = [BOOTS, OTHER_BOOTS, SALVAGE]
        .into_iter()
        .zip(ids)
        .map(|(row, item)| (ObjectId(row), ObjectId(item)))
        .collect();
    run(&mut h, &open, 2);
    open.pack = vec![
        item(ids[0], 7897, "Steel Toe Boots"),
        item(ids[1], 7897, "Steel Toe Boots"),
        item(ids[2], 20983, "Salvage (73)"),
    ];
    run(&mut h, &open, 2);
    let marks = |h: &Harness, s: &GameState| ids.map(|id| mark_of(h, s, id));
    let junk = Some(Mark::Junk);
    assert_eq!(marks(&h, &open), [junk, None, junk]);
    assert_eq!(
        h.ui.windows.add_junk(&open).len(),
        2,
        "as any Junk item now"
    );
    // Taken off by the player, it stays off; one marked Keep stays Keep.
    let first = open.pack[0].clone();
    h.ui.windows.marks.set(&first, None);
    run(&mut h, &open, HOLD);
    assert_eq!(marks(&h, &open), [None, None, junk]);
    // Another bag, bought and marked Keep before it is seen here.
    open.pack.push(item(BOUGHT + 3, 20983, "Salvage (73)"));
    h.ui.windows
        .marks
        .set(&open.pack[3].clone(), Some(Mark::Keep));
    open.bought.push((ObjectId(SALVAGE), ObjectId(BOUGHT + 3)));
    run(&mut h, &open, 2);
    assert_eq!(mark_of(&h, &open, BOUGHT + 3), Some(Mark::Keep));
    // The marks are the character's own: there at the next login.
    let mut gone = state.clone();
    gone.in_world = false;
    run(&mut h, &gone, 2);
    let mut h = harness(&dir);
    let mut next = on("Larkbow", WALL + 3600);
    next.pack = open.pack.clone();
    run(&mut h, &next, 2);
    assert_eq!(marks(&h, &next), [None, None, junk]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Shop window's Keep and Junk buttons, left to right.
fn mark_buttons(h: &Harness) -> Vec<Rect> {
    let mut r: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 34.0).abs() < 0.5 && (r.h - 28.0).abs() < 0.5)
        .collect();
    r.sort_by(|a, b| a.x.total_cmp(&b.x));
    r
}

fn press(h: &mut Harness, state: &GameState, r: Rect) {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
}

/// `state` with `id` selected in the game.
fn selecting(state: &GameState, id: u32) -> GameState {
    let mut s = state.clone();
    s.target = Some(Target {
        id: ObjectId(id),
        ..Target::default()
    });
    s.new_chat.clear();
    s
}

fn the_file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(file_name(ADDRESS, ACCOUNT))).unwrap_or_default()
}

#[test]
fn the_shops_keep_and_junk_mark_the_mules_selected_item_and_again_take_the_mark_off() {
    let dir = folder("press");
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let open = vault(&state, "Larkbow", &holds(), true);
    run(&mut h, &open, HOLD);
    let buttons = mark_buttons(&h);
    assert_eq!(buttons.len(), 2, "Keep and Junk: {buttons:?}");
    let (keep, can) = (buttons[0], buttons[1]);
    // Nothing selected: nothing marked, and no file made.
    let mut none = open.clone();
    none.new_chat.clear();
    press(&mut h, &none, can);
    assert_eq!((marked(&h), the_file(&dir)), ([false; 3], String::new()));
    // A click on a row chooses it, before the game says it is selected.
    let row = h.input.nav.last.targets.iter().map(|t| t.rect);
    let row = row.filter(|r| (r.h - 34.0).abs() < 0.5);
    let row = row.min_by(|a, b| a.y.total_cmp(&b.y)).expect("a row");
    press(&mut h, &none, row);
    press(&mut h, &none, can);
    assert_eq!(marked(&h), [true, false, false]);
    assert_eq!(the_file(&dir), BOOTS_LINE, "as a tool writes it");
    let boots = selecting(&open, BOOTS);
    assert_eq!(cans(&h, WindowId::Vendor), 1);
    // Keep takes Junk's place, and again takes it off.
    press(&mut h, &boots, keep);
    assert_eq!(mule_mark(&h, BOOTS), Some(Mark::Keep));
    assert_eq!(the_file(&dir), BOOTS_LINE.replace("junk", "keep"));
    press(&mut h, &boots, keep);
    assert_eq!(
        (mule_mark(&h, BOOTS), the_file(&dir)),
        (None, String::new())
    );
    // The count DreamWeave writes in a name is left out.
    press(&mut h, &selecting(&open, SALVAGE), can);
    assert_eq!(the_file(&dir), SALVAGE_LINE);
    assert!(
        h.ui.windows.marks.all().is_empty(),
        "nothing carried is marked"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_press_changes_only_the_lines_about_its_item() {
    let dir = folder("others-lines");
    let rest = format!("# the tool's own\r\nnot a mark\n\n{SALVAGE_LINE}keep 80000999 5 Lost");
    write(&dir, "");
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let open = vault(&state, "Larkbow", &holds(), true);
    run(&mut h, &open, HOLD);
    // The tool writes just before the press.
    write(&dir, &rest);
    let can = mark_buttons(&h)[1];
    let boots = selecting(&open, BOOTS);
    press(&mut h, &boots, can);
    assert_eq!(the_file(&dir), format!("{rest}\n{BOOTS_LINE}"));
    assert_eq!(marked(&h), [true, false, true], "the tool's marks show too");
    press(&mut h, &boots, can);
    assert_eq!(the_file(&dir), format!("{rest}\n"));
    // A file that cannot be read is not written over.
    let large = "x".repeat(usize::try_from(MOST_BYTES).unwrap() + 1);
    write(&dir, &large);
    press(&mut h, &boots, can);
    assert_eq!(the_file(&dir), large);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mark_put_on_in_the_shop_is_changed_and_taken_off_under_the_items_new_id() {
    let dir = folder("press-renewed");
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let open = vault(&state, "Larkbow", &holds(), true);
    run(&mut h, &open, HOLD);
    let can = mark_buttons(&h)[1];
    press(&mut h, &selecting(&open, BOOTS), can);
    let mut gone = state.clone();
    gone.in_world = false;
    run(&mut h, &gone, 2);
    let mut h = harness(&dir);
    let state = on("Larkcook", WALL + 3600);
    run(&mut h, &state, 2);
    let mut rows = holds();
    for r in &mut rows {
        r.id += 0x100;
    }
    let open = vault(&state, "Larkbow", &rows, true);
    run(&mut h, &open, HOLD);
    assert!(junk(&h, BOOTS + 0x100));
    let boots = selecting(&open, BOOTS + 0x100);
    let keep = mark_buttons(&h)[0];
    press(&mut h, &boots, keep);
    assert_eq!(the_file(&dir), "keep 80000201 7897 Steel Toe Boots\n");
    press(&mut h, &boots, keep);
    assert_eq!(
        (mule_mark(&h, BOOTS + 0x100), the_file(&dir)),
        (None, String::new())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_latest_line_about_an_item_counts() {
    let dir = folder("latest");
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let open = vault(&state, "Larkbow", &holds(), true);
    run(&mut h, &open, HOLD);
    // Two ids the same boots had, seen one after the other, and now a third.
    write(
        &dir,
        "keep 80000201 7897 Steel Toe Boots\njunk 80000101 7897 Steel Toe Boots\n",
    );
    for (n, want) in [(0, Mark::Junk), (0x100, Mark::Keep), (0x200, Mark::Junk)] {
        run(&mut h, &state, 2);
        let rows = [held(
            BOOTS + n,
            7897,
            "Steel Toe Boots",
            1,
            "Armor Level: 90",
        )];
        run(&mut h, &vault(&state, "Larkbow", &rows, true), HOLD);
        assert_eq!(mule_mark(&h, BOOTS + n), Some(want), "{n:x}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_mark_keys_mark_the_mules_selected_item() {
    let dir = folder("keys");
    let mut h = harness(&dir);
    let mut state = on("Larkbow", WALL);
    state.pack = vec![item(BOUGHT, 7897, "Steel Toe Boots")];
    run(&mut h, &state, 2);
    let open = vault(&state, "Larkbow", &holds(), true);
    run(&mut h, &open, HOLD);
    let key = |h: &mut Harness, s: &GameState, action: u32| {
        h.input.actions.push(action);
        h.frame(s);
    };
    let boots = selecting(&open, BOOTS);
    key(&mut h, &boots, MARK_JUNK.0);
    assert_eq!(marked(&h), [true, false, false]);
    assert_eq!(mark_of(&h, &open, BOUGHT), None);
    key(&mut h, &boots, MARK_JUNK.0);
    assert_eq!(marked(&h), [false; 3]);
    key(&mut h, &selecting(&open, BOUGHT), MARK_KEEP.0);
    assert_eq!(
        mark_of(&h, &open, BOUGHT),
        Some(Mark::Keep),
        "one carried, as before"
    );
    assert_eq!(the_file(&dir), "");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_accounts_own_mule_has_keep_and_junk() {
    let dir = folder("no-buttons");
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let mut vendor = vault(&state, "Larkbow", &holds(), true);
    vendor.new_chat.clear();
    for (shop, what) in [
        (
            vault(&state, "Borin", &holds(), true),
            "a mule shared by another",
        ),
        (vendor, "a vendor"),
    ] {
        run(&mut h, &shop, HOLD);
        assert!(h.ui.windows.is_open(WindowId::Vendor), "{what}");
        assert!(mark_buttons(&h).is_empty(), "{what}");
        h.input.actions.push(MARK_JUNK.0);
        h.frame(&selecting(&shop, BOOTS));
        assert_eq!(
            (marked(&h), the_file(&dir)),
            ([false; 3], String::new()),
            "{what}"
        );
        run(&mut h, &state, 2);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_item_bought_from_a_row_marked_keep_is_marked_keep() {
    let dir = folder("bought-keep");
    write(&dir, &BOOTS_LINE.replace("junk", "keep"));
    let mut h = harness(&dir);
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let mut open = vault(&state, "Larkbow", &holds(), true);
    run(&mut h, &open, HOLD);
    open.new_chat.clear();
    open.bought = vec![(ObjectId(BOOTS), ObjectId(BOUGHT))];
    open.pack = vec![item(BOUGHT, 7897, "Steel Toe Boots")];
    run(&mut h, &open, 2);
    assert_eq!(mark_of(&h, &open, BOUGHT), Some(Mark::Keep));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Not a claim: the Shop window with the mule open and some of its rows marked, and the Mule
/// page, into `<PYREAL_UI_SHOTS>/mule-marks-*.png`. Item pictures come from the data under
/// `PYREAL_TEST_DAT_DIR` when it is there.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_marked_mule_for_a_person_to_look_at() {
    let Some(shots) = std::env::var_os("PYREAL_UI_SHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&shots).expect("the pictures' folder");
    let dir = folder("shots");
    let things: [(&str, u32, i32, bool); 9] = [
        ("Ivory Long Sword", 0x0600_1355, 1, true),
        ("Yew Longbow", 0x0600_1036, 1, true),
        ("Bronze Helm", 0x0600_1393, 1, true),
        ("Chainmail Gauntlets", 0x0600_1031, 1, false),
        ("Leather Boots", 0x0600_1043, 1, true),
        ("Copper Ring", 0x0600_10B2, 1, false),
        ("Mana Stone (12 in vault)", 0x0600_32D0, 12, false),
        ("Salvaged Iron (4 in vault)", 0x0600_33A4, 4, true),
        ("Sapphire (4 in vault)", 0x0600_2C9B, 4, false),
    ];
    let rows: Vec<Held> = (0..)
        .zip(things)
        .map(|(i, (name, _, amount, _))| {
            held(0x8000_0301 + i, 500 + i, name, amount, "Workmanship: 4")
        })
        .collect();
    let text: String = rows
        .iter()
        .zip(things)
        .filter(|(_, t)| t.3)
        .map(|(r, t)| {
            let word = if t.0.contains("Sword") {
                "keep"
            } else {
                "junk"
            };
            format!("{word} {:08x} {} {}\n", r.id, r.wcid, r.name)
        })
        .collect();
    write(&dir, &text);
    let mut h = harness(&dir);
    if let Some(dats) = std::env::var_os("PYREAL_TEST_DAT_DIR") {
        use pyreal_horizon::art::AcArt as _;
        pyreal_client_contract::options::store::init();
        let store =
            pyreal_dat::RetailDatStore::open_dir(Path::new(&dats)).expect("the data files open");
        h.ui.art.set_ac_store(std::sync::Arc::new(store));
    }
    let state = on("Larkbow", WALL);
    run(&mut h, &state, 2);
    let mut open = vault(&state, "Larkbow", &rows, true);
    let shop = open.shop.as_mut().expect("open");
    for (row, (_, icon, ..)) in shop.stock.iter_mut().zip(things) {
        row.icon = Some(DataId(icon));
    }
    shop.buy_list = vec![shop.stock[2].clone(), shop.stock[5].clone()];
    for (look, (_, icon, ..)) in open.looks.iter_mut().zip(things) {
        look.ac_icon = Some(icon);
    }
    run(&mut h, &open, HOLD);
    let picture = |h: &Harness, id: WindowId, name: &str| {
        let r = h.ui.windows.rects(1.0);
        let r = r.into_iter().find(|(w, _)| *w == id).map(|(_, r)| r);
        crate::ui_shots::write_part(&shots.join(name), h, &h.ui.art.clone(), r);
    };
    let junk = mark_buttons(&h)[1];
    h.move_to(junk.x + junk.w / 2.0, junk.y + junk.h / 2.0);
    run(&mut h, &selecting(&open, rows[4].id), 90);
    crate::ui_shots::write(&shots.join("mule-marks-tooltip.png"), &h, &h.ui.art.clone());
    h.move_to(1.0, 1.0);
    run(&mut h, &selecting(&open, rows[4].id), 30);
    picture(&h, WindowId::Vendor, "mule-marks-shop.png");
    h.ui.windows.close(WindowId::Vendor);
    h.ui.windows.dreamweave.page = MULE_PAGE;
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    run(&mut h, &state, 30);
    picture(&h, WindowId::DreamWeave, "mule-marks-page.png");
    let _ = std::fs::remove_dir_all(&dir);
}

const STATUS: &str = "This item cannot be activated.\n\n";
/// A pair of boots' spells, as one login and the next list them.
const SPELLS: &str = "Armor Level: 90\n\nSpells: Bane, Ward\n\nSpellcraft: 200.\n\nSpell Descriptions:\n~ Bane: Protects.\n~ Ward: Wards.";
const TURNED: &str = "Armor Level: 90\n\nSpells: Ward, Bane\n\nSpellcraft: 200.\n\nSpell Descriptions:\n~ Ward: Wards.\n~ Bane: Protects.";
const OTHERS: &str = "Armor Level: 90\n\nSpells: Bane, Wall\n\nSpellcraft: 200.\n\nSpell Descriptions:\n~ Bane: Protects.\n~ Wall: Walls.";
const CAST_ON: &str = "\n\nEnchantments:\n\n~ Impenetrability: Hardens.";

/// The mule holding boots at each of `rows`' ids, saying what each says.
fn boots(state: &GameState, rows: &[(u32, &str)]) -> GameState {
    let rows: Vec<Held> = rows
        .iter()
        .map(|(id, says)| {
            let says: &'static str = Box::leak((*says).to_owned().into_boxed_str());
            held(*id, 7897, "Steel Toe Boots", 1, says)
        })
        .collect();
    vault(state, "Larkbow", &rows, true)
}

/// The boots the mule holds, and those of them marked Junk.
type Visit<'a> = (&'a [(u32, &'a str)], &'a [u32]);

/// Each of `visits` in a login of its own, with the marks it must show.
fn logins(dir: &Path, visits: &[Visit<'_>]) {
    for (n, (rows, want)) in visits.iter().enumerate() {
        let mut h = harness(dir);
        let state = on("Larkbow", WALL + 3600 * n as u64);
        run(&mut h, &state, 2);
        run(&mut h, &boots(&state, rows), HOLD);
        let shown: Vec<u32> = rows.iter().map(|r| r.0).filter(|r| junk(&h, *r)).collect();
        assert_eq!(shown, *want, "login {n}");
        let mut gone = state.clone();
        gone.in_world = false;
        run(&mut h, &gone, 2);
    }
}

#[test]
fn a_mark_stays_when_the_spells_come_in_another_order_or_a_passing_line_comes_or_goes() {
    for (name, then) in [
        ("turned", TURNED.to_owned()),
        ("status", format!("{STATUS}{SPELLS}")),
        ("buffed", format!("{SPELLS}{CAST_ON}")),
    ] {
        let dir = folder(name);
        write(&dir, BOOTS_LINE);
        let (new, newest) = (BOOTS + 0x100, BOOTS + 0x200);
        logins(
            &dir,
            &[
                (&[(BOOTS, SPELLS), (OTHER_BOOTS, OTHERS)], &[BOOTS]),
                (&[(new, OTHERS), (new + 1, &then)], &[new + 1]),
                (&[(newest, SPELLS), (newest + 1, OTHERS)], &[newest]),
                // Under the same id too.
                (&[(newest, &then), (newest + 1, OTHERS)], &[newest]),
            ],
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_buff_that_changes_the_armor_level_leaves_the_mark_on() {
    let dir = folder("raised");
    write(&dir, BOOTS_LINE);
    let raised = format!("{}{CAST_ON}", SPELLS.replace("90", "310"));
    logins(
        &dir,
        &[
            (&[(BOOTS, &raised)], &[BOOTS]),
            (&[(BOOTS, SPELLS)], &[BOOTS]),
            (&[(BOOTS, &raised)], &[BOOTS]),
            (&[(BOOTS + 0x100, TURNED)], &[BOOTS + 0x100]),
        ],
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_id_used_again_for_another_item_does_not_take_the_mark_along() {
    let dir = folder("reused");
    write(&dir, BOOTS_LINE);
    let moved = BOOTS + 0x100;
    logins(
        &dir,
        &[
            (&[(BOOTS, SPELLS)], &[BOOTS]),
            (&[(BOOTS, OTHERS), (moved, TURNED)], &[moved]),
            (&[(BOOTS, OTHERS)], &[]),
            (&[(moved + 1, SPELLS)], &[moved + 1]),
        ],
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_mark_on_an_id_used_again_counts() {
    // By a press, and by a tool that writes another line for the id.
    for tool in [false, true] {
        let dir = folder(if tool { "reused-tool" } else { "reused-press" });
        write(&dir, BOOTS_LINE);
        logins(&dir, &[(&[(BOOTS, SPELLS)], &[BOOTS])]);
        let mut h = harness(&dir);
        let state = on("Larkbow", WALL + 3600);
        run(&mut h, &state, 2);
        let mut open = boots(&state, &[(BOOTS, OTHERS)]);
        run(&mut h, &open, HOLD);
        assert_eq!(mule_mark(&h, BOOTS), None);
        if tool {
            write(&dir, &format!("{BOOTS_LINE}{BOOTS_LINE}"));
            open.wall += 2;
        } else {
            let can = mark_buttons(&h)[1];
            press(&mut h, &selecting(&open, BOOTS), can);
            assert_eq!(the_file(&dir), BOOTS_LINE);
        }
        run(&mut h, &open, HOLD);
        assert!(junk(&h, BOOTS), "tool: {tool}");
        let mut gone = state.clone();
        gone.in_world = false;
        run(&mut h, &gone, 2);
        logins(
            &dir,
            &[(
                &[(BOOTS + 0x100, OTHERS), (BOOTS + 0x101, SPELLS)],
                &[BOOTS + 0x100],
            )],
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn marks_kept_by_an_older_pyreal_last_through_the_update() {
    use pyreal_horizon::ui::panels::dreamweave::mule::Detail;
    use pyreal_horizon::ui::panels::dreamweave::mule_marks::old_look;
    let dir = folder("updated");
    // The marked boots are on the mule under their id, and under a newer one than the line's.
    let lines = format!("{BOOTS_LINE}junk 80000050 7897 Steel Toe Boots\n");
    write(&dir, &lines);
    let said = format!("{STATUS}{SPELLS}");
    logins(
        &dir,
        &[(&[(BOOTS, &said), (OTHER_BOOTS, OTHERS)], &[BOOTS])],
    );
    let path = dir.join(mule_file_name(ADDRESS, ACCOUNT));
    let own = std::fs::read_to_string(&path).unwrap();
    let mut own: serde_json::Value = serde_json::from_str(&own).unwrap();
    let number = |id: u32| {
        let kept = own["details"][id.to_string()].clone();
        old_look(&serde_json::from_value::<Detail>(kept).unwrap())
    };
    // As 0.6.3 wrote it: the numbers under `marked` alone.
    let marked = serde_json::json!({
        BOOTS.to_string(): number(BOOTS),
        0x8000_0050_u32.to_string(): number(OTHER_BOOTS),
    });
    let file = own.as_object_mut().unwrap();
    assert!(file.remove("looks").is_some());
    file.insert("marked".into(), marked);
    std::fs::write(&path, own.to_string()).unwrap();
    // The first visit after the update has new ids and another order of spells.
    let new = BOOTS + 0x100;
    logins(
        &dir,
        &[
            (&[(new, TURNED), (new + 1, OTHERS)], &[new, new + 1]),
            (&[(new, TURNED), (new + 1, OTHERS)], &[new, new + 1]),
        ],
    );
    let own = std::fs::read_to_string(&path).unwrap();
    let own: serde_json::Value = serde_json::from_str(&own).unwrap();
    assert!(own.get("marked").is_none(), "no old numbers left");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_old_number_with_no_assessment_left_is_still_compared() {
    use pyreal_horizon::ui::panels::dreamweave::mule::Detail;
    use pyreal_horizon::ui::panels::dreamweave::mule_marks::old_look;
    let dir = folder("updated-late");
    write(&dir, BOOTS_LINE);
    logins(&dir, &[(&[(BOOTS, SPELLS)], &[BOOTS])]);
    let path = dir.join(mule_file_name(ADDRESS, ACCOUNT));
    let own = std::fs::read_to_string(&path).unwrap();
    let mut own: serde_json::Value = serde_json::from_str(&own).unwrap();
    let kept: Detail = serde_json::from_value(own["details"][BOOTS.to_string()].clone()).unwrap();
    let file = own.as_object_mut().unwrap();
    file.remove("looks");
    file.insert("details".into(), serde_json::json!({}));
    file.insert("items".into(), serde_json::json!([]));
    file.insert(
        "marked".into(),
        serde_json::json!({ BOOTS.to_string(): old_look(&kept) }),
    );
    std::fs::write(&path, own.to_string()).unwrap();
    let new = BOOTS + 0x100;
    logins(
        &dir,
        &[
            (&[(new, OTHERS), (new + 1, SPELLS)], &[new + 1]),
            (&[(new + 2, TURNED)], &[new + 2]),
        ],
    );
    let _ = std::fs::remove_dir_all(&dir);
}
