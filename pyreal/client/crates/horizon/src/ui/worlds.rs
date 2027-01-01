//! The screens before any world: the player's worlds, signing in to one, and the data files.
//!
//! The host hands the worlds and the data files over ([`FrontDoorView`]) and carries out what the
//! player asks ([`FrontDoorRequest`]). The world list is the first screen; a world is added,
//! changed or removed there, and signed in to on its right. The data files' panel comes up
//! instead while the client has none, and from the list's Data Files button; the Plugins screen
//! from its Plugins button. Play Several, from its button above the sign-in, ticks saved characters
//! to play together and shows the Clients list ([`crate::ui::clients`]). Release Notes, from its
//! button at the foot, shows what each release changed ([`crate::ui::release_notes`]).

use crate::art::Family;
use crate::draw::Rect;
use crate::front_door::{
    CharacterRow, DatsFolder, DatsMark, DatsView, FrontDoorRequest, FrontDoorView, KeptAccount,
    ListedRow, UpdateNotice, UpdateStage, WorldRow,
};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::pregame::message_box;
use crate::ui::release_notes;
use crate::ui::Outcome;

/// The text boxes' ids, for the keyboard's focus.
const ACCOUNT: u32 = 101;
const PASSWORD: u32 = 102;
const NAME: u32 = 103;
const HOST: u32 = 104;
const PORT: u32 = 105;
const DATS: u32 = 106;
const SOURCE: u32 = 108;
const SEARCH: u32 = 110;

/// What the password box holds while the password kept for the account stands in it: never the
/// password itself, only as many dots.
const SAVED: &str = "\u{25CF}\u{25CF}\u{25CF}\u{25CF}\u{25CF}\u{25CF}\u{25CF}\u{25CF}";

/// A world being added or changed.
#[derive(Debug, Clone, Default)]
struct WorldForm {
    slug: Option<String>,
    name: String,
    host: String,
    port: String,
}

impl WorldForm {
    /// Whether it can be saved: a name, a host and a port from 1 to 65535.
    fn ready(&self) -> bool {
        !self.name.trim().is_empty()
            && !self.host.trim().is_empty()
            && self.port.trim().parse::<u16>().is_ok_and(|p| p != 0)
    }
}

/// The open list of the accounts kept for a world.
#[derive(Clone, Copy, Debug, Default)]
struct AccountsMenu {
    /// Its first row shown.
    top: usize,
    /// The row the arrow keys moved to or the typing names, which Enter picks.
    at: Option<usize>,
}

impl AccountsMenu {
    /// The list opened over `names` with `typed` in the box: that account's row marked.
    fn opened(names: &[&str], typed: &str) -> Self {
        let at = names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(typed.trim()));
        let mut menu = Self { top: 0, at };
        menu.show_at(names.len());
        menu
    }

    /// The first of `names` that starts with `typed`, in any case, marked; none for no typing.
    fn follow(&mut self, names: &[&str], typed: &str) {
        let typed = typed.trim().to_lowercase();
        self.at = names
            .iter()
            .position(|n| n.to_lowercase().starts_with(&typed))
            .filter(|_| !typed.is_empty());
        self.show_at(names.len());
    }

    /// The mark moved one row down, or up when `up`, among `count`; from none to the first or last.
    fn step(&mut self, count: usize, up: bool) {
        let last = count.saturating_sub(1);
        self.at = Some(match (self.at, up) {
            (None, false) => 0,
            (None, true) => last,
            (Some(i), false) => (i + 1).min(last),
            (Some(i), true) => i.saturating_sub(1),
        });
        self.show_at(count);
    }

    /// The list scrolled so the marked row is among those shown.
    fn show_at(&mut self, count: usize) {
        let rows = kit::DROPDOWN_ROWS;
        if let Some(i) = self.at {
            if i < self.top {
                self.top = i;
            } else if i >= self.top + rows {
                self.top = i + 1 - rows;
            }
        }
        self.top = self.top.min(count.saturating_sub(rows));
    }
}

/// The world list's state across frames.
#[derive(Debug, Default)]
pub struct Worlds {
    selected: Option<String>,
    /// The sign-in fields, and the world they were filled for.
    account: String,
    password: String,
    remember: bool,
    /// The kept password stands in the password box ([`SAVED`]), for this account.
    saved_for: Option<String>,
    filled_for: Option<String>,
    /// The kept accounts' list under the Account box, while open.
    accounts_menu: Option<AccountsMenu>,
    /// The account whose minus was pressed, while its question stands: the world's slug and the
    /// account.
    removing_account: Option<(String, String)>,
    focus: u32,
    form: Option<WorldForm>,
    removing: Option<(String, String)>,
    /// The data files' panel, shown on request; its folder field, and the host's folder it was
    /// last filled from (none to fill it again).
    pub dats_open: bool,
    dats_folder: String,
    dats_filled: Option<Option<String>>,
    scroll: f32,
    /// The art packs' library, while the host offers it: under the data files.
    pub art_packs: Option<crate::art_packs::ArtPacksView>,
    /// What the player asked of it, for the host.
    pub art_pack_requests: Vec<crate::art_packs::ArtPackRequest>,
    /// The Plugins screen, shown on request; its source box and its lists' scrolls.
    pub plugins_open: bool,
    source_url: String,
    installed_scroll: f32,
    available_scroll: f32,
    /// The installed plugins and the sources, while the host offers them.
    pub plugins: Option<crate::plugin_shelf::PluginShelfView>,
    /// What the player asked of them, for the host.
    pub plugin_requests: Vec<crate::plugin_shelf::PluginShelfRequest>,
    /// Whether RynthSuite is on, as the options have it.
    pub rynthsuite: bool,
    /// What RynthSuite's row on the Plugins screen drew last frame, for tests.
    pub rynthsuite_drawn: crate::ui::clients::Drawn,
    /// The Known Worlds screen, shown on request; its search box and its list's scroll.
    directory_open: bool,
    search: String,
    directory_scroll: f32,
    /// The Release Notes window, shown on request.
    pub release_notes: release_notes::ReleaseNotes,
    /// Play Several, shown on request: the characters ticked, and its lists' scrolls.
    several_open: bool,
    ticked: Vec<CharacterRow>,
    several_scroll: f32,
    clients_scroll: f32,
    /// What Play Several and the world list's Play Several button drew last frame, for tests.
    pub several_drawn: crate::ui::clients::Drawn,
    /// The sign-in's boxes and buttons last frame, and the kept accounts' rows while their list
    /// is open, for tests.
    pub sign_in_drawn: crate::ui::clients::Drawn,
    /// Where the Explore panel was drawn last frame, for tests.
    pub explore_drawn: Option<Rect>,
    /// Where the newer release's notice was drawn last frame, for tests.
    pub notice_drawn: Option<Rect>,
    /// The notice's light holds still, as in Low-Power Mode.
    pub still: bool,
    /// The notice's border of light.
    notice_border: pyreal_ui_kit::glow_border::GlowBorder,
}

/// Play Several's button and heading.
pub const SEVERAL_TITLE: &str = "Play Multiple Accounts";
/// Play Several's first line.
pub const SEVERAL_INTRO: &str =
    "Select one character per account. Each character opens in a separate window, a few seconds apart.";
/// Play Several with no characters kept.
pub const NO_CHARACTERS: &str = "Log in to a server once to see your characters here.";
/// The Remove button of the question a kept account's minus asks.
const REMOVE: &str = "Remove";

/// What removing `account` from a world's list asks.
#[must_use]
pub fn remove_account_text(account: &str) -> String {
    format!("Remove \"{account}\" and its saved password from Pyreal?")
}

/// The arrow at the Account box's end that opens the list of accounts kept for the world, for
/// tests.
pub const KEPT_ACCOUNTS: &str = "Saved accounts";
/// Play Several while no world has characters of two accounts.
pub const ONE_ACCOUNT: &str =
    "You can play one character per account. Log in with another account from the server list to \
     add its characters.";
/// While the worlds' rules are checked.
pub const CHECKING: &str = "Checking server rules...";

/// What the sign-in says under the password.
pub const PASSWORD_ADVICE: &str = "Use a unique password for this account.";

/// The account among `kept` named `typed`, in any case, when its password is kept.
fn kept_password<'a>(kept: &'a [KeptAccount], typed: &str) -> Option<&'a KeptAccount> {
    kept.iter()
        .find(|a| a.password_saved && a.name.eq_ignore_ascii_case(typed.trim()))
}

/// Whether there are characters and each world's are all of one account.
fn one_account_each(characters: &[CharacterRow]) -> bool {
    !characters.is_empty()
        && characters.iter().all(|c| {
            characters
                .iter()
                .filter(|o| o.world_slug == c.world_slug)
                .all(|o| o.account.eq_ignore_ascii_case(&c.account))
        })
}

/// What Play Several says of the clients still to start.
#[must_use]
pub fn starting_line(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("Starting {one}.")),
        [rest @ .., last] => Some(format!(
            "Starting {} and {last}, a few seconds apart.",
            rest.join(", ")
        )),
    }
}

/// The art packs' section of the Data Files panel: its heading, a row a pack and the button.
const PACK_ROW: f32 = 30.0;

/// What the world list asks of the interface besides the host's requests.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// Open the Settings window.
    pub settings: bool,
    /// Open the Report a Bug window.
    pub report_bug: bool,
}

/// The Explore panel's buttons, by the data files the player has: none without the End of
/// Retail files, Explore for those alone, else one for each era's.
fn explore_eras(dats: &DatsView) -> Vec<(&'static str, DatsFolder)> {
    if !dats.ready {
        return Vec::new();
    }
    let mut eras = vec![("End of Retail", DatsFolder::Modern)];
    if dats.has(DatsFolder::Classic) {
        eras.push(("2005", DatsFolder::Classic));
    }
    if dats.has(DatsFolder::Original) {
        eras.push(("1999", DatsFolder::Original));
    }
    if eras.len() == 1 {
        eras[0].0 = "Explore";
    }
    eras
}

