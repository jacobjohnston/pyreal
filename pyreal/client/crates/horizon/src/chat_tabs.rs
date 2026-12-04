//! The log window's tabs and the windows that hold them, as this interface keeps them in its
//! settings file: any number of tabs, each with its name, the channels it shows, whether it counts
//! unread lines and the window it is in. Window 0 is the docked one, with the input line; the
//! others are for reading. The docked window always holds at least one tab.
//!
//! While automation runs the docked window also has an Automation tab ([`Tab::automation`]): the
//! automation log, not chat. It is never written to the settings file as a tab; only the window it
//! is in is kept, with that window's place, so it comes back there.
//!
//! None of this is the game's: the chat windows' filters the character keeps on the server are
//! read once, for a tab of the first five that has never had channels of its own
//! ([`Tab::channels`] `None`), and never written.

use std::collections::BTreeMap;

/// The longest name a tab keeps, in characters.
pub const NAME_MAX: usize = 32;

/// The five tabs a player starts with, the game's five chat windows' names.
pub const DEFAULT_NAMES: [&str; 5] = ["Main", "Combat", "Allegiance", "Fellowship", "Global"];

/// The Automation tab's name.
pub const AUTOMATION: &str = "Automation";

/// How opaque a log window's ground is until the player sets it, active or not.
pub const DEFAULT_OPACITY: f32 = 144.0 / 255.0;

/// One tab of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// Its number in the settings file, kept while it lives.
    pub id: u32,
    /// Its name as typed; an empty one shows as `Tab <id>`.
    pub name: String,
    /// The chat types it shows, a bit each; `None` until set, when one of the first five takes
    /// the character's kept filter once.
    pub channels: Option<u64>,
    /// It shows how many lines came since it was last shown.
    pub unread: bool,
    /// The window it is in: 0 the docked one.
    pub window: u32,
    /// The Automation tab: automation's log, never kept in the settings.
    pub automation: bool,
}

impl Tab {
    /// A tab numbered `id` with its starting settings, in the docked window.
    #[must_use]
    pub fn new(id: u32) -> Self {
        Self {
            id,
            name: String::new(),
            channels: None,
            unread: true,
            window: 0,
            automation: false,
        }
    }

    /// The name it shows: the one typed, else `Tab <id>` (one of the first five, its game
    /// window's).
    #[must_use]
    pub fn title(&self) -> String {
        if self.automation {
            return AUTOMATION.to_owned();
        }
        let typed = self.name.trim();
        if !typed.is_empty() {
            return typed.to_owned();
        }
        let first = usize::try_from(self.id)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| DEFAULT_NAMES.get(i));
        first.map_or_else(|| format!("Tab {}", self.id), |n| (*n).to_owned())
    }
}

/// Where a log window stands, how large it is, and its two opacities.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// Its top-left in layout units; for the docked window, how far it stands from its own place.
    pub at: Option<(f32, f32)>,
    /// Its size in layout units, its tabs included.
    pub size: Option<(f32, f32)>,
    /// Its ground's opacity: active (the pointer over it, or its line typed), then inactive.
    pub opacity: [f32; 2],
}

impl Default for Place {
    fn default() -> Self {
        Self {
            at: None,
            size: None,
            opacity: [DEFAULT_OPACITY; 2],
        }
    }
}

impl Place {
    /// Its opacity, active or not.
    #[must_use]
    pub fn opacity(&self, active: bool) -> f32 {
        self.opacity[usize::from(!active)]
    }
}

/// The log's tabs, in order, and the windows' places.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatTabs {
    pub tabs: Vec<Tab>,
    /// By window number; the docked window's is 0. A window holding no tab is not drawn.
    pub places: BTreeMap<u32, Place>,
    /// The window the Automation tab was last in, kept while it is out.
    pub automation_window: u32,
}

impl Default for ChatTabs {
    fn default() -> Self {
        Self {
            tabs: (1..=5)
                .zip(DEFAULT_NAMES)
                .map(|(id, name)| Tab {
                    name: name.to_owned(),
                    ..Tab::new(id)
                })
                .collect(),
            places: BTreeMap::from([(0, Place::default())]),
            automation_window: 0,
        }
    }
}

/// A window's name: the docked one is the main window, the others are numbered from 2.
#[must_use]
pub fn window_name(window: u32) -> String {
    if window == 0 {
        "Main Window".to_owned()
    } else {
        format!("Window {}", window + 1)
    }
}

