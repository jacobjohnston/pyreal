//! Loot sorting: new items in the main pack go to the side pack a rule names once they have
//! settled and the player is not busy; a split stack or an item moved in by hand stays; a world
//! that does not let items move without a click stops it, and Sort Now still works. What a
//! combine makes moves as soon as the use is over.

use pyreal_client_contract::view::{ItemRunKind, ItemStep, SlotDecoration};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::game::{GameState, Item};
use pyreal_horizon::ui::panels::sort::SortBy;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;
use pyreal_rules::weenie::item_type;

use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0201);
const RUBY: ObjectId = ObjectId(0x8000_0202);
const SACK: ObjectId = ObjectId(0x8000_0205);
const OPAL: ObjectId = ObjectId(0x8000_0206);

fn item(id: ObjectId, name: &str, obj_type: u32, stack: u32) -> Item {
    Item {
        id,
        name: name.into(),
        stack: Some(stack),
        decoration: Some(SlotDecoration {
            obj_type,
            items_capacity: if obj_type == item_type::CONTAINER {
                24
            } else {
                0
            },
            ..SlotDecoration::default()
        }),
        ..Item::default()
    }
}

fn carrying() -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        pack: vec![item(SWORD, "Long Sword", item_type::MELEE_WEAPON, 1)],
        side_packs: vec![(
            item(SACK, "Sack", item_type::CONTAINER, 1),
            vec![item(OPAL, "Black Opal", item_type::GEM, 2)],
        )],
        ..GameState::default()
    }
}

/// The interface in the world with the character's items settled and a rule sending gems to
/// the sack.
fn settled(state: &GameState) -> Harness {
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions {
        sort_loot: true,
        ..Default::default()
    });
    h.frame(state);
    h.ui.windows
        .sort_rules
        .set(SACK, SortBy::Kind(item_type::GEM));
    h.ui.time += 11.0;
    h.frame(state);
    h.frame(state);
    h
}

/// `seconds` later, what the frame asked for.
fn after(h: &mut Harness, state: &GameState, seconds: f64) -> Outcome {
    h.ui.time += seconds;
    h.frame(state)
}

fn sort_runs(out: &Outcome) -> Vec<&UiRequest> {
    out.requests
        .iter()
        .filter(|r| {
            matches!(
                r,
                UiRequest::ItemRun {
                    kind: ItemRunKind::Sort,
                    ..
                }
            )
        })
        .collect()
}

#[test]
fn new_loot_goes_to_its_pack_once_settled_and_once_the_corpse_is_closed() {
    let mut state = carrying();
    let mut h = settled(&state);
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    state.loot = Some((ObjectId(0x8000_0900), "Corpse".into(), Vec::new()));
    h.frame(&state);
    assert!(h.ui.windows.sorter.new_loot.contains_key(&RUBY));
    assert!(
        sort_runs(&after(&mut h, &state, 5.0)).is_empty(),
        "the corpse is still open"
    );
    state.loot = None;
    assert!(
        sort_runs(&after(&mut h, &state, 1.0)).is_empty(),
        "not quiet for long enough"
    );
    let out = after(&mut h, &state, 1.0);
    let run = UiRequest::ItemRun {
        kind: ItemRunKind::Sort,
        steps: vec![ItemStep::Move {
            item: RUBY,
            container: SACK,
        }],
    };
    assert_eq!(sort_runs(&out), [&run]);
    assert!(
        sort_runs(&after(&mut h, &state, 5.0)).is_empty(),
        "sent once"
    );
}

#[test]
fn new_loot_waits_while_rynth_sorts_auto_sort_has_the_packs() {
    let mut state = carrying();
    let mut h = settled(&state);
    h.ui.windows.automation.view.auto_sort = true;
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    h.frame(&state);
    assert!(sort_runs(&after(&mut h, &state, 5.0)).is_empty());
    h.ui.windows.automation.view.auto_sort = false;
    assert_eq!(sort_runs(&after(&mut h, &state, 5.0)).len(), 1);
}