impl Worlds {
    /// Draw the screens before any world and say what the player asked.
    pub fn frame(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &FrontDoorView,
        requests: &mut Vec<FrontDoorRequest>,
        out: &mut Outcome,
    ) -> Asked {
        let k = p.scale;
        let (sw, sh) = p.screen;
        let mut asked = Asked::default();
        let logo = logo(p);
        self.fill_dats(&view.dats);
        self.explore_drawn = None;
        self.notice_drawn = None;
        let modal =
            self.form.is_some() || self.removing.is_some() || self.removing_account.is_some();
        if !view.dats.ready || self.dats_open {
            self.data_files(p, ctx, view, requests);
        } else if self.plugins_open && self.plugins.is_some() {
            self.plugin_screen(p, ctx, out);
        } else if self.directory_open {
            self.directory(p, ctx, view, requests);
        } else if self.release_notes.open {
            self.release_notes
                .frame(p, ctx, &view.release_notes, requests);
        } else if self.several_open {
            self.play_several(p, ctx, view, requests);
        } else {
            self.world_list(p, ctx, view, requests, modal, logo, &mut asked, out);
        }
        if let Some(message) = &view.message {
            let style = TextStyle::new(Family::Body, 14.0, 0xFFFF_9A6A).edge(0xFF00_0000);
            let lines = p.wrap(&style, message, sw - 80.0 * k);
            for (i, line) in lines.iter().rev().enumerate() {
                let r = Rect::new(
                    40.0 * k,
                    sh - (44.0 + lines_tall(i)) * k,
                    sw - 80.0 * k,
                    24.0 * k,
                );
                p.text_in(&style, r, Align::Centre, line);
            }
        }
        self.form_box(p, ctx, requests);
        if let Some((slug, name)) = self.removing.clone() {
            let text =
                format!("Remove {name} and all its saved accounts and passwords from Pyreal?");
            match message_box(p, ctx, "Remove Server", &text, &["Remove", "Cancel"]) {
                Some(0) => {
                    requests.push(FrontDoorRequest::RemoveWorld { slug });
                    self.removing = None;
                    self.selected = None;
                }
                Some(_) => self.removing = None,
                None => {}
            }
        }
        if let Some((slug, account)) = self.removing_account.clone() {
            match message_box(
                p,
                ctx,
                "Remove Account",
                &remove_account_text(&account),
                &[REMOVE, "Cancel"],
            ) {
                Some(0) => {
                    requests.push(FrontDoorRequest::RemoveAccount { slug, account });
                    self.removing_account = None;
                    // The sign-in is filled again from what the world keeps after.
                    self.filled_for = None;
                }
                Some(_) => self.removing_account = None,
                None => {}
            }
        }
        asked
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn world_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &FrontDoorView,
        requests: &mut Vec<FrontDoorRequest>,
        modal: bool,
        logo: Rect,
        asked: &mut Asked,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        if self
            .selected
            .as_ref()
            .is_none_or(|s| !view.worlds.iter().any(|w| &w.slug == s))
        {
            self.selected = view
                .last_world
                .clone()
                .filter(|s| view.worlds.iter().any(|w| &w.slug == s))
                .or_else(|| view.worlds.first().map(|w| w.slug.clone()));
        }
        let selected = self
            .selected
            .as_ref()
            .and_then(|s| view.worlds.iter().find(|w| &w.slug == s))
            .cloned();
        if let Some(w) = &selected {
            if self.filled_for.as_deref() != Some(w.slug.as_str()) {
                self.fill_for(w);
            }
        }
        // The list on the left with its own buttons; the sign-in pinned to the right with the
        // client's buttons in a row above it.
        let gap = 10.0 * k;
        let ListLayout {
            row,
            several,
            sign,
            list,
            quit,
            notes,
            report,
            notice,
        } = ListLayout::new(p.screen, k, logo, view.update.is_some());
        kit::grounded_panel(p, list, 0.85, 2);
        // A newer release at the column's top, the row and the panels under it.
        self.notice_drawn = notice;
        if let Some((u, r)) = view.update.as_ref().zip(notice) {
            self.notice_border.draw(p, r, ctx.time, self.still);
            update_notice(p, ctx, u, r, modal, requests);
        }
        let head = TextStyle::new(Family::Heading, 22.0, ctx.colours.heading()).edge(0xFF00_0000);
        p.text(&head, list.x + 16.0 * k, list.y + 10.0 * k, "Servers");
        // Up and down the list, at the panel's top right, for the selected world.
        let place = selected
            .as_ref()
            .and_then(|w| view.worlds.iter().position(|v| v.slug == w.slug));
        let arrow = |i: f32| {
            Rect::new(
                list.right() - (16.0 + 34.0 * (2.0 - i)) * k,
                list.y + 12.0 * k,
                28.0 * k,
                28.0 * k,
            )
        };
        for (i, up, can, tip) in [
            (0.0, true, place.is_some_and(|i| i > 0), "Move Up"),
            (
                1.0,
                false,
                place.is_some_and(|i| i + 1 < view.worlds.len()),
                "Move Down",
            ),
        ] {
            let b = arrow(i);
            let can = can && !modal;
            if move_button(p, ctx, b, up, can) {
                if let Some(w) = &selected {
                    requests.push(FrontDoorRequest::MoveWorld {
                        slug: w.slug.clone(),
                        up,
                    });
                }
            }
            if can && ctx.input.hover(&b) {
                ctx.tip(tip, Vec::new());
            }
        }
        let area = Rect::new(
            list.x + 12.0 * k,
            list.y + 48.0 * k,
            list.w - 24.0 * k,
            list.h - 108.0 * k,
        );
        let row_h = 52.0 * k;
        let name_style = TextStyle::new(Family::Body, 17.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let info_style = TextStyle::new(Family::Numerals, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        if view.worlds.is_empty() {
            let dim = TextStyle::new(Family::Body, 14.0, 0xFFA0_A8B0).edge(0xFF00_0000);
            p.text(
                &dim,
                area.x + 4.0 * k,
                area.y,
                "Add a server to get started.",
            );
        }
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * view.worlds.len() as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.scroll);
        p.list.push_clip(area);
        for (i, w) in view.worlds.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                area.x,
                area.y + row_h * i as f32 - offset,
                area.w - 10.0 * k,
                row_h - 4.0 * k,
            );
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            let on = self.selected.as_deref() == Some(w.slug.as_str());
            let over = !modal && ctx.over(&r) && ctx.input.hover(&area);
            p.fill(
                r,
                if on {
                    0xC020_4070
                } else if over {
                    0xA018_2840
                } else {
                    0x8010_1830
                },
            );
            p.text(&name_style, r.x + 12.0 * k, r.y + 5.0 * k, &w.name);
            p.text(&info_style, r.x + 12.0 * k, r.y + 28.0 * k, &world_line(w));
            if over && ctx.input.clicked(&r) {
                if on && ctx.input.double {
                    self.sign_in(w, requests);
                }
                self.selected = Some(w.slug.clone());
            }
        }
        p.list.pop_clip();
        // The list's own buttons, along its foot.
        // Known Worlds at the right end, as wide as its label; the rest from the left.
        let known_w = (kit::button_label_width(p, "Server Directory") + 40.0 * k).max(110.0 * k);
        let bw = (110.0 * k).min((list.w - 32.0 * k - 3.0 * gap - known_w) / 3.0);
        let by = list.bottom() - 48.0 * k;
        let at = |i: f32| Rect::new(list.x + 16.0 * k + (bw + gap) * i, by, bw, 32.0 * k);
        if kit::button(p, ctx, at(0.0), "Add", !modal) {
            self.form = Some(WorldForm {
                port: "9000".into(),
                ..WorldForm::default()
            });
            self.focus = NAME;
        }
        if kit::button(p, ctx, at(1.0), "Edit", !modal && selected.is_some()) {
            if let Some(w) = &selected {
                self.form = Some(WorldForm {
                    slug: Some(w.slug.clone()),
                    name: w.name.clone(),
                    host: w.host.clone(),
                    port: w.port.to_string(),
                });
                self.focus = NAME;
            }
        }
        if kit::button_danger(p, ctx, at(2.0), "Remove", !modal && selected.is_some()) {
            if let Some(w) = &selected {
                self.removing = Some((w.slug.clone(), w.name.clone()));
            }
        }
        let known = Rect::new(list.right() - 16.0 * k - known_w, by, known_w, 32.0 * k);
        if kit::button(p, ctx, known, "Server Directory", !modal) {
            self.directory_open = true;
            requests.push(FrontDoorRequest::ReadDirectory { again: false });
        }
        // The client's buttons above the sign-in, and Quit at the foot of the column.
        let cw = (row.w - 2.0 * gap) / 3.0;
        let col = |i: f32| Rect::new(row.x + (cw + gap) * i, row.y, cw, row.h);
        if kit::button(p, ctx, col(0.0), "Settings", !modal) {
            asked.settings = true;
        }
        if kit::button(p, ctx, col(1.0), "Data Files", !modal) {
            self.dats_open = true;
            self.dats_filled = None;
            // The checklist is filled in the first time it is opened.
            if let (Some(folder), false) = (&view.dats.folder, view.dats.scanned) {
                requests.push(FrontDoorRequest::ScanDats {
                    folder: folder.clone(),
                });
            }
        }
        if kit::button(
            p,
            ctx,
            col(2.0),
            "Plugins",
            !modal && self.plugins.is_some(),
        ) {
            self.plugins_open = true;
        }
        self.several_drawn.controls = vec![
            (SEVERAL_TITLE.to_owned(), several),
            ("Plugins".to_owned(), col(2.0)),
        ];
        if kit::button(p, ctx, several, SEVERAL_TITLE, !modal) {
            self.several_open = true;
            self.focus = 0;
        }
        if kit::button(p, ctx, report, "Report a Bug", !modal) {
            asked.report_bug = true;
        }
        if kit::button(p, ctx, notes, release_notes::TITLE, !modal) {
            self.release_notes.show();
            requests.push(FrontDoorRequest::ReadReleaseNotes);
        }
        ctx.input.nav.cancel(quit);
        if kit::button(p, ctx, quit, "Quit", !modal) {
            out.quit = true;
        }
        // Explore, under the sign-in where the screen has room for it.
        let top = if selected.is_some() {
            sign.bottom() + gap
        } else {
            sign.y
        };
        let explore = Rect::new(sign.x, top, sign.w, 132.0 * k);
        if explore.bottom() + gap <= quit.y && !explore_eras(&view.dats).is_empty() {
            self.explore_drawn = Some(explore);
            self.explore(p, ctx, view, requests, explore, modal);
        }
        // Signing in to the selected world.
        self.sign_in_drawn = crate::ui::clients::Drawn::default();
        let Some(w) = selected else {
            return;
        };
        kit::grounded_panel(p, sign, 0.85, 2);
        p.text(&head, sign.x + 16.0 * k, sign.y + 10.0 * k, &w.name);
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(0xFF00_0000);
        let x = sign.x + 16.0 * k;
        let fw = sign.w - 32.0 * k;
        p.text(
            &info_style,
            x,
            sign.y + 42.0 * k,
            &format!("{}:{}", w.host, w.port),
        );
        p.text(&label, x, sign.y + 70.0 * k, "Account");
        let account = Rect::new(x, sign.y + 90.0 * k, fw, 28.0 * k);
        // With an account kept here, the box is a dropdown of them too.
        let names: Vec<&str> = w.accounts.iter().map(|a| a.name.as_str()).collect();
        let listed = !names.is_empty();
        if modal || !listed {
            self.accounts_menu = None;
        }
        let arrow = Rect::new(account.right() - account.h, account.y, account.h, account.h);
        let occluders = ctx.input.occluders.len();
        if let Some(mut menu) = self.accounts_menu {
            use crate::ui::input::vk;
            let typing = Rect::new(account.x, account.y, account.w - arrow.w, account.h);
            let mut shut = false;
            if ctx.input.pressed[0] && ctx.input.hover(&typing) {
                // A press in the text shuts the list and leaves the press to place the caret.
                shut = true;
            } else if kit::dropdown_dismissed(p, ctx, account, names.len()) {
                shut = true;
            } else {
                if ctx.input.take_key(vk::DOWN) {
                    menu.step(names.len(), false);
                }
                if ctx.input.take_key(vk::UP) {
                    menu.step(names.len(), true);
                }
                if ctx.input.take_key(vk::ENTER) {
                    shut = true;
                    if let Some(i) = menu.at {
                        self.pick_account(&w.accounts[i]);
                    }
                }
                ctx.input
                    .occluders
                    .push(kit::dropdown_list_rect(p, account, names.len()));
            }
            self.accounts_menu = (!shut).then_some(menu);
        }
        let mut enter = false;
        let (before_account, before_password) = (self.account.clone(), self.password.clone());
        if !modal && listed {
            let open = self.accounts_menu.is_some();
            let combo = kit::combo_box(
                p,
                ctx,
                account,
                &mut self.account,
                &mut self.focus,
                ACCOUNT,
                open,
            );
            enter |= combo.enter;
            if combo.toggle {
                self.accounts_menu = (!open).then(|| AccountsMenu::opened(&names, &self.account));
            }
            if let Some(menu) = self.accounts_menu.as_mut() {
                if self.account != before_account {
                    menu.follow(&names, &self.account);
                }
            }
        } else if !modal {
            enter |= kit::text_box(p, ctx, account, &mut self.account, &mut self.focus, ACCOUNT);
        }
        self.sign_in_drawn
            .controls
            .push(("Account".to_owned(), account));
        if listed {
            self.sign_in_drawn
                .controls
                .push((KEPT_ACCOUNTS.to_owned(), arrow));
        }
        p.text(&label, x, sign.y + 128.0 * k, "Password");
        let password = Rect::new(x, sign.y + 148.0 * k, fw, 28.0 * k);
        self.sign_in_drawn
            .controls
            .push(("Password".to_owned(), password));
        if !modal {
            enter |= kit::password_box(
                p,
                ctx,
                password,
                &mut self.password,
                &mut self.focus,
                PASSWORD,
            );
            self.typed(&before_account, &before_password, &w.accounts);
        }
        let remember = Rect::new(x, sign.y + 188.0 * k, 22.0 * k, 22.0 * k);
        if !modal {
            if let Some(on) = kit::checkbox(p, ctx, remember, self.remember) {
                self.set_remember(on);
            }
        }
        p.text(
            &label,
            remember.right() + 8.0 * k,
            remember.y + 2.0 * k,
            "Remember password",
        );
        // The game's log-in sends it as plain text, so the world's owner can read it.
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        p.text(&dim, x, sign.y + 213.0 * k, PASSWORD_ADVICE);
        let go = Rect::new(x, sign.y + 236.0 * k, fw, 36.0 * k);
        ctx.input.nav.home(go);
        let can = !modal && !self.account.trim().is_empty();
        self.sign_in_drawn.controls.push(("Log In".to_owned(), go));
        if (kit::button(p, ctx, go, "Log In", can) || (enter && can)) && !modal {
            self.sign_in(&w, requests);
        }
        ctx.input.occluders.truncate(occluders);
        // The kept accounts' list, over the password under it.
        if let Some(menu) = self.accounts_menu.as_mut() {
            let at = menu.at.unwrap_or(usize::MAX);
            let top = &mut menu.top;
            let list = kit::dropdown_list_rect(p, account, names.len());
            let row_h = account.h.max(24.0 * k);
            let mut removes = Vec::new();
            for (n, name) in names.iter().enumerate().skip(*top).take(kit::DROPDOWN_ROWS) {
                #[allow(clippy::cast_precision_loss)]
                let row = Rect::new(
                    list.x + 3.0 * k,
                    list.y + 3.0 * k + (n - *top) as f32 * row_h,
                    list.w - 6.0 * k,
                    row_h,
                );
                // A square minus at the row's right end.
                let side = row.h - 6.0 * k;
                let remove = Rect::new(row.right() - side - 3.0 * k, row.y + 3.0 * k, side, side);
                self.sign_in_drawn.controls.extend([
                    (format!("account {name}"), row),
                    (format!("remove {name}"), remove),
                ]);
                removes.push((n, remove));
            }
            // A press on a row's minus is taken before the list reads it as a pick.
            let removing = removes
                .iter()
                .find(|(_, r)| ctx.input.clicked(r))
                .map(|(n, _)| *n);
            if let Some(i) = kit::dropdown_list(p, ctx, account, &names, at, top) {
                self.accounts_menu = None;
                self.pick_account(&w.accounts[i]);
            }
            if self.accounts_menu.is_some() {
                for (_, r) in &removes {
                    kit::button_danger(p, ctx, *r, "", true);
                    let (bar_w, bar_h) = ((r.w * 0.4).round(), (2.0 * k).round().max(2.0));
                    p.fill(
                        Rect::new(
                            (r.x + (r.w - bar_w) / 2.0).round(),
                            (r.y + (r.h - bar_h) / 2.0).round(),
                            bar_w,
                            bar_h,
                        ),
                        ctx.colours.text(),
                    );
                }
            }
            if let Some(i) = removing {
                self.accounts_menu = None;
                self.removing_account = Some((w.slug.clone(), names[i].to_owned()));
            }
        }
    }

    /// The Explore panel across `r`: one Explore button for the End of Retail files alone, else a
    /// button for each era's files the player has.
    fn explore(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &FrontDoorView,
        requests: &mut Vec<FrontDoorRequest>,
        r: Rect,
        modal: bool,
    ) {
        let k = p.scale;
        kit::grounded_panel(p, r, 0.85, 2);
        let head = TextStyle::new(Family::Heading, 22.0, ctx.colours.heading()).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        let x = r.x + 16.0 * k;
        p.text(&head, x, r.y + 10.0 * k, "Explore");
        p.text(
            &dim,
            x,
            r.y + 42.0 * k,
            "Explore Dereth offline in fly mode.",
        );
        let eras = explore_eras(&view.dats);
        let gap = 10.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let n = eras.len() as f32;
        let span = r.w - 32.0 * k - (n - 1.0) * gap;
        // The first button's name is the longest.
        let widths: &[f32] = match eras.len() {
            1 => &[1.0],
            2 => &[0.55, 0.45],
            _ => &[0.4, 0.3, 0.3],
        };
        let mut bx = x;
        for ((label, folder), share) in eras.into_iter().zip(widths) {
            let bw = span * share;
            let b = Rect::new(bx, r.bottom() - 48.0 * k, bw, 32.0 * k);
            bx += bw + gap;
            if kit::button(p, ctx, b, label, !modal) {
                requests.push(FrontDoorRequest::Explore { folder });
            }
        }
    }

    fn sign_in(&mut self, w: &WorldRow, requests: &mut Vec<FrontDoorRequest>) {
        requests.push(FrontDoorRequest::SignIn {
            slug: w.slug.clone(),
            account: self.account.trim().to_owned(),
            password: self.password_to_send(),
            remember: self.remember,
        });
        self.focus = 0;
    }

    /// The sign-in filled for world `w`: its last account, and the dots of its kept password.
    fn fill_for(&mut self, w: &WorldRow) {
        self.account = w.account.clone().unwrap_or_default();
        self.remember = w.password_saved;
        self.saved_for = w.password_saved.then(|| self.account.clone());
        self.password = if self.saved_for.is_some() {
            SAVED.to_owned()
        } else {
            String::new()
        };
        self.filled_for = Some(w.slug.clone());
    }

    /// After the boxes took this frame's keys (the account and the password as they were
    /// `before`): typing over the dots replaces them, another account has no kept password, and
    /// an account typed whose password is kept among `kept` shows its dots.
    fn typed(&mut self, before_account: &str, before: &str, kept: &[KeptAccount]) {
        if let Some(account) = self.saved_for.as_deref() {
            if self.password != before {
                // What was typed after the dots, or nothing for a deletion.
                self.password = self
                    .password
                    .strip_prefix(SAVED)
                    .unwrap_or_default()
                    .to_owned();
                self.saved_for = None;
                return;
            } else if self.account.trim() != account.trim() {
                self.password.clear();
                self.saved_for = None;
            }
        }
        if self.account != before_account
            && self.saved_for.is_none()
            && self.password.is_empty()
            && kept_password(kept, &self.account).is_some()
        {
            self.saved_for = Some(self.account.trim().to_owned());
            self.password = SAVED.to_owned();
            self.remember = true;
        }
    }

    /// Sign in as `a` next: its name, and its kept password's dots when it has one.
    fn pick_account(&mut self, a: &KeptAccount) {
        a.name.clone_into(&mut self.account);
        self.saved_for = a.password_saved.then(|| a.name.clone());
        self.password = if a.password_saved {
            self.remember = true;
            SAVED.to_owned()
        } else {
            String::new()
        };
    }

    /// Remember the password or not: not, and the kept one is no longer offered.
    fn set_remember(&mut self, on: bool) {
        self.remember = on;
        if !on && self.saved_for.take().is_some() {
            self.password.clear();
        }
    }

    /// The password a sign-in carries: none while the dots stand (the host reads the kept one),
    /// else what was typed.
    fn password_to_send(&mut self) -> String {
        if self.saved_for.take().is_some() {
            self.password.clear();
            return String::new();
        }
        std::mem::take(&mut self.password)
    }

    /// The world being added or changed, over everything.
    fn form_box(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        requests: &mut Vec<FrontDoorRequest>,
    ) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let k = p.scale;
        let (sw, sh) = p.screen;
        let r = Rect::new(
            sw / 2.0 - 220.0 * k,
            sh / 2.0 - 150.0 * k,
            440.0 * k,
            300.0 * k,
        );
        p.fill(Rect::new(0.0, 0.0, sw, sh), 0x8000_0000);
        kit::panel(p, r, 0.95);
        let head = TextStyle::new(Family::Heading, 22.0, ctx.colours.heading()).edge(0xFF00_0000);
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(0xFF00_0000);
        p.text(
            &head,
            r.x + 16.0 * k,
            r.y + 10.0 * k,
            if form.slug.is_some() {
                "Edit Server"
            } else {
                "Add Server"
            },
        );
        let x = r.x + 16.0 * k;
        let fw = r.w - 32.0 * k;
        let mut enter = false;
        for (i, (name, text, id)) in [
            ("Name", &mut form.name, NAME),
            ("Host", &mut form.host, HOST),
            ("Port", &mut form.port, PORT),
        ]
        .into_iter()
        .enumerate()
        {
            #[allow(clippy::cast_precision_loss)]
            let y = r.y + (50.0 + 64.0 * i as f32) * k;
            p.text(&label, x, y, name);
            enter |= kit::text_box(
                p,
                ctx,
                Rect::new(x, y + 20.0 * k, fw, 28.0 * k),
                text,
                &mut self.focus,
                id,
            );
        }
        let save = Rect::new(x, r.bottom() - 50.0 * k, 120.0 * k, 32.0 * k);
        let cancel = Rect::new(r.right() - 136.0 * k, save.y, 120.0 * k, 32.0 * k);
        let ready = form.ready();
        if kit::button(p, ctx, save, "Save", ready) || (enter && ready) {
            requests.push(FrontDoorRequest::SaveWorld {
                slug: form.slug.clone(),
                name: form.name.clone(),
                host: form.host.clone(),
                port: form.port.clone(),
            });
            if form.slug.is_none() {
                // The world added, or the one already at its address, is selected next frame.
                self.selected = None;
            }
            self.form = None;
            self.focus = 0;
            return;
        }
        if kit::button(p, ctx, cancel, "Cancel", true)
            || ctx.input.take_key(crate::ui::input::vk::ESCAPE)
        {
            self.form = None;
            self.focus = 0;
        }
    }

    /// The list of known worlds, each added to the player's list in one press.
    fn directory(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &FrontDoorView,
        requests: &mut Vec<FrontDoorRequest>,
    ) {
        let d = &view.directory;
        let k = p.scale;
        let (sw, sh) = p.screen;
        let r = Rect::new(40.0 * k, 120.0 * k, sw - 80.0 * k, sh - 180.0 * k);
        kit::grounded_panel(p, r, 0.92, 2);
        let head = TextStyle::new(Family::Heading, 22.0, ctx.colours.heading()).edge(0xFF00_0000);
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        let name_style = TextStyle::new(Family::Body, 17.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let info_style = TextStyle::new(Family::Numerals, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        p.text(&head, r.x + 16.0 * k, r.y + 10.0 * k, "Server Directory");
        p.text(
            &dim,
            r.x + 180.0 * k,
            r.y + 16.0 * k,
            "Click Add beside a server in the Dereth Network directory to add it to your server list.",
        );
        // The search, and reading the list again.
        let x = r.x + 16.0 * k;
        let row_y = r.y + 52.0 * k;
        p.text(&label, x, row_y + 6.0 * k, "Search");
        let search = Rect::new(x + 60.0 * k, row_y, (r.w * 0.4).min(360.0 * k), 28.0 * k);
        kit::filter_box(
            p,
            ctx,
            search,
            &mut self.search,
            &mut self.focus,
            SEARCH,
            "",
        );
        let refresh = Rect::new(r.right() - 136.0 * k, row_y - 2.0 * k, 120.0 * k, 32.0 * k);
        if kit::button(p, ctx, refresh, "Refresh", !d.reading) {
            requests.push(FrontDoorRequest::ReadDirectory { again: true });
        }
        // The worlds.
        let area = Rect::new(x, r.y + 96.0 * k, r.w - 32.0 * k, r.h - 160.0 * k);
        p.fill(area, 0x4010_1820);
        let shown: Vec<&ListedRow> = d
            .worlds
            .iter()
            .filter(|w| matches(w, &self.search))
            .collect();
        if shown.is_empty() {
            let text = if d.reading {
                "Loading servers..."
            } else if d.worlds.is_empty() {
                "The server list failed to load. Select Refresh to try again."
            } else {
                "No servers match your search."
            };
            p.text(&dim, area.x + 8.0 * k, area.y + 8.0 * k, text);
        }
        let row_h = 52.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * shown.len() as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.directory_scroll);
        let mut hovered = None;
        p.list.push_clip(area);
        for (i, w) in shown.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let rr = Rect::new(
                area.x,
                area.y + row_h * i as f32 - offset,
                area.w - 12.0 * k,
                row_h - 4.0 * k,
            );
            if rr.bottom() < area.y || rr.y > area.bottom() {
                continue;
            }
            p.fill(rr, 0x8010_1830);
            p.text(&name_style, rr.x + 12.0 * k, rr.y + 5.0 * k, &w.name);
            p.text(
                &info_style,
                rr.x + 12.0 * k,
                rr.y + 28.0 * k,
                &listed_line(w),
            );
            let add = Rect::new(rr.right() - 110.0 * k, rr.y + 8.0 * k, 100.0 * k, 32.0 * k);
            let label = if w.added { "Added" } else { "Add" };
            let inside = ctx.input.hover(&area);
            if kit::button(p, ctx, add, label, !w.added) && inside {
                requests.push(FrontDoorRequest::AddListedWorld {
                    slug: w.slug.clone(),
                });
            }
            if inside && ctx.input.hover(&rr) && !ctx.input.hover(&add) {
                hovered = Some(i);
            }
        }
        p.list.pop_clip();
        if let Some(w) = hovered.and_then(|i| shown.get(i)) {
            if let Some(desc) = &w.description {
                ctx.tip(&w.name, vec![desc.clone()]);
            }
        }
        // Where the list came from, and closing.
        if let Some(note) = &d.note {
            p.text(&dim, x, r.bottom() - 42.0 * k, note);
        }
        let close = Rect::new(
            r.right() - 136.0 * k,
            r.bottom() - 50.0 * k,
            120.0 * k,
            32.0 * k,
        );
        ctx.input.nav.cancel(close);
        if kit::button(p, ctx, close, "Done", true)
            || (self.focus != SEARCH && ctx.input.take_key(crate::ui::input::vk::ESCAPE))
        {
            self.directory_open = false;
            self.focus = 0;
        }
    }

    /// Play Several: the characters kept, ticked to play together, the switch for every client,
    /// and the Clients list.
    #[allow(clippy::too_many_lines)]
    fn play_several(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &FrontDoorView,
        requests: &mut Vec<FrontDoorRequest>,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        let mut drawn = crate::ui::clients::Drawn::default();
        self.ticked
            .retain(|t| view.characters.iter().any(|c| c.same(t)));
        let r = Rect::new(40.0 * k, 120.0 * k, sw - 80.0 * k, sh - 180.0 * k);
        kit::grounded_panel(p, r, 0.92, 2);
        let head = TextStyle::new(Family::Heading, 22.0, ctx.colours.heading()).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(0xFF00_0000);
        let warn = TextStyle::new(Family::Body, 13.0, 0xFFFF_9A6A).edge(0xFF00_0000);
        let name_style = TextStyle::new(Family::Body, 15.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let x = r.x + 16.0 * k;
        let w = r.w - 32.0 * k;
        p.text(&head, x, r.y + 10.0 * k, SEVERAL_TITLE);
        let intro_x = p.measure(&head, SEVERAL_TITLE) + 24.0 * k;
        p.text(
            &dim,
            x + intro_x,
            r.y + 16.0 * k,
            &p.fit(&dim, SEVERAL_INTRO, w - intro_x),
        );
        drawn
            .texts
            .extend([SEVERAL_TITLE, SEVERAL_INTRO].map(str::to_owned));
        // The characters, to tick.
        let body_h = r.h - 260.0 * k;
        let list = Rect::new(x, r.y + 48.0 * k, w, (body_h * 0.45).max(80.0 * k));
        p.fill(list, 0x4010_1820);
        if view.characters.is_empty() {
            p.text(&dim, list.x + 8.0 * k, list.y + 8.0 * k, NO_CHARACTERS);
            drawn.texts.push(NO_CHARACTERS.to_owned());
        }
        let row_h = 34.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * view.characters.len() as f32;
        let offset = kit::scroll(p, ctx, list, content, &mut self.several_scroll);
        let inside = ctx.input.hover(&list);
        p.list.push_clip(list);
        for (i, c) in view.characters.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let rr = Rect::new(
                list.x,
                list.y + row_h * i as f32 - offset,
                list.w - 12.0 * k,
                row_h - 2.0 * k,
            );
            if rr.bottom() < list.y || rr.y > list.bottom() {
                continue;
            }
            let on = self.ticked.iter().any(|t| t.same(c));
            p.fill(rr, if on { 0xC020_4070 } else { 0x8010_1830 });
            let tick = Rect::new(rr.x + 8.0 * k, rr.y + 6.0 * k, 20.0 * k, 20.0 * k);
            drawn.controls.push((format!("select {}", c.name), tick));
            if let Some(now) = kit::checkbox(p, ctx, tick, on) {
                if inside {
                    if now {
                        self.ticked.push(c.clone());
                    } else {
                        self.ticked.retain(|t| !t.same(c));
                    }
                }
            }
            p.text(&name_style, rr.x + 38.0 * k, rr.y + 7.0 * k, &c.name);
            let where_ = format!("{}, account {}", c.world, c.account);
            p.text(&dim, rr.x + 260.0 * k, rr.y + 9.0 * k, &where_);
            drawn.texts.extend([c.name.clone(), where_]);
            if let Some(note) = c.note.as_ref().filter(|_| c.held_by_world(&self.ticked)) {
                let nx = rr.x + rr.w * 0.55;
                p.text(
                    &warn,
                    nx,
                    rr.y + 9.0 * k,
                    &p.fit(&warn, note, rr.right() - nx - 8.0 * k),
                );
                drawn.texts.push(note.clone());
            }
        }
        p.list.pop_clip();
        // The switch for every client, Play, and how it goes.
        let mut y = list.bottom() + 12.0 * k;
        if one_account_each(&view.characters) {
            p.text(&dim, x, y, &p.fit(&dim, ONE_ACCOUNT, w));
            drawn.texts.push(ONE_ACCOUNT.to_owned());
            y += 24.0 * k;
        }
        let mut asked = Vec::new();
        crate::ui::clients::switch(
            p,
            ctx,
            Rect::new(x, y, w, 24.0 * k),
            &view.clients,
            &mut asked,
            &mut drawn,
        );
        y += 34.0 * k;
        let play = Rect::new(x, y, 160.0 * k, 34.0 * k);
        drawn.controls.push(("Play".to_owned(), play));
        let busy = view.several.checking || !view.several.starting.is_empty();
        if kit::button(p, ctx, play, "Play", !self.ticked.is_empty() && !busy) {
            requests.push(FrontDoorRequest::PlaySeveral {
                characters: self.ticked.clone(),
            });
        }
        drawn.texts.push("Play".to_owned());
        let status_x = play.right() + 16.0 * k;
        let status = if view.several.checking {
            Some(CHECKING.to_owned())
        } else {
            starting_line(&view.several.starting)
        };
        if let Some(line) = status {
            p.text(&label, status_x, y + 8.0 * k, &line);
            drawn.texts.push(line);
        }
        y += 40.0 * k;
        for (name, why) in &view.several.held {
            let line = format!("{name}: {why}");
            p.text(&warn, x, y, &p.fit(&warn, &line, w));
            drawn.texts.push(line);
            y += 18.0 * k;
        }
        // The Clients list.
        y += 6.0 * k;
        p.text(&head, x, y, "Clients");
        p.text(&dim, x + 100.0 * k, y + 6.0 * k, crate::ui::clients::INTRO);
        drawn
            .texts
            .extend(["Clients", crate::ui::clients::INTRO].map(str::to_owned));
        let foot = r.bottom() - 50.0 * k;
        let table = Rect::new(
            x,
            y + 34.0 * k,
            w,
            (foot - 8.0 * k - y - 34.0 * k).max(60.0 * k),
        );
        crate::ui::clients::rows(
            p,
            ctx,
            table,
            &view.clients,
            &mut self.clients_scroll,
            &mut asked,
            &mut drawn,
        );
        let all = Rect::new(x, foot, 130.0 * k, 32.0 * k);
        drawn.controls.push(("Log Out All".to_owned(), all));
        if kit::button(
            p,
            ctx,
            all,
            "Log Out All",
            crate::ui::clients::any_signed_in(&view.clients),
        ) {
            asked.push(crate::clients::ClientsRequest::LogOutAll);
        }
        drawn.texts.push("Log Out All".to_owned());
        requests.extend(asked.into_iter().map(FrontDoorRequest::Clients));
        let close = Rect::new(r.right() - 136.0 * k, foot, 120.0 * k, 32.0 * k);
        drawn.controls.push(("Done".to_owned(), close));
        ctx.input.nav.cancel(close);
        if kit::button(p, ctx, close, "Done", true)
            || ctx.input.take_key(crate::ui::input::vk::ESCAPE)
        {
            self.several_open = false;
        }
        drawn.texts.push("Done".to_owned());
        self.several_drawn = drawn;
    }

    /// The data files: their folder, how its scan goes, and the checklist of what is in it.
    fn data_files(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &FrontDoorView,
        requests: &mut Vec<FrontDoorRequest>,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        let dats = &view.dats;
        let packs = self.art_packs.clone();
        let head = TextStyle::new(Family::Heading, 22.0, ctx.colours.heading()).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 14.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        // The text is wrapped first, so the panel is sized to hold it.
        let fw = (640.0 - 32.0) * k;
        let intro = p.wrap(&dim, DATS_INTRO, fw);
        let (status, colour) = dats_status(dats);
        let status_style = TextStyle::new(Family::Body, 14.0, colour).edge(0xFF00_0000);
        let status = p.wrap(&status_style, &status, fw);
        let field_top = 46.0 + lines_tall(intro.len()) + 10.0;
        let status_top = field_top + 28.0 + 10.0;
        let rows_top = status_top + lines_tall(status.len().max(1)) + 10.0;
        let rows_tall: f32 = dats.sets.iter().map(|s| dats_row_tall(s) + 3.0).sum();
        let packs_top = rows_top + rows_tall + 10.0;
        let extra = packs
            .as_ref()
            .map_or(0.0, |v| art_pack_library_tall(p, v, fw));
        let h = packs_top + 52.0 + extra;
        let r = Rect::new(
            sw / 2.0 - 320.0 * k,
            sh / 2.0 - h / 2.0 * k,
            640.0 * k,
            h * k,
        );
        kit::grounded_panel(p, r, 0.92, 2);
        p.text(&head, r.x + 16.0 * k, r.y + 10.0 * k, "Data Files");
        let x = r.x + 16.0 * k;
        for (i, line) in intro.iter().enumerate() {
            p.text(&dim, x, r.y + (46.0 + lines_tall(i)) * k, line);
        }
        let scanning = dats.scanning.is_some();
        let browse_w = if view.can_browse { 110.0 * k } else { 0.0 };
        let field = Rect::new(x, r.y + field_top * k, fw - browse_w, 28.0 * k);
        let enter = kit::text_box_holding(
            p,
            ctx,
            field,
            &mut self.dats_folder,
            &mut self.focus,
            DATS,
            Align::Left,
            1024,
        );
        if view.can_browse {
            let b = Rect::new(
                field.right() + 10.0 * k,
                field.y,
                browse_w - 10.0 * k,
                field.h,
            );
            if kit::button(p, ctx, b, "Browse...", !scanning) {
                self.dats_open = true;
                requests.push(FrontDoorRequest::BrowseDats);
            }
        }
        for (i, line) in status.iter().enumerate() {
            let at = Rect::new(x, r.y + (status_top + lines_tall(i)) * k, fw, 18.0 * k);
            if scanning && i == 0 {
                kit::busy_text_in(p, &status_style, at, Align::Left, ctx.time, line);
            } else {
                p.text(&status_style, at.x, at.y, line);
            }
        }
        let mut y = r.y + rows_top * k;
        let mut cut = None;
        for (folder, set) in DatsFolder::ALL.into_iter().zip(&dats.sets) {
            let row = Rect::new(x, y, fw, dats_row_tall(set) * k);
            if let Some(whole) = dats_row(p, ctx, row, folder, set, scanning) {
                cut = Some((dats_set_name(folder), whole));
            }
            y += row.h + 3.0 * k;
        }
        if let Some(packs) = &packs {
            let at = Rect::new(x, r.y + packs_top * k, fw, extra * k);
            self.art_pack_library(p, ctx, packs, at);
        }
        let foot = r.bottom() - 44.0 * k;
        let rescan = Rect::new(x, foot, 140.0 * k, 32.0 * k);
        let done = Rect::new(r.right() - 156.0 * k, foot, 140.0 * k, 32.0 * k);
        let typed = self.dats_folder.trim();
        let new = typed != dats.folder.as_deref().unwrap_or_default();
        if dats.ready && !scanning {
            ctx.input.nav.cancel(done);
        }
        let can_scan = !typed.is_empty() && !scanning;
        let again = kit::button(p, ctx, rescan, "Rescan", can_scan);
        let close = kit::button(
            p,
            ctx,
            done,
            "Done",
            !scanning && (dats.ready || new && !typed.is_empty()),
        );
        // A folder typed is scanned before the screen closes.
        if (again || enter || close && new) && can_scan {
            requests.push(FrontDoorRequest::ScanDats {
                folder: typed.to_owned(),
            });
            self.dats_open = true;
        } else if close {
            self.dats_open = false;
            self.dats_filled = None;
            self.focus = 0;
        }
        if let Some((name, whole)) = cut {
            ctx.tip(name, whole);
        }
    }
}

