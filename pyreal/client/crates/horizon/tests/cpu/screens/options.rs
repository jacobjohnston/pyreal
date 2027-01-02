//! Settings, driven by the pointer and the keys: each of its pages asks the game for what the
//! other interfaces' pages ask for, from the shared options sheet's rows.

use pyreal_client_contract::options::{sheet, store};
use pyreal_client_contract::resolution::WindowSizes;
use pyreal_client_contract::view::PrefValue;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::chat;
use pyreal_horizon::ui::game::{
    ChatLine, ChatWindow, GameState, KeyBindingsView, KeyCapture, KeyRequest, KeyRow,
};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::options::{CONFIGURATION, RESET_NOTE, RESOLUTION_CAPTION};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;

use crate::Harness;

fn in_world() -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    }
}

/// The interface with Settings open on `tab`.
fn options_on(tab: &str, state: &GameState) -> Harness {
    let mut h = Harness::new(Default::default());
    h.frame(state);
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(state);
    click(&mut h, state, tab);
    h
}

fn control(h: &Harness, label: &str) -> Rect {
    h.ui.windows
        .options_page
        .control(label)
        .unwrap_or_else(|| panic!("no control {label:?}"))
}

/// Scroll the page's list from its top until `label` is wholly in it.
fn scroll_to(h: &mut Harness, state: &GameState, label: &str) {
    let page = h.ui.windows.options_page.tab;
    h.ui.windows.options_page.scroll[page] = 0.0;
    h.frame(state);
    for _ in 0..200 {
        let list = control(h, "list");
        if let Some(r) = h.ui.windows.options_page.control(label) {
            if r.y >= list.y && r.bottom() <= list.bottom() {
                return;
            }
        }
        let page = h.ui.windows.options_page.tab;
        h.ui.windows.options_page.scroll[page] += 20.0;
        h.frame(state);
    }
    panic!("{label:?} never came into view");
}

/// Choose the Chat page's tab `n` (counting from one) in its list, and the frame after.
fn chat_tab(h: &mut Harness, state: &GameState, n: usize) {
    click(h, state, &format!("Tab {n}"));
    let id = h.ui.windows.options_page.chat.tabs[n - 1].id;
    assert_eq!(h.ui.windows.options_page.chat_tab, Some(id));
}

/// A left click at `(x, y)`, and the frame after it; what both frames asked for.
fn click_at(h: &mut Harness, state: &GameState, x: f32, y: f32) -> Outcome {
    h.move_to(x, y);
    h.press();
    let mut out = h.frame(state);
    h.release();
    let after = h.frame(state);
    out.requests.extend(after.requests);
    out.settings.extend(after.settings);
    out.key_requests.extend(after.key_requests);
    out
}

fn click(h: &mut Harness, state: &GameState, label: &str) -> Outcome {
    let r = control(h, label);
    click_at(h, state, r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Open the dropdown box of the row captioned `label` and click the `n`th choice in its list,
/// which opens under the box, each row as tall as the box; what that asked for.
fn choose(h: &mut Harness, state: &GameState, label: &str, n: usize) -> Outcome {
    let r = control(h, label);
    let box_ = if label == "Interface" {
        // The interface's box leaves room for Apply at its right.
        Rect::new(r.x, r.y, r.w - 88.0, r.h)
    } else {
        r
    };
    click_at(h, state, box_.x + 10.0, box_.y + box_.h / 2.0);
    assert!(
        h.ui.windows.options_page.menu.is_some(),
        "{label}'s list opened"
    );
    #[allow(clippy::cast_precision_loss)]
    let y = box_.bottom() + 5.0 + box_.h * (n as f32 + 0.5);
    let mut out = click_at(h, state, box_.x + 20.0, y);
    assert!(
        h.ui.windows.options_page.menu.is_none(),
        "a choice closes it"
    );
    // The row acts on the choice as it is drawn.
    let after = h.frame(state);
    out.requests.extend(after.requests);
    out.settings.extend(after.settings);
    out
}

/// A key, and the frame that takes it.
fn key(h: &mut Harness, state: &GameState, vk: usize) -> Outcome {
    h.input.keys.push(vk);
    h.frame(state)
}

#[test]
fn a_channel_box_turns_its_group_off_in_that_tab_and_defaults_put_the_five_tabs_back() {
    let main = sheet::window::MAIN;
    let mut state = in_world();
    state.chat_filters = vec![(main, 0xFFFF_FFFF)];
    let mut h = options_on("Chat", &state);
    chat_tab(&mut h, &state, 1);
    let combat = group("Combat");
    scroll_to(&mut h, &state, "Combat");
    let out = click(&mut h, &state, "Combat");
    assert_eq!(
        out.settings,
        [(
            "chat-tab-1-channels".to_owned(),
            format!("{:x}", 0xFFFF_FFFF_u64 & !combat)
        )],
        "the filter the character kept was carried over once, and the tab keeps its own"
    );
    assert!(out.requests.is_empty(), "nothing is asked of the server");
    let out = click(&mut h, &state, "Defaults");
    for (n, window) in chat::WINDOWS.iter().enumerate() {
        let key = format!("chat-tab-{}-channels", n + 1);
        let want = format!("{:x}", chat::default_filter(*window));
        assert!(out.settings.contains(&(key, want)));
    }
    assert!(out
        .settings
        .contains(&("chat-tab-order".to_owned(), "1,2,3,4,5".to_owned())));
    assert!(out.requests.is_empty());
}

/// A world whose policy turns the client's feature `key` off.
fn deny(key: &str) -> std::sync::Arc<pyreal_plugin_api::WorldPolicy> {
    let mut policy = pyreal_plugin_api::WorldPolicy::unpublished();
    policy
        .features
        .insert(key.to_owned(), pyreal_plugin_api::FeatureRule::Deny);
    std::sync::Arc::new(policy)
}

/// A filter group's mask, by its caption on the pages.
fn group(caption: &str) -> u64 {
    sheet::FILTER_GROUPS
        .iter()
        .find(|(c, _)| *c == caption)
        .map(|(_, m)| *m)
        .unwrap()
}

/// In the world with the game's five chat windows, keeping no filters for them.
fn with_chat_windows() -> GameState {
    let mut state = in_world();
    state.chat_windows = chat::WINDOWS
        .iter()
        .map(|id| ChatWindow {
            id: *id,
            filter: 0,
            title: None,
        })
        .collect();
    state
}

/// A right click on the log window's tab named `name`, and the frame after it.
fn right_click_tab(h: &mut Harness, state: &GameState, name: &str) {
    let r =
        h.ui.hud
            .log
            .control(name)
            .unwrap_or_else(|| panic!("no tab {name:?}"));
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(state);
}

/// A click on the open tab menu's control captioned `label`; what it asked for.
fn click_menu(h: &mut Harness, state: &GameState, label: &str) -> Outcome {
    let r =
        h.ui.hud
            .log
            .control(label)
            .unwrap_or_else(|| panic!("no menu control {label:?}"));
    click_at(h, state, r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// The settings `out` asked for, taken as the interface's runtime takes them.
fn take(h: &mut Harness, out: &Outcome) {
    for (key, value) in &out.settings {
        if !h.ui.options.chat_rules.set(key, value) && !h.ui.options.chat_look.set(key, value) {
            h.ui.options.chat.set(key, value);
        }
    }
    h.ui.options.chat.fix();
}

/// Tab `tab` in a window of its own standing at `at`, in `options`: the window's number.
fn in_window(options: &mut HorizonOptions, tab: u32, at: (f32, f32)) -> u32 {
    let w = options.chat.move_to(tab, None).expect("a window");
    options.chat.place_mut(w).at = Some(at);
    w
}

#[test]
fn a_tab_s_menu_and_the_chat_page_set_its_channels_and_ask_nothing_of_the_server() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    right_click_tab(&mut h, &state, "Combat");
    assert!(h.ui.hud.log.filters_open());
    // Until set, the second tab shows combat and magic; turning magic effects off keeps combat
    // and the spell words, which are a group of their own.
    let out = click_menu(&mut h, &state, "Magic Effects");
    let kept = group("Combat") | 1 << 17;
    assert!(out
        .settings
        .contains(&("chat-tab-2-channels".to_owned(), format!("{kept:x}"))));
    assert!(!out
        .requests
        .iter()
        .any(|r| matches!(r, UiRequest::SetChatWindowFilter { .. })));
    // The Chat page shows the same channels, so its magic effects box turns them back on.
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(&state);
    click(&mut h, &state, "Chat");
    chat_tab(&mut h, &state, 2);
    scroll_to(&mut h, &state, "Magic Effects");
    let out = click(&mut h, &state, "Magic Effects");
    assert_eq!(
        out.settings,
        [(
            "chat-tab-2-channels".to_owned(),
            format!("{:x}", kept | group("Magic"))
        )]
    );
    assert!(out.requests.is_empty());
}

#[test]
fn the_chat_page_sets_each_tab_s_unread_count() {
    let state = with_chat_windows();
    let mut h = options_on("Chat", &state);
    chat_tab(&mut h, &state, 2);
    scroll_to(&mut h, &state, "Unread Count");
    let out = click(&mut h, &state, "Unread Count");
    assert_eq!(
        out.settings,
        [("chat-tab-2-unread".to_owned(), "false".to_owned())]
    );
}

#[test]
fn the_chat_page_adds_and_removes_tabs_and_the_docked_window_keeps_one() {
    let state = with_chat_windows();
    let mut h = options_on("Chat", &state);
    for n in 1..=5 {
        control(&h, &format!("Tab {n}"));
    }
    assert!(h.ui.windows.options_page.control("Tab 6").is_none());
    control(&h, "Chat General");
    // Add Tab puts a new tab after the one chosen, named by its place and showing nothing.
    chat_tab(&mut h, &state, 2);
    let out = click(&mut h, &state, "Add Tab");
    take(&mut h, &out);
    h.frame(&state);
    let names: Vec<String> = h.ui.options.chat.tabs.iter().map(|t| t.title()).collect();
    assert_eq!(
        names,
        [
            "Main",
            "Combat",
            "Tab 6",
            "Allegiance",
            "Fellowship",
            "Global"
        ]
    );
    assert_eq!(h.ui.windows.options_page.chat_tab, Some(6));
    assert_eq!(h.ui.options.chat.tab(6).and_then(|t| t.channels), Some(0));
    control(&h, "Tab 6");
    // The new tab goes to a window of its own from its Window list.
    let out = choose(&mut h, &state, "Window", 1);
    assert!(out
        .settings
        .contains(&("chat-tab-6-window".to_owned(), "1".to_owned())));
    take(&mut h, &out);
    h.frame(&state);
    control(&h, "Window Mark 3");
    // Remove Tab takes the chosen one away, the one in a window of its own too, until one is
    // left in the docked window.
    for _ in 0..5 {
        chat_tab(&mut h, &state, 1);
        let out = click(&mut h, &state, "Remove Tab");
        take(&mut h, &out);
        h.frame(&state);
    }
    assert_eq!(h.ui.options.chat.tabs.len(), 1);
    assert_eq!(h.ui.options.chat.tabs[0].window, 0, "and it is docked");
    chat_tab(&mut h, &state, 1);
    let out = click(&mut h, &state, "Remove Tab");
    assert!(out.settings.is_empty(), "the last tab stays");
}

#[test]
fn a_tab_renamed_on_the_chat_page_is_kept_in_the_settings_and_named_so_on_the_log_window() {
    let state = with_chat_windows();
    let mut h = options_on("Chat", &state);
    chat_tab(&mut h, &state, 2);
    scroll_to(&mut h, &state, "Tab Name");
    click(&mut h, &state, "Tab Name");
    h.input.chars = vec!['!'];
    let out = h.frame(&state);
    assert_eq!(
        out.settings,
        [("chat-tab-2".to_owned(), "Combat!".to_owned())],
        "the box holds the tab's name, and an edit is a setting to keep"
    );
    let mut options = HorizonOptions::default();
    options.chat.rename(2, "Fights");
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    assert!(h.ui.hud.log.control("Fights").is_some());
    assert!(h.ui.hud.log.control("Combat").is_none());
    assert!(h.ui.hud.log.control("Main").is_some());
}

#[test]
fn the_client_page_sets_the_shared_preferences() {
    store::init();
    let state = in_world();
    let mut h = options_on("Graphics", &state);
    // A check box: the shared store, at once, and the game's preference chain.
    let row = sheet::rows_for(sheet::PageId::Client)
        .find(|r| r.caption == "Detailed Faces")
        .expect("a check row");
    let sheet::Value::Check(name) = row.value else {
        unreachable!()
    };
    let Some(PrefValue::Bool(was)) = store::inq_value(name) else {
        panic!("{name} is registered")
    };
    scroll_to(&mut h, &state, row.caption);
    let r = control(&h, row.caption);
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(
        out.requests,
        [UiRequest::SetPreference(name, PrefValue::Bool(!was))]
    );
    assert_eq!(store::inq_value(name), Some(PrefValue::Bool(!was)));
    // On a Mac the window's own button makes it full screen; elsewhere the page offers it.
    if cfg!(target_os = "macos") {
        assert!(h.ui.windows.options_page.control("Full Screen").is_none());
    } else {
        scroll_to(&mut h, &state, "Full Screen");
    }
}

/// The Performance Panel box is on the Interface tab, not the Graphics tab, and keeps its key.
#[test]
fn the_performance_panel_box_is_on_the_interface_tab() {
    store::init();
    let state = in_world();
    let caption = pyreal_client_contract::options::performance::CAPTION;
    let name = pyreal_client_contract::options::performance::PERFORMANCE_PANEL;
    assert_eq!(name, "Debug.PerformancePanel");
    let mut h = options_on("Graphics", &state);
    for _ in 0..200 {
        assert!(
            h.ui.windows.options_page.control(caption).is_none(),
            "not on the Graphics tab"
        );
        let page = h.ui.windows.options_page.tab;
        h.ui.windows.options_page.scroll[page] += 20.0;
        h.frame(&state);
    }
    let mut h = options_on("Interface", &state);
    scroll_to(&mut h, &state, caption);
    let r = control(&h, caption);
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(
        out.requests,
        [UiRequest::SetPreference(name, PrefValue::Bool(true))]
    );
    assert_eq!(store::inq_value(name), Some(PrefValue::Bool(true)));
}

/// Show Detailed Info is the row under Performance Panel, indented, and takes no press while the
/// panel is off.
#[test]
fn show_detailed_info_stands_indented_under_the_performance_panel() {
    use pyreal_client_contract::options::performance as perf;
    assert_eq!(perf::DETAILED_CAPTION, "Show Detailed Info");
    assert_eq!(perf::DETAILED, "Debug.PerformancePanelDetailed");
    store::init();
    let state = in_world();
    let mut h = options_on("Interface", &state);
    scroll_to(&mut h, &state, perf::DETAILED_CAPTION);
    let (panel, detail) = (
        control(&h, perf::CAPTION),
        control(&h, perf::DETAILED_CAPTION),
    );
    let k = panel.h / 28.0;
    assert!((detail.y - panel.y - 34.0 * k).abs() < 0.5, "the next row");
    // Where each caption's first letter is drawn.
    let list = control(&h, "list");
    let left = |r: Rect| {
        let quads = h.list.quads.iter().filter(|q| q.clip == Some(list));
        quads
            .map(|q| q.dst)
            .filter(|q| q.y >= r.y && q.bottom() <= r.bottom() && q.x < r.x)
            .map(|q| q.x)
            .fold(f32::INFINITY, f32::min)
    };
    let indent = left(detail) - left(panel);
    assert!((indent - 16.0 * k).abs() < 3.0 * k, "{indent} at {k}");

    let press = |h: &mut Harness| {
        let r = control(h, perf::DETAILED_CAPTION);
        click_at(h, &state, r.x + 10.0, r.y + r.h / 2.0).requests
    };
    assert!(press(&mut h).is_empty(), "greyed while the panel is off");
    let _ = store::set_value(perf::PERFORMANCE_PANEL, PrefValue::Bool(true));
    h.frame(&state);
    assert_eq!(
        press(&mut h),
        [UiRequest::SetPreference(
            perf::DETAILED,
            PrefValue::Bool(true)
        )]
    );
}

/// Use RynthSort for Tidy Pack stands under Enable RynthSuite, off to begin with, and takes no
/// press while RynthSuite is off.
#[test]
fn the_rynthsort_bags_box_stands_under_rynthsuite_and_needs_it_on() {
    use pyreal_horizon::ui::panels::options::{RYNTHSORT_BAGS_CAPTION, RYNTHSUITE_CAPTION};
    assert_eq!(RYNTHSORT_BAGS_CAPTION, "Use RynthSort for Tidy Pack");
    let state = in_world();
    let mut h = options_on("Interface", &state);
    assert!(!h.ui.windows.options_page.rynthsort_bags);
    scroll_to(&mut h, &state, RYNTHSORT_BAGS_CAPTION);
    let r = control(&h, RYNTHSORT_BAGS_CAPTION);
    assert!(r.y > control(&h, RYNTHSUITE_CAPTION).y);
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(
        out.settings,
        [("rynthsort-bags".to_owned(), "true".to_owned())]
    );
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(control(&h, RYNTHSORT_BAGS_CAPTION), r, "the row stays");
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert!(out.settings.is_empty(), "{:?}", out.settings);
}

/// Enable RynthSuite is a box under Built-In Integrations on the Interface tab, ticked by
/// default. Unticking it asks for the setting off and closes RynthAi's windows; a saved off
/// starts with them shut and ticking it again offers them.
#[test]
fn the_rynthsuite_box_is_ticked_by_default_and_unticking_it_saves_it_off() {
    use pyreal_horizon::ui::panels::options::RYNTHSUITE_CAPTION;
    use pyreal_horizon::ui::panels::WindowId;
    assert_eq!(RYNTHSUITE_CAPTION, "Enable RynthSuite");
    let state = in_world();
    let mut h = options_on("Interface", &state);
    assert!(h.ui.windows.options_page.rynthsuite, "on to begin with");
    assert!(h.ui.windows.offers(WindowId::RynthAi));
    scroll_to(&mut h, &state, RYNTHSUITE_CAPTION);
    let r = control(&h, RYNTHSUITE_CAPTION);
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(
        out.settings,
        [("rynthsuite".to_owned(), "false".to_owned())]
    );
    // Off, its windows close and stay shut.
    h.ui.windows.open(WindowId::Monsters, 0.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Monsters));
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.options_page.rynthsuite);
    assert!(!h.ui.windows.offers(WindowId::RynthAi));
    assert!(!h.ui.windows.is_open(WindowId::Monsters));
    h.ui.windows.open(WindowId::Monsters, 0.0);
    assert!(
        !h.ui.windows.is_open(WindowId::Monsters),
        "kept shut while off"
    );
    // On again, they are offered.
    h.ui.options.rynthsuite = true;
    h.frame(&state);
    assert!(h.ui.windows.offers(WindowId::RynthAi));
    h.ui.windows.open(WindowId::Monsters, 0.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::Monsters));
}