impl ChatTabs {
    /// The tab numbered `id`.
    #[must_use]
    pub fn tab(&self, id: u32) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    fn tab_mut(&mut self, id: u32) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// The tabs window `window` holds, in order, by number.
    #[must_use]
    pub fn in_window(&self, window: u32) -> Vec<u32> {
        self.tabs
            .iter()
            .filter(|t| t.window == window)
            .map(|t| t.id)
            .collect()
    }

    /// The windows holding a tab, the docked one first.
    #[must_use]
    pub fn windows(&self) -> Vec<u32> {
        let mut out: Vec<u32> = self.tabs.iter().map(|t| t.window).collect();
        out.push(0);
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Window `window`'s place, its first one until it is moved, sized or its opacity set.
    #[must_use]
    pub fn place(&self, window: u32) -> Place {
        self.places.get(&window).copied().unwrap_or_default()
    }

    /// Window `window`'s place, to change.
    pub fn place_mut(&mut self, window: u32) -> &mut Place {
        self.places.entry(window).or_default()
    }

    /// Whether tab `id` may be taken out of its window or removed: not the docked window's only
    /// tab.
    #[must_use]
    pub fn can_leave(&self, id: u32) -> bool {
        self.tab(id)
            .is_some_and(|t| t.window != 0 || t.automation || self.docked_chat() > 1)
    }

    /// How many chat tabs, not the Automation tab, the docked window holds.
    fn docked_chat(&self) -> usize {
        self.tabs
            .iter()
            .filter(|t| t.window == 0 && !t.automation)
            .count()
    }

    /// The Automation tab, while it is in.
    #[must_use]
    pub fn automation(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.automation)
    }

    /// Put the Automation tab in, unless it is: as `was` stood (its number and window) when its
    /// number is free, else last in the docked window. Its number.
    pub fn add_automation(&mut self, was: Option<&Tab>) -> u32 {
        if let Some(t) = self.automation() {
            return t.id;
        }
        let id = was
            .map(|t| t.id)
            .filter(|id| *id > 0 && self.tab(*id).is_none())
            .unwrap_or_else(|| self.tabs.iter().map(|t| t.id).max().unwrap_or(0) + 1);
        self.tabs.push(Tab {
            name: AUTOMATION.to_owned(),
            channels: Some(0),
            window: was.map_or(self.automation_window, |t| t.window),
            automation: true,
            ..Tab::new(id)
        });
        self.automation_last();
        id
    }

    /// Take the Automation tab out.
    pub fn remove_automation(&mut self) {
        self.tabs.retain(|t| !t.automation);
        self.forget_empty();
    }

    /// The Automation tab last in the docked window's row while it is docked.
    pub fn automation_last(&mut self) {
        let Some(i) = self.tabs.iter().position(|t| t.automation && t.window == 0) else {
            return;
        };
        if self.tabs[i + 1..].iter().any(|t| t.window == 0) {
            let t = self.tabs.remove(i);
            self.tabs.push(t);
        }
    }

    /// The tabs as the settings keep them: without the Automation tab.
    #[must_use]
    pub fn without_automation(&self) -> Self {
        let mut out = self.clone();
        out.remove_automation();
        out
    }

    /// A new tab after tab `after` (at the end when there is none), in `window`, showing nothing
    /// until its channels are chosen: its number.
    pub fn add(&mut self, after: Option<u32>, window: u32) -> u32 {
        let id = self.tabs.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        let tab = Tab {
            name: format!(
                "Tab {}",
                self.tabs.iter().filter(|t| !t.automation).count() + 1
            ),
            channels: Some(0),
            window,
            ..Tab::new(id)
        };
        let at = after
            .and_then(|a| self.tabs.iter().position(|t| t.id == a))
            .map_or(self.tabs.len(), |i| i + 1);
        self.tabs.insert(at, tab);
        id
    }

    /// Remove tab `id`, unless it is the docked window's only tab.
    pub fn remove(&mut self, id: u32) -> bool {
        if !self.can_leave(id) {
            return false;
        }
        self.tabs.retain(|t| t.id != id);
        self.forget_empty();
        true
    }

    /// The smallest window number no tab is in, its place starting afresh.
    pub fn new_window(&mut self) -> u32 {
        let mut used = self.windows();
        used.push(self.automation_window);
        let w = (1..).find(|w| !used.contains(w)).unwrap_or(1);
        self.places.insert(w, Place::default());
        w
    }