/// What the Data Files screen asks for.
const DATS_INTRO: &str =
    "Choose the folder that holds your Asheron's Call data files. Pyreal will \
                          scan subfolders for all supported files.";

const GOOD: u32 = 0xFF9F_E08A;
const WARN: u32 = 0xFFFF_C46A;
/// Something needed that is not there.
const UNMET: u32 = 0xFFFF_6A5A;
const SECONDARY: u32 = 0xFF98_A4B0;

fn dats_set_name(folder: DatsFolder) -> &'static str {
    match folder {
        DatsFolder::Modern => "End of Retail",
        DatsFolder::Classic => "February 2005",
        DatsFolder::ClassicDereth => "February 2005 (ClassicDereth)",
        DatsFolder::Original => "1999 Retail CD",
    }
}

/// The line over the checklist, and its color.
fn dats_status(dats: &DatsView) -> (String, u32) {
    const PLAIN: u32 = 0xFFC8_D8E8;
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    if let Some((folders, files)) = dats.scanning {
        let (folders, files) = (count(folders, "folder"), count(files, "data file"));
        return (format!("Scanning... {folders}, {files}"), 0xFFFF_FFFF);
    }
    if dats.folder.is_none() {
        return ("Choose a folder to begin.".to_owned(), WARN);
    }
    let found = dats.sets.iter().filter(|s| s.mark.found()).count();
    let odd = dats
        .sets
        .iter()
        .filter(|s| matches!(s.mark, DatsMark::Modified | DatsMark::WrongVersion))
        .count();
    let all = dats.sets.len();
    if dats.late && found < all {
        let text =
            "Stopped after 5 seconds. Choose a folder closer to your data files to find the \
                    rest.";
        return (text.to_owned(), WARN);
    }
    if !dats.has(DatsFolder::Modern) {
        let text = "The End of Retail files were not found. Pyreal needs them to play.";
        return (text.to_owned(), WARN);
    }
    let text = match (found == all, odd) {
        (true, 0) => return (format!("Found all {all} sets of data files."), GOOD),
        (false, 0) => {
            return (
                format!(
                    "Found {found} of {all} sets. The rest are only needed for their own servers."
                ),
                PLAIN,
            )
        }
        (_, 1) => format!("Found {found} of {all} sets. 1 needs your attention."),
        (_, n) => format!("Found {found} of {all} sets. {n} need your attention."),
    };
    (text, WARN)
}