/// Color Items by Rarity, Show Vendor Terms, Show Monster Weaknesses, Equipment Sets,
/// Announce Discovered Places, Open Spellbook for New Spells and Open Inventory With Shop are boxes on the Interface tab, ticked by default, each with a tooltip; unticking one saves its key off.
#[test]
fn the_interface_tab_s_feature_boxes_are_ticked_with_tooltips_and_untick_to_off() {
    use pyreal_horizon::ui::panels::options::{
        ANNOUNCE_PLACES_CAPTION, CORPSE_LOOT_CAPTION, EQUIPMENT_SETS_CAPTION,
        LEARNED_SPELL_CAPTION, MONSTER_WEAKNESSES_CAPTION, RARITY_COLOURS_CAPTION,
        SHOP_INVENTORY_CAPTION, VENDOR_TERMS_CAPTION,
    };
    let state = in_world();
    let mut h = options_on("Interface", &state);
    let page = &h.ui.windows.options_page;
    assert!(page.rarity_colours && page.equipment_sets && page.server_interfaces);
    assert!(page.announce_places && page.vendor_terms && page.monster_weaknesses);
    assert!(page.corpse_loot && page.learned_spell_opens && page.shop_opens_inventory);
    for (caption, key, tip) in [
        (
            RARITY_COLOURS_CAPTION,
            "rarity-colours",
            "Color item stats, spells and effects by roll rarity. Green marks a good roll, followed by blue, purple and orange for the rarest rolls.",
        ),
        (
            EQUIPMENT_SETS_CAPTION,
            "equipment-sets",
            "Show the Sets tab and equipment shortcuts. Turning this off keeps your sets and reserves their shortcut slots until you put something else there.",
        ),
        (
            ANNOUNCE_PLACES_CAPTION,
            "announce-places",
            "Announce new landmarks, dungeons, portals, Lifestones and Bind Stones in chat. Your map updates even when announcements are off.",
        ),
        (
            VENDOR_TERMS_CAPTION,
            "vendor-terms",
            "Show vendor prices, accepted items and payout limits beside Buy and Sell. Hover for full terms.",
        ),
        (
            SHOP_INVENTORY_CAPTION,
            "shop-opens-inventory",
            "When you open a vendor's Shop window, the Inventory window also opens and shows your main pack. Closing the Shop window closes the Inventory window again, unless you moved, resized or popped out the Inventory window while shopping. If the Inventory window is already open, it stays open and does not change.",
        ),
        (
            MONSTER_WEAKNESSES_CAPTION,
            "monster-weaknesses",
            "Hover over a monster's target bar or check Spawns in the Journal to see which damage types work best, when known.",
        ),
        (
            CORPSE_LOOT_CAPTION,
            "corpse-loot",
            "Show a bag beside the selected corpse's name. A tied bag indicates an unopened corpse. After opening, the icon shows whether items remained at the last check.",
        ),
        (
            LEARNED_SPELL_CAPTION,
            "learned-spell-opens",
            "Open the Spellbook to a spell when you learn it. New spells are added to your Spellbook even when this is off.",
        ),
    ] {
        scroll_to(&mut h, &state, caption);
        let r = control(&h, caption);
        let list = control(&h, "list");
        h.move_to(list.x + 30.0, r.y + r.h / 2.0);
        h.frame(&state);
        assert_eq!(
            h.ui.windows.tip().map(|(t, l)| (t.as_str(), l.clone())),
            Some((caption, vec![tip.to_owned()])),
            "{caption}'s tooltip"
        );
        let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
        assert_eq!(out.settings, [(key.to_owned(), "false".to_owned())]);
    }
    assert_eq!(RARITY_COLOURS_CAPTION, "Color Items by Rarity");
    assert_eq!(EQUIPMENT_SETS_CAPTION, "Equipment Sets");
    assert_eq!(ANNOUNCE_PLACES_CAPTION, "Announce Discovered Places");
    assert_eq!(VENDOR_TERMS_CAPTION, "Show Vendor Terms");
    assert_eq!(MONSTER_WEAKNESSES_CAPTION, "Show Monster Weaknesses");
    assert_eq!(CORPSE_LOOT_CAPTION, "Show Corpse Loot");
    assert_eq!(LEARNED_SPELL_CAPTION, "Open Spellbook for New Spells");
    assert_eq!(SHOP_INVENTORY_CAPTION, "Open Inventory With Shop");
}

/// Connected to the server known as `server`.
fn on_server(server: Option<&str>) -> GameState {
    GameState {
        connected: true,
        server_id: server.map(Into::into),
        ..in_world()
    }
}

/// The captions of a server's own options on the page, from the list's top to its end.
fn server_rows(h: &mut Harness, state: &GameState) -> Vec<&'static str> {
    const ALL: [&str; 5] = [
        "Show DreamWeave Interface",
        "Show Quest Markers on NPCs",
        "Show Debuffs on All Monsters",
        "Show Conquest Interface",
        "Show JawnTide Interface",
    ];
    let page = h.ui.windows.options_page.tab;
    h.ui.windows.options_page.scroll[page] = 0.0;
    let mut seen = Vec::new();
    for _ in 0..200 {
        h.frame(state);
        for caption in ALL {
            if h.ui.windows.options_page.control(caption).is_some() && !seen.contains(&caption) {
                seen.push(caption);
            }
        }
        h.ui.windows.options_page.scroll[page] += 20.0;
    }
    seen
}

/// DreamWeave's options are in a section of their own while connected to it: its switch, and the
/// two rows under it while that is on. No other server has the section.
#[test]
fn dreamweave_s_options_show_only_while_connected_to_it() {
    use pyreal_horizon::ui::panels::options::{DREAMWEAVE_CAPTION, SERVER_HEADING};
    assert_eq!(SERVER_HEADING, "Server Specific Interfaces");
    let whole = [
        "Show DreamWeave Interface",
        "Show Quest Markers on NPCs",
        "Show Debuffs on All Monsters",
    ];
    let state = on_server(Some("dreamweave"));
    let mut h = options_on("Interface", &state);
    assert_eq!(server_rows(&mut h, &state), whole);
    for (caption, key) in
        whole
            .into_iter()
            .zip(["server-interfaces", "quest-markers", "all-debuffs"])
    {
        scroll_to(&mut h, &state, caption);
        let r = control(&h, caption);
        let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
        assert_eq!(out.settings, [(key.to_owned(), "false".to_owned())]);
    }
    h.ui.options.server_interfaces = false;
    h.frame(&state);
    assert_eq!(server_rows(&mut h, &state), [DREAMWEAVE_CAPTION]);
    h.ui.options.server_interfaces = true;
    // The window stays open over a change of server: another, one not known, and none.
    let gone = GameState {
        connected: false,
        ..on_server(Some("dreamweave"))
    };
    for state in [on_server(Some("levistras")), on_server(None), gone] {
        assert!(server_rows(&mut h, &state).is_empty());
    }
    assert_eq!(server_rows(&mut h, &on_server(Some("dreamweave"))), whole);
}

/// Another custom server with a window has its own switch under the same heading.
#[test]
fn a_custom_server_s_switch_shows_only_while_connected_to_it() {
    let state = on_server(Some("conquest"));
    let mut h = options_on("Interface", &state);
    let caption = "Show Conquest Interface";
    assert_eq!(server_rows(&mut h, &state), [caption]);
    scroll_to(&mut h, &state, caption);
    let r = control(&h, caption);
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    let off = ("server-window-conquest".to_owned(), "false".to_owned());
    assert_eq!(out.settings, [off]);
    let jawntide = on_server(Some("jawntide"));
    assert_eq!(server_rows(&mut h, &jawntide), ["Show JawnTide Interface"]);
    assert!(server_rows(&mut h, &on_server(Some("levistras"))).is_empty());
}

/// A saved off unticks each feature's box.
#[test]
fn saved_feature_switches_off_show_their_boxes_unticked() {
    let state = in_world();
    let mut h = Harness::new(HorizonOptions::parse(
        "rarity-colours=false\nequipment-sets=false\nserver-interfaces=false\nannounce-places=false\nvendor-terms=false\nmonster-weaknesses=false\ncorpse-loot=false\nlearned-spell-opens=false\nshop-opens-inventory=false\n",
    ));
    h.frame(&state);
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(&state);
    let page = &h.ui.windows.options_page;
    assert!(!page.rarity_colours && !page.equipment_sets && !page.server_interfaces);
    assert!(!page.announce_places && !page.vendor_terms && !page.monster_weaknesses);
    assert!(!page.corpse_loot && !page.learned_spell_opens && !page.shop_opens_inventory);
}

