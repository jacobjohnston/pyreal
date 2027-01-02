//! RynthSuite's Global Inventory (the RynthInventory plugin): every character's items, carried,
//! worn and in the storage it opened, in one search. Each character is recorded while it plays
//! ([`scan`]) to a file of its own beside its other files ([`store`]); the window merges the
//! files ([`index`]) and searches them as the inventory's own search does, with rating words
//! ([`rating`]). `/ra ginv` opens it; `/ra ginv <words>` searches; `scan`, `keep`, `reload` and
//! `status` as RynthInventory's `/ginv` has them.

pub mod index;
pub mod rating;
pub mod record;
pub mod scan;
pub mod store;

use std::path::{Path, PathBuf};

use pyreal_client_contract::UiRequest;
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use self::index::{Found, Index, Query, Sort};
use self::record::{Category, Place, Snapshot};
use super::{rynth_settings, WindowId, Windows};
use crate::art::AcArt as _;
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The search box's keyboard id.
pub const SEARCH_FIELD: u32 = 0x0C4B_1000;
/// How often the files are looked at for changes while the window is open, in seconds.
const RELOAD_EVERY: f64 = 5.0;
/// The window's two tabs.
const TABS: [&str; 2] = ["Search", "Characters"];
/// The most servers given a button of their own.
const SERVER_KEYS: usize = 4;

/// A `/ra ginv` typed in the chat box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Window,
    Search(String),
    Scan,
    Keep,
    Reload,
    Status,
    Help,
}

impl Asked {
    /// RynthInventory's `/ginv` words: anything that isn't a verb is a search.
    #[must_use]
    pub fn parse(words: &str) -> Self {
        let w = words.trim();
        match w.to_lowercase().as_str() {
            "" => Self::Window,
            "scan" | "rescan" => Self::Scan,
            "keep" => Self::Keep,
            "reload" => Self::Reload,
            "status" => Self::Status,
            "help" | "?" => Self::Help,
            _ => Self::Search(w.to_owned()),
        }
    }
}

/// `/ra ginv`'s usage.
pub const USAGE: &str = "Enter /ra ginv to open Global Inventory. Add search terms or ratings such as cd3 to filter results.\n/ra ginv scan records the current character.\n/ra ginv keep tracks the open container as storage.\n/ra ginv reload reloads inventory files.\n/ra ginv status displays the recorded inventory details.";

/// The dropdown open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    Character,
    Category,
    Sort,
}