    /// Put tab `id` in window `window`, after its tabs; a new window for `None`, the tab keeping
    /// its place in the list. The docked window's only tab stays. The window it went to.
    pub fn move_to(&mut self, id: u32, window: Option<u32>) -> Option<u32> {
        if !self.can_leave(id) && window != Some(0) {
            return None;
        }
        let window = window.unwrap_or_else(|| self.new_window());
        let i = self.tabs.iter().position(|t| t.id == id)?;
        let mut tab = self.tabs.remove(i);
        tab.window = window;
        // After the window's tabs; in a window of no tabs yet, where it was.
        let at = self
            .tabs
            .iter()
            .rposition(|t| t.window == window)
            .map_or(i, |i| i + 1);
        self.tabs.insert(at, tab);
        self.forget_empty();
        Some(window)
    }

    /// Put tab `id` just before tab `before`, in its window, or at the end of `window` when
    /// `before` is `None`.
    pub fn place_before(&mut self, id: u32, before: Option<u32>, window: u32) {
        if self.tab(id).is_some_and(|t| t.window != window) && !self.can_leave(id) {
            return;
        }
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let mut tab = self.tabs.remove(i);
        tab.window = window;
        let at = before
            .filter(|b| *b != id)
            .and_then(|b| self.tabs.iter().position(|t| t.id == b))
            .or_else(|| {
                self.tabs
                    .iter()
                    .rposition(|t| t.window == window)
                    .map(|i| i + 1)
            })
            .unwrap_or(self.tabs.len());
        self.tabs.insert(at, tab);
        self.forget_empty();
    }

    /// The places of windows no tab is in are let go, but the Automation tab's.
    fn forget_empty(&mut self) {
        if let Some(t) = self.automation() {
            self.automation_window = t.window;
        }
        let used = self.windows();
        let auto = self.automation_window;
        self.places.retain(|w, _| used.contains(w) || *w == auto);
    }

    /// Rename tab `id`, cut to [`NAME_MAX`] characters.
    pub fn rename(&mut self, id: u32, name: &str) {
        if let Some(t) = self.tab_mut(id) {
            t.name = name.chars().take(NAME_MAX).collect();
        }
    }

    /// Tab `id`'s channels set to `channels`.
    pub fn set_channels(&mut self, id: u32, channels: u64) {
        if let Some(t) = self.tab_mut(id) {
            t.channels = Some(channels);
        }
    }

    /// Whether tab `id` counts its unread lines.
    pub fn set_unread(&mut self, id: u32, on: bool) {
        if let Some(t) = self.tab_mut(id) {
            t.unread = on;
        }
    }

    /// Hold the rules: at least one tab, at least one of them docked, and every number once.
    pub fn fix(&mut self) {
        let mut seen = Vec::new();
        let mut next = self.tabs.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        for t in &mut self.tabs {
            if t.id == 0 || seen.contains(&t.id) {
                t.id = next;
                next += 1;
            }
            seen.push(t.id);
        }
        if !self.tabs.iter().any(|t| !t.automation) {
            self.tabs.insert(0, Tab::new(next));
        }
        if self.docked_chat() == 0 {
            if let Some(t) = self.tabs.iter_mut().find(|t| !t.automation) {
                t.window = 0;
            }
        }
        self.places.entry(0).or_default();
        self.forget_empty();
    }

    /// Every key and value, as the settings file writes them; the order first, so a settings
    /// change made of these lines replaces the tabs as a whole.
    #[must_use]
    pub fn entries(&self) -> Vec<(String, String)> {
        let kept = self.without_automation();
        let mut out = Vec::new();
        let order: Vec<String> = kept.tabs.iter().map(|t| t.id.to_string()).collect();
        out.push(("chat-tab-order".to_owned(), order.join(",")));
        for t in &kept.tabs {
            let key = format!("chat-tab-{}", t.id);
            out.push((key.clone(), t.title()));
            if let Some(c) = t.channels {
                out.push((format!("{key}-channels"), format!("{c:x}")));
            }
            out.push((format!("{key}-unread"), t.unread.to_string()));
            out.push((format!("{key}-window"), t.window.to_string()));
        }
        let auto = self
            .automation()
            .map_or(self.automation_window, |t| t.window);
        out.push(("chat-automation-window".to_owned(), auto.to_string()));
        let point = |v: Option<(f32, f32)>| v.map_or_else(String::new, |(x, y)| format!("{x},{y}"));
        let mut windows = kept.windows();
        if !windows.contains(&auto) {
            windows.push(auto);
        }
        for w in windows {
            let p = self.place(w);
            let at = place_key(w, "at");
            let size = place_key(w, "size");
            out.push((at, point(p.at)));
            out.push((size, point(p.size)));
            for active in [true, false] {
                out.push((opacity_key(w, active), p.opacity(active).to_string()));
            }
        }
        out
    }