/// A saved off starts RynthSuite off, its windows not offered.
#[test]
fn a_saved_rynthsuite_off_starts_with_its_windows_not_offered() {
    use pyreal_horizon::ui::panels::WindowId;
    let state = in_world();
    let mut h = Harness::new(pyreal_horizon::options::HorizonOptions::parse(
        "rynthsuite=false\n",
    ));
    h.frame(&state);
    assert!(!h.ui.windows.offers(WindowId::RynthAi));
}

/// In the world with the window at `size` on a screen whose usable area holds `usable`.
fn sized(size: (u32, u32), usable: (u32, u32), full_screen: bool) -> GameState {
    GameState {
        window_sizes: Some(WindowSizes {
            size,
            usable: Some(usable),
            full_screen,
        }),
        ..in_world()
    }
}

/// The Resolution row's box, with the page scrolled to it.
fn resolution_box(h: &mut Harness, state: &GameState) -> Rect {
    h.frame(state);
    scroll_to(h, state, RESOLUTION_CAPTION);
    control(h, RESOLUTION_CAPTION)
}

/// The Resolution list offers the common sizes a 1920x1080 screen less its taskbar holds, shows
/// the window's own, and a pick asks for that size at once.
#[test]
fn the_resolution_list_offers_the_sizes_the_screen_holds_and_a_pick_sets_the_window_size() {
    store::init();
    let state = sized((1280, 720), (1904, 1001), false);
    let mut h = options_on("Graphics", &state);
    let r = resolution_box(&mut h, &state);
    click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    let menu =
        h.ui.windows
            .options_page
            .menu
            .clone()
            .expect("the list opens");
    assert_eq!(
        menu.names,
        [
            "1024 \u{d7} 768",
            "1280 \u{d7} 720",
            "1280 \u{d7} 800",
            "1366 \u{d7} 768",
            "1440 \u{d7} 900",
            "1600 \u{d7} 900"
        ]
    );
    assert_eq!(menu.at, 1, "the window's own size is the one shown");
    click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    let out = choose(&mut h, &state, RESOLUTION_CAPTION, 5);
    assert_eq!(
        out.requests,
        [UiRequest::SetPreference(
            store::DISPLAY_RESOLUTION,
            PrefValue::Int(store::mode_desc(1600, 900))
        )]
    );
}

/// A window whose edges were dragged shows its own size as Custom, last; picking it changes
/// nothing.
#[test]
fn a_dragged_size_shows_as_custom_and_picking_it_again_changes_nothing() {
    store::init();
    let state = sized((1503, 877), (2544, 1381), false);
    let mut h = options_on("Graphics", &state);
    let r = resolution_box(&mut h, &state);
    click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    let menu =
        h.ui.windows
            .options_page
            .menu
            .clone()
            .expect("the list opens");
    assert_eq!(
        menu.names.len(),
        10,
        "the nine sizes up to 1920x1200, and the dragged one"
    );
    assert_eq!(menu.at, 9);
    assert_eq!(menu.names[9], "Custom (1503 \u{d7} 877)");
    h.ui.windows.options_page.choose_in_open_list(9);
    let out = h.frame(&state);
    assert!(out.requests.is_empty(), "{:?}", out.requests);
}

/// Full screen is the screen's own size: the row shows it and its box does not open.
#[test]
fn full_screen_shows_the_screens_size_and_the_box_does_not_open() {
    store::init();
    let state = sized((2560, 1440), (2544, 1381), true);
    let mut h = options_on("Graphics", &state);
    let r = resolution_box(&mut h, &state);
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert!(out.requests.is_empty(), "{:?}", out.requests);
    assert!(h.ui.windows.options_page.menu.is_none());
}

/// The pad's focus rests on the Resolution box as on the other choices, and its press (a press
/// where the focus is) opens the list while the window is a window. In full screen the focus
/// still stops there, as on every control shown disabled, and the press does nothing.
#[test]
fn the_pad_reaches_the_resolution_box_and_opens_it_only_while_it_can_be_changed() {
    store::init();
    for full_screen in [false, true] {
        let state = sized((1280, 720), (1904, 1001), full_screen);
        let mut h = options_on("Graphics", &state);
        let r = resolution_box(&mut h, &state);
        h.frame(&state);
        let focus = h
            .input
            .nav
            .last
            .targets
            .iter()
            .find(|t| t.rect == r)
            .map(|t| t.rect)
            .expect("the focus can rest on the box");
        click_at(
            &mut h,
            &state,
            focus.x + focus.w / 2.0,
            focus.y + focus.h / 2.0,
        );
        assert_eq!(
            h.ui.windows.options_page.menu.is_some(),
            !full_screen,
            "full screen: {full_screen}"
        );
    }
}

fn keys_state() -> GameState {
    let mut state = in_world();
    state.key_bindings = Some(KeyBindingsView {
        rows: vec![KeyRow {
            map: 3,
            action: 0x10,
            group: 0,
            caption: "Walk Forward".into(),
            keys: vec!["W".into()],
            changed: false,
        }],
        capture: None,
        refused: None,
    });
    state
}

#[test]
fn a_key_button_waits_for_a_key_in_its_place_or_beside_the_keys_and_a_right_click_clears_it() {
    let state = keys_state();
    let mut h = options_on("Key Bindings", &state);
    let out = click(&mut h, &state, "Walk Forward#0");
    assert_eq!(
        out.key_requests,
        [KeyRequest::Capture {
            map: 3,
            action: 0x10,
            slot: Some(0)
        }]
    );
    let out = click(&mut h, &state, "Walk Forward#1");
    assert_eq!(
        out.key_requests,
        [KeyRequest::Capture {
            map: 3,
            action: 0x10,
            slot: None
        }]
    );
    let r = control(&h, "Walk Forward#0");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.input.pressed[1] = true;
    let out = h.frame(&state);
    assert_eq!(
        out.key_requests,
        [KeyRequest::Clear {
            map: 3,
            action: 0x10,
            slot: 0
        }]
    );
}

#[test]
fn a_layout_s_defaults_are_used_only_after_the_page_asks() {
    let state = keys_state();
    let mut h = options_on("Key Bindings", &state);
    let out = click(&mut h, &state, "Use Classic Defaults");
    assert!(out.key_requests.is_empty(), "the click only asks");
    assert!(out.settings.is_empty());
    assert!(h.ui.windows.options_modal(&state), "the question is up");
    // Escape leaves the keys as they are.
    let out = key(&mut h, &state, vk::ESCAPE);
    assert!(out.key_requests.is_empty() && out.settings.is_empty());
    assert!(!h.ui.windows.options_modal(&state));
    // Enter answers the question's first button, which uses the layout.
    click(&mut h, &state, "Use Classic Defaults");
    let out = key(&mut h, &state, vk::ENTER);
    assert_eq!(
        out.settings,
        [("key-layout".to_owned(), "classic".to_owned())]
    );
    assert_eq!(out.key_requests, [KeyRequest::RestoreDefaults]);
    // The same layout's button sets the keys back to its defaults.
    click(&mut h, &state, "Use Modern Defaults");
    let out = key(&mut h, &state, vk::ENTER);
    assert_eq!(out.key_requests, [KeyRequest::RestoreDefaults]);
}

#[test]
fn the_key_page_turns_inverted_camera_keys_on_beside_the_layout() {
    let state = keys_state();
    let mut h = options_on("Key Bindings", &state);
    let r = control(&h, "Inverted Camera Keys");
    let layout = control(&h, "Key Layout");
    assert!((r.y - layout.y).abs() < 4.0, "on the layout's line");
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(
        out.settings,
        [("inverted-camera-keys".to_owned(), "true".to_owned())]
    );
}

#[test]
fn while_a_key_is_awaited_enter_and_escape_reach_the_game_and_its_question_is_answered() {
    let mut state = keys_state();
    let mut h = options_on("Key Bindings", &state);
    if let Some(k) = state.key_bindings.as_mut() {
        k.capture = Some(KeyCapture {
            map: 3,
            action: 0x10,
            caption: "Walk Forward".into(),
            question: None,
        });
    }
    let out = key(&mut h, &state, vk::ENTER);
    assert!(out.key_requests.is_empty(), "Enter can be the key bound");
    let out = key(&mut h, &state, vk::ESCAPE);
    assert!(
        out.key_requests.is_empty(),
        "the input manager cancels on Escape"
    );
    assert!(
        h.ui.windows.is_open(WindowId::Options),
        "Escape closes nothing"
    );
    if let Some(k) = state.key_bindings.as_mut() {
        k.capture.as_mut().unwrap().question = Some("Bind it anyway?".into());
    }
    h.frame(&state);
    let out = key(&mut h, &state, vk::ENTER);
    assert_eq!(out.key_requests, [KeyRequest::Answer(true)]);
}

#[test]
fn the_pages_are_character_chat_interface_graphics_sound_camera_and_key_bindings() {
    let state = in_world();
    let h = options_on("Character", &state);
    for gone in ["Game / Support", "Style"] {
        assert!(h.ui.windows.options_page.control(gone).is_none(), "{gone}");
    }
    for tab in [
        "Character",
        "Chat",
        "Interface",
        "Graphics",
        "Sound",
        "Camera",
        "Key Bindings",
    ] {
        assert!(h.ui.windows.options_page.control(tab).is_some(), "{tab}");
    }
    assert!(h.ui.windows.options_page.control("Display").is_none());
}

/// The interface with Settings open on `tab`, on a window of `screen` pixels, with `options`.
fn options_at(
    tab: &str,
    state: &GameState,
    screen: (f32, f32),
    options: HorizonOptions,
) -> Harness {
    let mut h = Harness::new(options);
    h.screen = screen;
    h.frame(state);
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(state);
    click(&mut h, state, tab);
    h
}

/// The list of the dropdown on the row captioned `caption`, opened.
fn open_list(
    h: &mut Harness,
    state: &GameState,
    caption: &str,
) -> pyreal_horizon::ui::panels::options::OpenMenu {
    scroll_to(h, state, caption);
    let r = control(h, caption);
    click_at(h, state, r.x + 10.0, r.y + r.h / 2.0);
    h.ui.windows
        .options_page
        .menu
        .clone()
        .expect("the list opens")
}

/// Cursor Size lists every size, 100% shown until another is chosen, and a choice is sent.
#[test]
fn the_cursor_size_lists_every_size() {
    store::init();
    let state = in_world();
    let fhd = (1920.0, 1080.0);
    let mut h = options_at("Interface", &state, fhd, HorizonOptions::default());
    let menu = open_list(&mut h, &state, "Cursor Size");
    assert_eq!(
        menu.names,
        ["75%", "100%", "125%", "150%", "175%", "200%", "300%"]
    );
    assert_eq!(menu.at, 1);
    assert!(
        menu.tips.iter().all(Option::is_none),
        "every size is offered"
    );
    h.ui.windows.options_page.choose_in_open_list(4);
    let out = h.frame(&state);
    assert_eq!(
        out.settings,
        [("cursor-size".to_owned(), "1.75".to_owned())]
    );
    let chose = HorizonOptions {
        cursor_size: 0.75,
        ..HorizonOptions::default()
    };
    let mut h = options_at("Interface", &state, fhd, chose);
    assert_eq!(open_list(&mut h, &state, "Cursor Size").at, 0);
}

/// A size saved in the settings file that the lists don't offer shows as itself, last in the
/// list, and stays when it is picked there.
#[test]
fn a_saved_size_the_lists_do_not_offer_shows_as_itself() {
    store::init();
    let state = in_world();
    let uhd = (3840.0, 2160.0);
    let saved = HorizonOptions {
        scale: Some(1.35),
        cursor_size: 2.4,
        ..HorizonOptions::default()
    };
    for (caption, name, sent) in [
        ("Interface Scale", "135%", ("scale", "1.35")),
        ("Cursor Size", "240%", ("cursor-size", "2.40")),
    ] {
        let mut h = options_at("Interface", &state, uhd, saved.clone());
        let menu = open_list(&mut h, &state, caption);
        assert_eq!(menu.names[menu.at], name);
        assert_eq!(menu.at, menu.names.len() - 1);
        h.ui.windows.options_page.choose_in_open_list(menu.at);
        for (key, value) in h.frame(&state).settings {
            assert_eq!((key.as_str(), value.as_str()), sent);
        }
    }
}

/// Interface Scale lists Auto and every step; a step the window does not offer is dim, with what
/// it needs as its tooltip, and can still be chosen.
#[test]
fn the_interface_scale_lists_every_step_and_says_what_a_larger_one_needs() {
    store::init();
    let state = in_world();
    let uhd = (3840.0, 2160.0);
    let mut h = options_at("Interface", &state, uhd, HorizonOptions::default());
    let menu = open_list(&mut h, &state, "Interface Scale");
    assert_eq!(
        menu.names,
        ["Auto", "100%", "125%", "150%", "175%", "200%", "300%"]
    );
    assert_eq!(menu.at, 0);
    assert_eq!(
        menu.tips,
        [
            None,
            None,
            None,
            None,
            None,
            None,
            Some(
                "300% needs a window of 4320 \u{d7} 2592 or larger. Until then, the interface \
                 uses the largest size that fits."
                    .to_owned()
            )
        ]
    );
    h.ui.windows.options_page.choose_in_open_list(6);
    let out = h.frame(&state);
    assert_eq!(out.settings, [("scale".to_owned(), "3.00".to_owned())]);

    // A 1080p window: every step past 125% is dim, and a choice shows until Auto is picked.
    let fhd = (1920.0, 1080.0);
    let chose = HorizonOptions {
        scale: Some(1.5),
        ..HorizonOptions::default()
    };
    let mut h = options_at("Interface", &state, fhd, chose);
    let menu = open_list(&mut h, &state, "Interface Scale");
    assert_eq!(menu.at, 3);
    let dim: Vec<bool> = menu.tips.iter().map(Option::is_some).collect();
    assert_eq!(dim, [false, false, false, true, true, true, true]);
    h.ui.windows.options_page.choose_in_open_list(0);
    let out = h.frame(&state);
    assert_eq!(out.settings, [("scale".to_owned(), "auto".to_owned())]);
}