/// The height of a set's row, unscaled: its name, what it is for, where it is and what there is to
/// say of it.
fn dats_row_tall(set: &crate::front_door::DatsRow) -> f32 {
    let more = |t: &Option<String>| if t.is_some() { 16.0 } else { 0.0 };
    45.0 + more(&set.place) + more(&set.note)
}

/// A set's row across `r`: a check mark, dimmed until the set is found. The lines cut short to fit,
/// whole, while the pointer is over the row.
fn dats_row(
    p: &mut Painter<'_>,
    ctx: &Ctx<'_>,
    r: Rect,
    folder: DatsFolder,
    set: &crate::front_door::DatsRow,
    scanning: bool,
) -> Option<Vec<String>> {
    let k = p.scale;
    let style =
        |points: f32, colour: u32| TextStyle::new(Family::Body, points, colour).edge(0xFF00_0000);
    p.fill(r, 0x4010_1820);
    let found = set.mark.found();
    let side = (20.0 * k).round();
    let mark = Rect::new(
        (r.x + 10.0 * k).round(),
        (r.y + 5.0 * k).round(),
        side,
        side,
    );
    if let Some(check) = p.piece("control.check") {
        // Gold when found, else grayed.
        let tint = if found { 0xFFFF_FFFF } else { 0xA0A8_C4FF };
        p.sprite(&check, mark, tint);
    }
    let x = mark.right() + 10.0 * k;
    let right = r.right() - 10.0 * k;
    let (word, colour) = match set.mark {
        DatsMark::Unknown => ("", SECONDARY),
        DatsMark::Looking => ("Looking...", SECONDARY),
        DatsMark::Checking => ("Checking...", 0xFFFF_FFFF),
        DatsMark::Found => ("Found", GOOD),
        DatsMark::Modified => ("Modified", WARN),
        DatsMark::WrongVersion => ("Wrong version", WARN),
        DatsMark::Missing => ("Not found", SECONDARY),
    };
    let label = style(14.0, if found { 0xFFFF_FFFF } else { 0xFFB0_B8C0 });
    p.text(&label, x, r.y + 4.0 * k, dats_set_name(folder));
    let top = Rect::new(x, r.y + 4.0 * k, right - x, 18.0 * k);
    p.text_in(&style(13.0, colour), top, Align::Right, word);
    let use_line = style(13.0, 0xFFC8_D8E8);
    let mut at = x;
    let used = match folder {
        DatsFolder::Modern => {
            let unmet = !found && !scanning;
            let need = if unmet { style(13.0, UNMET) } else { use_line };
            p.text(&need, at, r.y + 22.0 * k, "Required.");
            at += p.measure(&need, "Required. ");
            "Used by most servers."
        }
        DatsFolder::Classic => "For many 2005, pre-Throne of Destiny servers.",
        DatsFolder::ClassicDereth => "For Seedsow and Snowreap.",
        DatsFolder::Original => "For 1999, pre-Dark Majesty servers.",
    };
    p.text(&use_line, at, r.y + 22.0 * k, used);
    let mut y = r.y + 40.0 * k;
    let mut cut = false;
    for (text, style) in [
        (&set.place, style(11.5, SECONDARY)),
        (&set.note, style(12.0, WARN)),
    ] {
        if let Some(text) = text {
            let line = p.fit(&style, text, right - x);
            cut |= line != *text;
            p.text(&style, x, y, &line);
            y += 16.0 * k;
        }
    }
    (cut && ctx.input.hover(&r)).then(|| {
        [&set.place, &set.note]
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    })
}

impl Worlds {
    /// Fill the folder field from the host's folder when it changed, or when asked to. A folder
    /// picked with Browse reaches the view a frame after the request.
    fn fill_dats(&mut self, dats: &DatsView) {
        if self.dats_filled.as_ref() == Some(&dats.folder) {
            return;
        }
        self.dats_folder = dats.folder.clone().unwrap_or_default();
        self.dats_filled = Some(dats.folder.clone());
    }