/// Global Inventory's state: the recorder and the window.
#[derive(Debug, Default)]
pub struct GlobalInventory {
    dir: Option<PathBuf>,
    settings: store::Settings,
    /// The character recorded: its address and name.
    who: Option<String>,
    schedule: scan::Schedule,
    /// This character's latest record.
    pub live: Option<Snapshot>,
    path: Option<PathBuf>,
    pub last_saved: Option<u64>,
    pub save_error: String,
    /// The storage container open and being recorded, and when it is next recorded.
    pub open_storage: Option<(u32, String)>,
    next_storage: f64,
    /// The container last opened, for `/ra ginv keep`.
    last_opened: Option<(u32, String)>,
    /// The merged view, rebuilt when a file or the live record changes.
    pub index: Option<Index>,
    files_seen: Vec<(PathBuf, std::time::SystemTime)>,
    next_reload: f64,
    stale_index: bool,
    pub broken: usize,
    found: Option<(Query, Found)>,
    // The window.
    tab: usize,
    pub search: String,
    server: Option<String>,
    character: Option<String>,
    category: Option<Category>,
    menu: Option<(Menu, Rect)>,
    scroll: f32,
    selected: Option<usize>,
    forget: Option<String>,
    message: String,
    /// What the window drew this frame, for tests: its controls and its lines.
    pub controls: Vec<(String, Rect)>,
    pub texts: Vec<String>,
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl GlobalInventory {
    /// The search, typed or asked for.
    pub fn set_search(&mut self, text: &str) {
        text.clone_into(&mut self.search);
        self.tab = 0;
        self.selected = None;
        self.scroll = 0.0;
    }

    /// The folder the files are in.
    #[must_use]
    pub fn folder(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// One frame: record the character in the world in `dir` at `time` (seconds), and keep the
    /// merged view fresh while the window is `open`. Nothing is recorded while RynthSuite is off
    /// (`on` false).
    pub fn follow(
        &mut self,
        state: &GameState,
        dir: Option<&Path>,
        time: f64,
        open: bool,
        on: bool,
    ) {
        let wall = if state.wall > 0 {
            state.wall
        } else {
            now_unix()
        };
        if self.dir.as_deref() != dir {
            self.dir = dir.map(Path::to_path_buf);
            self.settings = dir.map(store::Settings::load).unwrap_or_default();
            self.stale_index = true;
            self.files_seen.clear();
        }
        if on && state.in_world && !state.name.is_empty() {
            self.record(state, time, wall);
        } else if self.who.is_some() {
            self.flush(wall);
            self.who = None;
            self.live = None;
            self.open_storage = None;
            self.stale_index = true;
        }
        if open {
            self.refresh(state, time);
        }
    }

    fn record(&mut self, state: &GameState, time: f64, wall: u64) {
        let who = format!("{}|{}", state.address, state.name);
        if self.who.as_deref() != Some(who.as_str()) {
            self.flush(wall);
            self.who = Some(who);
            self.schedule = scan::Schedule::login(time);
            self.path = self
                .dir
                .as_ref()
                .map(|d| d.join(store::file_name(&state.address, &state.name)));
            // What was kept: its storage is carried over, and an unchanged record not written.
            let kept = self.path.as_deref().and_then(|p| store::load(p).ok());
            if let Some(k) = &kept {
                self.schedule.known_saved(k.content_hash());
            }
            self.live = kept;
            self.open_storage = None;
            self.last_opened = None;
            self.stale_index = true;
        }
        // The container open now.
        let opened = state
            .loot
            .as_ref()
            .filter(|_| !state.loot_on_behalf)
            .map(|(id, name, _)| (id.0, name.clone()));
        if opened.as_ref().map(|o| o.0) != self.open_storage.as_ref().map(|o| o.0) {
            if let Some((id, name)) = opened.clone() {
                self.last_opened = Some((id, name.clone()));
                let kept = self
                    .settings
                    .kept
                    .contains(&store::Settings::keep_key(&self.server_name(state), id));
                match scan::is_storage(&name, &self.settings.words(), kept) {
                    Ok(why) => {
                        tracing::info!("Global Inventory: recording {name} ({id:08X}): {why}");
                        self.open_storage = Some((id, name));
                        self.next_storage = time + 0.7;
                    }
                    Err(_) => self.open_storage = None,
                }
            } else {
                self.open_storage = None;
            }
        }
        if self.schedule.should_poll(time) {
            self.schedule.polled(time, scan::fingerprint(state));
        }
        if self.schedule.should_record(time) {
            let storage = self
                .live
                .as_ref()
                .map(|s| s.storage.clone())
                .unwrap_or_default();
            let snap = scan::snapshot(state, wall, storage);
            self.schedule
                .recorded(time, snap.content_hash(), scan::fingerprint(state));
            self.live = Some(snap);
            self.stale_index = true;
        }
        if self.open_storage.is_some() && time >= self.next_storage {
            self.next_storage = time + scan::STORAGE_EVERY;
            if let (Some(st), Some(live)) = (scan::storage(state, wall), self.live.as_mut()) {
                // Nothing in it yet may be its contents still coming.
                if !st.items.is_empty() {
                    let mut storage = live.storage.clone();
                    match storage.iter_mut().find(|s| s.id == st.id) {
                        Some(s) => *s = st,
                        None => storage.push(st),
                    }
                    live.storage = storage;
                    let hash = live.content_hash();
                    self.schedule.changed(time, hash);
                    self.stale_index = true;
                }
            }
        }
        if self.schedule.should_write(time) {
            self.write(time, wall);
        }
    }

    fn server_name(&self, state: &GameState) -> String {
        self.live.as_ref().map_or_else(
            || state.world.clone().unwrap_or_else(|| state.address.clone()),
            |s| s.server.clone(),
        )
    }

    fn write(&mut self, time: f64, wall: u64) {
        let (Some(path), Some(live)) = (&self.path, &self.live) else {
            return;
        };
        match store::save(path, live) {
            Ok(()) => {
                self.schedule.written(live.content_hash());
                self.last_saved = Some(wall);
                self.save_error.clear();
            }
            Err(e) => {
                tracing::warn!("Global Inventory could not save {}: {e}", path.display());
                self.save_error = e;
                self.schedule.write_failed(time);
            }
        }
    }

    /// Write what isn't written yet, at logout.
    fn flush(&mut self, wall: u64) {
        if self.schedule.dirty() {
            self.write(f64::INFINITY, wall);
        }
    }

    /// Read the files again where they changed, and rebuild the merged view.
    fn refresh(&mut self, state: &GameState, time: f64) {
        if time >= self.next_reload {
            self.next_reload = time + RELOAD_EVERY;
            let seen = self.dir.as_deref().map(store::list).unwrap_or_default();
            if seen != self.files_seen {
                self.files_seen = seen;
                self.stale_index = true;
            }
        }
        if !self.stale_index && self.index.is_some() {
            return;
        }
        self.stale_index = false;
        let (files, broken) = self.dir.as_deref().map(store::load_all).unwrap_or_default();
        self.broken = broken;
        let own = self.path.as_ref().map(|p| p.display().to_string());
        // This client's own file is its live record.
        let files = files
            .into_iter()
            .filter(|(f, _)| self.live.is_none() || own.as_ref() != Some(f))
            .collect();
        let here = state.world.clone().unwrap_or_default();
        self.index = Some(Index::build(files, self.live.as_ref(), &here));
        self.found = None;
    }

    /// What `/ra ginv` was typed with: the window opened on a search, or a line for the chat.
    pub fn asked(&mut self, asked: &Asked, state: &GameState, time: f64) -> (bool, Option<String>) {
        match asked {
            Asked::Window => (true, None),
            Asked::Search(t) => {
                self.set_search(t);
                (true, Some(format!("Searching Global Inventory for {t}.")))
            }
            Asked::Scan if state.in_world => {
                self.schedule.want_full();
                self.next_reload = 0.0;
                (
                    false,
                    Some("Recording the current character's inventory.".into()),
                )
            }
            Asked::Scan => (false, Some("Log in to record a character.".into())),
            Asked::Keep => (false, Some(self.keep(state, time))),
            Asked::Reload => {
                self.stale_index = true;
                self.files_seen.clear();
                (false, Some("Reloading Global Inventory files.".into()))
            }
            Asked::Status => (false, Some(self.status_line())),
            Asked::Help => (false, Some(USAGE.into())),
        }
    }

    fn keep(&mut self, state: &GameState, time: f64) -> String {
        let Some((id, name)) = self.last_opened.clone().filter(|_| state.loot.is_some()) else {
            return "Open a container before entering /ra ginv keep.".into();
        };
        if let Err(why) = scan::is_storage(&name, &[], true) {
            return format!("{name} cannot be tracked as storage because {why}.");
        }
        let key = store::Settings::keep_key(&self.server_name(state), id);
        if !self.settings.kept.contains(&key) {
            self.settings.kept.push(key);
            if let Some(d) = &self.dir {
                self.settings.save(d);
            }
        }
        self.open_storage = Some((id, name.clone()));
        self.next_storage = time;
        format!("Global Inventory now tracks {name} as storage.")
    }

    /// `/ra ginv status`.
    #[must_use]
    pub fn status_line(&self) -> String {
        let Some(live) = &self.live else {
            return "No characters recorded.".into();
        };
        let saved = self.last_saved.map_or_else(
            || "not saved yet".to_owned(),
            |t| format!("saved {}", index::age(t, now_unix())),
        );
        let n = |count: usize, one: &str, many: &str| {
            format!("{count} {}", if count == 1 { one } else { many })
        };
        format!(
            "{} on {}: {} and {} recorded, {saved}.",
            live.character,
            live.server,
            n(live.items.len(), "item", "items"),
            n(
                live.storage.len(),
                "storage container",
                "storage containers"
            )
        )
    }

    fn query(&self) -> Query {
        Query {
            text: self.search.clone(),
            server: self.server.clone(),
            character: self.character.clone(),
            category: self.category,
            storage: self.settings.storage,
            equipped: self.settings.equipped,
            wide: self.settings.wide,
            sort: Sort::ALL
                .get(self.settings.sort)
                .copied()
                .unwrap_or_default(),
            descending: self.settings.descending,
        }
    }

    /// The window's settings, as they stand.
    pub(super) const fn settings(&self) -> &store::Settings {
        &self.settings
    }

    /// Changes the settings with `f` and saves them.
    pub(super) fn change(&mut self, f: impl FnOnce(&mut store::Settings)) {
        f(&mut self.settings);
        self.save_settings();
    }

    fn save_settings(&mut self) {
        if let Some(d) = self.dir.clone() {
            self.settings.save(&d);
        }
        self.found = None;
    }
}

impl Windows {
    /// The window's body, in RynthSuite's look.
    pub(super) fn global_inventory_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        let mut focus = self.typing_field;
        let now = if state.wall > 0 {
            state.wall
        } else {
            now_unix()
        };
        let settings = self.global_inventory.body(&mut ui, panel, &mut focus, now);
        self.typing_field = focus;
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        self.global_inventory.controls = controls;
        self.global_inventory.texts = texts;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
        if settings {
            self.open_rynth_settings(rynth_settings::RECORDS_TAB, ctx.time);
        }
    }

    /// `/ra ginv` typed: carried out, and its line said.
    pub fn global_inventory_asked(
        &mut self,
        words: &str,
        state: &GameState,
        time: f64,
    ) -> Option<UiRequest> {
        let (open, said) = self
            .global_inventory
            .asked(&Asked::parse(words), state, time);
        if open {
            if matches!(Asked::parse(words), Asked::Window)
                && self.is_open(WindowId::GlobalInventory)
            {
                self.close(WindowId::GlobalInventory);
            } else {
                self.open(WindowId::GlobalInventory, time);
            }
        }
        said.map(|text| UiRequest::DisplayChatText {
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
            channel: pyreal_client_model::chat::text_type::DEFAULT,
            text,
        })
    }
}

impl GlobalInventory {
    fn status(&self, state_name: Option<&str>) -> String {
        if let Some((_, name)) = &self.open_storage {
            return format!("Recording {name}.");
        }
        match (&self.live, state_name) {
            (_, None) => "No character logged in.".into(),
            (None, Some(n)) => format!("Recording {n}."),
            (Some(_), _) if !self.save_error.is_empty() => {
                format!("Inventory could not be saved ({})", self.save_error)
            }
            (Some(l), _) => match self.last_saved {
                Some(t) => format!(
                    "Recorded {}. Saved {}.",
                    l.character,
                    index::age(t, now_unix())
                ),
                None => format!("Recorded {}.", l.character),
            },
        }
    }