#[test]
fn the_interface_follows_its_window_frame_by_frame_and_a_choice_waits_for_one_that_offers_it() {
    let state = with_chat_windows();
    let uhd = (3840.0, 2160.0);
    let fhd = (1920.0, 1080.0);
    // The log window's height at 100%, to measure the scale a frame was drawn at by.
    let mut h = Harness::new(HorizonOptions::default());
    h.frame(&state);
    let at_100 = h.ui.hud.log.dock.h;
    let drawn_at = |h: &mut Harness, screen: (f32, f32)| {
        h.screen = screen;
        h.frame(&state);
        h.ui.hud.log.dock.h / at_100
    };
    // Never chosen: the largest the window offers up to 200%, as it is resized or moved to
    // another monitor.
    let mut h = Harness::new(HorizonOptions::default());
    for (screen, scale) in [
        (uhd, 2.0),
        (fhd, 1.0),
        ((2560.0, 1440.0), 1.5),
        ((2560.0, 1377.0), 1.5),
        ((1920.0, 1200.0), 1.0),
        (uhd, 2.0),
    ] {
        assert!(
            (drawn_at(&mut h, screen) - scale).abs() < 0.01,
            "{screen:?} at {scale}"
        );
        assert!((h.ui.layout_scale(screen) - scale).abs() < 0.01);
    }
    assert_eq!(h.ui.options.scale, None, "the window's choice is not saved");
    // Chosen: drawn at while the window offers it, the automatic scale while it does not, and
    // the choice kept for when it does again.
    for (chosen, screens) in [
        (1.5, [(uhd, 1.5), (fhd, 1.0), (uhd, 1.5)]),
        (3.0, [(uhd, 2.0), (fhd, 1.0), ((6016.0, 3384.0), 3.0)]),
        (1.0, [(uhd, 1.0), (fhd, 1.0), (uhd, 1.0)]),
    ] {
        let mut h = Harness::new(HorizonOptions {
            scale: Some(chosen),
            ..HorizonOptions::default()
        });
        for (screen, scale) in screens {
            assert!(
                (drawn_at(&mut h, screen) - scale).abs() < 0.01,
                "{chosen} on {screen:?} at {scale}"
            );
            assert_eq!(h.ui.options.scale, Some(chosen), "the choice is kept");
        }
    }
}

#[test]
fn the_camera_page_sets_the_movement_scheme_and_the_turning_directions() {
    let state = in_world();
    let mut h = options_on("Camera", &state);
    let out = choose(&mut h, &state, CONFIGURATION, 0);
    assert_eq!(
        out.settings,
        [("movement".to_owned(), "classic".to_owned())]
    );
    let out = choose(&mut h, &state, CONFIGURATION, 2);
    assert_eq!(out.settings, [("movement".to_owned(), "camera".to_owned())]);
    scroll_to(&mut h, &state, "Movement in Gamepad Mode");
    let out = choose(&mut h, &state, "Movement in Gamepad Mode", 1);
    assert_eq!(
        out.settings,
        [("gamepad-movement".to_owned(), "character".to_owned())]
    );
    scroll_to(&mut h, &state, "Reverse Horizontal Turning");
    let r = control(&h, "Reverse Horizontal Turning");
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(out.settings, [("reverse-x".to_owned(), "true".to_owned())]);
}

/// A right click on the control captioned `label`.
fn right_click(h: &mut Harness, state: &GameState, label: &str) -> Outcome {
    scroll_to(h, state, label);
    let r = control(h, label);
    h.move_to(r.x + 10.0, r.y + r.h / 2.0);
    h.input.pressed[1] = true;
    h.frame(state)
}

/// Movement Options' Defaults sets every option under it to the configuration's own defaults, and
/// leaves the configuration and the pad's settings alone.
#[test]
fn defaults_sets_the_movement_options_to_the_configuration_s_own() {
    use pyreal_client_contract::options::names::{
        CAMERA_ALIGN_TO_SLOPE, FIELD_OF_VIEW, WIDE_SCREEN_VIEW,
    };
    use pyreal_client_runtime::orbit::{MovementMode, OrbitSettings};
    store::init();
    let state = in_world();
    for movement in MovementMode::ALL {
        let mut h = options_on("Camera", &state);
        h.ui.options.orbit = OrbitSettings {
            movement,
            distance: 9.0,
            reverse_x: true,
            sidestep: true,
            pitch_max: 0.1,
            height: 2.0,
            ..OrbitSettings::default()
        };
        h.frame(&state);
        let out = click(&mut h, &state, "Defaults");
        let mut text = format!(
            "movement={}\n",
            pyreal_horizon::options::movement_word(movement)
        );
        for (key, value) in &out.settings {
            text.push_str(&format!("{key}={value}\n"));
        }
        assert_eq!(
            out.settings.len(),
            pyreal_horizon::options::MOVEMENT_KEYS.len()
        );
        assert_eq!(
            HorizonOptions::parse(&text).orbit,
            OrbitSettings::defaults(movement)
        );
        assert_eq!(
            out.requests,
            [
                UiRequest::SetPreference(FIELD_OF_VIEW, PrefValue::Float(90.0)),
                UiRequest::SetPreference(WIDE_SCREEN_VIEW, PrefValue::Bool(false)),
                UiRequest::SetPreference(CAMERA_ALIGN_TO_SLOPE, PrefValue::Bool(true)),
            ]
        );
    }
}

/// Field of View and the ultrawide box under it are on the Camera tab and not the Graphics one.
#[test]
fn the_camera_page_sets_the_field_of_view_and_a_right_click_puts_it_back() {
    use pyreal_client_contract::options::names::{FIELD_OF_VIEW, WIDE_SCREEN_VIEW};
    store::init();
    let state = in_world();
    let (fov, wide) = ("Field of View", "Expand View on Ultrawide Displays");
    let mut h = options_on("Graphics", &state);
    for _ in 0..200 {
        for caption in [fov, wide] {
            assert!(h.ui.windows.options_page.control(caption).is_none());
        }
        let page = h.ui.windows.options_page.tab;
        h.ui.windows.options_page.scroll[page] += 20.0;
        h.frame(&state);
    }
    let mut h = options_on("Camera", &state);
    let r = control(&h, fov);
    let out = click_at(&mut h, &state, r.right() - 64.0, r.y + r.h / 2.0);
    let [UiRequest::SetPreference(FIELD_OF_VIEW, PrefValue::Float(v))] = out.requests[..] else {
        panic!("{:?}", out.requests);
    };
    assert!(v > 150.0, "the right end is the widest: {v}");
    let r = control(&h, wide);
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(
        out.requests,
        [UiRequest::SetPreference(
            WIDE_SCREEN_VIEW,
            PrefValue::Bool(true)
        )]
    );
    for (caption, name, value) in [
        (fov, FIELD_OF_VIEW, PrefValue::Float(90.0)),
        (wide, WIDE_SCREEN_VIEW, PrefValue::Bool(false)),
    ] {
        let out = right_click(&mut h, &state, caption);
        assert!(out.settings.is_empty(), "{caption}: {:?}", out.settings);
        assert_eq!(
            out.requests,
            [UiRequest::SetPreference(name, value.clone())]
        );
        assert_eq!(store::inq_value(name), Some(value));
    }
}

/// A right click on an option of the page sets that one back to its default and does nothing else.
#[test]
fn a_right_click_on_a_camera_option_sets_it_back_to_its_default() {
    use pyreal_client_contract::options::names::CAMERA_ALIGN_TO_SLOPE;
    use pyreal_client_runtime::orbit::{MovementMode, OrbitSettings};
    store::init();
    let state = in_world();
    let mut h = options_on("Camera", &state);
    h.ui.options.orbit = OrbitSettings {
        distance: 9.0,
        ..OrbitSettings::defaults(MovementMode::Classic)
    };
    h.frame(&state);
    let at =
        |h: &Harness, caption: &str| h.ui.windows.options_page.control(caption).expect("shown");
    assert!(
        at(&h, RESET_NOTE).bottom() <= at(&h, CONFIGURATION).y,
        "the note about it is at the top"
    );
    for (caption, key, value) in [
        ("Camera Distance", "camera-distance", "2.871084"),
        ("Reverse Horizontal Turning", "reverse-x", "false"),
        ("Reverse Vertical Turning", "reverse-y", "false"),
        ("Sidestep Instead of Running", "sidestep", "false"),
        ("Zoom In to First Person", "first-person", "true"),
        ("Mouse Turning Speed", "mouse-turn", "0.005"),
        ("Lowest Tilt", "tilt-min", "-1.5"),
        ("Highest Tilt", "tilt-max", "1.139597"),
        ("Camera Height", "camera-height", "0"),
        ("Camera Recenter Speed", "camera-recentre", "0.2"),
        ("Lock Minimap North", "minimap-rotates", "false"),
        ("Gamepad Mode", "gamepad", "false"),
        ("Movement in Gamepad Mode", "gamepad-movement", "camera"),
    ] {
        let out = right_click(&mut h, &state, caption);
        assert_eq!(out.settings, [(key.to_owned(), value.to_owned())]);
        assert!(out.requests.is_empty(), "{caption}: {:?}", out.requests);
    }
    for (caption, key) in [
        ("Stick Dead Zone", "gamepad-dead-zone"),
        ("Camera Speed", "gamepad-camera-speed"),
    ] {
        let out = right_click(&mut h, &state, caption);
        assert_eq!(out.settings.len(), 1, "{caption}");
        assert_eq!(out.settings[0].0, key);
    }
    let out = right_click(&mut h, &state, "Align Camera to Slope");
    assert!(out.settings.is_empty());
    assert_eq!(
        out.requests,
        [UiRequest::SetPreference(
            CAMERA_ALIGN_TO_SLOPE,
            PrefValue::Bool(true)
        )]
    );
    // The configuration's default goes with the keys.
    for (keys, word) in [
        (pyreal_horizon::options::KeyLayout::Modern, "character"),
        (pyreal_horizon::options::KeyLayout::Classic, "classic"),
    ] {
        h.ui.options.key_layout = Some(keys);
        h.ui.options.orbit.movement = MovementMode::Camera;
        h.frame(&state);
        let out = right_click(&mut h, &state, CONFIGURATION);
        assert_eq!(out.settings, [("movement".to_owned(), word.to_owned())]);
    }
}

/// Choosing a configuration sets the camera's distance, tilt limits and height to its own, and
/// keeps the rest.
#[test]
fn choosing_a_configuration_sets_its_own_distance_tilts_and_height() {
    use pyreal_client_runtime::orbit::{MovementMode, OrbitSettings};
    let h = Harness::new(HorizonOptions {
        orbit: OrbitSettings {
            distance: 9.0,
            height: 1.0,
            pitch_min: -0.4,
            reverse_y: true,
            ..OrbitSettings::defaults(MovementMode::Character)
        },
        ..HorizonOptions::default()
    });
    let mut front = pyreal_horizon::runtime::HorizonFrontEnd::new(
        std::sync::Arc::clone(&h.ui.art),
        h.ui.options.clone(),
        None,
    );
    front.apply_settings(&[("movement".to_owned(), "classic".to_owned())]);
    assert_eq!(
        front.ui.options.orbit,
        OrbitSettings {
            reverse_y: true,
            ..OrbitSettings::defaults(MovementMode::Classic)
        }
    );
    front.apply_settings(&[("camera-distance".to_owned(), "5".to_owned())]);
    assert!((front.ui.options.orbit.distance - 5.0).abs() < 1e-6);
}

/// Classic's camera keys turn it as fast as the original game's, with no speed of their own to set.
#[test]
fn key_turning_speed_is_not_set_under_classic_movement() {
    use pyreal_client_runtime::orbit::MovementMode;
    let state = in_world();
    let mut h = options_on("Camera", &state);
    for movement in MovementMode::ALL {
        h.ui.options.orbit.movement = movement;
        h.frame(&state);
        let r = control(&h, "Key Turning Speed");
        let out = click_at(&mut h, &state, r.x + 20.0, r.y + r.h / 2.0);
        assert_eq!(
            out.settings.iter().any(|(name, _)| name == "key-turn"),
            movement != MovementMode::Classic,
            "{movement:?}"
        );
    }
}

/// Zoom In to First Person is on to begin with, and its box turns it off.
#[test]
fn the_camera_page_turns_zooming_in_to_first_person_off() {
    let state = in_world();
    let mut h = options_on("Camera", &state);
    assert!(h.ui.options.orbit.first_person, "on to begin with");
    let r = control(&h, "Zoom In to First Person");
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(
        out.settings,
        [("first-person".to_owned(), "false".to_owned())]
    );
}

/// Turn the wheel over the page until it is at its foot.
fn scroll_to_foot(h: &mut Harness, state: &GameState) {
    let list = control(h, "list");
    h.move_to(list.x + list.w / 2.0, list.y + list.h / 2.0);
    for _ in 0..20 {
        h.input.wheel = -1.0;
        h.frame(state);
    }
}

/// On a screen too short for the whole page, the wheel brings its last row into sight, where it
/// takes a press.
#[test]
fn the_camera_page_scrolls_to_its_last_row_on_a_short_screen() {
    let state = in_world();
    let mut h = options_on("Camera", &state);
    h.screen = (1280.0, 500.0);
    h.frame(&state);
    let list = control(&h, "list");
    let hidden = control(&h, "Camera Speed");
    assert!(
        hidden.bottom() > list.bottom(),
        "the last row {hidden:?} starts below the page {list:?}"
    );
    scroll_to_foot(&mut h, &state);
    let last = control(&h, "Camera Speed");
    assert!(
        last.y >= list.y && last.bottom() <= list.bottom(),
        "the last row {last:?} is on the page {list:?}"
    );
    let out = click_at(&mut h, &state, last.x + 4.0, last.y + last.h / 2.0);
    assert!(
        out.settings
            .iter()
            .any(|(name, _)| name == "gamepad-camera-speed"),
        "{:?}",
        out.settings
    );
}