    /// The art packs' library across `r`: each pack, its size and a button taking it out, and the
    /// button adding one.
    fn art_pack_library(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        view: &crate::art_packs::ArtPacksView,
        r: Rect,
    ) {
        use crate::art_packs::ArtPackRequest;
        let k = p.scale;
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        p.text(&label, r.x, r.y, "Art Packs (optional)");
        let first = art_pack_intro(p, view, r.w);
        for (i, line) in first.iter().enumerate() {
            p.text(&dim, r.x, r.y + (20.0 + lines_tall(i)) * k, line);
        }
        let mut y = r.y + (44.0 + lines_tall(first.len() - 1)) * k;
        for pack in &view.packs {
            let row = Rect::new(r.x, y, r.w, (PACK_ROW - 4.0) * k);
            p.fill(row, 0x4010_1820);
            let drawn = view.chosen.as_deref() == Some(pack.path.as_str());
            let text = match (&pack.problem, drawn) {
                (Some(_), _) => format!("{}   (unavailable)", pack.label()),
                (None, true) => format!("{}   (drawn)", pack.label()),
                (None, false) => pack.label(),
            };
            let text = p.fit(&label, &text, row.w - 112.0 * k);
            p.text_in(&label, row.inset(8.0 * k), Align::Left, &text);
            let remove = Rect::new(
                row.right() - 96.0 * k,
                row.y + 1.0 * k,
                92.0 * k,
                row.h - 2.0 * k,
            );
            if kit::button(p, ctx, remove, "Remove", true) {
                self.art_pack_requests
                    .push(ArtPackRequest::Remove(pack.path.clone()));
            }
            y += PACK_ROW * k;
        }
        let add = Rect::new(r.x, y + 4.0 * k, 140.0 * k, 28.0 * k);
        if kit::button(p, ctx, add, "Add Pack...", view.can_browse) {
            self.art_pack_requests.push(ArtPackRequest::AddPack);
        }
        let top = p.text_top(&dim, add.y, add.h);
        for (i, line) in art_pack_status(p, view, r.w).iter().enumerate() {
            p.text(&dim, add.right() + 12.0 * k, top + lines_tall(i) * k, line);
        }
    }
}

/// The height of `n` lines of the front door's 14-point text, unscaled.
fn lines_tall(n: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let n = n as f32;
    18.0 * n
}

/// The art packs' status wrapped beside the Add Pack button, in a library `w` wide.
fn art_pack_status(p: &Painter<'_>, view: &crate::art_packs::ArtPacksView, w: f32) -> Vec<String> {
    let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
    let room = w - (140.0 + 12.0) * p.scale;
    view.status
        .as_ref()
        .map(|s| p.wrap(&dim, s, room))
        .unwrap_or_default()
}

/// What the art packs' library says under its heading, wrapped in a library `w` wide.
fn art_pack_intro(p: &Painter<'_>, view: &crate::art_packs::ArtPacksView, w: f32) -> Vec<String> {
    let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
    let text = if view.packs.is_empty() {
        "Using the built-in art pack."
    } else {
        "Select an art pack with Selected Art Pack, under Surfaces & Detail in the Graphics \
         settings. It overrides matching assets in the built-in pack."
    };
    p.wrap(&dim, text, w)
}

/// The art packs' library's height in a library `w` wide, unscaled: its rows, and the intro's and
/// the status's lines past the first.
fn art_pack_library_tall(p: &Painter<'_>, view: &crate::art_packs::ArtPacksView, w: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let rows = PACK_ROW * view.packs.len() as f32;
    let status = art_pack_status(p, view, w).len().saturating_sub(1);
    let intro = art_pack_intro(p, view, w).len().saturating_sub(1);
    96.0 + rows + lines_tall(status + intro)
}