#[test]
fn new_loot_is_sorted_in_peace_and_in_each_combat_stance() {
    use pyreal_client_contract::combat_mode::{MAGIC, MELEE, MISSILE, NONCOMBAT};
    for stance in [NONCOMBAT, MELEE, MISSILE, MAGIC] {
        let mut state = carrying();
        state.combat_mode = stance;
        let mut h = settled(&state);
        state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
        h.frame(&state);
        let out = after(&mut h, &state, 5.0);
        let run = UiRequest::ItemRun {
            kind: ItemRunKind::Sort,
            steps: vec![ItemStep::Move {
                item: RUBY,
                container: SACK,
            }],
        };
        assert_eq!(sort_runs(&out), [&run], "stance {stance}");
    }
}

#[test]
fn a_bought_item_is_sorted_with_the_shop_still_open_and_one_up_for_sale_stays() {
    use pyreal_client_contract::view::{ShopRow, ShopView};
    let mut state = carrying();
    state.shop = Some(ShopView {
        open: true,
        vendor: Some(ObjectId(0x8000_0950)),
        ..ShopView::default()
    });
    let mut h = settled(&state);
    const EMERALD: ObjectId = ObjectId(0x8000_0209);
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    state.pack.push(item(EMERALD, "Emerald", item_type::GEM, 1));
    if let Some(shop) = state.shop.as_mut() {
        shop.sell_list.push(ShopRow {
            item: EMERALD,
            ..ShopRow::default()
        });
    }
    h.frame(&state);
    let out = after(&mut h, &state, 5.0);
    let run = UiRequest::ItemRun {
        kind: ItemRunKind::Sort,
        steps: vec![ItemStep::Move {
            item: RUBY,
            container: SACK,
        }],
    };
    assert_eq!(sort_runs(&out), [&run]);
    assert!(
        h.ui.windows.sorter.new_loot.contains_key(&EMERALD),
        "kept for when it comes off the sell list"
    );
}

#[test]
fn an_item_moved_in_by_hand_or_split_off_a_stack_is_not_new() {
    let mut state = carrying();
    let mut h = settled(&state);
    // The opal comes out of the sack into the main pack.
    let opal = state.side_packs[0].1.remove(0);
    state.pack.push(opal);
    h.frame(&state);
    // A stack of two split in two: a new id, but no more opals than before.
    state.pack.last_mut().unwrap().stack = Some(1);
    state
        .pack
        .push(item(ObjectId(0x8000_0207), "Black Opal", item_type::GEM, 1));
    h.frame(&state);
    assert!(h.ui.windows.sorter.new_loot.is_empty());
    assert!(sort_runs(&after(&mut h, &state, 10.0)).is_empty());
}

fn ruby_to_the_sack() -> UiRequest {
    UiRequest::ItemRun {
        kind: ItemRunKind::Sort,
        steps: vec![ItemStep::Move {
            item: RUBY,
            container: SACK,
        }],
    }
}

#[test]
fn new_loot_auto_cram_put_in_another_side_pack_still_goes_to_its_rules_pack() {
    const BAG: ObjectId = ObjectId(0x8000_0208);
    let mut state = carrying();
    state
        .side_packs
        .push((item(BAG, "Bag", item_type::CONTAINER, 1), Vec::new()));
    let mut h = settled(&state);
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    after(&mut h, &state, 0.5);
    // Auto Cram sends it to the bag; the move lands a moment later.
    h.ui.windows.sorter.note_moved(&[RUBY.0], h.ui.time);
    assert!(
        sort_runs(&after(&mut h, &state, 4.0)).is_empty(),
        "the cram is waited for"
    );
    let ruby = state.pack.pop().unwrap();
    state.side_packs[1].1.push(ruby);
    let out = after(&mut h, &state, 0.5);
    assert_eq!(sort_runs(&out), [&ruby_to_the_sack()]);
    assert!(h.ui.windows.sorter.new_loot.is_empty());
}

#[test]
fn new_loot_the_player_moves_to_a_side_pack_by_hand_stays_there() {
    const BAG: ObjectId = ObjectId(0x8000_0208);
    let mut state = carrying();
    state
        .side_packs
        .push((item(BAG, "Bag", item_type::CONTAINER, 1), Vec::new()));
    let mut h = settled(&state);
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    after(&mut h, &state, 0.5);
    let ruby = state.pack.pop().unwrap();
    state.side_packs[1].1.push(ruby);
    after(&mut h, &state, 0.5);
    assert!(h.ui.windows.sorter.new_loot.is_empty());
    assert!(sort_runs(&after(&mut h, &state, 5.0)).is_empty());
}