/// Gamepad Mode ticked with no pad connected says so beside the box; a pad, or the box unticked,
/// takes the line away.
#[test]
fn gamepad_mode_ticked_with_no_pad_says_no_controller_is_connected() {
    use pyreal_horizon::ui::panels::options::NO_PAD;
    let state = in_world();
    let mut h = options_on("Camera", &state);
    let shown = |h: &Harness| h.ui.windows.options_page.control(NO_PAD).is_some();
    assert!(!shown(&h), "not while the box is unticked");
    h.ui.options.pad.enabled = true;
    h.frame(&state);
    assert!(shown(&h), "ticked with no pad");
    let line = control(&h, NO_PAD);
    let tick = control(&h, "Gamepad Mode");
    assert!(
        line.x > tick.x && (line.y - tick.y).abs() < 0.5,
        "beside the box: {line:?} {tick:?}"
    );
    h.input.pad.connected = true;
    h.frame(&state);
    assert!(!shown(&h), "a pad connected");
    h.input.pad.connected = false;
    h.ui.options.pad.enabled = false;
    h.frame(&state);
    assert!(!shown(&h), "unticked again");
}

#[test]
fn the_camera_page_turns_the_profile_s_align_camera_to_slope_off_and_on_again() {
    use pyreal_client_contract::options::names::CAMERA_ALIGN_TO_SLOPE;
    store::init();
    let state = in_world();
    let mut h = options_on("Camera", &state);
    assert_eq!(
        store::inq_value(CAMERA_ALIGN_TO_SLOPE),
        Some(PrefValue::Bool(true)),
        "on until unticked"
    );
    for on in [false, true] {
        let r = control(&h, "Align Camera to Slope");
        let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
        assert_eq!(
            out.requests,
            [UiRequest::SetPreference(
                CAMERA_ALIGN_TO_SLOPE,
                PrefValue::Bool(on)
            )]
        );
        assert!(out.settings.is_empty(), "{:?}", out.settings);
        assert_eq!(
            store::inq_value(CAMERA_ALIGN_TO_SLOPE),
            Some(PrefValue::Bool(on))
        );
    }
}

#[test]
fn the_camera_page_switches_gamepad_mode_on_and_sets_its_dead_zone_and_camera_speed() {
    let state = in_world();
    let mut h = options_on("Camera", &state);
    scroll_to(&mut h, &state, "Gamepad Mode");
    let r = control(&h, "Gamepad Mode");
    let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert_eq!(out.settings, [("gamepad".to_owned(), "true".to_owned())]);
    scroll_to_foot(&mut h, &state);
    for name in ["Stick Dead Zone", "Camera Speed"] {
        let r = control(&h, name);
        let out = click_at(&mut h, &state, r.x + 4.0, r.y + r.h / 2.0);
        let [(setting, value)] = out.settings.as_slice() else {
            panic!("{name}: {:?}", out.settings);
        };
        assert!(setting.starts_with("gamepad-"), "{name}: {setting}");
        let v: f32 = value.parse().unwrap();
        assert!(v < 0.3, "{name}: the left end is near the least: {v}");
    }
}

#[test]
fn the_camera_page_sets_how_quickly_the_camera_comes_round_slowly_at_the_left_at_once_at_the_right()
{
    use pyreal_client_runtime::orbit::limits;
    let state = in_world();
    let mut h = options_on("Camera", &state);
    let r = control(&h, "Camera Recenter Speed");
    // Its track leaves room at its right for the value shown beside it.
    let mut set_at = |x: f32| {
        let out = click_at(&mut h, &state, x, r.y + r.h / 2.0);
        let [(setting, value)] = out.settings.as_slice() else {
            panic!("{:?}", out.settings);
        };
        assert_eq!(setting, "camera-recentre");
        value.parse::<f32>().unwrap()
    };
    let right = set_at(r.right() - 60.0);
    assert!(
        right.abs() < 1e-6,
        "the right end comes round at once: {right}"
    );
    let left = set_at(r.x - 4.0);
    assert!(
        (left - limits::RECENTRE.1).abs() < 1e-6,
        "the left end is the slowest: {left}"
    );
    let middle = set_at(r.x + (r.w - 64.0) * 0.75);
    assert!(
        middle > 0.2 && middle < 0.3,
        "three quarters along, a quarter of the slowest: {middle}"
    );
}

#[test]
fn an_open_dropdown_list_takes_the_presses_over_it_and_a_press_elsewhere_only_closes_it() {
    let state = in_world();
    let mut h = options_on("Camera", &state);
    let r = control(&h, CONFIGURATION);
    click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert!(h.ui.windows.options_page.menu.is_some());
    // A press on the list, over the slider under it, is the list's: choosing the scheme
    // already in use asks for nothing, and the slider under it does not change.
    let under = control(&h, "Camera Distance");
    let out = click_at(
        &mut h,
        &state,
        under.x + 10.0,
        r.y + r.h + 2.0 + 1.5 * r.h.max(24.0),
    );
    assert!(out.settings.is_empty(), "{:?}", out.settings);
    assert!(
        h.ui.windows.options_page.menu.is_none(),
        "a choice closes it"
    );
    // A press off the list only closes it: the tab under it is not changed.
    click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert!(h.ui.windows.options_page.menu.is_some());
    let chat = control(&h, "Chat");
    click_at(&mut h, &state, chat.x + chat.w / 2.0, chat.y + chat.h / 2.0);
    assert!(h.ui.windows.options_page.menu.is_none());
    assert_eq!(
        h.ui.windows.options_page.tab,
        pyreal_horizon::ui::panels::options::tab::CAMERA,
        "still on Camera"
    );
    // Escape closes the list, not the window.
    click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
    assert!(h.ui.windows.options_page.menu.is_some());
    key(&mut h, &state, vk::ESCAPE);
    assert!(h.ui.windows.options_page.menu.is_none());
    assert!(h.ui.windows.is_open(WindowId::Options));
}

/// The ground a log window draws at `opacity`, where it was drawn this frame at `x, y`.
fn ground_at(h: &Harness, x: f32, y: f32) -> Option<u32> {
    h.list
        .quads
        .iter()
        .find(|q| q.tex.is_none() && (q.dst.x - x).abs() < 0.5 && (q.dst.y - y).abs() < 0.5)
        .map(|q| q.colour)
}

#[test]
fn a_tab_s_window_list_gives_it_a_window_like_the_docked_one_moved_by_dragging_its_tab() {
    let state = with_chat_windows();
    let mut h = Harness::new(HorizonOptions::default());
    h.frame(&state);
    pop_out(&mut h, &state, "Combat");
    assert_eq!(h.ui.hud.log.window_of(2), Some(1));
    assert!(!h.ui.hud.log.filters_open(), "the choice closes the menu");
    h.ui.hud.log.tabs.place_mut(1).opacity = [0.75, 0.25];
    h.move_to(5.0, 5.0);
    h.frame(&state);
    let (x, y) = h.ui.hud.log.popped_at(1).expect("placed");
    let dock = h.ui.hud.log.dock;
    // Its tab on top, its lines under it on the ground the docked window has, at the window's own
    // opacity.
    let tab = h.ui.hud.log.control("Combat").expect("its tab");
    assert!((tab.x - x).abs() < 0.5 && (tab.y - y).abs() < 0.5);
    assert_eq!(
        ground_at(&h, x, y + tab.h),
        Some(pyreal_horizon::draw::with_alpha(0xFF10_1010, 0.25))
    );
    let lines = h
        .list
        .quads
        .iter()
        .find(|q| q.tex.is_none() && (q.dst.x - x).abs() < 0.5 && (q.dst.y - y - tab.h).abs() < 0.5)
        .expect("its ground")
        .dst;
    assert!(
        (lines.w - dock.w).abs() < 0.5,
        "as wide as the docked window"
    );
    // A drag on its only tab carries the window.
    h.move_to(tab.x + 10.0, tab.y + 10.0);
    h.press();
    h.frame(&state);
    h.move_to(tab.x + 10.0 + 60.0, tab.y + 10.0 + 40.0);
    h.frame(&state);
    h.release();
    let out = h.frame(&state);
    assert_eq!(h.ui.hud.log.popped_at(1), Some((x + 60.0, y + 40.0)));
    // Where it was let go is kept, in layout units.
    assert_eq!(
        out.settings,
        [(
            "chat-window-1-at".to_owned(),
            format!("{},{}", x + 60.0, y + 40.0)
        )]
    );
    // Its menu puts it back in the docked window.
    right_click_tab(&mut h, &state, "Combat");
    click_menu(&mut h, &state, "Window");
    click_menu(&mut h, &state, "Main Window");
    assert_eq!(h.ui.hud.log.window_of(2), Some(0));
    h.frame(&state);
    assert_eq!(h.ui.hud.log.windows(), [0], "the empty window is let go");
}

/// Give the tab named `name` a window of its own from its menu, and draw a frame with it out.
fn pop_out(h: &mut Harness, state: &GameState, name: &str) {
    right_click_tab(h, state, name);
    click_menu(h, state, "Window");
    click_menu(h, state, "New Window");
    h.move_to(1900.0, 5.0);
    h.frame(state);
}

#[test]
fn windows_of_their_own_stand_in_a_column_over_the_docked_window_until_put_elsewhere() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    for name in ["Combat", "Allegiance", "Fellowship", "Global"] {
        pop_out(&mut h, &state, name);
    }
    let dock = h.ui.hud.log.dock;
    let at: Vec<(f32, f32)> = (1..5)
        .map(|w| h.ui.hud.log.popped_at(w).expect("out"))
        .collect();
    // Each a window (its tab and its lines) and a gap apart, the first just above the docked
    // window's tab bar and each next one above it, held on the screen.
    let step = 24.0 + (dock.h - 26.0) + 8.0;
    for (n, (x, y)) in at.iter().enumerate() {
        assert!((x - dock.x).abs() < 0.5, "at the docked window's left edge");
        #[allow(clippy::cast_precision_loss)]
        let above = (n + 1) as f32;
        let want = (dock.y - 24.0 - above * step).max(0.0);
        assert!(
            (y - want).abs() < 0.5,
            "window {} at {y}, not {want}",
            n + 1
        );
    }
    assert!(at[1].1 < at[0].1 && at[2].1 < at[1].1);
    assert!(
        at[0].1 + step - 8.0 <= dock.y - 24.0 + 0.5,
        "above the docked window"
    );
}

#[test]
fn a_window_of_its_own_comes_back_where_it_was_put_at_any_scale() {
    let state = with_chat_windows();
    let mut options = HorizonOptions {
        scale: Some(2.0),
        ..HorizonOptions::default()
    };
    let w = in_window(&mut options, 3, (300.0, 150.0));
    let mut h = Harness::new(options);
    // 200% is offered on a 4K window.
    h.screen = (3840.0, 2160.0);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.popped_at(w), Some((600.0, 300.0)));
    // Put off the screen, it is held on it.
    let mut options = HorizonOptions::default();
    let w = in_window(&mut options, 3, (5000.0, -80.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    let (x, y) = h.ui.hud.log.popped_at(w).unwrap();
    let dock = h.ui.hud.log.dock;
    assert!((x - (1920.0 - dock.w)).abs() < 0.5 && y.abs() < 0.5);
}

#[test]
fn the_docked_window_s_only_tab_cannot_leave_and_a_right_click_shows_the_tab_it_was_on() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    right_click_tab(&mut h, &state, "Main");
    assert!(h.ui.hud.log.filters_open());
    assert!(h.ui.hud.log.control("Window").is_some());
    assert!(h.ui.hud.log.control("Society").is_some());
    right_click_tab(&mut h, &state, "Allegiance");
    assert!(h.ui.hud.log.filters_open());
    assert_eq!(h.ui.hud.log.shown_tab(), 3);
    // With the others gone, Main's menu removes nothing and offers no window but the docked one.
    let mut options = HorizonOptions::default();
    for id in 2..=5 {
        options.chat.remove(id);
    }
    let mut h = Harness::new(options);
    h.frame(&state);
    right_click_tab(&mut h, &state, "Main");
    let out = click_menu(&mut h, &state, "Remove Tab");
    assert!(out.settings.is_empty());
    assert_eq!(h.ui.hud.log.tabs.tabs.len(), 1);
    click_menu(&mut h, &state, "Window");
    let out = click_menu(&mut h, &state, "New Window");
    assert!(out.settings.is_empty());
    assert_eq!(h.ui.hud.log.window_of(1), Some(0));
}

#[test]
fn the_filters_menu_closes_on_any_other_click_or_key_but_not_on_its_own_boxes() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    right_click_tab(&mut h, &state, "Main");
    click_menu(&mut h, &state, "Trade");
    assert!(
        h.ui.hud.log.filters_open(),
        "a box of its own keeps it open"
    );
    // Another tab, which takes the press itself.
    let other = h.ui.hud.log.control("Fellowship").unwrap();
    click_at(
        &mut h,
        &state,
        other.x + other.w / 2.0,
        other.y + other.h / 2.0,
    );
    assert!(!h.ui.hud.log.filters_open());
    assert_eq!(h.ui.hud.log.shown_tab(), 4);
    right_click_tab(&mut h, &state, "Main");
    assert!(h.ui.hud.log.filters_open());
    key(&mut h, &state, 0x57);
    assert!(!h.ui.hud.log.filters_open(), "a key closes it");
    right_click_tab(&mut h, &state, "Main");
    click_at(&mut h, &state, 1500.0, 300.0);
    assert!(!h.ui.hud.log.filters_open(), "so does a click in the world");
}