impl Worlds {
    /// RynthSuite's row over the installed plugins: its tick is Enable RynthSuite, and it has
    /// nothing to update or remove. Whether the pointer is on it.
    fn rynthsuite_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        out: &mut Outcome,
    ) -> bool {
        let k = p.scale;
        let name = TextStyle::new(Family::Body, 16.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        p.fill(r, 0x4010_1820);
        let rr = Rect::new(r.x, r.y, r.w - 12.0 * k, r.h - 4.0 * k);
        p.fill(rr, 0x8010_1830);
        let texts = ["RynthSuite", "Built-In"];
        p.text(&name, rr.x + 40.0 * k, rr.y + 4.0 * k, texts[0]);
        p.text(&dim, rr.x + 40.0 * k, rr.y + 24.0 * k, texts[1]);
        let tick = Rect::new(rr.x + 10.0 * k, rr.y + 11.0 * k, 20.0 * k, 20.0 * k);
        if let Some(on) = kit::checkbox(p, ctx, tick, self.rynthsuite) {
            out.settings
                .push((crate::options::RYNTHSUITE_KEY.into(), on.to_string()));
        }
        self.rynthsuite_drawn = crate::ui::clients::Drawn {
            texts: texts.map(str::to_owned).to_vec(),
            controls: vec![("row".to_owned(), rr), ("tick".to_owned(), tick)],
        };
        ctx.input.hover(&rr)
    }

    /// The Plugins screen: the installed plugins on the left, the sources and what they list on
    /// the right.
    #[allow(clippy::too_many_lines)]
    fn plugin_screen(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, out: &mut Outcome) {
        use crate::plugin_shelf::PluginShelfRequest as Ask;
        let Some(view) = self.plugins.clone() else {
            return;
        };
        // Under a question nothing else on the screen takes a press.
        let occluders = ctx.input.occluders.len();
        if view.asking.is_some() {
            self.focus = 0;
            ctx.input
                .occluders
                .push(Rect::new(0.0, 0.0, p.screen.0, p.screen.1));
        }
        let k = p.scale;
        let (sw, sh) = p.screen;
        let r = Rect::new(40.0 * k, 120.0 * k, sw - 80.0 * k, sh - 180.0 * k);
        kit::grounded_panel(p, r, 0.92, 2);
        let head = TextStyle::new(Family::Heading, 22.0, ctx.colours.heading()).edge(0xFF00_0000);
        let label = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(0xFF00_0000);
        let dim = TextStyle::new(Family::Body, 13.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        let name_style = TextStyle::new(Family::Body, 16.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let warn = TextStyle::new(Family::Body, 13.0, 0xFFFF_C46A).edge(0xFF00_0000);
        p.text(&head, r.x + 16.0 * k, r.y + 10.0 * k, "Plugins");
        p.text(
            &dim,
            r.x + 120.0 * k,
            r.y + 16.0 * k,
            "Experimental. Checked plugins load automatically. Pyreal does not review plugins from \
             these sources.",
        );
        let gap = 24.0 * k;
        let left = Rect::new(
            r.x + 16.0 * k,
            r.y + 52.0 * k,
            (r.w - 32.0 * k - gap) * 0.55,
            r.h - 120.0 * k,
        );
        let right = Rect::new(
            left.right() + gap,
            left.y,
            r.w - 32.0 * k - gap - left.w,
            left.h,
        );

        // Installed, with each one's tick, update and removal.
        p.text(&label, left.x, left.y, "Installed");
        let list = Rect::new(left.x, left.y + 22.0 * k, left.w, left.h - 64.0 * k);
        let built_in = Rect::new(list.x, list.y, list.w, 46.0 * k);
        let described = self.rynthsuite_row(p, ctx, built_in, out);
        let area = Rect::new(list.x, built_in.bottom(), list.w, list.h - built_in.h);
        p.fill(area, 0x4010_1820);
        let row_h = 46.0 * k;
        // Each row's websites are wrapped whole under it, so none is cut off.
        let line_h = 16.0 * k;
        let sites = |p: &Painter<'_>, sites: &[String], adds: &[String], w: f32| {
            let mut lines = p.wrap(&dim, &crate::plugin_shelf::sites_said(sites), w);
            if !adds.is_empty() {
                let more = format!("This update adds access to {}.", adds.join(", "));
                lines.extend(p.wrap(&dim, &more, w));
            }
            lines
        };
        #[allow(clippy::cast_precision_loss)]
        let tall = |lines: &[String]| row_h + line_h * lines.len() as f32 + 5.0 * k;
        if view.installed.is_empty() {
            p.text(
                &dim,
                area.x + 8.0 * k,
                area.y + 8.0 * k,
                "No plugins installed. Install from a file or choose a source.",
            );
        }
        let installed_sites: Vec<Vec<String>> = view
            .installed
            .iter()
            .map(|row| sites(p, &row.sites, &row.update_adds, area.w - 60.0 * k))
            .collect();
        let content = installed_sites.iter().map(|l| tall(l)).sum();
        let offset = kit::scroll(p, ctx, area, content, &mut self.installed_scroll);
        p.list.push_clip(area);
        let mut next = area.y - offset;
        for (row, lines) in view.installed.iter().zip(&installed_sites) {
            let rr = Rect::new(area.x, next, area.w - 12.0 * k, tall(lines) - 4.0 * k);
            next += tall(lines);
            if rr.bottom() < area.y || rr.y > area.bottom() {
                continue;
            }
            p.fill(rr, 0x8010_1830);
            let title = if row.version.is_empty() {
                row.name.clone()
            } else {
                format!("{}  {}", row.name, row.version)
            };
            p.text(&name_style, rr.x + 40.0 * k, rr.y + 4.0 * k, &title);
            let second = row.problem.clone().unwrap_or_else(|| row.about());
            let buttons = if row.update.is_some() { 236.0 } else { 104.0 };
            let line = Rect::new(
                rr.x + 40.0 * k,
                rr.y + 24.0 * k,
                rr.w - (40.0 + buttons) * k,
                20.0 * k,
            );
            p.list.push_clip(line);
            p.text(
                if row.problem.is_some() { &warn } else { &dim },
                line.x,
                line.y,
                &second,
            );
            p.list.pop_clip();
            let mut y = rr.y + 43.0 * k;
            for l in lines {
                p.text(&dim, rr.x + 40.0 * k, y, l);
                y += line_h;
            }
            let tick = Rect::new(rr.x + 10.0 * k, rr.y + 11.0 * k, 20.0 * k, 20.0 * k);
            match row.on {
                Some(on) => {
                    if let Some(on) = kit::checkbox(p, ctx, tick, on) {
                        self.plugin_requests.push(Ask::SetOn {
                            id: row.id.clone(),
                            on,
                        });
                    }
                }
                None => kit::checkbox_greyed(p, tick, false),
            }
            let remove = Rect::new(rr.right() - 92.0 * k, rr.y + 7.0 * k, 86.0 * k, 28.0 * k);
            if kit::button(p, ctx, remove, "Remove", true) {
                self.plugin_requests.push(match &row.folder {
                    Some(folder) => Ask::RemoveFolder {
                        folder: folder.clone(),
                    },
                    None => Ask::Remove { id: row.id.clone() },
                });
            }
            if let Some(to) = &row.update {
                let up = Rect::new(remove.x - 132.0 * k, remove.y, 126.0 * k, remove.h);
                if kit::button(p, ctx, up, &format!("Update to {to}"), !view.busy) {
                    self.plugin_requests
                        .push(Ask::Update { id: row.id.clone() });
                }
            }
        }
        p.list.pop_clip();
        let by = area.bottom() + 10.0 * k;
        let file = Rect::new(left.x, by, 170.0 * k, 30.0 * k);
        if kit::button(p, ctx, file, "Install from File...", view.can_browse) {
            self.plugin_requests.push(Ask::InstallFile);
        }
        let folder = Rect::new(file.right() + 10.0 * k, by, 150.0 * k, 30.0 * k);
        if kit::button(p, ctx, folder, "Add Folder...", view.can_browse) {
            self.plugin_requests.push(Ask::AddFolder);
        }

        // The sources, a box adding one, and what they list.
        p.text(&label, right.x, right.y, "Sources");
        let add_w = 70.0 * k;
        let field = Rect::new(
            right.x,
            right.y + 22.0 * k,
            right.w - add_w - 8.0 * k,
            28.0 * k,
        );
        let enter = kit::text_box(p, ctx, field, &mut self.source_url, &mut self.focus, SOURCE);
        if self.source_url.is_empty() && self.focus != SOURCE {
            p.text_in(
                &dim,
                field.inset(6.0 * k),
                Align::Left,
                "https://.../plugins.json",
            );
        }
        let add = Rect::new(field.right() + 8.0 * k, field.y, add_w, field.h);
        let can_add = !view.busy && !self.source_url.trim().is_empty();
        if (kit::button(p, ctx, add, "Add", can_add) || enter) && can_add {
            self.plugin_requests.push(Ask::AddSource {
                url: self.source_url.trim().to_owned(),
            });
            self.source_url.clear();
            self.focus = 0;
        }
        let mut y = field.bottom() + 8.0 * k;
        if view.sources.is_empty() {
            p.text(
                &dim,
                right.x,
                y + 4.0 * k,
                "Enter a URL to add a plugin source.",
            );
            y += 26.0 * k;
        }
        for s in &view.sources {
            let rr = Rect::new(right.x, y, right.w, 40.0 * k);
            p.fill(rr, 0x4010_1820);
            p.text(&label, rr.x + 8.0 * k, rr.y + 3.0 * k, &s.name);
            let (style, said) = match &s.error {
                Some(e) => (&warn, e.clone()),
                None => (&dim, format!("{} plugin(s)   {}", s.plugins, s.url)),
            };
            let line = Rect::new(rr.x + 8.0 * k, rr.y + 20.0 * k, rr.w - 104.0 * k, 18.0 * k);
            p.list.push_clip(line);
            p.text(style, line.x, line.y, &said);
            p.list.pop_clip();
            let remove = Rect::new(rr.right() - 90.0 * k, rr.y + 6.0 * k, 84.0 * k, 28.0 * k);
            if kit::button(p, ctx, remove, "Remove", !view.busy) {
                self.plugin_requests
                    .push(Ask::RemoveSource { url: s.url.clone() });
            }
            y += 44.0 * k;
        }
        let refresh = Rect::new(right.x, y + 2.0 * k, 110.0 * k, 28.0 * k);
        if kit::button(
            p,
            ctx,
            refresh,
            "Refresh",
            !view.busy && !view.sources.is_empty(),
        ) {
            self.plugin_requests.push(Ask::Refresh);
        }
        y = refresh.bottom() + 14.0 * k;
        p.text(&label, right.x, y, "Available");
        let area = Rect::new(
            right.x,
            y + 22.0 * k,
            right.w,
            (right.bottom() - y - 22.0 * k).max(row_h),
        );
        p.fill(area, 0x4010_1820);
        if view.available.is_empty() {
            p.text(
                &dim,
                area.x + 8.0 * k,
                area.y + 8.0 * k,
                "No other plugins available from these sources.",
            );
        }
        let available_sites: Vec<Vec<String>> = view
            .available
            .iter()
            .map(|a| sites(p, &a.sites, &[], area.w - 28.0 * k))
            .collect();
        let content = available_sites.iter().map(|l| tall(l)).sum();
        let offset = kit::scroll(p, ctx, area, content, &mut self.available_scroll);
        p.list.push_clip(area);
        let mut next = area.y - offset;
        for (a, lines) in view.available.iter().zip(&available_sites) {
            let rr = Rect::new(area.x, next, area.w - 12.0 * k, tall(lines) - 4.0 * k);
            next += tall(lines);
            if rr.bottom() < area.y || rr.y > area.bottom() {
                continue;
            }
            p.fill(rr, 0x8010_1830);
            p.text(
                &name_style,
                rr.x + 8.0 * k,
                rr.y + 4.0 * k,
                &format!("{}  {}", a.name, a.version),
            );
            let second = a.problem.clone().unwrap_or_else(|| {
                if a.description.is_empty() {
                    a.source_name.clone()
                } else {
                    format!("{}: {}", a.source_name, a.description)
                }
            });
            let line = Rect::new(rr.x + 8.0 * k, rr.y + 24.0 * k, rr.w - 110.0 * k, 20.0 * k);
            p.list.push_clip(line);
            p.text(
                if a.problem.is_some() { &warn } else { &dim },
                line.x,
                line.y,
                &second,
            );
            p.list.pop_clip();
            let mut y = rr.y + 43.0 * k;
            for l in lines {
                p.text(&dim, rr.x + 8.0 * k, y, l);
                y += line_h;
            }
            let install = Rect::new(rr.right() - 92.0 * k, rr.y + 7.0 * k, 86.0 * k, 28.0 * k);
            let can = !view.busy && a.problem.is_none();
            if kit::button(p, ctx, install, "Install", can) {
                self.plugin_requests.push(Ask::Install {
                    source: a.source.clone(),
                    id: a.id.clone(),
                });
            }
        }
        p.list.pop_clip();

        if let Some(status) = &view.status {
            let at = Rect::new(
                r.x + 16.0 * k,
                r.bottom() - 46.0 * k,
                r.w - 200.0 * k,
                28.0 * k,
            );
            p.text_in(&dim, at, Align::Left, status);
        }
        if described {
            let note = crate::ui::panels::options::RYNTHSUITE_NOTE.to_owned();
            ctx.tip("RynthSuite", vec![note]);
        }
        let done = Rect::new(
            r.right() - 156.0 * k,
            r.bottom() - 50.0 * k,
            140.0 * k,
            32.0 * k,
        );
        ctx.input.nav.cancel(done);
        if kit::button(p, ctx, done, "Done", true)
            || (view.asking.is_none()
                && self.focus != SOURCE
                && ctx.input.take_key(crate::ui::input::vk::ESCAPE))
        {
            self.plugins_open = false;
            self.focus = 0;
        }
        ctx.input.occluders.truncate(occluders);
        if let Some(q) = &view.asking {
            let (title, go) = if q.update {
                ("Update Plugin", "Update")
            } else {
                ("Install Plugin", "Install")
            };
            if let Some(b) = message_box(p, ctx, title, &q.text(), &[go, "Cancel"]) {
                self.plugin_requests.push(Ask::Answer { yes: b == 0 });
            }
        }
    }
}

/// A small button with an arrow up (`up`) or down; `true` when clicked.
fn move_button(p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, up: bool, enabled: bool) -> bool {
    let clicked = kit::button(p, ctx, r, "", enabled);
    let pal = *p.art.palette();
    let colour = if enabled {
        pal.label
    } else {
        pal.label_disabled
    };
    let k = p.scale;
    let a = Rect::new(
        r.x + r.w / 2.0 - 6.0 * k,
        r.y + r.h / 2.0 - 4.0 * k,
        12.0 * k,
        8.0 * k,
    );
    if up {
        kit::up_arrow(p, a, colour);
    } else {
        kit::down_arrow(p, a, colour);
    }
    clicked
}

/// A known world's second line: where it is, its server software, rules and how settled it is.
fn listed_line(w: &ListedRow) -> String {
    let mut line = format!("{}:{}   {}", w.host, w.port, w.emulator);
    for part in [&w.ruleset, &w.maturity].into_iter().flatten() {
        line.push_str("   ");
        line.push_str(part);
    }
    line
}

/// Whether a known world matches the search: its name or host holds every word of it.
fn matches(w: &ListedRow, search: &str) -> bool {
    let hay = format!("{} {}", w.name, w.host).to_lowercase();
    search
        .to_lowercase()
        .split_whitespace()
        .all(|word| hay.contains(word))
}

/// The PYREAL logo at the top left; where it was drawn.
fn logo(p: &mut Painter<'_>) -> Rect {
    let k = p.scale;
    let title = TextStyle::new(Family::Heading, 54.0, 0xFFFF_FFFF)
        .edge(0xFF15_3A70)
        .tracking(4.0);
    let title_w = p.text(&title, 40.0 * k, 24.0 * k, "PYREAL");
    let sub = TextStyle::new(Family::Numerals, 12.0, 0xFFEE_E1C5)
        .edge(0xFF00_0000)
        .tracking(4.0);
    let sub_w = p.text(&sub, 44.0 * k, 88.0 * k, "ASHERON'S CALL");
    Rect::new(
        40.0 * k,
        24.0 * k,
        title_w.max(4.0 * k + sub_w),
        64.0 * k + p.line_height(&sub),
    )
}

/// How tall the newer release's notice is, unscaled.
const NOTICE_H: f32 = 52.0;

/// The room between the notice and the row under it, unscaled: its glow and a clear margin.
const NOTICE_GAP: f32 = 30.0;

/// The notice's icon, and its side, unscaled.
pub const NOTICE_ICON: &str = "icon.update";
const NOTICE_ICON_SIDE: f32 = 28.0;

/// What the notice says above its bar or on its lines, its button's label, tip and request.
struct NoticeFace {
    says: String,
    /// What it says where that is too long for a line: a shorter line, or two.
    narrow: String,
    button: Option<(&'static str, String, FrontDoorRequest)>,
    /// How full the bar is, while there is one.
    bar: Option<f32>,
    /// Whether the button is the green one.
    go: bool,
}

impl NoticeFace {
    fn of(u: &UpdateNotice) -> Self {
        let v = &u.version;
        let out = format!("Pyreal {v} is available.");
        let narrow = match &u.stage {
            UpdateStage::Page | UpdateStage::Offered => format!("Pyreal {v}\nis available."),
            UpdateStage::Ready => format!("Pyreal {v}\nis ready."),
            UpdateStage::Downloading { .. } => format!("Downloading {v}"),
            UpdateStage::Preparing => format!("Preparing {v}"),
            UpdateStage::Stopping | UpdateStage::Failed { .. } => String::new(),
        };
        let face = |says, label, tip: &str, asks, go| Self {
            says,
            narrow: narrow.clone(),
            button: Some((label, tip.to_owned(), asks)),
            bar: None,
            go,
        };
        match &u.stage {
            UpdateStage::Page => face(
                out,
                "Download",
                "Opens the release page in your browser.",
                FrontDoorRequest::OpenUpdate,
                true,
            ),
            UpdateStage::Offered => face(
                out,
                "Update",
                "Downloads the update. Restart Pyreal to install it.",
                FrontDoorRequest::InstallUpdate,
                true,
            ),
            UpdateStage::Downloading { percent } => Self {
                bar: Some(f32::from(*percent) / 100.0),
                ..face(
                    format!("Downloading Pyreal {v}"),
                    "Cancel",
                    "Stops the download.",
                    FrontDoorRequest::CancelUpdate,
                    false,
                )
            },
            UpdateStage::Preparing => Self {
                bar: Some(1.0),
                ..face(
                    format!("Preparing Pyreal {v}"),
                    "Cancel",
                    "Stops the update.",
                    FrontDoorRequest::CancelUpdate,
                    false,
                )
            },
            UpdateStage::Stopping => Self {
                says: "Stopping the update...".to_owned(),
                narrow: String::new(),
                button: None,
                bar: None,
                go: false,
            },
            UpdateStage::Ready => face(
                format!("Pyreal {v} is ready."),
                "Restart",
                "Closes Pyreal, installs the update and opens it again.",
                FrontDoorRequest::RestartToUpdate,
                true,
            ),
            UpdateStage::Failed { why, again: true } => face(
                "The update failed.".to_owned(),
                "Try Again",
                why,
                FrontDoorRequest::InstallUpdate,
                true,
            ),
            UpdateStage::Failed { why, again: false } => face(
                "The update failed.".to_owned(),
                "Download",
                &format!("{why} You can download it from the website instead."),
                FrontDoorRequest::OpenUpdate,
                true,
            ),
        }
    }
}

/// The newer release's notice's contents across `r`, over its border of light: its icon, how far
/// the update is, and its button.
fn update_notice(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    u: &UpdateNotice,
    r: Rect,
    modal: bool,
    requests: &mut Vec<FrontDoorRequest>,
) {
    let k = p.scale;
    let face = NoticeFace::of(u);
    let side = NOTICE_ICON_SIDE * k;
    let mut x = r.x + 10.0 * k;
    if let Some(icon) = p.piece(NOTICE_ICON) {
        p.sprite(
            &icon,
            Rect::new(x, r.y + (r.h - side) / 2.0, side, side),
            0xFFFF_FFFF,
        );
        x += side + 8.0 * k;
    }
    let button = face
        .button
        .map(|(label, tip, asks)| (notice_button(p, r, label), label, tip, asks));
    let end = button.as_ref().map_or(r.right() - 14.0 * k, |b| b.0.x);
    let style = TextStyle::new(Family::Body, 14.0, ctx.colours.heading()).edge(0xFF00_0000);
    let room = end - x - 4.0 * k;
    let lines: Vec<&str> = if p.measure(&style, &face.says) <= room || face.narrow.is_empty() {
        vec![&face.says]
    } else {
        face.narrow.lines().collect()
    };
    let line_h = p.line_height(&style);
    let bar_h = if face.bar.is_some() { 12.0 * k } else { 0.0 };
    #[allow(clippy::cast_precision_loss)]
    let mut y = r.y + (r.h - line_h * lines.len() as f32 - bar_h) / 2.0;
    for line in &lines {
        p.text(&style, x, y, line);
        y += line_h;
    }
    if let Some(full) = face.bar {
        let track = Rect::new(x, y + 4.0 * k, room - 8.0 * k, 6.0 * k);
        p.fill(track, 0xC010_1820);
        p.fill(
            Rect::new(track.x, track.y, track.w * full, track.h),
            0xFFE0_B050,
        );
    }
    let Some((at, label, tip, asks)) = button else {
        return;
    };
    let pressed = if face.go {
        kit::button_go(p, ctx, at, label, !modal)
    } else {
        kit::button(p, ctx, at, label, !modal)
    };
    if pressed {
        requests.push(asks);
    }
    // Why it failed shows wherever the pointer is on the notice.
    let over = if matches!(u.stage, UpdateStage::Failed { .. }) {
        r
    } else {
        at
    };
    if !modal && ctx.input.hover(&over) {
        ctx.tip(tip, Vec::new());
    }
}

/// The notice's button in `r`, at its right end, as wide as `label` needs.
fn notice_button(p: &Painter<'_>, r: Rect, label: &str) -> Rect {
    let k = p.scale;
    let (w, h) = (kit::button_label_width(p, label) + 32.0 * k, 30.0 * k);
    Rect::new(r.right() - 14.0 * k - w, r.y + (r.h - h) / 2.0, w, h)
}

/// The world list's places: the newer release's notice when there is one, the client's button
/// row under it, Play Several and the sign-in under that, the list, and at the column's foot Report a
/// Bug, Release Notes and Quit.
struct ListLayout {
    row: Rect,
    several: Rect,
    sign: Rect,
    list: Rect,
    quit: Rect,
    notes: Rect,
    report: Rect,
    notice: Option<Rect>,
}

impl ListLayout {
    /// The places on a `screen` at `k`, the row and both panels lowered below the `logo` where
    /// the row would meet it. With a `notice` it takes the row's place, the row and the sign-in's
    /// column [`NOTICE_GAP`] under it; the list stays where it was.
    fn new(screen: (f32, f32), k: f32, logo: Rect, notice: bool) -> Self {
        let (sw, sh) = screen;
        let gap = 10.0 * k;
        let sign_x = sw - 420.0 * k;
        let row_h = 32.0 * k;
        let mut row_y = if sign_x < logo.right() + 24.0 * k {
            logo.bottom() + gap
        } else {
            140.0 * k - row_h - gap
        };
        // The list starts where Play Several would without a notice.
        let list_y = row_y + row_h + gap;
        let notice = notice.then(|| Rect::new(sign_x, row_y, 380.0 * k, NOTICE_H * k));
        if let Some(n) = notice {
            row_y = n.bottom() + NOTICE_GAP * k;
        }
        let top = row_y + row_h + gap;
        let several = Rect::new(sign_x, top, 380.0 * k, row_h);
        let sign_y = several.bottom() + gap;
        let sign = Rect::new(sign_x, sign_y, 380.0 * k, top + 330.0 * k - sign_y);
        let list_w = (sw * 0.45).max(360.0 * k).min(sign.x - 70.0 * k);
        let bottom = sh - 60.0 * k;
        let list = Rect::new(40.0 * k, list_y, list_w, bottom - list_y);
        // As wide as their labels need at full size, Quit with the rest of the room.
        let report = Rect::new(sign.x, bottom - 32.0 * k, 134.0 * k, 32.0 * k);
        let notes = Rect::new(report.right() + gap, report.y, 142.0 * k, report.h);
        let quit_x = notes.right() + gap;
        let quit = Rect::new(quit_x, report.y, sign.right() - quit_x, report.h);
        Self {
            row: Rect::new(sign_x, row_y, sign.w, row_h),
            several,
            sign,
            list,
            quit,
            notes,
            report,
            notice,
        }
    }
}

/// A world's second line: where it is, and the account last played there.
fn world_line(w: &WorldRow) -> String {
    match &w.account {
        Some(a) => format!("{}:{}   {a}", w.host, w.port),
        None => format!("{}:{}", w.host, w.port),
    }
}

#[cfg(test)]
mod explore_tests {
    use super::*;

    /// Behaviour: none (Pyreal's own: the front door's Explore panel)
    #[test]
    fn the_explore_panel_has_a_button_for_each_era_installed_and_one_for_end_of_retail_alone() {
        let names = |dats: &DatsView| -> Vec<&str> {
            explore_eras(dats).into_iter().map(|(n, _)| n).collect()
        };
        let mut dats = DatsView::default();
        assert!(names(&dats).is_empty(), "no files, no panel");
        dats.sets[DatsFolder::Original as usize].mark = DatsMark::Found;
        assert!(names(&dats).is_empty(), "nothing without the later files");
        dats.sets[DatsFolder::Original as usize].mark = DatsMark::Missing;
        dats.ready = true;
        assert_eq!(names(&dats), ["Explore"]);
        dats.sets[DatsFolder::Original as usize].mark = DatsMark::Found;
        assert_eq!(names(&dats), ["End of Retail", "1999"]);
        dats.sets[DatsFolder::Classic as usize].mark = DatsMark::Modified;
        assert_eq!(names(&dats), ["End of Retail", "2005", "1999"]);
    }
}

#[cfg(test)]
mod data_files_tests {
    use super::*;
    use crate::art_packs::{ArtPackRow, ArtPacksView};
    use crate::front_door::{DatsRow, DatsView};

    const DIM: u32 = 0xFFC8_D8E8;

    /// The glyphs of the Data Files panel drawn on a `screen` at `scale`, as (colour, place).
    fn drawn(
        scale: f32,
        screen: (f32, f32),
        dats: DatsView,
        packs: Option<ArtPacksView>,
    ) -> Vec<(u32, Rect)> {
        let art = crate::art::Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()));
        let colours = crate::ui::colours::Colours::default();
        let mut list = crate::draw::DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art: &art,
            scale,
            screen,
            fade: 1.0,
        };
        let mut input = crate::ui::input::InputFrame::default();
        let mut drag = None;
        let mut ctx = Ctx {
            kit: pyreal_ui_kit::widgets::Ctx {
                time: 0.0,
                dt: 1.0 / 60.0,
                input: &mut input,
                colours: &colours,
                hot: false,
            },
            drag: &mut drag,
            drops: Vec::new(),
            magic: Vec::new(),
            airborne: false,
            pad_family: pyreal_input::pad::PadFamily::default(),
        };
        let view = FrontDoorView {
            dats,
            can_browse: true,
            ..FrontDoorView::default()
        };
        let mut w = Worlds {
            art_packs: packs,
            ..Worlds::default()
        };
        w.data_files(&mut p, &mut ctx, &view, &mut Vec::new());
        list.quads.iter().map(|q| (q.colour, q.dst)).collect()
    }

    /// Every set found, each with a place and a note too long for a line.
    fn crowded() -> DatsView {
        let row = DatsRow {
            mark: DatsMark::Modified,
            place: Some("a folder with a long name/".repeat(12)),
            note: Some("These files have been changed. ".repeat(8)),
        };
        DatsView {
            folder: Some("/games".into()),
            ready: true,
            scanned: true,
            sets: [row.clone(), row.clone(), row.clone(), row],
            ..DatsView::default()
        }
    }

    /// The panel stays on the screen and its lines inside it at any scale, however long, with the
    /// art packs under the checklist and without.
    #[test]
    fn the_data_files_text_stays_inside_the_panel() {
        let packs = ArtPacksView {
            packs: vec![ArtPackRow {
                path: "/packs/a".into(),
                name: "A pack with a name long enough to reach the Remove button and past it"
                    .into(),
                bytes: 1 << 30,
                problem: Some("no manifest".into()),
            }],
            status: Some(format!(
                "The file could not be opened (the file at {} is not an art pack).",
                "/Users/someone/Library/Application_Support/Pyreal/packs/remastered_textures.zip"
            )),
            can_browse: true,
            ..ArtPacksView::default()
        };
        for (scale, screen) in [
            (1.0, (1280.0, 800.0)),
            (0.73, (1280.0, 800.0)),
            (1.5, (1920.0, 1080.0)),
        ] {
            for packs in [None, Some(packs.clone())] {
                let quads = drawn(scale, screen, crowded(), packs);
                let (top, bottom) = quads.iter().fold((f32::MAX, 0.0_f32), |(t, b), q| {
                    (t.min(q.1.y), b.max(q.1.bottom()))
                });
                assert!(
                    top >= 0.0 && bottom <= screen.1,
                    "{scale}: {top} to {bottom}"
                );
                let right = screen.0 / 2.0 + (320.0 - 16.0) * scale + 1.0;
                for tone in [WARN, DIM, SECONDARY] {
                    let mut glyphs = quads.iter().filter(|q| q.0 == tone).peekable();
                    assert!(glyphs.peek().is_some(), "{scale}: drawn");
                    for (_, g) in glyphs {
                        assert!(g.right() <= right, "{scale}: a glyph at {g:?} past {right}");
                    }
                }
            }
        }
    }

    /// Required is red only while the End of Retail files are not found and no scan is looking.
    #[test]
    fn required_is_red_until_it_is_met() {
        let red = |dats: DatsView| {
            drawn(1.0, (1280.0, 800.0), dats, None)
                .iter()
                .any(|q| q.0 == UNMET)
        };
        let mut dats = DatsView::default();
        assert!(red(dats.clone()));
        dats.scanning = Some((3, 1));
        assert!(!red(dats.clone()));
        dats.scanning = None;
        dats.sets[0].mark = DatsMark::Missing;
        assert!(red(dats.clone()));
        dats.sets[0].mark = DatsMark::Found;
        assert!(!red(dats));
    }

    #[test]
    fn the_status_line_says_how_the_scan_went() {
        let mut dats = DatsView::default();
        let says = |d: &DatsView| dats_status(d).0;
        assert_eq!(says(&dats), "Choose a folder to begin.");
        dats.folder = Some("/games".into());
        dats.scanning = Some((1, 10));
        assert_eq!(says(&dats), "Scanning... 1 folder, 10 data files");
        dats.scanning = None;
        dats.late = true;
        assert!(says(&dats).starts_with("Stopped after 5 seconds."));
        dats.late = false;
        assert!(says(&dats).starts_with("The End of Retail files were not found."));
        dats.sets[0].mark = DatsMark::Found;
        assert!(says(&dats).starts_with("Found 1 of 4 sets. The rest are"));
        dats.sets[2].mark = DatsMark::WrongVersion;
        assert_eq!(says(&dats), "Found 2 of 4 sets. 1 needs your attention.");
        for s in &mut dats.sets {
            s.mark = DatsMark::Found;
        }
        dats.late = true;
        assert_eq!(says(&dats), "Found all 4 sets of data files.");
    }
}