    /// The window's contents; whether the gear was pressed.
    #[allow(clippy::too_many_lines)]
    fn body(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect, focus: &mut u32, now: u64) -> bool {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let who = self
            .who
            .as_ref()
            .and_then(|w| w.split_once('|'))
            .map(|(_, n)| n.to_owned());
        let status = self.status(who.as_deref());
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        ui.text(dim, panel.x, panel.y, ui.px(flat::ROW_H), &status);
        let tabs_r = Rect::new(
            panel.x,
            panel.y + ui.px(flat::ROW_H) + ui.px(2.0),
            panel.w - ctl - gap,
            ctl,
        );
        let gear = Rect::new(panel.right() - ctl, tabs_r.y, ctl, ctl);
        let settings = rynth_settings::gear(ui, gear);
        let chars = self.index.as_ref().map_or(0, |i| i.characters.len());
        let chars_label = format!("Characters ({chars})");
        if let Some(chosen) = flat::tabs(
            ui,
            "tab",
            tabs_r,
            &[TABS[0], &chars_label],
            Some(self.tab),
            None,
        ) {
            self.tab = chosen;
            self.menu = None;
        }
        let area = Rect::new(
            panel.x,
            tabs_r.bottom() + gap,
            panel.w,
            panel.bottom() - tabs_r.bottom() - gap,
        );
        let Some(index) = self.index.take() else {
            ui.text(
                dim,
                area.x,
                area.y,
                ui.px(flat::ROW_H),
                "Loading inventory files.",
            );
            return settings;
        };
        if self.tab == 0 {
            self.search_tab(ui, area, &index, focus, now);
        } else {
            self.characters_tab(ui, area, &index, now);
        }
        self.index = Some(index);
        settings
    }