#[test]
fn the_chat_page_sets_the_docked_window_s_opacities_and_each_other_window_s() {
    let state = with_chat_windows();
    let mut options = HorizonOptions::default();
    options.chat.place_mut(0).opacity = [0.75, 0.25];
    let w = in_window(&mut options, 5, (900.0, 100.0));
    let mut h = Harness::new(options.clone());
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(&state);
    click(&mut h, &state, "Chat");
    control(&h, "Active Opacity");
    control(&h, "Inactive Opacity");
    chat_tab(&mut h, &state, 2);
    assert!(
        h.ui.windows
            .options_page
            .control("Window 2 Opacity (Active)")
            .is_none(),
        "a docked tab has no window of its own"
    );
    chat_tab(&mut h, &state, 5);
    scroll_to(&mut h, &state, "Window 2 Opacity (Inactive)");
    let r = control(&h, "Window 2 Opacity (Inactive)");
    let out = click_at(&mut h, &state, r.x + 1.0, r.y + r.h / 2.0);
    assert_eq!(out.settings.len(), 1);
    assert_eq!(
        out.settings[0].0,
        format!("chat-window-{w}-opacity-inactive")
    );
    assert!(out.settings[0].1.parse::<f32>().unwrap() < 0.05);
    // Defaults puts the names and the opacities back too, every tab docked.
    let out = click(&mut h, &state, "Defaults");
    assert!(out
        .settings
        .contains(&("chat-tab-2".to_owned(), "Combat".to_owned())));
    assert!(out.settings.contains(&(
        "chat-opacity-inactive".to_owned(),
        (144.0_f32 / 255.0).to_string()
    )));
    assert!(out
        .settings
        .contains(&("chat-tab-5-window".to_owned(), "0".to_owned())));
    // The docked window is drawn at its own opacities: inactive, and active under the pointer.
    let mut h = Harness::new(options);
    h.frame(&state);
    let dock = h.ui.hud.log.dock;
    h.frame(&state);
    let inactive = ground_at(&h, dock.x, dock.y);
    h.move_to(dock.x + 50.0, dock.y + 50.0);
    h.frame(&state);
    let active = ground_at(&h, dock.x, dock.y);
    use pyreal_horizon::draw::with_alpha;
    assert_eq!(inactive, Some(with_alpha(0xFF10_1010, 0.25)));
    assert_eq!(active, Some(with_alpha(0xFF10_1010, 0.75)));
}