#[cfg(test)]
mod saved_password_tests {
    use super::*;

    fn kept() -> WorldRow {
        WorldRow {
            slug: "home".into(),
            name: "Home".into(),
            host: "127.0.0.1".into(),
            port: 9000,
            account: Some("lark".into()),
            password_saved: true,
            accounts: vec![kept_account("lark", true)],
        }
    }

    fn kept_account(name: &str, password_saved: bool) -> KeptAccount {
        KeptAccount {
            name: name.into(),
            password_saved,
        }
    }

    /// A folder picked with Browse shows in its field, though the view that first follows the
    /// request still holds the folder from before.
    #[test]
    fn a_picked_folder_shows_in_its_field_the_first_time() {
        let of = |folder: &str| DatsView {
            folder: Some(folder.into()),
            ..DatsView::default()
        };
        let mut w = Worlds::default();
        w.fill_dats(&of("/before"));
        w.dats_folder = "/typed".into();
        w.fill_dats(&of("/before"));
        assert_eq!(
            w.dats_folder, "/typed",
            "typing is kept while the host's folder stands"
        );
        w.fill_dats(&of("/picked"));
        assert_eq!(w.dats_folder, "/picked");
    }

    #[test]
    fn a_kept_password_shows_as_dots_and_signs_in_with_none_typed() {
        let mut w = Worlds::default();
        w.fill_for(&kept());
        assert_eq!(w.password, SAVED);
        assert!(w.remember);
        let mut asked = Vec::new();
        w.sign_in(&kept(), &mut asked);
        let [FrontDoorRequest::SignIn {
            password, remember, ..
        }] = asked.as_slice()
        else {
            panic!("{asked:?}");
        };
        assert!(
            password.is_empty() && *remember,
            "the host reads the kept one"
        );
    }

    #[test]
    fn typing_replaces_the_dots() {
        let mut w = Worlds::default();
        w.fill_for(&kept());
        w.password.push('x');
        w.typed("lark", SAVED, &[]);
        assert_eq!(w.password, "x");
        w.password.push('y');
        w.typed("lark", "x", &[]);
        assert_eq!(w.password_to_send(), "xy");
        // A deletion clears them.
        w.fill_for(&WorldRow {
            slug: "other".into(),
            ..kept()
        });
        w.password.pop();
        w.typed("lark", SAVED, &[]);
        assert_eq!(w.password, "");
    }

    #[test]
    fn unticking_remember_or_another_account_clears_the_dots() {
        let mut w = Worlds::default();
        w.fill_for(&kept());
        w.set_remember(false);
        assert_eq!((w.password.as_str(), w.remember), ("", false));
        let mut w = Worlds::default();
        w.fill_for(&kept());
        w.account = "wren".into();
        w.typed("lark", SAVED, &[]);
        assert_eq!(w.password, "");
        let none = WorldRow {
            password_saved: false,
            ..kept()
        };
        w.fill_for(&none);
        assert_eq!((w.password.as_str(), w.remember), ("", false));
    }
}

#[cfg(test)]
mod kept_account_tests {
    use super::*;

    fn kept(name: &str, password_saved: bool) -> KeptAccount {
        KeptAccount {
            name: name.into(),
            password_saved,
        }
    }

    fn home() -> WorldRow {
        WorldRow {
            slug: "home".into(),
            name: "Home".into(),
            host: "127.0.0.1".into(),
            port: 9000,
            account: Some("lark".into()),
            password_saved: true,
            accounts: vec![kept("lark", true), kept("Wren", true), kept("finch", false)],
        }
    }

    /// Another account kept for the world, typed in any case or picked from the list, shows its
    /// kept password's dots and signs in with none typed; one with no kept password asks for it.
    #[test]
    fn another_kept_account_typed_or_picked_shows_its_dots() {
        let world = home();
        let mut w = Worlds::default();
        w.fill_for(&world);
        w.account = "wren".into();
        w.typed("lark", SAVED, &world.accounts);
        assert_eq!((w.password.as_str(), w.remember), (SAVED, true));
        let mut asked = Vec::new();
        w.sign_in(&world, &mut asked);
        let [FrontDoorRequest::SignIn {
            account,
            password,
            remember,
            ..
        }] = asked.as_slice()
        else {
            panic!("{asked:?}");
        };
        assert_eq!(
            (account.as_str(), password.as_str(), *remember),
            ("wren", "", true)
        );
        w.fill_for(&world);
        w.account = "finch".into();
        w.typed("lark", SAVED, &world.accounts);
        assert_eq!(w.password, "", "finch's password is not kept");
        w.pick_account(&world.accounts[1]);
        assert_eq!((w.account.as_str(), w.password.as_str()), ("Wren", SAVED));
        // Deleting the dots leaves the box empty while the account stays.
        w.password.pop();
        w.typed("Wren", SAVED, &world.accounts);
        assert_eq!(w.password, "");
        w.pick_account(&world.accounts[2]);
        assert_eq!((w.account.as_str(), w.password.as_str()), ("finch", ""));
    }

    fn character(world: &str, account: &str) -> CharacterRow {
        CharacterRow {
            world_slug: world.into(),
            world: world.into(),
            account: account.into(),
            name: format!("{account} of {world}"),
            ..CharacterRow::default()
        }
    }

    /// Play Several says how to add another account's characters until a world has two.
    #[test]
    fn the_one_account_line_shows_until_a_world_has_two_accounts() {
        assert!(!one_account_each(&[]));
        let mut chars = vec![character("home", "admin"), character("away", "lark")];
        chars.push(character("home", "ADMIN"));
        assert!(one_account_each(&chars));
        chars.push(character("home", "wren"));
        assert!(!one_account_each(&chars));
    }
}

#[cfg(test)]
mod form_tests {
    use super::*;

    fn ready(name: &str, host: &str, port: &str) -> bool {
        WorldForm {
            slug: None,
            name: name.into(),
            host: host.into(),
            port: port.into(),
        }
        .ready()
    }

    /// Save waits for a name, a host and a port from 1 to 65535.
    #[test]
    fn save_waits_for_a_name_a_host_and_a_port() {
        assert!(ready("Home", "localhost", "9000"));
        assert!(ready("Home", "localhost", " 65535 "));
        assert!(!ready("", "localhost", "9000"));
        assert!(!ready("  ", "localhost", "9000"));
        assert!(!ready("Home", "", "9000"));
        assert!(!ready("Home", "localhost", ""));
        assert!(!ready("Home", "localhost", "0"));
        assert!(!ready("Home", "localhost", "65536"));
        assert!(!ready("Home", "localhost", "90a"));
    }

    /// A known world matches a search when its name or host holds every word of it.
    #[test]
    fn the_search_matches_every_word_in_the_name_or_host() {
        let w = ListedRow {
            name: "Frostfell PvE".into(),
            host: "play.frostfell.example".into(),
            ..ListedRow::default()
        };
        assert!(matches(&w, ""));
        assert!(matches(&w, "frost"));
        assert!(matches(&w, "PVE frostfell"));
        assert!(matches(&w, "play.frost"));
        assert!(!matches(&w, "frost pk"));
    }
}

#[cfg(test)]
mod list_layout_tests {
    use super::*;