    #[allow(clippy::too_many_lines)]
    fn search_tab(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        area: Rect,
        index: &Index,
        focus: &mut u32,
        now: u64,
    ) {
        let t = ui.t;
        let (gap, ctl, row_h) = (ui.px(6.0), ui.px(flat::CONTROL_H), ui.px(24.0));
        let mut y = area.y;
        // The search box.
        let before = self.search.clone();
        flat::entry(
            ui,
            "search",
            Rect::new(area.x, y, area.w, ctl),
            &mut self.search,
            focus,
            SEARCH_FIELD,
            flat::Entry {
                max: 128,
                ..flat::Entry::filter("Search items across all characters")
            },
        );
        if ui.ctx.over_quiet(&Rect::new(area.x, y, area.w, ctl)) {
            let mut lines = vec![
                "Match the start of each word in an item name or enter a category such as armor or salvage. Use quotation marks to search for a phrase.",
            ];
            lines.extend(rating::HELP);
            ui.tip("Search", &lines);
        }
        if self.search != before {
            self.selected = None;
            self.scroll = 0.0;
        }
        y += ctl + gap;
        // The servers.
        let mut labels: Vec<String> = vec!["All servers".into()];
        let servers: Vec<&String> = index.servers.iter().take(SERVER_KEYS).collect();
        labels.extend(servers.iter().map(|s| (*s).clone()));
        let chosen = match &self.server {
            None => 0,
            Some(k) => servers
                .iter()
                .position(|s| record::server_key(s) == *k)
                .map_or(0, |i| i + 1),
        };
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        if let Some(i) = flat::segments(
            ui,
            "server",
            Rect::new(area.x, y, area.w, ctl),
            &refs,
            Some(chosen),
            None,
        ) {
            self.server = (i > 0).then(|| record::server_key(servers[i - 1]));
            self.character = None;
            self.selected = None;
        }
        y += ctl + gap;
        // The switches.
        let quarter = (area.w - 3.0 * gap) / 4.0;
        let checks = [
            (
                "storage",
                "Storage",
                self.settings.storage,
                "Storage\nInclude items in storage containers your characters have opened.",
            ),
            (
                "equipped",
                "Equipped",
                self.settings.equipped,
                "Equipped\nInclude worn and wielded items.",
            ),
            (
                "wide",
                "Materials and Spells",
                self.settings.wide,
                "Materials and Spells\nInclude materials and spells in the search, such as Legendary Strength.",
            ),
            (
                "group",
                "Group by name",
                self.settings.group,
                "Group by Name\nShow one row per item name with the total quantity and the characters who own it.",
            ),
        ];
        let mut i = 0.0;
        for (name, label, on, tip) in checks {
            let r = Rect::new(area.x + i * (quarter + gap), y, quarter, ctl);
            i += 1.0;
            if let Some(v) = flat::check(ui, name, r, label, on, Look::Plain) {
                match name {
                    "storage" => self.settings.storage = v,
                    "equipped" => self.settings.equipped = v,
                    "wide" => self.settings.wide = v,
                    _ => self.settings.group = v,
                }
                self.selected = None;
                self.save_settings();
            }
            if ui.ctx.over_quiet(&r) {
                ui.tip_text(tip);
            }
        }
        y += ctl + gap;
        // The character, the category and the sort.
        let third = (area.w - 3.0 * gap - quarter) / 3.0;
        let char_names: Vec<(String, String)> = index
            .characters
            .iter()
            .filter(|c| {
                self.server
                    .as_ref()
                    .is_none_or(|k| *k == record::server_key(&c.snapshot.server))
            })
            .map(|c| (c.key(), c.snapshot.character.clone()))
            .collect();
        let char_shown = self
            .character
            .as_ref()
            .and_then(|k| char_names.iter().find(|(ck, _)| ck == k))
            .map_or("All characters", |(_, n)| n.as_str())
            .to_owned();
        let cat_shown = self.category.map_or("All categories", Category::label);
        let sort = Sort::ALL
            .get(self.settings.sort)
            .copied()
            .unwrap_or_default();
        let drops = [
            (Menu::Character, "character", char_shown.as_str()),
            (Menu::Category, "category", cat_shown),
            (Menu::Sort, "sort", sort.label()),
        ];
        for (n, (m, name, value)) in drops.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: three boxes.
            let r = Rect::new(area.x + n as f32 * (third + gap), y, third, ctl);
            let lit = self.menu.is_some_and(|(open, _)| open == m);
            if flat::dropdown(
                ui,
                name,
                r,
                value,
                if lit { Look::Lit } else { Look::Plain },
            ) {
                self.menu = if lit { None } else { Some((m, r)) };
            }
        }
        let desc_r = Rect::new(area.right() - quarter, y, quarter, ctl);
        if let Some(v) = flat::check(
            ui,
            "descending",
            desc_r,
            "Descending",
            self.settings.descending,
            Look::Plain,
        ) {
            self.settings.descending = v;
            self.save_settings();
        }
        y += ctl + gap;
        // The search's answer, kept until the search or the files change.
        let q = self.query();
        if self.found.as_ref().is_none_or(|(had, _)| *had != q) {
            self.found = Some((q.clone(), index.query(&q)));
        }
        let found = self
            .found
            .as_ref()
            .map(|(_, f)| f.clone())
            .unwrap_or_default();
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let gold = ui.style(Face::NarrowBold11, t.accent, 0.0);
        let line_h = ui.px(flat::ROW_H);
        if !self.search.trim().is_empty() {
            for total in found.totals.iter().take(3) {
                ui.text_clipped(gold, area.x, y, line_h, &index::total_text(total), area);
                y += line_h;
            }
        }
        let summary = format!(
            "{} results, {} items in total across {} characters.",
            index::thousands(found.rows.len() as u64),
            index::thousands(found.count),
            found.characters
        );
        ui.text(dim, area.x, y, line_h, &summary);
        y += line_h + ui.px(2.0);
        let detail_h = if self.selected.is_some() {
            ui.px(120.0)
        } else {
            0.0
        };
        let list = Rect::new(area.x, y, area.w, (area.bottom() - y - detail_h).max(row_h));
        if found.rows.is_empty() {
            let note = if index.rows.is_empty() {
                "No items recorded. Global Inventory records each character during play."
            } else {
                "No matching items."
            };
            ui.text(dim, list.x, list.y, line_h, note);
        }
        let group = self.settings.group;
        let count = if group {
            found.totals.len()
        } else {
            found.rows.len()
        };
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a list of rows.
        let content = row_h * count as f32;
        flat::scroll(ui, "results", list, content, &mut self.scroll);
        let offset = self.scroll;
        let w = list.w - ui.px(flat::SCROLL_W + 4.0);
        ui.flush_text();
        ui.p.list.push_clip(list);
        let text = ui.style(Face::Narrow11, t.text, 0.0);
        for n in 0..count {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a list of rows.
            let ry = list.y - offset + n as f32 * row_h;
            let band = Rect::new(list.x, ry, w, row_h);
            if band.bottom() < list.y || band.y > list.bottom() {
                continue;
            }
            flat::table_row(
                ui,
                band,
                n,
                flat::RowMark {
                    selected: self.selected == Some(n),
                    active: false,
                },
            );
            let (item, label, place) = if group {
                let total = &found.totals[n];
                let first = &index.rows[found.rows[total.rows[0]]];
                (
                    first.item.clone(),
                    format!("{} x{}", total.name, index::thousands(total.count)),
                    format!(
                        "{} character{}",
                        total.characters,
                        if total.characters == 1 { "" } else { "s" }
                    ),
                )
            } else {
                let r = &index.rows[found.rows[n]];
                let owner = &index.characters[r.owner];
                let who = if index.servers.len() > 1 {
                    format!("{} ({})", owner.snapshot.character, owner.snapshot.server)
                } else {
                    owner.snapshot.character.clone()
                };
                (
                    r.item.clone(),
                    stacked(&r.item),
                    format!("{who}: {}", r.place),
                )
            };
            let icon = Rect::new(
                band.x + ui.px(2.0),
                band.y + ui.px(1.0),
                row_h - ui.px(2.0),
                row_h - ui.px(2.0),
            );
            if let Some(s) = ui.p.art.ac_item(&tile_item(&item)) {
                ui.p.sprite(&s, icon, 0xFFFF_FFFF);
            }
            let name_x = icon.right() + ui.px(6.0);
            let place_x = band.x + band.w * 0.5;
            ui.text_clipped(
                text,
                name_x,
                band.y,
                row_h,
                &label,
                Rect::new(name_x, band.y, place_x - name_x - gap, row_h),
            );
            ui.text_clipped(
                dim,
                place_x,
                band.y,
                row_h,
                &place,
                Rect::new(place_x, band.y, band.right() - place_x, row_h),
            );
            if ui.hit(&format!("row {n}"), band, true).click {
                self.selected = if self.selected == Some(n) {
                    None
                } else {
                    Some(n)
                };
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        if let Some(sel) = self.selected.filter(|s| *s < count) {
            let d = Rect::new(
                area.x,
                list.bottom() + ui.px(4.0),
                area.w,
                detail_h - ui.px(4.0),
            );
            if group {
                self.group_detail(ui, d, index, &found, sel);
            } else {
                self.row_detail(ui, d, index, found.rows[sel], now);
            }
        } else {
            self.selected = None;
        }
        // An open dropdown's list, over the rest.
        if let Some((m, anchor)) = self.menu {
            let rows: Vec<(String, String)> = match m {
                Menu::Character => std::iter::once(("All characters".to_owned(), String::new()))
                    .chain(char_names.iter().map(|(_, n)| (n.clone(), String::new())))
                    .collect(),
                Menu::Category => std::iter::once(("All categories".to_owned(), String::new()))
                    .chain(
                        Category::ALL
                            .iter()
                            .map(|c| (c.label().to_owned(), String::new())),
                    )
                    .collect(),
                Menu::Sort => Sort::ALL
                    .iter()
                    .map(|s| (s.label().to_owned(), String::new()))
                    .collect(),
            };
            let chosen = match m {
                Menu::Character => Some(
                    self.character
                        .as_ref()
                        .and_then(|k| char_names.iter().position(|(ck, _)| ck == k))
                        .map_or(0, |i| i + 1),
                ),
                Menu::Category => Some(
                    self.category
                        .and_then(|c| Category::ALL.iter().position(|x| *x == c))
                        .map_or(0, |i| i + 1),
                ),
                Menu::Sort => Some(self.settings.sort),
            };
            let refs: Vec<(&str, &str)> =
                rows.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            let name = match m {
                Menu::Character => "character",
                Menu::Category => "category",
                Menu::Sort => "sort",
            };
            let (r, clicked) = flat::menu(ui, name, anchor, area, &refs, chosen);
            if let Some(i) = clicked {
                match m {
                    Menu::Character => {
                        self.character = (i > 0).then(|| char_names[i - 1].0.clone())
                    }
                    Menu::Category => self.category = (i > 0).then(|| Category::ALL[i - 1]),
                    Menu::Sort => {
                        self.settings.sort = i;
                        self.save_settings();
                    }
                }
                self.selected = None;
                self.menu = None;
            } else if (ui.ctx.input.pressed[0] || ui.ctx.input.pressed[1])
                && !ui.ctx.input.hover(&r)
                && !ui.ctx.input.hover(&anchor)
            {
                self.menu = None;
            }
        }
    }

    fn row_detail(&self, ui: &mut Ui<'_, '_, '_>, d: Rect, index: &Index, row: usize, now: u64) {
        let t = ui.t;
        let r = &index.rows[row];
        let it = &r.item;
        let owner = &index.characters[r.owner];
        let line_h = ui.px(flat::ROW_H) * 0.85;
        let gold = ui.style(Face::NarrowBold11, t.accent, 0.0);
        let text = ui.style(Face::Narrow11, t.text, 0.0);
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let mut y = d.y;
        let mut line = |ui: &mut Ui<'_, '_, '_>, style, s: &str| {
            if y + line_h <= d.bottom() + 0.5 {
                ui.text_clipped(style, d.x, y, line_h, s, d);
            }
            y += line_h;
        };
        line(ui, gold, &stacked(it));
        line(
            ui,
            text,
            &format!(
                "{} on {}: {}",
                owner.snapshot.character, owner.snapshot.server, r.place
            ),
        );
        let stale = now.saturating_sub(r.seen) > u64::from(self.settings.stale_days) * 86_400;
        let seen = if r.storage.is_some() {
            format!(
                "Storage last opened {}. Open the container again to update its contents.",
                index::age(r.seen, now)
            )
        } else if stale {
            format!(
                "Last recorded {}. Log in with this character to update the record.",
                index::age(r.seen, now)
            )
        } else {
            format!("Last recorded {}.", index::age(r.seen, now))
        };
        line(ui, dim, &seen);
        let mut facts = vec![Category::of(it.item_type).label().to_owned()];
        if !it.material.is_empty() {
            facts.push(it.material.clone());
        }
        if let Some(w) = it.workmanship {
            facts.push(format!("workmanship {w:.1}"));
        }
        if let Some(v) = it.value {
            facts.push(format!(
                "value {}",
                index::thousands(u64::try_from(v).unwrap_or(0))
            ));
        }
        if let Some(b) = it.burden {
            facts.push(format!("burden {b}"));
        }
        if let Some(a) = it.armor_level {
            facts.push(format!("armor level {a}"));
        }
        if it.max_uses > 0 {
            facts.push(format!("{} of {} uses", it.uses, it.max_uses));
        }
        line(ui, text, &facts.join(", "));
        let ratings = rating::describe(it);
        if !ratings.is_empty() {
            line(ui, text, &format!("Ratings: {ratings}"));
        }
        if !it.spells.is_empty() {
            line(ui, text, &format!("Spells: {}", it.spells.join(", ")));
        }
        for m in &it.mods {
            line(ui, text, m);
        }
        if !it.identified {
            line(
                ui,
                dim,
                "This item was not assessed when recorded. Spells and ratings may be missing.",
            );
        }
    }