#[test]
fn an_item_a_combine_makes_moves_as_soon_as_the_use_is_over() {
    let mut state = carrying();
    let mut h = settled(&state);
    // A tool is aimed, then used on an item.
    state.targeting = true;
    h.frame(&state);
    state.targeting = false;
    state.combines += 1;
    after(&mut h, &state, 0.3);
    // What it made comes a moment later.
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    after(&mut h, &state, 0.4);
    assert!(h.ui.windows.sorter.made.contains(&RUBY));
    assert!(
        sort_runs(&after(&mut h, &state, 0.2)).is_empty(),
        "it has only just come"
    );
    let out = after(&mut h, &state, 0.4);
    assert_eq!(sort_runs(&out), [&ruby_to_the_sack()]);
    assert!(h.ui.windows.sorter.made.is_empty());
}

#[test]
fn an_item_that_comes_long_after_a_combine_waits_as_loot_does() {
    let mut state = carrying();
    let mut h = settled(&state);
    state.combines += 1;
    h.frame(&state);
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    after(&mut h, &state, 6.0);
    assert!(h.ui.windows.sorter.made.is_empty());
    assert!(
        sort_runs(&after(&mut h, &state, 1.0)).is_empty(),
        "not settled"
    );
    let out = after(&mut h, &state, 2.5);
    assert_eq!(sort_runs(&out), [&ruby_to_the_sack()]);
}

#[test]
fn a_world_that_stops_items_moving_without_a_click_leaves_sort_now() {
    let mut state = carrying();
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy.automation.insert(
        pyreal_plugin_api::AutoDomain::Loot,
        pyreal_plugin_api::DomainRule::InteractiveOnly,
    );
    state.world_policy = std::sync::Arc::new(policy);
    let mut h = settled(&state);
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    h.frame(&state);
    assert!(sort_runs(&after(&mut h, &state, 10.0)).is_empty());
    assert!(matches!(
        h.ui.windows.sort_now(&state),
        Some(UiRequest::ItemRun {
            kind: ItemRunKind::Sort,
            ..
        })
    ));
    assert!(pyreal_horizon::ui::panels::sort::refusal(&state).is_some());
}

const SACK_TWO: ObjectId = ObjectId(0x8000_0208);

/// The character with a second sack after the first, the ruby in the main pack, and the
/// inventory open.
fn two_sacks() -> (GameState, Harness) {
    let mut state = carrying();
    state.pack.push(item(RUBY, "Ruby", item_type::GEM, 1));
    state
        .side_packs
        .push((item(SACK_TWO, "Sack", item_type::CONTAINER, 1), Vec::new()));
    let mut h = Harness::new(Default::default());
    h.ui.windows
        .open(pyreal_horizon::ui::panels::WindowId::Inventory, -1.0);
    h.frame(&state);
    h.frame(&state);
    (state, h)
}

fn click(h: &mut Harness, state: &GameState, r: pyreal_horizon::draw::Rect) -> Outcome {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.press();
    let mut out = h.frame(state);
    h.release();
    let up = h.frame(state);
    out.requests.extend(up.requests);
    out.settings.extend(up.settings);
    h.frame(state);
    out
}

/// The nav stops `w` wide and `h` high, top to bottom.
fn stops(h: &Harness, w: f32, high: f32) -> Vec<pyreal_horizon::draw::Rect> {
    let mut r: Vec<_> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - w).abs() < 0.5 && (r.h - high).abs() < 0.5)
        .collect();
    r.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
    r
}

#[test]
fn two_packs_of_one_name_are_numbered_by_place_and_a_rule_stays_with_its_pack() {
    let (mut state, mut h) = two_sacks();
    let w = &h.ui.windows;
    assert_eq!(w.pack_label(&state, SACK), "Sack (1)");
    assert_eq!(w.pack_label(&state, SACK_TWO), "Sack (2)");
    h.ui.windows
        .sort_rules
        .set(SACK_TWO, SortBy::Kind(item_type::GEM));
    // The packs change places: the numbers follow the places, the rule its pack.
    state.side_packs.swap(0, 1);
    h.frame(&state);
    let w = &h.ui.windows;
    assert_eq!(w.pack_label(&state, SACK_TWO), "Sack (1)");
    assert_eq!(w.pack_label(&state, SACK), "Sack (2)");
    let ruby = state.pack.iter().find(|i| i.id == RUBY).unwrap().clone();
    assert_eq!(w.sort_rules.pack_for(&ruby, None), Some(SACK_TWO));
    // A pack the player named goes by that name, and the other is just a Sack.
    h.ui.windows.pack_names.set(SACK_TWO, "Gem Sack");
    assert_eq!(h.ui.windows.pack_label(&state, SACK_TWO), "Gem Sack");
    assert_eq!(h.ui.windows.pack_label(&state, SACK), "Sack");
}