    /// Set what the settings file's `key` names to `value`; `false` when the key is not one of
    /// these.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let value = value.trim();
        if key == "chat-tab-order" {
            let ids: Vec<u32> = value
                .split(',')
                .filter_map(|v| v.trim().parse().ok())
                .filter(|id| *id > 0)
                .collect();
            let mut tabs = Vec::new();
            for id in ids {
                if tabs.iter().any(|t: &Tab| t.id == id) {
                    continue;
                }
                tabs.push(self.tab(id).cloned().unwrap_or_else(|| Tab::new(id)));
            }
            // The Automation tab is not the settings', and stays.
            let auto = self
                .automation()
                .filter(|a| !tabs.iter().any(|t| t.id == a.id));
            tabs.extend(auto.cloned());
            self.tabs = tabs;
            return true;
        }
        if key == "chat-automation-window" {
            self.automation_window = value.parse().unwrap_or(0);
            return true;
        }
        if let Some((w, what)) = place_of(key) {
            let p = self.place_mut(w);
            match what {
                "at" => p.at = crate::options::parse_point(value),
                "size" => p.size = crate::options::parse_point(value),
                active => {
                    if let Ok(v) = value.parse::<f32>() {
                        if v.is_finite() {
                            p.opacity[usize::from(active != "opacity-active")] = v.clamp(0.0, 1.0);
                        }
                    }
                }
            }
            return true;
        }
        let Some(rest) = key.strip_prefix("chat-tab-") else {
            return false;
        };
        let (id, what) = rest.split_once('-').unwrap_or((rest, ""));
        let Ok(id) = id.parse::<u32>() else {
            return false;
        };
        if id == 0 {
            return false;
        }
        // An older file's places for a tab popped out, and the docked window's by the main tab.
        match what {
            "at" | "size" if id == 1 => {
                let p = self.place_mut(0);
                let v = crate::options::parse_point(value);
                if what == "at" {
                    p.at = v;
                } else {
                    p.size = v;
                }
                return true;
            }
            "at" | "size" | "opacity-active" | "opacity-inactive" => return true,
            "" | "channels" | "unread" | "window" => {}
            _ => return false,
        }
        if self.tab(id).is_none() {
            self.tabs.push(Tab::new(id));
        }
        let Some(t) = self.tab_mut(id) else {
            return false;
        };
        match what {
            "" => t.name = value.chars().take(NAME_MAX).collect(),
            "channels" => t.channels = u64::from_str_radix(value, 16).ok(),
            "unread" => t.unread = crate::options::parse_switch(value),
            _ => t.window = value.parse().unwrap_or(0),
        }
        true
    }
}

/// The settings file's key for window `window`'s `what` (`at` or `size`).
#[must_use]
pub fn place_key(window: u32, what: &str) -> String {
    if window == 0 {
        format!("chat-dock-{what}")
    } else {
        format!("chat-window-{window}-{what}")
    }
}

/// The settings file's key for window `window`'s opacity, active or not.
#[must_use]
pub fn opacity_key(window: u32, active: bool) -> String {
    let which = if active { "active" } else { "inactive" };
    if window == 0 {
        format!("chat-opacity-{which}")
    } else {
        format!("chat-window-{window}-opacity-{which}")
    }
}