    fn group_detail(
        &self,
        ui: &mut Ui<'_, '_, '_>,
        d: Rect,
        index: &Index,
        found: &Found,
        sel: usize,
    ) {
        let t = ui.t;
        let total = &found.totals[sel];
        let line_h = ui.px(flat::ROW_H) * 0.85;
        let gold = ui.style(Face::NarrowBold11, t.accent, 0.0);
        let text = ui.style(Face::Narrow11, t.text, 0.0);
        ui.text_clipped(gold, d.x, d.y, line_h, &index::total_text(total), d);
        let mut y = d.y + line_h;
        for &n in &total.rows {
            if y + line_h > d.bottom() + 0.5 {
                break;
            }
            let r = &index.rows[found.rows[n]];
            let owner = &index.characters[r.owner];
            let s = format!(
                "{}: {}{}",
                owner.snapshot.character,
                r.place,
                count_text(&r.item)
            );
            ui.text_clipped(text, d.x, y, line_h, &s, d);
            y += line_h;
        }
    }

    fn characters_tab(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, index: &Index, now: u64) {
        let t = ui.t;
        let (gap, ctl, row_h) = (ui.px(6.0), ui.px(flat::CONTROL_H), ui.px(24.0));
        let foot = Rect::new(area.x, area.bottom() - ctl, area.w, ctl);
        let key_w = ui.px(110.0);
        if flat::key_tip(
            ui,
            "rescan",
            Rect::new(foot.x, foot.y, key_w, ctl),
            "Record Now",
            if self.who.is_some() {
                Look::Plain
            } else {
                Look::Off("Log in to record a character.")
            },
            "Record Now\nRecord this character's inventory now. The file is saved within a few seconds.",
        ) {
            self.schedule.want_full();
            self.message = "Recording this character's inventory.".into();
        }
        if flat::key_tip(
            ui,
            "reload",
            Rect::new(foot.x + key_w + gap, foot.y, key_w, ctl),
            "Reload Files",
            Look::Plain,
            "Reload Files\nReload the inventory files for all characters.",
        ) {
            self.stale_index = true;
            self.files_seen.clear();
            self.message = "Reloading inventory files.".into();
        }
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let text = ui.style(Face::Narrow11, t.text, 0.0);
        let line_h = ui.px(flat::ROW_H);
        let note = Rect::new(area.x, foot.y - 2.0 * line_h, area.w, 2.0 * line_h);
        let folder = self
            .dir
            .as_ref()
            .map_or_else(String::new, |d| d.display().to_string());
        let mut said = format!(
            "Records older than {} days are marked as stale. Files are stored in {folder}.",
            self.settings.stale_days
        );
        if self.broken > 0 {
            said = format!(
                "Inventory files that could not be read: {}. {said}",
                self.broken
            );
        }
        if !self.message.is_empty() {
            ui.text_clipped(dim, note.x, note.y, line_h, &self.message, note);
        }
        ui.text_clipped(dim, note.x, note.y + line_h, line_h, &said, note);
        let list = Rect::new(area.x, area.y, area.w, note.y - gap - area.y);
        if index.characters.is_empty() {
            ui.text(dim, list.x, list.y, line_h, "No characters recorded.");
        }
        let mut forget: Option<String> = None;
        let mut y = list.y;
        let mut server = String::new();
        ui.flush_text();
        ui.p.list.push_clip(list);
        for (n, c) in index.characters.iter().enumerate() {
            if record::server_key(&c.snapshot.server) != server {
                server = record::server_key(&c.snapshot.server);
                let head = if c.here_server {
                    format!("{} (this server)", c.snapshot.server)
                } else {
                    c.snapshot.server.clone()
                };
                y = flat::section(ui, list.x, y, list.w, &head);
            }
            let band = Rect::new(list.x, y, list.w, row_h);
            flat::table_row(
                ui,
                band,
                n,
                flat::RowMark {
                    selected: false,
                    active: c.here,
                },
            );
            let stale = now.saturating_sub(c.snapshot.scanned)
                > u64::from(self.settings.stale_days) * 86_400;
            let line = format!(
                "{}{}: {} items, {} in storage. Recorded {}{}",
                c.snapshot.character,
                if c.here { " (you)" } else { "" },
                c.items,
                c.storage.len(),
                index::age(c.snapshot.scanned, now),
                if stale { ", stale" } else { "" }
            );
            let forget_w = ui.px(70.0);
            ui.text_clipped(
                text,
                band.x + ui.px(4.0),
                band.y,
                row_h,
                &line,
                Rect::new(band.x, band.y, band.w - forget_w - gap, row_h),
            );
            let key = c.key();
            let fr = Rect::new(
                band.right() - forget_w,
                band.y + (row_h - ctl) / 2.0,
                forget_w,
                ctl,
            );
            if self.forget.as_deref() == Some(key.as_str()) {
                let half = (forget_w * 2.0 + gap) / 2.0;
                let yes = Rect::new(band.right() - 2.0 * half - gap, fr.y, half, ctl);
                let no = Rect::new(band.right() - half, fr.y, half, ctl);
                if flat::key(ui, &format!("forget yes {n}"), yes, "Forget", Look::Danger) {
                    forget = Some(c.file.clone());
                }
                if flat::key(ui, &format!("forget no {n}"), no, "Cancel", Look::Plain) {
                    self.forget = None;
                }
                if ui.ctx.over_quiet(&yes) {
                    let why = if c.here {
                        "The next inventory update will restore this character's record while you remain logged in."
                    } else {
                        "Use for deleted or renamed characters. Pyreal moves the file to the Forgotten inventory folder and preserves its contents."
                    };
                    ui.tip(&format!("Forget {}", c.snapshot.character), &[why]);
                }
            } else if flat::key(ui, &format!("forget {n}"), fr, "Forget", Look::Plain) {
                self.forget = Some(key);
            }
            y += row_h;
        }
        ui.flush_text();
        ui.p.list.pop_clip();
        if let Some(file) = forget {
            self.forget = None;
            let gone = if file.is_empty() {
                // The live record's own file.
                self.path.clone()
            } else {
                Some(PathBuf::from(file))
            };
            match (self.dir.clone(), gone) {
                (Some(dir), Some(f)) => match store::forget(&dir, &f) {
                    Ok(()) => {
                        self.message =
                            "Record removed from Global Inventory. The file is in the Forgotten inventory folder.".into()
                    }
                    Err(e) => self.message = format!("The record could not be removed ({e})."),
                },
                _ => self.message = "The record could not be removed because no file exists.".into(),
            }
            self.stale_index = true;
            self.files_seen.clear();
        }
    }
}

/// The name with the stack: "Pyreal x25".
fn stacked(it: &record::ItemRecord) -> String {
    format!("{}{}", record::shown_name(it), count_text(it))
}

fn count_text(it: &record::ItemRecord) -> String {
    if it.stack > 1 {
        format!(" x{}", index::thousands(u64::from(it.stack)))
    } else {
        String::new()
    }
}

/// An item as the inventory draws its tile.
fn tile_item(it: &record::ItemRecord) -> Item {
    Item {
        id: pyreal_primitives::ObjectId(it.id),
        name: it.name.clone(),
        ac_icon: Some(it.icon).filter(|i| *i != 0),
        underlay: Some(it.underlay).filter(|i| *i != 0),
        overlay: Some(it.overlay).filter(|i| *i != 0),
        stack: Some(it.stack),
        worn: if it.place == Place::Equipped {
            it.slot
        } else {
            0
        },
        wcid: it.wcid,
        decoration: Some(pyreal_client_contract::view::SlotDecoration {
            obj_type: it.item_type,
            icon_id: it.icon,
            stack_size: it.stack.max(1),
            ..pyreal_client_contract::view::SlotDecoration::default()
        }),
        ..Item::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ginv_words_read_as_rynthinventory_reads_them() {
        assert_eq!(Asked::parse(""), Asked::Window);
        assert_eq!(Asked::parse(" Rescan "), Asked::Scan);
        assert_eq!(Asked::parse("keep"), Asked::Keep);
        assert_eq!(Asked::parse("cd3 ring"), Asked::Search("cd3 ring".into()));
    }

    #[test]
    fn the_character_is_recorded_saved_and_read_back_beside_another() {
        let dir = std::env::temp_dir().join(format!("pyreal-ginv-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let other = Snapshot {
            server: "Thistledown".into(),
            character: "Alt".into(),
            scanned: 1,
            items: vec![record::ItemRecord {
                name: "Pyreal".into(),
                stack: 7,
                ..record::ItemRecord::default()
            }],
            ..Snapshot::default()
        };
        store::save(&dir.join(store::file_name("a", "Alt")), &other).unwrap();
        let state = GameState {
            in_world: true,
            name: "Bob".into(),
            address: "127.0.0.1:9000".into(),
            world: Some("Thistledown".into()),
            wall: 1000,
            pack: vec![Item {
                id: pyreal_primitives::ObjectId(5),
                name: "Pyreal".into(),
                stack: Some(3),
                ..Item::default()
            }],
            ..GameState::default()
        };
        let mut g = GlobalInventory::default();
        for n in 0..12 {
            g.follow(&state, Some(&dir), f64::from(n), true, true);
        }
        assert!(
            dir.join(store::file_name(&state.address, "Bob")).exists(),
            "saved"
        );
        g.set_search("pyreal");
        let index = g.index.as_ref().unwrap();
        assert_eq!(index.characters.len(), 2);
        let found = index.query(&g.query());
        assert_eq!(
            index::total_text(&found.totals[0]),
            "Pyreal: 10 across 2 characters"
        );
        assert!(g
            .status_line()
            .starts_with("Bob on Thistledown: 1 item and 0 storage containers"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