#[test]
fn sort_into_lists_the_packs_and_makes_a_rule_for_the_items_kind() {
    let (state, mut h) = two_sacks();
    let ruby = state.pack.iter().find(|i| i.id == RUBY).unwrap().clone();
    let at = pyreal_horizon::draw::Rect::new(100.0, 100.0, 44.0, 44.0);
    h.ui.windows.sort_menu = Some(pyreal_horizon::ui::panels::sort::SortMenu {
        item: ruby.clone(),
        at,
    });
    h.frame(&state);
    // The list's rows: Sack (1), Sack (2), Loot Sorting.
    let menu_rows: Vec<_> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.h - 26.0).abs() < 0.5 && r.y > at.y && (r.x - 103.0).abs() < 1.0)
        .collect();
    assert_eq!(menu_rows.len(), 3, "{menu_rows:?}");
    let out = click(&mut h, &state, menu_rows[1]);
    assert_eq!(
        h.ui.windows.sort_rules.pack_for(&ruby, None),
        Some(SACK_TWO)
    );
    assert!(out
        .settings
        .contains(&("sort-loot".to_owned(), "true".to_owned())));
}

#[test]
fn the_loot_sorting_button_opens_the_panel_where_a_rule_is_added_and_sort_now_moves_items() {
    let (state, mut h) = two_sacks();
    let button = *stops(&h, 34.0, 26.0)
        .last()
        .expect("the Loot Sorting button");
    click(&mut h, &state, button);
    assert!(h
        .ui
        .windows
        .is_open(pyreal_horizon::ui::panels::WindowId::LootSorting));
    // Add Rule, then the new rule's pack: the second sack.
    let add = *stops(&h, 110.0, 28.0).first().expect("Add Rule");
    click(&mut h, &state, add);
    assert_eq!(h.ui.windows.sort_rules.rules.len(), 1);
    let rule = h.ui.windows.sort_rules.rules[0].clone();
    assert_eq!(rule.by, pyreal_horizon::ui::panels::sort::kinds()[0].by());
    h.ui.windows.sort_rules.replace(
        0,
        pyreal_horizon::ui::panels::sort::SortRule {
            pack: SACK_TWO,
            by: SortBy::Kind(item_type::GEM),
        },
    );
    h.frame(&state);
    assert_eq!(h.ui.windows.sort_waiting(&state), 1);
    let sort_now = stops(&h, 110.0, 28.0).into_iter().last().expect("Sort Now");
    let out = click(&mut h, &state, sort_now);
    let run = UiRequest::ItemRun {
        kind: ItemRunKind::Sort,
        steps: vec![ItemStep::Move {
            item: RUBY,
            container: SACK_TWO,
        }],
    };
    assert!(out.requests.contains(&run), "{:?}", out.requests);
}

#[test]
fn a_choice_in_an_open_list_is_picked_over_the_rule_below_it() {
    use pyreal_horizon::ui::panels::sort::SortRule;
    let (state, mut h) = two_sacks();
    h.ui.windows
        .open(pyreal_horizon::ui::panels::WindowId::LootSorting, 0.0);
    let gems = SortBy::Kind(item_type::GEM);
    for _ in 0..2 {
        h.ui.windows.sort_rules.add(SortRule {
            pack: SACK_TWO,
            by: gems.clone(),
        });
    }
    h.frame(&state);
    // The two rules' pack boxes, one above the other.
    let packs = stops(&h, 128.0, 26.0);
    assert_eq!(packs.len(), 2, "{packs:?}");
    click(&mut h, &state, packs[0]);
    // The open list's first row, Sack (1), lies over the second rule's pack box.
    let first = pyreal_horizon::draw::Rect::new(
        packs[0].x + 3.0,
        packs[0].bottom() + 5.0,
        packs[0].w - 6.0,
        26.0,
    );
    let (mx, my) = (first.x + first.w / 2.0, first.y + first.h / 2.0);
    assert!(packs[1].contains(mx, my), "{first:?} misses {:?}", packs[1]);
    click(&mut h, &state, first);
    let rules = &h.ui.windows.sort_rules.rules;
    assert_eq!(
        rules[0].pack, SACK,
        "the list's choice goes to the first rule"
    );
    assert_eq!(
        rules[1].pack, SACK_TWO,
        "the rule under the list is left alone"
    );
}