/// The window and what of it a place or opacity key names: `at`, `size`, `opacity-active` or
/// `opacity-inactive`.
fn place_of(key: &str) -> Option<(u32, &str)> {
    if let Some(which) = key.strip_prefix("chat-opacity-") {
        return matches!(which, "active" | "inactive").then(|| {
            (
                0,
                if which == "active" {
                    "opacity-active"
                } else {
                    "opacity-inactive"
                },
            )
        });
    }
    if let Some(what) = key.strip_prefix("chat-dock-") {
        return matches!(what, "at" | "size").then_some((0, what));
    }
    let rest = key.strip_prefix("chat-window-")?;
    let (w, what) = rest.split_once('-')?;
    let w = w.parse::<u32>().ok().filter(|w| *w > 0)?;
    matches!(what, "at" | "size" | "opacity-active" | "opacity-inactive").then_some((w, what))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(entries: &[(String, String)]) -> ChatTabs {
        let mut t = ChatTabs::default();
        for (k, v) in entries {
            assert!(t.set(k, v), "{k} is a chat key");
        }
        t.fix();
        t
    }

    #[test]
    fn a_player_starts_with_the_game_s_five_tabs_docked_and_their_channels_unset() {
        let t = ChatTabs::default();
        let names: Vec<String> = t.tabs.iter().map(Tab::title).collect();
        assert_eq!(names, DEFAULT_NAMES);
        assert!(t.tabs.iter().all(|t| t.window == 0 && t.channels.is_none()));
    }

    #[test]
    fn tabs_added_moved_and_removed_read_back_from_their_settings() {
        let mut t = ChatTabs::default();
        let loot = t.add(Some(2), 0);
        t.rename(loot, "Loot");
        t.set_channels(loot, 0x40);
        let w = t.move_to(loot, None).expect("a new window");
        assert_eq!(w, 1);
        t.move_to(2, Some(w));
        assert!(t.remove(4));
        t.place_mut(w).at = Some((300.0, 120.0));
        let back = read(&t.entries());
        assert_eq!(back, t);
        assert_eq!(back.in_window(1), [loot, 2]);
        assert_eq!(back.tab(loot).map(Tab::title).as_deref(), Some("Loot"));
        assert_eq!(back.tab(loot).and_then(|t| t.channels), Some(0x40));
    }

    #[test]
    fn the_docked_window_always_keeps_a_tab() {
        let mut t = ChatTabs::default();
        for id in 2..=5 {
            assert!(t.remove(id));
        }
        assert!(!t.remove(1), "the last tab stays");
        assert_eq!(t.move_to(1, None), None, "and stays docked");
        let added = t.add(None, 0);
        let w = t.move_to(added, None).expect("a window");
        t.tabs.retain(|t| t.window != 0);
        t.fix();
        assert_eq!(
            t.in_window(0).len(),
            1,
            "a tab comes back to the docked window"
        );
        assert!(w > 0);
        let mut none = ChatTabs {
            tabs: Vec::new(),
            ..ChatTabs::default()
        };
        none.fix();
        assert_eq!(none.tabs.len(), 1);
    }

    #[test]
    fn a_window_whose_last_tab_leaves_is_let_go_and_its_number_is_used_again() {
        let mut t = ChatTabs::default();
        let a = t.move_to(2, None).expect("a window");
        t.place_mut(a).at = Some((1.0, 2.0));
        t.move_to(2, Some(0));
        assert_eq!(t.windows(), [0]);
        assert!(!t.places.contains_key(&a));
        assert_eq!(t.move_to(3, None), Some(a));
        assert_eq!(t.place(a).at, None, "a new window starts in its own place");
    }

    #[test]
    fn an_older_file_s_tab_names_and_docked_place_carry_over() {
        let old = [
            ("chat-tab-1", "Main"),
            ("chat-tab-2", "Fights"),
            ("chat-tab-1-at", "0,-40"),
            ("chat-tab-1-size", "500,260"),
            ("chat-tab-2-at", "900,100"),
            ("chat-tab-3-unread", "false"),
            ("chat-tab-3-opacity-active", "0.2"),
            ("chat-opacity-inactive", "0.25"),
        ];
        let mut t = ChatTabs::default();
        for (k, v) in old {
            assert!(t.set(k, v), "{k}");
        }
        t.fix();
        assert_eq!(t.tabs.len(), 5);
        assert_eq!(t.tabs[1].title(), "Fights");
        assert!(!t.tabs[2].unread);
        assert!(t.tabs.iter().all(|t| t.window == 0 && t.channels.is_none()));
        let dock = t.place(0);
        assert_eq!(dock.at, Some((0.0, -40.0)));
        assert_eq!(dock.size, Some((500.0, 260.0)));
        assert!((dock.opacity(false) - 0.25).abs() < 1e-6);
        assert!(!t.set("chat-input", "modern"));
    }

    #[test]
    fn a_new_tab_shows_nothing_and_is_named_by_its_place() {
        let mut t = ChatTabs::default();
        let id = t.add(None, 0);
        assert_eq!(t.tab(id).map(Tab::title).as_deref(), Some("Tab 6"));
        assert_eq!(t.tab(id).and_then(|t| t.channels), Some(0));
        assert_eq!(id, 6);
    }

    #[test]
    fn the_automation_tab_comes_last_in_the_docked_row_and_is_never_kept() {
        let mut t = ChatTabs::default();
        let kept = t.entries();
        let id = t.add_automation(None);
        assert_eq!(t.add_automation(None), id, "only one");
        assert_eq!(t.in_window(0).last(), Some(&id));
        assert_eq!(t.tab(id).map(Tab::title).as_deref(), Some(AUTOMATION));
        // A tab added after it goes before it.
        let new = t.add(Some(id), 0);
        assert_eq!(t.tab(new).map(Tab::title).as_deref(), Some("Tab 6"));
        t.automation_last();
        assert_eq!(t.in_window(0).last(), Some(&id));
        t.remove(new);
        assert_eq!(t.entries(), kept, "the settings never see it");
        // A settings change of the order keeps it.
        let order = kept.iter().find(|(k, _)| k == "chat-tab-order").unwrap();
        t.set(&order.0, &order.1);
        assert!(t.automation().is_some());
        t.remove_automation();
        assert!(t.automation().is_none());
        assert_eq!(t, ChatTabs::default());
    }

    #[test]
    fn the_automation_tab_s_window_and_its_place_are_kept_while_it_is_out_and_after_a_restart() {
        let mut t = ChatTabs::default();
        let id = t.add_automation(None);
        let w = t.move_to(id, None).expect("a window of its own");
        t.place_mut(w).at = Some((300.0, 120.0));
        t.place_mut(w).size = Some((420.0, 260.0));
        let entries = t.entries();
        assert!(entries.contains(&("chat-automation-window".to_owned(), w.to_string())));
        assert!(!entries
            .iter()
            .any(|(k, v)| k == "chat-tab-order" && v.split(',').any(|n| n == id.to_string())));
        // The settings' copy never holds the tab, and keeps the window's place all the same.
        let mut kept = read(&entries);
        assert!(kept.automation().is_none());
        kept.set(&place_key(w, "at"), "310,130");
        kept.fix();
        assert_eq!(kept.place(w).at, Some((310.0, 130.0)));
        assert_eq!(kept.place(w).size, Some((420.0, 260.0)));
        // A new chat window takes another number, and the tab comes back to its own.
        let other = kept.add(None, 0);
        assert_ne!(kept.move_to(other, None), Some(w));
        let back = kept.add_automation(None);
        assert_eq!(kept.tab(back).map(|t| t.window), Some(w));
        // Docked again, the docked window is kept and the window's place let go.
        kept.move_to(back, Some(0));
        let again = read(&kept.entries());
        assert_eq!(again.automation_window, 0);
        assert!(!again.places.contains_key(&w));
    }

    #[test]
    fn the_automation_tab_leaves_freely_and_never_counts_as_the_docked_window_s_tab() {
        let mut t = ChatTabs {
            tabs: vec![Tab {
                name: "Main".into(),
                ..Tab::new(1)
            }],
            ..ChatTabs::default()
        };
        let id = t.add_automation(None);
        assert!(!t.can_leave(1), "Main is the only chat tab docked");
        assert!(t.can_leave(id));
        let w = t.move_to(id, None).expect("a window of its own");
        assert_eq!(t.tab(id).map(|t| t.window), Some(w));
        // Its window is kept, the tab never.
        let entries = t.entries();
        assert!(entries.iter().any(|(k, _)| *k == place_key(w, "at")));
        assert!(entries
            .iter()
            .all(|(k, _)| !k.starts_with(&format!("chat-tab-{id}"))));
        // Put back where it stood, in its own window.
        let was = t.automation().cloned();
        t.remove_automation();
        assert_eq!(t.add_automation(was.as_ref()), id);
        assert_eq!(t.tab(id).map(|t| t.window), Some(w));
        // With only the Automation tab docked, a chat tab goes back to the docked window.
        let mut odd = t.clone();
        odd.tabs[0].window = 3;
        odd.tabs[1].window = 0;
        odd.fix();
        assert_eq!(odd.tab(1).map(|t| t.window), Some(0));
    }
}