#[test]
fn the_filters_menu_takes_a_press_over_a_window_of_its_own_under_it() {
    let state = with_chat_windows();
    let mut options = HorizonOptions::default();
    in_window(&mut options, 3, (500.0, 600.0));
    // Where the Allegiance tab's menu, opened from its window, shows its trade box.
    let mut h = Harness::new(options.clone());
    h.frame(&state);
    h.frame(&state);
    right_click_tab(&mut h, &state, "Allegiance");
    let trade = h.ui.hud.log.control("Trade").unwrap();
    // The Fellowship tab in a window with its tab right under that box.
    let under = in_window(&mut options, 4, (trade.x - 10.0, trade.y - 5.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    let at = h.ui.hud.log.popped_at(under).unwrap();
    right_click_tab(&mut h, &state, "Allegiance");
    let out = click_menu(&mut h, &state, "Trade");
    assert!(
        out.settings.contains(&(
            "chat-tab-3-channels".to_owned(),
            format!("{:x}", group("Allegiance") | group("Trade"))
        )),
        "the box under the pointer took the press"
    );
    assert_eq!(
        h.ui.hud.log.popped_at(under),
        Some(at),
        "the window under it was not moved"
    );
}

#[test]
fn the_hud_layout_s_default_puts_the_windows_back_in_their_column() {
    let state = with_chat_windows();
    let mut options = HorizonOptions::default();
    let w = in_window(&mut options, 2, (1300.0, 600.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.popped_at(w), Some((1300.0, 600.0)));
    h.ui.windows.open(WindowId::Layout, -1.0);
    h.frame(&state);
    let default = h.layout_button("Default");
    let out = click_at(&mut h, &state, default.0, default.1);
    assert!(out.settings.is_empty(), "nothing is forgotten before Save");
    assert!(h.ui.hud.layout_unsaved());
    let save = h.layout_button("Save");
    let mut out = click_at(&mut h, &state, save.0, save.1);
    out.settings.extend(h.frame(&state).settings);
    assert_eq!(
        out.settings,
        reset_settings(&[0, w]),
        "every kept place is forgotten"
    );
    take(&mut h, &out);
    h.frame(&state);
    let dock = h.ui.hud.log.dock;
    let (x, _) = h.ui.hud.log.popped_at(w).unwrap();
    assert!((x - dock.x).abs() < 0.5, "back over the docked window");
}

#[test]
fn a_window_over_a_chat_window_of_its_own_takes_the_press() {
    let state = with_chat_windows();
    // Where Settings shows its Chat tab.
    let h = options_on("Character", &state);
    let chat_tab = control(&h, "Chat");
    // The Combat tab in a window with its tab right under Settings' Chat tab.
    let mut options = HorizonOptions::default();
    let w = in_window(&mut options, 2, (chat_tab.x - 10.0, chat_tab.y - 5.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    let at = h.ui.hud.log.popped_at(w).unwrap();
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(&state);
    let out = click(&mut h, &state, "Chat");
    assert_eq!(h.ui.windows.options_page.tab, 1, "Settings took the press");
    assert!(out.settings.is_empty(), "the chat window was not let go");
    assert_eq!(h.ui.hud.log.popped_at(w), Some(at));
    // Away from Settings, the chat window's tab still takes a drag.
    h.ui.windows.close(WindowId::Options);
    h.frame(&state);
    h.move_to(at.0 + 10.0, at.1 + 10.0);
    h.press();
    h.frame(&state);
    h.move_to(at.0 + 30.0, at.1 + 30.0);
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(h.ui.hud.log.popped_at(w), Some((at.0 + 20.0, at.1 + 20.0)));
}

#[test]
fn the_hud_layout_window_over_a_chat_window_of_its_own_takes_the_press() {
    let state = with_chat_windows();
    // Where the HUD Layout window shows Default.
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.ui.windows.open(WindowId::Layout, -1.0);
    h.frame(&state);
    let reset = h.layout_button("Default");
    // The Combat tab in a window with its tab right under Default.
    let mut options = HorizonOptions::default();
    let w = in_window(&mut options, 2, (reset.0 - 10.0, reset.1 - 5.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    let at = h.ui.hud.log.popped_at(w).unwrap();
    h.ui.windows.open(WindowId::Layout, -1.0);
    h.frame(&state);
    let out = click_at(&mut h, &state, reset.0, reset.1);
    assert!(out.settings.is_empty(), "the chat window was not let go");
    assert!(h.ui.hud.layout_unsaved(), "Default took the press");
    // Not dragged: Default shows it back in its column over the docked window.
    let (x, _) = h.ui.hud.log.popped_at(w).unwrap();
    assert!((x - h.ui.hud.log.dock.x).abs() < 0.5 && (x - at.0).abs() > 0.5);
}

/// What HUD Layout's Default forgets of log windows `windows`: each one's place and size.
fn reset_settings(windows: &[u32]) -> Vec<(String, String)> {
    windows
        .iter()
        .flat_map(|w| ["at", "size"].map(|what| pyreal_horizon::chat_tabs::place_key(*w, what)))
        .map(|k| (k, String::new()))
        .collect()
}

/// A drag with the left button from `from` to `to`, and the frame after it lets go; what the
/// frame that let go asked for.
fn drag(h: &mut Harness, state: &GameState, from: (f32, f32), to: (f32, f32)) -> Outcome {
    h.move_to(from.0, from.1);
    h.press();
    h.frame(state);
    h.move_to(to.0, to.1);
    h.frame(state);
    h.release();
    h.frame(state)
}

#[test]
fn taking_hold_of_a_chat_window_by_its_tab_closes_the_filters_menu() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    pop_out(&mut h, &state, "Combat");
    right_click_tab(&mut h, &state, "Combat");
    assert!(h.ui.hud.log.filters_open());
    let tab = h.ui.hud.log.control("Combat").unwrap();
    h.move_to(tab.x + 10.0, tab.y + 10.0);
    h.press();
    h.frame(&state);
    assert!(
        !h.ui.hud.log.filters_open(),
        "closed as the press takes hold"
    );
    h.release();
    h.frame(&state);
}

#[test]
fn a_tab_dragged_to_another_window_s_row_joins_it_and_dragged_away_takes_a_window_of_its_own() {
    let state = with_chat_windows();
    let mut options = HorizonOptions::default();
    let w = in_window(&mut options, 2, (900.0, 300.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    // Allegiance, docked, dragged onto the Combat window's row: after Combat, as it was let go
    // right of it.
    let from = middle_of(&h, "Allegiance");
    let combat = h.ui.hud.log.control("Combat").unwrap();
    let out = drag(
        &mut h,
        &state,
        from,
        (combat.right() + 20.0, combat.y + 10.0),
    );
    assert_eq!(h.ui.hud.log.window_of(3), Some(w));
    assert_eq!(h.ui.hud.log.tabs.in_window(w), [2, 3]);
    assert!(out
        .settings
        .contains(&("chat-tab-3-window".to_owned(), w.to_string())));
    h.frame(&state);
    // Combat dragged before Allegiance in its own row.
    let from = middle_of(&h, "Combat");
    let allegiance = h.ui.hud.log.control("Allegiance").unwrap();
    drag(
        &mut h,
        &state,
        from,
        (allegiance.right() - 5.0, allegiance.y + 10.0),
    );
    assert_eq!(h.ui.hud.log.tabs.in_window(w), [3, 2]);
    h.frame(&state);
    // Fellowship dragged away from every window takes one of its own where it was let go.
    let from = middle_of(&h, "Fellowship");
    drag(&mut h, &state, from, (1200.0, 200.0));
    let mine = h.ui.hud.log.window_of(4).expect("a window");
    assert!(mine != 0 && mine != w);
    h.frame(&state);
    let (x, y) = h.ui.hud.log.popped_at(mine).unwrap();
    assert!((x - 1180.0).abs() < 0.5 && (y - 188.0).abs() < 0.5);
    // Main stays: the docked window keeps a tab whatever is dragged.
    for name in ["Main", "Global"] {
        let from = middle_of(&h, name);
        drag(&mut h, &state, from, (1500.0, 500.0));
        h.frame(&state);
    }
    assert!(!h.ui.hud.log.tabs.in_window(0).is_empty());
}

#[test]
fn a_new_tab_from_the_rows_plus_opens_its_menu_with_its_name_ready_to_type() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    let out = click_menu(&mut h, &state, "Add Tab");
    assert!(out
        .settings
        .contains(&("chat-tab-6".to_owned(), "Tab 6".to_owned())));
    assert!(h.ui.hud.log.filters_open());
    assert_eq!(h.ui.hud.log.shown_tab(), 6);
    assert!(h.ui.hud.log.has_text_focus(), "the name box has the keys");
    // Typing goes into its name and closes nothing.
    h.input.keys.push(vk::BACK);
    h.frame(&state);
    h.input.chars = "Loot".chars().collect();
    let out = h.frame(&state);
    assert!(out
        .settings
        .contains(&("chat-tab-6".to_owned(), "Tab Loot".to_owned())));
    assert!(h.ui.hud.log.filters_open());
    key(&mut h, &state, vk::ENTER);
    assert!(!h.ui.hud.log.has_text_focus());
    h.frame(&state);
    assert!(h.ui.hud.log.control("Tab Loot").is_some());
}

#[test]
fn a_world_that_keeps_chat_windows_off_shows_every_tab_docked() {
    let mut state = with_chat_windows();
    state.world_policy = deny("chat_windows");
    let mut options = HorizonOptions::default();
    in_window(&mut options, 2, (900.0, 300.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.windows(), [0]);
    assert_eq!(h.ui.hud.log.window_of(2), Some(0));
    right_click_tab(&mut h, &state, "Combat");
    assert!(h.ui.hud.log.control("Window").is_none());
    assert_eq!(
        h.ui.options.chat.tab(2).map(|t| t.window),
        Some(1),
        "its own window is kept for worlds that allow it"
    );
    // The Chat page says why.
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(&state);
    click(&mut h, &state, "Chat");
    chat_tab(&mut h, &state, 2);
    assert!(h.ui.windows.options_page.control("Window").is_none());
}

#[test]
fn every_chat_window_is_sized_by_its_bottom_corner_and_keeps_its_size() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    // The docked window, from its default size.
    let dock = h.ui.hud.log.dock;
    let (w, hh) = h.ui.hud.log.window_size(0, 1.0);
    let grip = h.ui.hud.log.control("Resize 1").unwrap();
    let c = (grip.x + grip.w / 2.0, grip.y + grip.h / 2.0);
    let out = drag(&mut h, &state, c, (c.0 + 100.0, c.1 - 60.0));
    assert_eq!(
        out.settings,
        [(
            "chat-dock-size".to_owned(),
            format!("{},{}", w + 100.0, hh - 60.0)
        )]
    );
    h.frame(&state);
    let now = h.ui.hud.log.dock;
    assert!((now.w - (dock.w + 100.0)).abs() < 0.5 && (now.x - dock.x).abs() < 0.5);
    assert!((now.y - dock.y).abs() < 0.5, "its top stays where it was");
    // Never smaller than its least.
    let grip = h.ui.hud.log.control("Resize 1").unwrap();
    let out = drag(&mut h, &state, (grip.x + 5.0, grip.y + 5.0), (0.0, 0.0));
    assert_eq!(
        out.settings,
        [("chat-dock-size".to_owned(), "200,120".to_owned())]
    );
    // A window of its own too, and it comes back at its size, at any scale.
    pop_out(&mut h, &state, "Combat");
    let (pw, ph) = h.ui.hud.log.window_size(1, 1.0);
    let grip = h.ui.hud.log.control("Resize 2").unwrap();
    let c = (grip.x + grip.w / 2.0, grip.y + grip.h / 2.0);
    let out = drag(&mut h, &state, c, (c.0 - 50.0, c.1 + 40.0));
    assert_eq!(
        out.settings,
        [(
            "chat-window-1-size".to_owned(),
            format!("{},{}", pw - 50.0, ph + 40.0)
        )]
    );
    let mut options = HorizonOptions {
        scale: Some(2.0),
        ..HorizonOptions::default()
    };
    let w = options.chat.move_to(2, None).expect("a window");
    options.chat.place_mut(w).size = Some((300.0, 150.0));
    let mut h = Harness::new(options);
    // 200% is offered on a 4K window.
    h.screen = (3840.0, 2160.0);
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.window_size(w, 2.0), (600.0, 300.0));
    let tab = h.ui.hud.log.control("Combat").unwrap();
    let ground = h
        .list
        .quads
        .iter()
        .find(|q| {
            q.tex.is_none() && (q.dst.x - tab.x).abs() < 0.5 && (q.dst.y - tab.y - 48.0).abs() < 0.5
        })
        .expect("its ground")
        .dst;
    assert!((ground.w - 600.0).abs() < 0.5 && (ground.h - 252.0).abs() < 0.5);
}

/// The middle of the log control captioned `label`.
fn middle_of(h: &Harness, label: &str) -> (f32, f32) {
    let r =
        h.ui.hud
            .log
            .control(label)
            .unwrap_or_else(|| panic!("no {label:?}"));
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Whether two edges are within half a pixel of each other.
fn same(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

#[test]
fn the_docked_chat_window_is_sized_from_every_corner_its_opposite_edges_staying_put() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    h.frame(&state);
    let home = h.ui.hud.log.dock;
    let was = home;
    let (w, hh) = h.ui.hud.log.window_size(0, 1.0);
    // The top-left corner moves the top and the left; the size and the place are kept.
    let c = middle_of(&h, "Resize 1 Top Left");
    let out = drag(&mut h, &state, c, (c.0 - 15.0, c.1 - 30.0));
    assert_eq!(
        out.settings,
        [
            (
                "chat-dock-size".to_owned(),
                format!("{},{}", w + 15.0, hh + 30.0)
            ),
            ("chat-dock-at".to_owned(), "-15,-30".to_owned()),
        ]
    );
    h.frame(&state);
    let now = h.ui.hud.log.dock;
    assert!(same(now.x, was.x - 15.0) && same(now.y, was.y - 30.0));
    assert!(same(now.right(), was.right()) && same(now.bottom(), was.bottom()));
    // The top-right corner: the left and the bottom stay.
    let was = now;
    let c = middle_of(&h, "Resize 1 Top Right");
    drag(&mut h, &state, c, (c.0 + 30.0, c.1 - 20.0));
    h.frame(&state);
    let now = h.ui.hud.log.dock;
    assert!(same(now.x, was.x) && same(now.bottom(), was.bottom()));
    assert!(same(now.right(), was.right() + 30.0) && same(now.y, was.y - 20.0));
    // The bottom-left corner: the right and the top stay.
    let was = now;
    let c = middle_of(&h, "Resize 1 Bottom Left");
    drag(&mut h, &state, c, (c.0 - 5.0, c.1 + 10.0));
    h.frame(&state);
    let now = h.ui.hud.log.dock;
    assert!(same(now.right(), was.right()) && same(now.y, was.y));
    assert!(same(now.x, was.x - 5.0) && same(now.bottom(), was.bottom() + 10.0));
    // Never smaller than its least, the bottom-right corner held where it was.
    let was = now;
    let c = middle_of(&h, "Resize 1 Top Left");
    let out = drag(&mut h, &state, c, (1900.0, 1070.0));
    assert_eq!(
        out.settings[0],
        ("chat-dock-size".to_owned(), "200,120".to_owned())
    );
    h.frame(&state);
    let now = h.ui.hud.log.dock;
    assert!(same(now.right(), was.right()) && same(now.bottom(), was.bottom()));
    // The top edge, held anywhere between the corners: the height alone changes.
    let was = now;
    let c = middle_of(&h, "Resize 1 Top");
    drag(&mut h, &state, c, (c.0 + 40.0, c.1 - 90.0));
    h.frame(&state);
    let now = h.ui.hud.log.dock;
    assert!(same(now.x, was.x) && same(now.right(), was.right()));
    assert!(same(now.y, was.y - 90.0) && same(now.bottom(), was.bottom()));
    // Its place and size come back with the settings.
    let mut options = HorizonOptions::default();
    options.chat.place_mut(0).at = Some((10.0, -30.0));
    options.chat.place_mut(0).size = Some((500.0, 260.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    let dock = h.ui.hud.log.dock;
    assert!(same(dock.x, home.x + 10.0) && same(dock.y, home.y - 30.0));
    assert!(same(dock.w, 500.0) && same(dock.h, 260.0 - 24.0));
}

#[test]
fn a_chat_window_of_its_own_is_sized_from_its_top_left_corner_and_keeps_its_place() {
    let state = with_chat_windows();
    let mut options = HorizonOptions::default();
    in_window(&mut options, 2, (600.0, 400.0));
    let mut h = Harness::new(options);
    h.frame(&state);
    h.frame(&state);
    let (x, y) = h.ui.hud.log.popped_at(1).expect("out");
    let (w, hh) = h.ui.hud.log.window_size(1, 1.0);
    let c = middle_of(&h, "Resize 2 Top Left");
    let out = drag(&mut h, &state, c, (c.0 - 50.0, c.1 - 40.0));
    assert_eq!(
        out.settings,
        [
            (
                "chat-window-1-size".to_owned(),
                format!("{},{}", w + 50.0, hh + 40.0)
            ),
            (
                "chat-window-1-at".to_owned(),
                format!("{},{}", x - 50.0, y - 40.0)
            ),
        ]
    );
    h.frame(&state);
    assert_eq!(h.ui.hud.log.popped_at(1), Some((x - 50.0, y - 40.0)));
    assert_eq!(h.ui.hud.log.window_size(1, 1.0), (w + 50.0, hh + 40.0));
    // A drag on its tab still moves it.
    let tab = h.ui.hud.log.control("Combat").unwrap();
    drag(
        &mut h,
        &state,
        (tab.x + 2.0, tab.y + 2.0),
        (tab.x + 22.0, tab.y + 2.0),
    );
    assert_eq!(h.ui.hud.log.popped_at(1), Some((x - 30.0, y - 40.0)));
    assert_eq!(h.ui.hud.log.window_size(1, 1.0), (w + 50.0, hh + 40.0));
    // So does one on the empty end of its row of tabs, to the very corner.
    let corner = (x - 30.0 + w + 50.0 - 2.0, y - 40.0 + 2.0);
    drag(&mut h, &state, corner, (corner.0 + 10.0, corner.1 + 5.0));
    assert_eq!(h.ui.hud.log.popped_at(1), Some((x - 20.0, y - 35.0)));
    assert_eq!(h.ui.hud.log.window_size(1, 1.0), (w + 50.0, hh + 40.0));
}

#[test]
fn a_chat_window_s_top_grips_are_at_the_top_of_its_text_and_leave_the_lines_and_scroll_bar_alone() {
    let mut state = with_chat_windows();
    state.new_chat = (0..90)
        .map(|n| ChatLine {
            chat_type: 0,
            text: format!("https://example.com/{n}"),
            window: 0,
        })
        .collect();
    let mut options = HorizonOptions::default();
    in_window(&mut options, 2, (600.0, 400.0));
    let mut h = Harness::with_built_in_art();
    h.ui.options.chat = options.chat;
    h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    let dock = h.ui.hud.log.dock;
    let (x, y) = h.ui.hud.log.popped_at(1).expect("out");
    let popped_w = h.ui.hud.log.window_size(1, 1.0).0;
    // Under the tabs, in the docked window and in one of its own.
    for (n, left, top, right) in [
        (1, dock.x, dock.y, dock.right()),
        (2, x, y + 24.0, x + popped_w),
    ] {
        let grip = |at: &str| {
            let name = format!("Resize {n} {at}");
            h.ui.hud.log.control(&name).expect("its grip")
        };
        let (tl, tr, edge) = (grip("Top Left"), grip("Top Right"), grip("Top"));
        assert!(same(tl.y, top) && same(tr.y, top) && same(edge.y, top));
        assert!(same(tl.x, left) && same(tr.right(), right));
        assert!(same(edge.x, left) && same(edge.right(), right));
    }
    // Taken and let go where it was, the window stays as it is.
    let size = h.ui.hud.log.window_size(0, 1.0);
    for at in ["Top Left", "Top Right", "Top"] {
        let c = middle_of(&h, &format!("Resize 1 {at}"));
        drag(&mut h, &state, c, c);
        h.frame(&state);
        assert!(h.ui.hud.log.dock == dock && h.ui.hud.log.window_size(0, 1.0) == size);
    }
    // The row of tabs, and the lines inside a corner, do not size it.
    for c in [
        (dock.right() - 2.0, dock.y - 22.0),
        (dock.x + 10.0, dock.y + 8.0),
    ] {
        let out = drag(&mut h, &state, c, (c.0, c.1 - 40.0));
        assert!(out.settings.is_empty(), "{c:?}");
        h.frame(&state);
        assert_eq!(h.ui.hud.log.dock, dock);
    }
    // The scroll bar's upper arrow, to its outer end, goes back through the lines.
    let oldest = |h: &Harness| {
        (0..90).find(|n| {
            let url = format!("https://example.com/{n}");
            h.ui.hud.log.control(&url).is_some()
        })
    };
    let before = oldest(&h).expect("a line");
    let arrow = (dock.right() - 10.0, dock.y + 9.0);
    drag(&mut h, &state, arrow, arrow);
    h.frame(&state);
    assert_eq!(oldest(&h), Some(before - 3));
    assert_eq!(h.ui.hud.log.dock, dock);
}

#[test]
fn hud_layout_moves_the_log_window_alone_and_each_window_of_its_own_on_its_own() {
    let state = with_chat_windows();
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    pop_out(&mut h, &state, "Combat");
    let at = h.ui.hud.log.popped_at(1).unwrap();
    // The log window moved in the HUD layout: the popped-out tab in its own place stays.
    h.ui.hud.layout.placements.insert(
        "chat".to_owned(),
        pyreal_horizon::ui::layout::Placement {
            dx: 300.0,
            dy: -100.0,
            scale: 1.0,
        },
    );
    h.frame(&state);
    h.frame(&state);
    assert_eq!(h.ui.hud.log.popped_at(1), Some(at));
    // With HUD Layout open, the popped-out tab is moved from anywhere on it and sized by the
    // wheel; its lines have no pointer meanwhile.
    h.ui.windows.open(WindowId::Layout, -1.0);
    h.frame(&state);
    let mid = (at.0 + 100.0, at.1 + 120.0);
    let out = drag(&mut h, &state, mid, (mid.0 + 50.0, mid.1 + 30.0));
    assert_eq!(h.ui.hud.log.popped_at(1), Some((at.0 + 50.0, at.1 + 30.0)));
    assert!(out.settings.is_empty(), "kept once the layout is saved");
    let (w, hh) = h.ui.hud.log.window_size(1, 1.0);
    h.move_to(mid.0 + 50.0, mid.1 + 30.0);
    h.input.wheel = 1.0;
    let out = h.frame(&state);
    assert!(out.settings.is_empty());
    let (w2, h2) = h.ui.hud.log.window_size(1, 1.0);
    assert!(w2 > w && h2 > hh, "a notch up makes it larger");
    // Save keeps its place and its size.
    let save = h.layout_button("Save");
    let mut out = click_at(&mut h, &state, save.0, save.1);
    out.settings.extend(h.frame(&state).settings);
    assert!(out.settings.contains(&(
        "chat-window-1-at".to_owned(),
        format!("{},{}", at.0 + 50.0, at.1 + 30.0)
    )));
    assert!(out
        .settings
        .contains(&("chat-window-1-size".to_owned(), format!("{w2},{h2}"))));
}

/// The Quality Preset's open list is drawn over every row of the page: after them all, and not
/// cut to the page's list.
#[test]
fn the_quality_preset_s_open_list_is_drawn_over_every_row_of_the_page() {
    use pyreal_client_contract::options::fidelity::PRESET_CAPTION;
    store::init();
    let state = in_world();
    let mut h = options_on("Graphics", &state);
    scroll_to(&mut h, &state, PRESET_CAPTION);
    let list = control(&h, "list");
    let anchor = control(&h, PRESET_CAPTION);
    click(&mut h, &state, PRESET_CAPTION);
    assert!(h.ui.windows.options_page.menu.is_some(), "the list opened");
    // Its ground, as wide as the box, just under it (or just over it).
    let at = h
        .list
        .quads
        .iter()
        .position(|q| {
            q.tex.is_none()
                && (q.dst.x - anchor.x).abs() < 0.5
                && (q.dst.w - anchor.w).abs() < 0.5
                && ((q.dst.y - (anchor.bottom() + 2.0)).abs() < 0.5
                    || (q.dst.bottom() - (anchor.y - 2.0)).abs() < 0.5)
        })
        .expect("the list's ground");
    h.assert_over_rows(at, list, "the open list");
}

#[test]
fn the_chat_page_s_general_sets_how_the_log_reads_and_a_world_can_grey_it() {
    let state = with_chat_windows();
    let mut h = options_on("Chat", &state);
    scroll_to(&mut h, &state, "Hide Bad Language");
    let out = click(&mut h, &state, "Hide Bad Language");
    assert_eq!(
        out.settings,
        [("chat-hide-bad-language".to_owned(), "true".to_owned())]
    );
    scroll_to(&mut h, &state, "Draw a Line After My Target's Death");
    let out = click(&mut h, &state, "Draw a Line After My Target's Death");
    assert_eq!(
        out.settings,
        [("chat-target-death-line".to_owned(), "true".to_owned())]
    );
    scroll_to(&mut h, &state, "Suggest Commands as I Type");
    let out = click(&mut h, &state, "Suggest Commands as I Type");
    assert_eq!(
        out.settings,
        [("chat-command-suggestions".to_owned(), "false".to_owned())]
    );
    let out = choose(&mut h, &state, "Timestamps", 2);
    assert!(out
        .settings
        .contains(&("chat-timestamps".to_owned(), "seconds".to_owned())));
    scroll_to(&mut h, &state, "Highlight My Name");
    let out = click(&mut h, &state, "Highlight My Name");
    assert_eq!(
        out.settings,
        [("chat-highlight-name".to_owned(), "false".to_owned())]
    );
    scroll_to(&mut h, &state, "Save Chat to a File");
    let out = click(&mut h, &state, "Save Chat to a File");
    assert_eq!(out.settings, [("chat-log".to_owned(), "true".to_owned())]);
    // A world that turns them off: the controls are greyed, but bad language stays the player's.
    let mut state = with_chat_windows();
    state.world_policy = deny("chat_settings");
    let mut h = options_on("Chat", &state);
    assert!(h.ui.windows.options_page.control("Timestamps").is_none());
    assert!(h
        .ui
        .windows
        .options_page
        .control("Highlight My Name")
        .is_none());
    scroll_to(&mut h, &state, "Hide Bad Language");
}

#[test]
fn the_rules_page_adds_a_rule_offers_common_ones_and_tries_a_line() {
    let state = with_chat_windows();
    let mut h = options_on("Chat", &state);
    click(&mut h, &state, "Chat Rules");
    assert!(h.ui.windows.options_page.chat_rules_open);
    let out = click(&mut h, &state, "Add Rule");
    assert!(out
        .settings
        .contains(&("chat-rule-order".to_owned(), "1".to_owned())));
    take(&mut h, &out);
    h.frame(&state);
    assert_eq!(h.ui.windows.options_page.chat_rule, Some(1));
    // The new rule's text, typed.
    click(&mut h, &state, "Rule Text");
    h.input.chars = "fizzle".chars().collect();
    let out = h.frame(&state);
    assert!(out
        .settings
        .contains(&("chat-rule-1-text".to_owned(), "fizzle".to_owned())));
    take(&mut h, &out);
    h.ui.windows.options_page.chat_rule = None;
    h.frame(&state);
    // A common rule, added as an ordinary one after it.
    let out = choose(&mut h, &state, "Common Rules", 4);
    assert!(out
        .settings
        .contains(&("chat-rule-2-text".to_owned(), "You evaded ".to_owned())));
    assert!(out
        .settings
        .contains(&("chat-rule-2-then".to_owned(), "hide".to_owned())));
    take(&mut h, &out);
    h.frame(&state);
    // A line tried against them.
    click(&mut h, &state, "Try");
    h.input.chars = "You evaded Tusker Guard!".chars().collect();
    h.frame(&state);
    h.frame(&state);
    assert_eq!(
        h.ui.windows.options_page.chat_rule_said,
        "Rule 2 matches this line and hides it."
    );
    // The up arrow says what it does under the pointer, and moves the chosen rule up.
    h.ui.windows.options_page.chat_rule = Some(2);
    h.frame(&state);
    let r = control(&h, "Move Rule Up");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    assert_eq!(
        h.ui.windows.tip().map(|t| t.0.as_str()),
        Some("Move this rule up")
    );
    let out = click(&mut h, &state, "Move Rule Up");
    assert!(out
        .settings
        .contains(&("chat-rule-order".to_owned(), "2,1".to_owned())));
    take(&mut h, &out);
    // A world that keeps rules off greys them.
    let mut state = with_chat_windows();
    state.world_policy = deny("chat_rules");
    let mut h = options_on("Chat", &state);
    click(&mut h, &state, "Chat Rules");
    assert!(h.ui.windows.options_page.control("Common Rules").is_none());
    assert!(h.ui.windows.options_page.control("Try").is_none());
}

#[test]
fn import_adds_a_picked_chat_file_with_its_tab_and_a_denying_world_offers_no_import() {
    use pyreal_horizon::ui::panels::file_exchange::{FileRequest, Subject};
    let state = with_chat_windows();
    let mut h = options_on("Chat", &state);
    h.ui.windows.exchange.can_browse = true;
    click(&mut h, &state, "Chat Rules");
    click(&mut h, &state, "Import Rules");
    assert_eq!(
        h.ui.windows.exchange.requests,
        [FileRequest::Import(Subject::Chat, &["json"])]
    );
    h.ui.windows.exchange.requests.clear();
    h.ui.windows.exchange.reply = Some((
        Subject::Chat,
        Ok(r##"{"version":2,"showTimestamps":true,"filters":[
            {"pattern":"you find","mode":"contains","action":"move","tab":"Loot","colorMode":"match","color":"#FF0000"},
            {"pattern":"evaded","action":"hide","when":"type:21"}]}"##
            .into()),
    ));
    let out = h.frame(&state);
    let has = |k: &str, v: &str| out.settings.contains(&(k.to_owned(), v.to_owned()));
    assert!(has("chat-rule-1-text", "you find"), "{:?}", out.settings);
    assert!(has("chat-rule-1-find", "contains"));
    assert!(has("chat-rule-2-types", "21"));
    assert!(has("chat-rule-2-in", "Combat"));
    assert!(out
        .settings
        .iter()
        .any(|(k, v)| k.starts_with("chat-tab-") && v == "Loot"));
    assert!(has("chat-timestamps", "minutes"));
    take(&mut h, &out);
    assert_eq!(h.ui.options.chat_rules.rules.len(), 2);
    // Export hands the host a settings file to save.
    click(&mut h, &state, "Export Rules");
    assert!(matches!(
        h.ui.windows.exchange.requests.first(),
        Some(FileRequest::Export { name, .. }) if name == "chat_settings.json"
    ));
    // A world that keeps rules off offers no import.
    let mut state = with_chat_windows();
    state.world_policy = deny("chat_rules");
    let mut h = options_on("Chat", &state);
    click(&mut h, &state, "Chat Rules");
    assert!(h.ui.windows.options_page.control("Import Rules").is_none());
}

/// The Interface tab's Color Scheme row offers Horizon and the four schemes after the original
/// game, and a choice is sent as the settings file's word; the interface opened with a scheme
/// draws its art and its text in it.
#[test]
fn the_colour_scheme_row_offers_each_scheme_and_a_choice_is_kept_by_its_word() {
    use pyreal_horizon::ui::scheme::ColourScheme;
    store::init();
    let state = in_world();
    for (n, scheme) in ColourScheme::ALL.into_iter().enumerate().skip(1) {
        let mut h = options_on("Interface", &state);
        scroll_to(&mut h, &state, "Color Scheme");
        let out = choose(&mut h, &state, "Color Scheme", n);
        assert_eq!(
            out.settings,
            [("colour-scheme".to_owned(), scheme.word().to_owned())],
            "{}",
            scheme.name()
        );
    }
    let leather = ColourScheme::ClassicLeather;
    let h = Harness::new(HorizonOptions {
        colour_scheme: leather,
        ..HorizonOptions::default()
    });
    assert_eq!(h.ui.art.scheme(), leather.scheme().as_ref());
    assert_eq!(
        h.ui.colours.text(),
        leather.scheme().map(|s| s.text).unwrap()
    );
    let h = Harness::new(HorizonOptions::default());
    assert!(h.ui.art.scheme().is_none(), "Horizon draws its art as made");
}

/// Force Daylight and House Restriction Effects are Graphics boxes for the character's own
/// options: each shows the value the server keeps and sends the change to it. House Restriction
/// Effects is ticked while its option, which turns the sparks off, is off.
#[test]
fn the_graphics_tab_s_daylight_and_house_boxes_set_the_character_s_options() {
    use pyreal_client_contract::options::sheet::{FORCE_DAYLIGHT_CAPTION, HOUSE_EFFECTS_CAPTION};
    use pyreal_client_contract::view::PlayerOption as P;
    store::init();
    let with = |day: bool, no_sparks: bool| GameState {
        options: vec![
            (P::PersistentAtDay, day),
            (P::DisableHouseRestrictionEffects, no_sparks),
        ],
        options_known: true,
        ..in_world()
    };
    for (day, no_sparks) in [(false, false), (true, true)] {
        let state = with(day, no_sparks);
        let mut h = options_on("Graphics", &state);
        scroll_to(&mut h, &state, FORCE_DAYLIGHT_CAPTION);
        let r = control(&h, FORCE_DAYLIGHT_CAPTION);
        let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
        assert_eq!(
            out.requests,
            [UiRequest::SetPlayerOption(P::PersistentAtDay, !day)]
        );
        scroll_to(&mut h, &state, HOUSE_EFFECTS_CAPTION);
        let r = control(&h, HOUSE_EFFECTS_CAPTION);
        let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
        assert_eq!(
            out.requests,
            [UiRequest::SetPlayerOption(
                P::DisableHouseRestrictionEffects,
                !no_sparks
            )]
        );
    }
}

/// The Interface tab's two confirmations send the character's options as they are clicked.
#[test]
fn the_interface_tab_s_confirmations_set_the_character_s_options() {
    use pyreal_client_contract::options::sheet::{CRAFT_CHANCE_CAPTION, RARE_GEMS_CAPTION};
    use pyreal_client_contract::view::PlayerOption as P;
    store::init();
    for on in [false, true] {
        let state = GameState {
            options: vec![
                (P::UseCraftSuccessDialog, on),
                (P::ConfirmVolatileRareUse, on),
            ],
            options_known: true,
            ..in_world()
        };
        let mut h = options_on("Interface", &state);
        for (caption, o) in [
            (CRAFT_CHANCE_CAPTION, P::UseCraftSuccessDialog),
            (RARE_GEMS_CAPTION, P::ConfirmVolatileRareUse),
        ] {
            scroll_to(&mut h, &state, caption);
            let r = control(&h, caption);
            let out = click_at(&mut h, &state, r.x + 10.0, r.y + r.h / 2.0);
            assert_eq!(
                out.requests,
                [UiRequest::SetPlayerOption(o, !on)],
                "{caption}"
            );
        }
    }
}

/// The Character tab has the game's salvage setting, which sends the character's option, and not
/// in a world that salvages one material at a time.
#[test]
fn the_character_tab_s_salvage_setting_sets_the_character_s_option() {
    use pyreal_client_contract::options::sheet;
    use pyreal_client_contract::view::PlayerOption as P;
    store::init();
    let row = sheet::row_of_option(P::SalvageMultiple).expect("the salvage row");
    let shown = |state: &GameState| {
        let mut h = options_on("Character", state);
        h.ui.windows.character_options = vec![(
            "Interface Behavior".to_owned(),
            vec![pyreal_horizon::ui::panels::CharacterOption {
                option: P::SalvageMultiple,
                label: row.caption.to_owned(),
                help: String::new(),
                needs: row.needs,
            }],
        )];
        h.frame(state);
        h
    };
    for on in [false, true] {
        let mut state = GameState {
            options: vec![(P::SalvageMultiple, on)],
            ..in_world()
        };
        let mut h = shown(&state);
        let r = control(&h, row.caption);
        let out = click_at(&mut h, &state, r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert_eq!(
            out.requests,
            [UiRequest::SetPlayerOption(P::SalvageMultiple, !on)]
        );
        state.era = Some(pyreal_primitives::EraFeatures {
            salvaging: false,
            ..pyreal_primitives::EraFeatures::ALL
        });
        let h = shown(&state);
        assert!(h.ui.windows.options_page.control(row.caption).is_none());
    }
}

/// A character whose world has the salvage setting off gets it turned on as it enters.
#[test]
fn entering_the_world_turns_the_salvage_setting_on() {
    use pyreal_client_contract::view::PlayerOption as P;
    let state = GameState {
        options_known: true,
        ..in_world()
    };
    let turn_on = UiRequest::SetPlayerOption(P::SalvageMultiple, true);
    let mut h = Harness::new(HorizonOptions::default());
    assert!(h.frame(&state).requests.contains(&turn_on));
    assert!(!h.frame(&state).requests.contains(&turn_on));
}

/// Allow Window Pop-Outs stands right under Color Scheme where the host offers windows of their
/// own, starts on only on Windows and is sent by its key; a host with none to give does not show it.
#[test]
fn allow_window_pop_outs_stands_under_the_colour_scheme_where_windows_can_pop_out() {
    store::init();
    let state = in_world();
    let mut h = Harness::new(Default::default());
    h.ui.popouts_offered = true;
    h.frame(&state);
    h.ui.windows.open(WindowId::Options, -1.0);
    h.frame(&state);
    click(&mut h, &state, "Interface");
    scroll_to(&mut h, &state, "Allow Window Pop-Outs");
    let scheme = control(&h, "Color Scheme");
    let row = control(&h, "Allow Window Pop-Outs");
    assert!(row.y > scheme.y, "under the colour scheme");
    assert!(
        row.y - scheme.y < scheme.h * 2.5,
        "right under it: {scheme:?} {row:?}"
    );
    assert_eq!(
        h.ui.windows.options_page.allow_popouts,
        cfg!(windows),
        "on by default on Windows only"
    );
    // The box stands at the control's left.
    let out = click_at(&mut h, &state, row.x + 10.0, row.y + row.h / 2.0);
    assert_eq!(
        out.settings,
        [("window-pop-outs".to_owned(), (!cfg!(windows)).to_string())]
    );

    let mut h = options_on("Interface", &state);
    scroll_to(&mut h, &state, "Color Scheme");
    assert!(
        h.ui.windows
            .options_page
            .control("Allow Window Pop-Outs")
            .is_none(),
        "a host with no windows to give"
    );
}