#[test]
fn escape_closes_the_rename_box_and_a_name_is_kept_on_save() {
    let (state, mut h) = two_sacks();
    let at = h.ui.drops.iter().map(|(r, _)| *r).next().unwrap();
    h.ui.windows.rename_box = Some(pyreal_horizon::ui::panels::pack_names::RenameBox {
        pack: SACK,
        name: "Gem Sack".into(),
        at,
    });
    h.frame(&state);
    let save = stops(&h, 90.0, 26.0).into_iter().next().expect("Save");
    click(&mut h, &state, save);
    assert!(h.ui.windows.rename_box.is_none());
    assert_eq!(h.ui.windows.pack_label(&state, SACK), "Gem Sack");
    h.ui.windows.rename_box = Some(pyreal_horizon::ui::panels::pack_names::RenameBox {
        pack: SACK,
        name: String::new(),
        at,
    });
    h.frame(&state);
    h.input.keys.push(pyreal_horizon::ui::input::vk::ESCAPE);
    h.frame(&state);
    assert!(h.ui.windows.rename_box.is_none());
    assert_eq!(
        h.ui.windows.pack_label(&state, SACK),
        "Gem Sack",
        "Escape keeps the name"
    );
}

#[test]
fn import_adds_a_picked_rules_file_once_and_export_hands_the_host_the_file_to_save() {
    use pyreal_horizon::ui::panels::file_exchange::{FileRequest, Subject};
    let (state, mut h) = two_sacks();
    h.ui.windows.exchange.can_browse = true;
    h.ui.windows
        .open(pyreal_horizon::ui::panels::WindowId::LootSorting, 0.0);
    h.ui.windows
        .sort_rules
        .set(SACK_TWO, SortBy::Name("Old".into()));
    h.frame(&state);
    let files = stops(&h, 82.0, 28.0);
    click(&mut h, &state, files[0]);
    assert_eq!(
        h.ui.windows.exchange.requests,
        [FileRequest::Import(Subject::Sort, &["json"])]
    );
    h.ui.windows.exchange.requests.clear();
    // The host picks the file and hands back its text.
    let file = r#"{"version":3,"rules":[{"on":true,"classes":[11,29],"names":["Shield"],"pack":2,"packId":0}]}"#;
    h.ui.windows.exchange.reply = Some((Subject::Sort, Ok(file.into())));
    h.frame(&state);
    assert_eq!(h.ui.windows.sort_rules.rules.len(), 4);
    assert!(h.ui.windows.sort_rules.rules[1..]
        .iter()
        .all(|r| r.pack == SACK_TWO));
    let now = h.ui.time;
    assert_eq!(
        h.ui.windows.exchange.note(Subject::Sort, now),
        Some("Imported 1 rule.")
    );
    // The same file again adds nothing.
    h.ui.windows.exchange.reply = Some((Subject::Sort, Ok(file.into())));
    h.frame(&state);
    assert_eq!(h.ui.windows.sort_rules.rules.len(), 4);
    h.ui.windows.exchange.reply = Some((Subject::Sort, Ok("not a file".into())));
    h.frame(&state);
    assert_eq!(h.ui.windows.sort_rules.rules.len(), 4);
    // Export hands the host the file and its name; the host says when it is saved.
    click(&mut h, &state, files[1]);
    let Some(FileRequest::Export { text, name, .. }) = h.ui.windows.exchange.requests.first()
    else {
        panic!("{:?}", h.ui.windows.exchange.requests);
    };
    assert!(text.contains("\"packsFixed\": true"), "{text}");
    assert_eq!(name, "Tester.json");
}

const GONE: ObjectId = ObjectId(0x8000_0209);

/// The rows of the open dropdown list under a pack box: 122 wide, a box's width less its rim.
fn list_rows(h: &Harness) -> Vec<pyreal_horizon::draw::Rect> {
    stops(h, 122.0, 26.0)
}