    /// Whether `a` and `b` share any area.
    fn meet(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    /// The client's buttons sit in a row above the sign-in, clear of the logo and the panels, on
    /// small and large windows at every scale they offer, Mac Retina sizes included.
    #[test]
    fn the_client_buttons_sit_above_the_sign_in_clear_of_the_logo() {
        let art = crate::art::Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()));
        let mut lowered = false;
        for screen in [
            (640.0, 480.0),
            (800.0, 600.0),
            (600.0, 1080.0),
            (700.0, 1080.0),
            (1024.0, 768.0),
            (1280.0, 720.0),
            (1280.0, 800.0),
            (1920.0, 1080.0),
            (2560.0, 1600.0),
            (2880.0, 1800.0),
            (3024.0, 1964.0),
            (3840.0, 2160.0),
        ] {
            for step in crate::scale::STEPS {
                if !crate::scale::offered(step, screen) {
                    continue;
                }
                let k = (screen.1 / 1080.0).clamp(0.5, 1.0) * step;
                let mut list = crate::draw::DrawList::default();
                let mut p = Painter {
                    list: &mut list,
                    art: &art,
                    scale: k,
                    screen,
                    fade: 1.0,
                };
                let logo = logo(&mut p);
                for notice in [false, true] {
                    let at = ListLayout::new(screen, k, logo, notice);
                    let case = format!("{screen:?} at {step}, notice {notice}");
                    assert!(!meet(at.row, logo), "{case}: the row meets the logo");
                    assert!(
                        at.row.bottom() < at.several.y && at.several.bottom() < at.sign.y,
                        "{case}: Play Several is not between the row and the sign-in"
                    );
                    assert!(
                        (at.several.x - at.sign.x).abs() < 0.01
                            && (at.several.w - at.sign.w).abs() < 0.01,
                        "{case}: Play Several is not as wide as the sign-in"
                    );
                    assert!(
                        kit::button_label_width(&p, SEVERAL_TITLE) < at.several.w,
                        "{case}: Play Several's label fits"
                    );
                    assert!(
                        at.sign.y + 272.0 * k < at.sign.bottom(),
                        "{case}: Log In is off the sign-in"
                    );
                    assert!(
                        !meet(at.row, at.list) && (notice || at.row.bottom() < at.list.y),
                        "{case}: the row meets the list"
                    );
                    assert!(!meet(at.list, logo) && !meet(at.sign, logo), "{case}");
                    assert!(
                        at.row.y >= 0.0 && at.row.right() <= screen.0,
                        "{case}: off screen"
                    );
                    let cw = (at.row.w - 20.0 * k) / 3.0;
                    assert!(
                        kit::button_label_width(&p, "Data Files") < cw,
                        "{case}: the labels fit"
                    );
                    assert!(
                        at.report.right() < at.notes.x && at.notes.right() < at.quit.x,
                        "{case}: Release Notes is not between Report a Bug and Quit"
                    );
                    for (label, r) in [
                        ("Report a Bug", at.report),
                        (release_notes::TITLE, at.notes),
                        ("Quit", at.quit),
                    ] {
                        assert!(
                            !meet(r, at.list) && !meet(r, at.sign),
                            "{case}: {label} meets a panel"
                        );
                        // Full size inside the button's ends, a little smaller on the least window.
                        let ends = if screen.0 < 800.0 && k < 0.55 {
                            0.0
                        } else {
                            27.2 * k
                        };
                        assert!(
                            kit::button_label_width(&p, label) <= r.w - ends,
                            "{case}: {label}'s label fits"
                        );
                    }
                    if let Some(n) = at.notice {
                        assert!(
                            !meet(n, logo) && n.y >= 0.0 && n.right() <= screen.0,
                            "{case}: the notice meets the logo or leaves the screen"
                        );
                        assert!(
                            (n.x - at.row.x).abs() < 0.01
                                && (n.w - at.row.w).abs() < 0.01
                                && n.bottom() + pyreal_ui_kit::glow_border::REACH * k < at.row.y,
                            "{case}: the notice or its glow is not clear above the row"
                        );
                    }
                    assert_eq!(at.notice.is_some(), notice, "{case}");
                    lowered |= at.row.y > logo.bottom();
                }
            }
        }
        assert!(lowered, "a narrow window lowers the row below the logo");
    }
}

#[cfg(test)]
mod update_notice_tests {
    use super::*;

    /// The interface's own pieces, read once for a test.
    fn art() -> crate::art::Art {
        crate::art::Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()))
    }

    /// The world list drawn once with `art` on a `screen` at `k` with the pointer pressed at
    /// `click`: what the player asked, the list's state after, and where the panels stood.
    fn frame(
        art: &crate::art::Art,
        screen: (f32, f32),
        k: f32,
        update: Option<&str>,
        signing_in: bool,
        click: Option<(f32, f32)>,
    ) -> (Vec<FrontDoorRequest>, Worlds, ListLayout) {
        let update = update.map(|v| UpdateNotice {
            version: v.into(),
            stage: UpdateStage::Page,
        });
        frame_at(art, screen, k, update, signing_in, click)
    }

    /// [`frame`] with the whole notice given.
    fn frame_at(
        art: &crate::art::Art,
        screen: (f32, f32),
        k: f32,
        update: Option<UpdateNotice>,
        signing_in: bool,
        click: Option<(f32, f32)>,
    ) -> (Vec<FrontDoorRequest>, Worlds, ListLayout) {
        let colours = crate::ui::colours::Colours::default();
        let mut list = crate::draw::DrawList::default();
        let mut p = Painter {
            list: &mut list,
            art,
            scale: k,
            screen,
            fade: 1.0,
        };
        let mut input = crate::ui::input::InputFrame::default();
        if let Some(at) = click {
            input.mouse = at;
            input.pressed[0] = true;
        }
        let mut drag = None;
        let mut ctx = Ctx {
            kit: pyreal_ui_kit::widgets::Ctx {
                time: 0.0,
                dt: 1.0 / 60.0,
                input: &mut input,
                colours: &colours,
                hot: false,
            },
            drag: &mut drag,
            drops: Vec::new(),
            magic: Vec::new(),
            airborne: false,
            pad_family: pyreal_input::pad::PadFamily::default(),
        };
        let worlds = if signing_in {
            vec![WorldRow {
                slug: "w".into(),
                name: "World".into(),
                host: "localhost".into(),
                port: 9000,
                ..WorldRow::default()
            }]
        } else {
            Vec::new()
        };
        let view = FrontDoorView {
            worlds,
            dats: DatsView {
                ready: true,
                ..DatsView::default()
            },
            update: update.clone(),
            ..FrontDoorView::default()
        };
        let mut requests = Vec::new();
        let mut w = Worlds::default();
        w.frame(
            &mut p,
            &mut ctx,
            &view,
            &mut requests,
            &mut crate::ui::Outcome::default(),
        );
        let logo = logo(&mut p);
        (
            requests,
            w,
            ListLayout::new(screen, k, logo, update.is_some()),
        )
    }

    /// The notice's button with `art` on a `screen` at `k`, where it was drawn at `r`.
    fn button(art: &crate::art::Art, screen: (f32, f32), k: f32, r: Rect) -> Rect {
        button_of(art, screen, k, r, "Download")
    }

    fn button_of(art: &crate::art::Art, screen: (f32, f32), k: f32, r: Rect, label: &str) -> Rect {
        let mut list = crate::draw::DrawList::default();
        let p = Painter {
            list: &mut list,
            art,
            scale: k,
            screen,
            fade: 1.0,
        };
        notice_button(&p, r, label)
    }

    /// Whether `a` and `b` share any area.
    fn meet(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    fn centre(r: Rect) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    /// The notice sits at the top of the sign-in's column at its width, with the row, Play Several,
    /// the sign-in and Explore lower by it and [`NOTICE_GAP`], the list where it was, and the
    /// buttons at the column's foot still clear under them, at 100%, 150% and 200% on the windows
    /// that offer them, with a world to sign in to and with none.
    #[test]
    fn the_notice_sits_above_the_row_and_moves_the_column_down_at_each_scale() {
        let art = art();
        let mut cases = 0;
        for screen in [
            (800.0, 600.0),
            (1024.0, 768.0),
            (1280.0, 720.0),
            (1280.0, 800.0),
            (1366.0, 768.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (2560.0, 1600.0),
            (2880.0, 1800.0),
            (3024.0, 1964.0),
            (3840.0, 2160.0),
        ] {
            for step in [1.0, 1.5, 2.0] {
                if !crate::scale::offered(step, screen) {
                    continue;
                }
                let k = (screen.1 / 1080.0).clamp(0.5, 1.0) * step;
                for signing_in in [true, false] {
                    let case = format!("{screen:?} at {step}, signing in {signing_in}");
                    let (_, w, at) = frame(&art, screen, k, Some("0.6.0"), signing_in, None);
                    let (_, alone, before) = frame(&art, screen, k, None, signing_in, None);
                    let n = w.notice_drawn.expect(&case);
                    assert_eq!(Some(n), at.notice, "{case}");
                    assert!(
                        (n.x - at.sign.x).abs() < 0.01 && (n.w - at.sign.w).abs() < 0.01,
                        "{case}: the notice {n:?} is not in line with the column"
                    );
                    assert!(
                        (n.y - before.row.y).abs() < 0.01,
                        "{case}: the notice is not where the row was"
                    );
                    let shift = n.h + NOTICE_GAP * k;
                    for (name, now, was) in [
                        ("row", at.row, before.row),
                        ("Play Several", at.several, before.several),
                        ("sign-in", at.sign, before.sign),
                    ] {
                        assert!(
                            (now.y - was.y - shift).abs() < 0.01 && (now.x - was.x).abs() < 0.01,
                            "{case}: the {name} did not move down by the notice"
                        );
                    }
                    assert_eq!(at.list, before.list, "{case}: the notice moved the list");
                    assert!(
                        !meet(n, at.list) && !meet(at.sign, at.list),
                        "{case}: the column meets the list"
                    );
                    let explore = w.explore_drawn.expect(&case);
                    let was = alone.explore_drawn.expect(&case);
                    assert!(
                        (explore.y - was.y - shift).abs() < 0.01
                            && explore.bottom() + 10.0 * k <= at.quit.y,
                        "{case}: Explore did not move down with the sign-in or meets Quit"
                    );
                    assert_eq!(alone.notice_drawn, None, "{case}");
                    let open = button(&art, screen, k, n);
                    assert!(
                        open.x > n.x + 200.0 * k && open.right() <= n.right(),
                        "{case}: the Download button {open:?} is off the notice"
                    );
                    cases += 1;
                }
            }
        }
        assert!(cases >= 30, "{cases}");
    }

    /// The notice shows only while a newer release is known, and its button asks the host to
    /// open the release page.
    #[test]
    fn the_notice_shows_only_for_a_newer_release_and_its_button_asks_the_host() {
        let art = art();
        let (screen, k) = ((1280.0, 800.0), 800.0 / 1080.0);
        let (none, w, _) = frame(&art, screen, k, Some("0.6.0"), true, None);
        assert!(none.is_empty());
        let r = w.notice_drawn.expect("a newer release is known");
        let open = button(&art, screen, k, r);
        let (asked, ..) = frame(&art, screen, k, Some("0.6.0"), true, Some(centre(open)));
        assert_eq!(asked, [FrontDoorRequest::OpenUpdate]);
        // With nothing newer there is no notice to press.
        let (asked, w, _) = frame(&art, screen, k, None, true, Some(centre(open)));
        assert!(asked.is_empty());
        assert_eq!(w.notice_drawn, None);
    }

    /// Each step of an update has the button for what comes next, on the smallest window too, and
    /// one being stopped has none.
    #[test]
    fn each_step_of_an_update_asks_for_what_comes_next() {
        use FrontDoorRequest as Ask;
        let art = art();
        let failed = |again| UpdateStage::Failed {
            why: "Why.".into(),
            again,
        };
        for (stage, label, asks) in [
            (UpdateStage::Offered, "Update", Some(Ask::InstallUpdate)),
            (
                UpdateStage::Downloading { percent: 40 },
                "Cancel",
                Some(Ask::CancelUpdate),
            ),
            (UpdateStage::Preparing, "Cancel", Some(Ask::CancelUpdate)),
            (UpdateStage::Stopping, "Cancel", None),
            (UpdateStage::Ready, "Restart", Some(Ask::RestartToUpdate)),
            (failed(true), "Try Again", Some(Ask::InstallUpdate)),
            (failed(false), "Download", Some(Ask::OpenUpdate)),
        ] {
            for screen in [(800.0, 600.0), (1920.0, 1080.0)] {
                let k = screen.1 / 1080.0;
                let notice = UpdateNotice {
                    version: "0.7.0 Preview 2".into(),
                    stage: stage.clone(),
                };
                let (_, w, _) = frame_at(&art, screen, k, Some(notice.clone()), true, None);
                let r = w.notice_drawn.expect("the notice");
                let at = button_of(&art, screen, k, r, label);
                assert!(at.x > r.x + 150.0 * k, "{stage:?}: no room for its words");
                let (asked, ..) = frame_at(&art, screen, k, Some(notice), true, Some(centre(at)));
                assert_eq!(asked, Vec::from_iter(asks.clone()), "{stage:?}");
            }
        }
    }

    /// Release Notes opens its window and asks the host for the notes, with a newer release out or
    /// not.
    #[test]
    fn release_notes_opens_its_window_and_asks_for_the_notes() {
        let art = art();
        let (screen, k) = ((1280.0, 800.0), 800.0 / 1080.0);
        for update in [None, Some("0.6.0")] {
            let (.., at) = frame(&art, screen, k, update, true, None);
            let (asked, w, _) = frame(&art, screen, k, update, true, Some(centre(at.notes)));
            assert_eq!(asked, [FrontDoorRequest::ReadReleaseNotes], "{update:?}");
            assert!(w.release_notes.open, "{update:?}");
        }
    }

    /// On the smallest window, 800 by 600, the notice and its button still fit.
    #[test]
    fn the_notice_fits_the_smallest_window() {
        let art = art();
        let (screen, k) = ((800.0, 600.0), 600.0 / 1080.0);
        let (_, w, _) = frame(&art, screen, k, Some("0.6.0"), true, None);
        let r = w.notice_drawn.expect("a newer release is known");
        let open = button(&art, screen, k, r);
        let (asked, ..) = frame(&art, screen, k, Some("0.6.0"), true, Some(centre(open)));
        assert_eq!(asked, [FrontDoorRequest::OpenUpdate]);
    }

    /// The notice's icon is one of the interface's own pieces.
    #[test]
    fn the_notice_s_icon_is_a_piece() {
        let art = art();
        for k in [1.0, 1.5, 2.0] {
            assert!(art.piece(NOTICE_ICON, k).is_some(), "{k}");
        }
    }
}