/// Three rules for a pack the character no longer carries, kept in a file, with the Loot Sorting
/// panel open over two new sacks of one name.
fn rules_for_a_gone_pack(name: &str) -> (GameState, Harness, std::path::PathBuf) {
    let (state, mut h) = two_sacks();
    let dir = std::env::temp_dir().join(format!("pyreal-sort-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rules = &mut h.ui.windows.sort_rules;
    *rules = pyreal_horizon::ui::panels::sort::SortRules::default();
    rules.load_for(Some(&dir), &state.address, &state.name);
    for kind in [item_type::GEM, item_type::MELEE_WEAPON, item_type::FOOD] {
        rules.add(pyreal_horizon::ui::panels::sort::SortRule {
            pack: GONE,
            by: SortBy::Kind(kind),
        });
    }
    h.ui.windows
        .open(pyreal_horizon::ui::panels::WindowId::LootSorting, -1.0);
    h.frame(&state);
    h.frame(&state);
    (state, h, dir)
}

#[test]
fn a_rule_whose_pack_is_gone_takes_the_new_pack_picked_over_the_rules_below() {
    let (state, mut h, dir) = rules_for_a_gone_pack("gone");
    let boxes = stops(&h, 128.0, 26.0);
    assert_eq!(boxes.len(), 3, "{boxes:?}");
    click(&mut h, &state, boxes[0]);
    // The list, Sack (1) and Sack (2), opens over the next two rules' pack boxes.
    let rows = list_rows(&h);
    assert_eq!(rows.len(), 2, "{rows:?}");
    let middle = rows[1].y + rows[1].h / 2.0;
    assert!(boxes[2].y < middle && middle < boxes[2].bottom());
    click(&mut h, &state, rows[1]);
    let packs: Vec<ObjectId> =
        h.ui.windows
            .sort_rules
            .rules
            .iter()
            .map(|r| r.pack)
            .collect();
    assert_eq!(packs, [SACK_TWO, GONE, GONE]);
    assert!(list_rows(&h).is_empty(), "the list closes on a choice");
    // The choice is kept: the character's rules read back from the file name the new pack.
    let mut again = pyreal_horizon::ui::panels::sort::SortRules::default();
    again.load_for(Some(&dir), &state.address, &state.name);
    assert_eq!(again.rules, h.ui.windows.sort_rules.rules);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_kind_picked_over_the_rules_below_changes_only_its_own_rule() {
    let (state, mut h, dir) = rules_for_a_gone_pack("kind");
    h.ui.windows.sort_rules.rules[0].by = SortBy::Kind(item_type::KEY);
    h.frame(&state);
    let values = stops(&h, 124.0, 26.0);
    assert_eq!(values.len(), 3, "{values:?}");
    click(&mut h, &state, values[0]);
    // The kinds list is 124 wide less its rim, over the next rules' kind boxes.
    let rows = stops(&h, 118.0, 26.0);
    assert!(rows.len() > 3, "{rows:?}");
    let middle = rows[1].y + rows[1].h / 2.0;
    assert!(values[2].y < middle && middle < values[2].bottom());
    click(&mut h, &state, rows[1]);
    let kinds = pyreal_horizon::ui::panels::sort::kinds();
    let by: Vec<SortBy> =
        h.ui.windows
            .sort_rules
            .rules
            .iter()
            .map(|r| r.by.clone())
            .collect();
    assert_eq!(
        by,
        [
            kinds[1].by(),
            SortBy::Kind(item_type::MELEE_WEAPON),
            SortBy::Kind(item_type::FOOD)
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pack_that_comes_back_takes_its_rules_again_and_the_main_pack_is_never_offered() {
    let (mut state, mut h, dir) = rules_for_a_gone_pack("back");
    let ruby = state.pack.iter().find(|i| i.id == RUBY).unwrap().clone();
    assert_eq!(h.ui.windows.sort_rules.pack_for(&ruby, None), Some(GONE));
    assert_eq!(h.ui.windows.sort_waiting(&state), 0);
    // The pack list offers the side packs that hold items, not the main pack.
    let boxes = stops(&h, 128.0, 26.0);
    click(&mut h, &state, boxes[2]);
    assert_eq!(list_rows(&h).len(), 2);
    click(&mut h, &state, boxes[2]);
    assert!(list_rows(&h).is_empty());
    // The pack is picked up again: its rules send the ruby and the sword to it, and it goes by
    // its name.
    state
        .side_packs
        .push((item(GONE, "Backpack", item_type::CONTAINER, 1), Vec::new()));
    h.frame(&state);
    assert_eq!(h.ui.windows.pack_label(&state, GONE), "Backpack");
    assert_eq!(h.ui.windows.sort_waiting(&state), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Not a claim: the Loot Sorting panel with a gone pack's rules, the pack list open over the rules
/// below and then the pack picked, into `<PYREAL_UI_SHOTS>/loot-sorting-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_pack_list_over_the_rules_below_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let (state, _) = two_sacks();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.pack_names.set(SACK, "Spell Comps");
    for kind in [item_type::GEM, item_type::MELEE_WEAPON, item_type::FOOD] {
        h.ui.windows
            .sort_rules
            .add(pyreal_horizon::ui::panels::sort::SortRule {
                pack: GONE,
                by: SortBy::Kind(kind),
            });
    }
    h.ui.windows
        .open(pyreal_horizon::ui::panels::WindowId::LootSorting, -1.0);
    h.frame(&state);
    h.frame(&state);
    let boxes = stops(&h, 128.0, 26.0);
    click(&mut h, &state, boxes[0]);
    let rows = list_rows(&h);
    h.move_to(rows[1].x + 40.0, rows[1].y + rows[1].h / 2.0);
    h.frame(&state);
    h.frame(&state);
    let part = pyreal_horizon::draw::Rect::new(
        boxes[0].x - 300.0,
        boxes[0].y - 110.0,
        520.0,
        boxes[2].bottom() - boxes[0].y + 260.0,
    );
    let art = std::sync::Arc::clone(&h.ui.art);
    crate::ui_shots::write_part(&dir.join("loot-sorting-1-list.png"), &h, &art, Some(part));
    click(&mut h, &state, rows[1]);
    h.move_to(part.right() + 40.0, part.y);
    h.frame(&state);
    h.frame(&state);
    crate::ui_shots::write_part(&dir.join("loot-sorting-2-picked.png"), &h, &art, Some(part));
    let packs: Vec<ObjectId> =
        h.ui.windows
            .sort_rules
            .rules
            .iter()
            .map(|r| r.pack)
            .collect();
    assert_eq!(packs, [SACK_TWO, GONE, GONE]);
}

#[test]
fn the_wheel_over_an_open_list_leaves_the_rules_under_it_where_they_are() {
    let (state, mut h, dir) = rules_for_a_gone_pack("wheel");
    for _ in 0..20 {
        h.ui.windows
            .sort_rules
            .add(pyreal_horizon::ui::panels::sort::SortRule {
                pack: GONE,
                by: SortBy::Kind(item_type::GEM),
            });
    }
    h.frame(&state);
    h.frame(&state);
    let first = stops(&h, 124.0, 26.0)[0];
    click(&mut h, &state, first);
    let rows = stops(&h, 118.0, 26.0);
    assert!(rows.len() > 3, "{rows:?}");
    // The pack boxes, beside the kinds list.
    let packs = stops(&h, 128.0, 26.0);
    h.move_to(rows[2].x + rows[2].w / 2.0, rows[2].y + rows[2].h / 2.0);
    h.frame(&state);
    for _ in 0..3 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    h.frame(&state);
    assert_eq!(stops(&h, 128.0, 26.0), packs, "the rules stay put");
    assert!(!stops(&h, 118.0, 26.0).is_empty(), "the list stays open");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_press_beside_an_open_list_closes_it_and_presses_nothing_else() {
    let (state, mut h, dir) = rules_for_a_gone_pack("beside");
    let first = stops(&h, 128.0, 26.0)[0];
    click(&mut h, &state, first);
    assert!(!list_rows(&h).is_empty(), "the list opens");
    // The second rule's remove button, beside the list.
    let gone = stops(&h, 26.0, 26.0);
    assert!(gone.len() >= 3, "{gone:?}");
    click(&mut h, &state, gone[1]);
    assert!(list_rows(&h).is_empty(), "the list closes");
    assert_eq!(h.ui.windows.sort_rules.rules.len(), 3, "no rule is removed");
    let _ = std::fs::remove_dir_all(&dir);
}
