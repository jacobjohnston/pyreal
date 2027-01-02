//! The screens before the world: character select, which is the first screen, and character
//! creation ([`crate::ui::creation`]), drawn over a view of the world.
//!
//! Character select is the title and the lobby in one: the client's name and the world it
//! reached, the world's news, the characters with the selected one standing in the middle, and
//! the ways on: log in, create, delete or restore, and exit. Character select and creation have
//! the switch between full screen and a window at their top right, where the host can make the
//! window full screen; Alt and Enter switch it too.

use pyreal_client_contract::pregame::{names_character, CharacterAction};
use pyreal_primitives::ObjectId;

use crate::art::Family;
use crate::draw::{with_alpha, Rect, WHITE};
use crate::options::HorizonOptions;
use crate::ui::game::GameState;
use crate::ui::input::vk;
use crate::ui::kit::{self, Ctx, WindowState};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::{colours, Outcome, Screen};

/// The screens' state before the world.
#[derive(Debug, Default)]
pub struct Pregame {
    /// The selected character, by its place in the list.
    pub selected: usize,
    /// A log-on or deletion awaiting the player's yes.
    confirm: Option<Confirm>,
    /// Where the automatic log-in has got to, and when it last moved.
    auto: AutoLogin,
    /// When the current screen came up, for its fade-in.
    shown_at: f64,
    last_screen: Option<Screen>,
    /// How far the world's news and the character list are scrolled.
    news_scroll: f32,
    /// Whether the news has come back to its top for the plugin's notice it shows.
    notice_shown: bool,
    /// Each character held for deletion: its seconds left as the list gave them, and when, so
    /// the countdown runs every frame.
    deleting: std::collections::HashMap<u32, (f64, f64)>,
    list_scroll: f32,
    /// Where the selected character stands this frame, and the mark in the draw list it is
    /// drawn over, while character select shows one.
    pub doll: Option<(Rect, usize)>,
    /// How far the player has turned the selected character.
    pub doll_turn: crate::ui::turn::Turn,
    /// Character select says, in place of the selected character, how to see it this frame.
    pub no_look_shown: bool,
    /// The character being made, while the creation screen is up.
    pub creation: Option<crate::ui::creation::Creation>,
    /// What creation is made from: the world's creation tables and their texts. `None` where the
    /// files hold none, and character select offers no creation.
    pub creation_source: Option<CreationSource>,
    /// Whether the screens before any world are there to go back to.
    pub front_door: bool,
}

/// The world's creation tables and the texts they name.
pub type CreationSource = (
    std::rc::Rc<pyreal_chargen::CreationTables>,
    std::rc::Rc<pyreal_chargen::CreationTexts>,
);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Confirm {
    LogIn(ObjectId, String),
    Delete(ObjectId, String),
    Restore(ObjectId, String),
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct AutoLogin {
    step: u8,
    at: f64,
}

/// The client's name, as character select and its footer show it.
const PRODUCT_NAME: &str = "Pyreal";

/// The version at the foot of the pre-game screens: the running client's, as its host names it.
/// With the own art the version alone (the mark names the client), else the name and the version.
fn version_line(own_art: bool, state: &GameState) -> String {
    if own_art {
        state.client_version.clone()
    } else {
        format!("{PRODUCT_NAME} {}", state.client_version)
    }
}

/// A layout's anchor: `(x, y)` in thousandths of the screen, with the widget's `alignment` point
/// (0-8, top-left to bottom-right) placed there. Returns the widget's top-left.
#[must_use]
pub fn anchor(
    screen: (f32, f32),
    per_mille: (f32, f32),
    alignment: u8,
    size: (f32, f32),
) -> (f32, f32) {
    let (ax, ay) = (
        screen.0 * per_mille.0 / 1000.0,
        screen.1 * per_mille.1 / 1000.0,
    );
    let fx = f32::from(alignment % 3) / 2.0;
    let fy = f32::from(alignment / 3) / 2.0;
    (ax - size.0 * fx, ay - size.1 * fy)
}

/// The line, in layout units from the top, the world's name and the character count stand on.
const COUNT_LINE: f32 = 160.0;

/// Shown where the selected character would stand when its look is not known yet.
pub const NO_LOOK: &str = "Enter the world with this character once to see it here.";

/// Where character select puts its parts on a screen of `screen` at `scale`: the news on the
/// left, the characters and their buttons on the right, the selected character between.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LobbyLayout {
    pub news: Rect,
    pub list: Rect,
    pub log_in: Rect,
    pub create: Rect,
    pub delete: Rect,
    pub exit: Rect,
    pub doll: Rect,
}

impl LobbyLayout {
    #[must_use]
    pub fn new(screen: (f32, f32), k: f32) -> Self {
        let (sw, sh) = screen;
        let top = 196.0 * k;
        // The bottom stripe holds the buttons; everything else stops above it.
        let stripe = sh - 110.0 * k;
        let bottom = stripe + 54.0 * k;
        let news_w = (sw * 0.3).clamp(260.0 * k, 480.0 * k);
        // As far above the lower band as it starts below the upper one (which ends at 180).
        let news = Rect::new(40.0 * k, top, news_w, stripe - (top - 180.0 * k) - top);
        let list_w = 360.0 * k;
        let buttons_h = 2.0 * 34.0 * k + 10.0 * k;
        let list = Rect::new(
            sw - list_w - 40.0 * k,
            top,
            list_w,
            bottom - top - buttons_h - 12.0 * k,
        );
        let log_in = Rect::new(list.x, stripe + 12.0 * k, list.w, 34.0 * k);
        let half = (list.w - 10.0 * k) / 2.0;
        let create = Rect::new(list.x, log_in.bottom() + 8.0 * k, half, 30.0 * k);
        let delete = Rect::new(create.right() + 10.0 * k, create.y, half, 30.0 * k);
        let exit = Rect::new(news.x, create.y, 120.0 * k, create.h);
        let doll_x = news.right() + 20.0 * k;
        let doll = Rect::new(
            doll_x,
            150.0 * k,
            (list.x - 20.0 * k - doll_x).max(0.0),
            bottom - 150.0 * k,
        );
        Self {
            news,
            list,
            log_in,
            create,
            delete,
            exit,
            doll,
        }
    }
}

/// The button beside the news panel's heading that closes a plugin's notice; `true` when pressed.
/// `inset` is the panel `r`'s from its right and top edges.
fn dismiss_button(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    inset: (f32, f32),
    enabled: bool,
) -> bool {
    let k = p.scale;
    let (w, h) = (84.0 * k, kit::button_height(p, 26.0 * k));
    let at = Rect::new(r.right() - inset.0 - w, r.y + inset.1, w, h);
    if ctx.over_quiet(&at) {
        ctx.tip("Dismiss", vec!["Closes the plugin's notice.".to_owned()]);
    }
    kit::button(p, ctx, at, "Dismiss", enabled)
}

/// `name` as a character's card shows it in `room` screen pixels: smaller where it does not fit at
/// its own size, down to 13 points, and cut only where it does not fit even then.
fn fit_name(p: &Painter<'_>, mut style: TextStyle, name: &str, room: f32) -> (TextStyle, String) {
    while style.points > 13.0 && p.measure(&style, name) > room {
        style.points -= 1.0;
    }
    let name = p.fit(&style, name, room);
    (style, name)
}

impl Pregame {
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        screen: &mut Screen,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        options: &HorizonOptions,
        out: &mut Outcome,
    ) {
        if self.last_screen.as_ref() != Some(screen) {
            self.last_screen = Some(screen.clone());
            self.shown_at = ctx.time;
            self.notice_shown = false;
        }
        if state.entering && *screen != Screen::Entering {
            *screen = Screen::Entering;
        }
        if options.auto_login {
            self.drive_auto_login(screen, ctx, state, options, out);
        }
        self.doll = None;
        self.no_look_shown = false;
        match screen {
            Screen::Lobby => self.lobby(screen, p, ctx, state, out),
            Screen::Entering => self.entering(p, ctx, state),
            Screen::Creation => self.creating(screen, p, ctx, state, out),
            Screen::Game | Screen::Worlds | Screen::Explore => {}
        }
        // Not over a question character select is asking.
        if matches!(screen, Screen::Lobby | Screen::Creation) && self.confirm.is_none() {
            full_screen_switch(p, ctx, state, out);
        }
        self.footer(p, ctx, state);
    }

    /// The creation screen: the wizard, and the way back to character select or on into the
    /// world.
    fn creating(
        &mut self,
        screen: &mut Screen,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let Some(creation) = self.creation.as_mut() else {
            *screen = Screen::Lobby;
            return;
        };
        if creation.follow_server(state, out) {
            self.creation = None;
            out.requests
                .push(pyreal_client_contract::UiRequest::CharacterCreation(false));
            *screen = Screen::Entering;
            return;
        }
        if creation.frame(p, ctx, state, out) == Some(false) {
            self.creation = None;
            out.requests
                .push(pyreal_client_contract::UiRequest::CharacterCreation(false));
            *screen = Screen::Lobby;
        }
    }

    /// Where the creation screen shows the character's model this frame.
    #[must_use]
    pub fn creation_preview(&self) -> Option<(Rect, &crate::ui::creation::Creation)> {
        let c = self.creation.as_ref()?;
        Some((c.preview?, c))
    }

    /// The scripted path a player's clicks would take: the first character (or the one named),
    /// Enter, Yes. Each step waits a moment so a capture can catch it.
    fn drive_auto_login(
        &mut self,
        screen: &mut Screen,
        ctx: &Ctx<'_>,
        state: &GameState,
        options: &HorizonOptions,
        out: &mut Outcome,
    ) {
        // Not before the server has finished with the data files, as Enter and Create wait.
        if state.connect_phase != crate::ui::game::ConnectPhase::Ready {
            return;
        }
        let wait = ctx.time - self.auto.at;
        // A character to make, when the account has none of that name: made as the Create
        // button and the wizard's Create make one, with the wizard's first choices. A privileged
        // account's character is listed with a mark before its name, and is still the one named.
        let make = options
            .create_character
            .as_deref()
            .filter(|n| !state.characters.iter().any(|c| names_character(&c.name, n)));
        if let (Some(name), 0, Screen::Lobby) = (make, self.auto.step, &*screen) {
            if (options.immediate_entry || wait > 1.5) && state.free_slot.is_some() {
                if let Some((tables, texts)) = self.creation_source.clone() {
                    let mut c = crate::ui::creation::Creation::new(
                        tables,
                        texts,
                        state.account_has_tod,
                        state.chargen_response_notices,
                    );
                    out.requests
                        .push(pyreal_client_contract::UiRequest::CharacterCreation(true));
                    c.create_now(name, state, out);
                    self.creation = Some(c);
                    *screen = Screen::Creation;
                    self.auto = AutoLogin {
                        step: 2,
                        at: ctx.time,
                    };
                }
            }
            return;
        }
        match (self.auto.step, &*screen) {
            (0, Screen::Lobby)
                if (options.immediate_entry || wait > 1.5) && !state.characters.is_empty() =>
            {
                let wanted = options
                    .start_character
                    .as_deref()
                    .or(options.create_character.as_deref());
                let found = wanted.and_then(|n| {
                    state
                        .characters
                        .iter()
                        .position(|c| names_character(&c.name, n))
                });
                if found.is_none() && options.only_named {
                    // The character is gone from the account: the player chooses.
                    self.auto = AutoLogin {
                        step: 2,
                        at: ctx.time,
                    };
                    return;
                }
                let index = found.unwrap_or(0);
                self.selected = index;
                if let Some(c) = state.characters.get(index) {
                    self.confirm = Some(Confirm::LogIn(c.id, c.name.clone()));
                }
                self.auto = AutoLogin {
                    step: 1,
                    at: ctx.time,
                };
            }
            (1, Screen::Lobby) if options.immediate_entry || wait > 1.0 => {
                if let Some(Confirm::LogIn(id, _)) = self.confirm.take() {
                    out.character_actions.push(CharacterAction::LogOn(id));
                    *screen = Screen::Entering;
                }
                self.auto = AutoLogin {
                    step: 2,
                    at: ctx.time,
                };
            }
            _ => {}
        }
    }

    fn fade(&self, ctx: &Ctx<'_>) -> f32 {
        crate::ui::narrow(((ctx.time - self.shown_at) / 0.35).min(1.0))
    }

    /// The client's name, drawn large in the heading font with the title glow, and the world
    /// it reached under it.
    fn title(&self, p: &mut Painter<'_>, ctx: &Ctx<'_>, state: &GameState) {
        let k = p.scale;
        let big = TextStyle::new(Family::Heading, 68.0, 0xFFFF_FFFF)
            .edge(0xFF15_3A70)
            .tracking(4.0);
        let name = PRODUCT_NAME.to_uppercase();
        let (x, y) = (40.0 * k, 22.0 * k);
        // With the interface's own art: the client's name centred in the top shade, then the
        // world.
        if p.art.has_piece("brand.mark") {
            let (sw, _) = p.screen;
            let band = 180.0 * k;
            let w = p.measure(&big, &name);
            let line = Rect::new(sw / 2.0 - w / 2.0, 0.0, w, band);
            p.text(&big, line.x, p.text_top(&big, line.y, line.h), &name);
            self.world_line(p, ctx, state, 40.0 * k, COUNT_LINE * k, true);
            return;
        }
        p.text(&big, x, y, &name);
        let sub = TextStyle::new(Family::Numerals, 12.0, 0xFFEE_E1C5)
            .edge(0xFF00_0000)
            .tracking(4.0);
        // A plain apostrophe: the heading face has no curly one.
        p.text(&sub, x + 4.0 * k, y + 74.0 * k, "ASHERON'S CALL");
        self.world_line(p, ctx, state, x, y + 104.0 * k, false);
    }

    /// The world's name and whether it answers, at `(x, wy)`; with the interface's own art a
    /// larger marker and no character count (the list carries it).
    fn world_line(
        &self,
        p: &mut Painter<'_>,
        ctx: &Ctx<'_>,
        state: &GameState,
        x: f32,
        wy: f32,
        own: bool,
    ) {
        let k = p.scale;
        // The world: its name, whether it answers, and how many characters the account has.
        let world = state.world.clone().unwrap_or_else(|| {
            if state.host.is_empty() {
                "No world".into()
            } else {
                state.host.clone()
            }
        });
        let head = TextStyle::new(Family::Heading, 34.0, 0xFFFF_FFFF)
            .edge(ctx.colours.ui(colours::row::MENU_GLOW));
        if !own {
            p.text(&head, x, wy, &world);
        }
        let (status, colour) = if state.connected {
            ("Online", 0xFF7B_D67B)
        } else if state.failure.is_some() {
            ("Unreachable", 0xFFFF_4A4A)
        } else if state.host.is_empty() {
            ("Offline", 0xFFA0_A0A0)
        } else {
            ("Connecting", 0xFFE8_C46A)
        };
        let small = TextStyle::new(Family::Body, 12.0, 0xFFD0_D0D0).edge(0xFF00_0000);
        if own {
            // From `x`, all on one line whose letters stand centred on `wy`: the name, the
            // lamp and the word.
            let word = TextStyle::new(Family::Numerals, 14.0, 0xFFE0_DCD0).edge(0xFF00_0000);
            let line = Rect::new(x, wy - 30.0 * k, 0.0, 60.0 * k);
            p.text(&head, x, p.text_top(&head, line.y, line.h), &world);
            let sx = x + p.measure(&head, &world) + 16.0 * k;
            // A lamp: the status colour in a dark ring, larger, then the word.
            let lamp = Rect::new(sx, wy - 7.0 * k, 14.0 * k, 14.0 * k);
            p.fill(lamp, 0xFF14_100C);
            p.fill(lamp.inset(2.0 * k), colour);
            p.fill(
                Rect::new(lamp.x + 4.0 * k, lamp.y + 4.0 * k, 3.0 * k, 3.0 * k),
                0x80FF_FFFF,
            );
            p.text(
                &word,
                sx + 22.0 * k,
                p.text_top(&word, line.y, line.h),
                status,
            );
            return;
        }
        let sx = x + p.measure(&head, &world) + 16.0 * k;
        p.fill(Rect::new(sx, wy + 16.0 * k, 8.0 * k, 8.0 * k), colour);
        let line = if state.character_slots > 0 {
            format!(
                "{status}, {} of {} characters",
                state.characters.len(),
                state.character_slots
            )
        } else {
            status.to_owned()
        };
        p.text(&small, sx + 14.0 * k, wy + 12.0 * k, &line);
    }

    /// The world's news, scrolled with the wheel: the message the world gives the players
    /// choosing a character, under the notice of a plugin that logged the last one out. `true`
    /// when the player closes that notice.
    fn news(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, state: &GameState, r: Rect) -> bool {
        let k = p.scale;
        kit::grounded_panel(p, r, 0.85, 2);
        let head = TextStyle::new(Family::Heading, 23.0, ctx.colours.heading()).edge(0xFF00_0000);
        let own = p.art.has_piece("window.tl");
        let (il, it, ir, ib) = if own {
            kit::panel_inset(p)
        } else {
            (14.0 * k, 8.0 * k, 10.0 * k, 10.0 * k)
        };
        p.text(
            &head,
            r.x + il,
            r.y + it,
            if own { "Announcements" } else { "News" },
        );
        let area = Rect::new(
            r.x + il,
            r.y + it + 36.0 * k,
            r.w - il - ir,
            r.h - it - ib - 36.0 * k,
        );
        let notice = state.plugin_notice.as_ref();
        if notice.is_some() && !self.notice_shown {
            self.news_scroll = 0.0;
        }
        self.notice_shown = notice.is_some();
        let closed =
            notice.is_some() && dismiss_button(p, ctx, r, (ir, it), self.confirm.is_none());
        let message = state
            .world_message
            .as_deref()
            .filter(|m| !m.trim().is_empty());
        if notice.is_none() && message.is_none() {
            let dim = TextStyle::new(Family::Body, 13.0, 0xFFA0_A8B0).edge(0xFF00_0000);
            let none = if own {
                "No announcements."
            } else {
                "No server news."
            };
            p.text(&dim, area.x, area.y, none);
            return false;
        }
        let body = TextStyle::new(Family::Body, 13.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let lh = p.line_height(&body);
        let named = TextStyle::new(Family::Body, 13.0, ctx.colours.heading()).edge(0xFF00_0000);
        // The notice under a line that names its plugin, a gap, then the world's own words.
        let mut parts: Vec<(&TextStyle, String)> = Vec::new();
        if let Some(n) = notice {
            parts.push((&named, format!("Plugin Notice ({})", n.plugin)));
            parts.push((&body, n.text.clone()));
            if message.is_some() {
                parts.push((&body, String::new()));
            }
        }
        parts.extend(
            message
                .unwrap_or_default()
                .lines()
                .map(|l| (&body, l.to_owned())),
        );
        let lines: Vec<(&TextStyle, String)> = parts
            .into_iter()
            .flat_map(|(style, l)| {
                let wrapped = p.wrap(style, &l, area.w - 10.0 * k);
                let wrapped = if wrapped.is_empty() {
                    vec![String::new()]
                } else {
                    wrapped
                };
                wrapped.into_iter().map(move |l| (style, l))
            })
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let content = lh * lines.len() as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.news_scroll);
        p.list.push_clip(area);
        for (i, (style, line)) in lines.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let ly = area.y + lh * i as f32 - offset;
            if ly + lh < area.y || ly > area.bottom() {
                continue;
            }
            p.text(style, area.x, ly, line);
        }
        p.list.pop_clip();
        closed
    }

    fn lobby(
        &mut self,
        screen: &mut Screen,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        p.fade = self.fade(ctx);
        let layout = LobbyLayout::new(p.screen, k);
        if self.selected >= state.characters.len() {
            self.selected = 0;
        }
        let ready = self.confirm.is_none();
        if ready && !state.characters.is_empty() {
            let n = state.characters.len();
            if ctx.input.take_key(vk::DOWN) {
                self.selected = (self.selected + 1) % n;
            }
            if ctx.input.take_key(vk::UP) {
                self.selected = (self.selected + n - 1) % n;
            }
            let c = &state.characters[self.selected];
            // Logging in, deleting and restoring wait for the server to finish with the data
            // files.
            let open = state.connect_phase == crate::ui::game::ConnectPhase::Ready;
            if open && ctx.input.take_key(vk::ENTER) && c.delete_seconds == 0 {
                self.confirm = Some(Confirm::LogIn(c.id, c.name.clone()));
            }
            if open && ctx.input.take_key(vk::DELETE) {
                self.confirm = Some(if c.delete_seconds > 0 {
                    Confirm::Restore(c.id, c.name.clone())
                } else {
                    Confirm::Delete(c.id, c.name.clone())
                });
            }
        }
        // The selected character stands over the world and under everything else, the shades
        // along the top and the foot included.
        if let Some(c) = state.characters.get(self.selected) {
            if state.known_looks.contains(&c.id) {
                self.doll = Some((layout.doll, p.list.mark()));
                // Dragging the character turns it; another character chosen faces front.
                let free = self.confirm.is_none();
                self.doll_turn
                    .step(ctx, k, layout.doll, u64::from(c.id.0) + 1, free);
                let hint = TextStyle::new(Family::Body, 12.0, 0xC0E0_E0E0).edge(0xFF00_0000);
                let at = Rect::new(
                    layout.doll.x,
                    layout.doll.bottom() - 20.0 * k,
                    layout.doll.w,
                    18.0 * k,
                );
                p.text_in(&hint, at, Align::Centre, crate::ui::turn::HINT);
            } else if layout.doll.w > 0.0 {
                // This world does not describe its characters: the look comes from the world.
                self.no_look_shown = true;
                let hint = TextStyle::new(Family::Body, 15.0, 0xFFC8_D8E8).edge(0xFF00_0000);
                let lines = p.wrap(&hint, NO_LOOK, layout.doll.w.min(360.0 * k));
                #[allow(clippy::cast_precision_loss)]
                let top = layout.doll.y + layout.doll.h / 2.0 - 11.0 * k * lines.len() as f32;
                for (i, line) in lines.iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let y = top + 22.0 * k * i as f32;
                    p.text_in(
                        &hint,
                        Rect::new(layout.doll.x, y, layout.doll.w, 22.0 * k),
                        Align::Centre,
                        line,
                    );
                }
            }
        }
        // A shade along the top and the foot, so the words read over the world.
        p.fill(Rect::new(0.0, 0.0, sw, 180.0 * k), 0x7000_0000);
        p.fill(Rect::new(0.0, sh - 110.0 * k, sw, 110.0 * k), 0x6000_0000);
        self.title(p, ctx, state);
        if self.news(p, ctx, state, layout.news) {
            out.requests
                .push(pyreal_client_contract::UiRequest::DismissPluginNotice);
        }
        // With the own art, how many characters of how many above the list, on the right.
        if p.art.has_piece("window.tl") && state.character_slots > 0 {
            let count = TextStyle::new(Family::Numerals, 22.0, 0xFFF0_E6CC).edge(0xFF00_0000);
            let k = p.scale;
            p.text_in(
                &count,
                Rect::new(
                    layout.list.x,
                    (COUNT_LINE - 14.0) * k,
                    layout.list.w - 8.0 * k,
                    28.0 * k,
                ),
                Align::Right,
                &format!("{} / {}", state.characters.len(), state.character_slots),
            );
        }
        self.character_list(p, ctx, state, layout.list);
        // The ways on, under the list.
        let selected = state.characters.get(self.selected);
        // Not before the server has finished with the data files.
        let phase_ready = state.connect_phase == crate::ui::game::ConnectPhase::Ready;
        if !phase_ready {
            connect_status(p, ctx, state);
        }
        let can_log_in = ready && phase_ready && selected.is_some_and(|c| c.delete_seconds == 0);
        ctx.input.nav.home(layout.log_in);
        let enter =
            selected.map_or_else(|| "Enter".to_owned(), |c| format!("Enter with {}", c.name));
        if kit::button(p, ctx, layout.log_in, &enter, can_log_in) {
            if let Some(c) = selected {
                self.confirm = Some(Confirm::LogIn(c.id, c.name.clone()));
            }
        }
        // Creation, while the account has a free slot and the world's files hold the tables.
        let can_create =
            ready && phase_ready && state.free_slot.is_some() && self.creation_source.is_some();
        if phase_ready {
            if let Some(reason) = create_off_reason(state, self.creation_source.is_some()) {
                lobby_notice(p, reason);
            }
        }
        if kit::button(p, ctx, layout.create, "Create", can_create) {
            if let Some((tables, texts)) = self.creation_source.clone() {
                self.creation = Some(crate::ui::creation::Creation::new(
                    tables,
                    texts,
                    state.account_has_tod,
                    state.chargen_response_notices,
                ));
                out.requests
                    .push(pyreal_client_contract::UiRequest::CharacterCreation(true));
                *screen = Screen::Creation;
            }
        }
        // A character being deleted is restored with the same button.
        let restoring = selected.is_some_and(|c| c.delete_seconds > 0);
        let label = if restoring { "Restore" } else { "Delete" };
        let can_delete = ready && phase_ready && selected.is_some();
        let pressed = if restoring {
            kit::button(p, ctx, layout.delete, label, can_delete)
        } else {
            kit::button_danger(p, ctx, layout.delete, label, can_delete)
        };
        if pressed {
            if let Some(c) = selected {
                self.confirm = Some(if restoring {
                    Confirm::Restore(c.id, c.name.clone())
                } else {
                    Confirm::Delete(c.id, c.name.clone())
                });
            }
        }
        // The pad's cancel brings the focus to Exit: with the screens before any world, Log Out,
        // back to the world list.
        ctx.input.nav.cancel(layout.exit);
        let exit = if self.front_door { "Log Out" } else { "Exit" };
        if kit::button(p, ctx, layout.exit, exit, ready) {
            if self.front_door {
                out.log_out_session = true;
            } else {
                out.quit = true;
            }
        }
        p.fade = 1.0;
        if let Some(confirm) = self.confirm.clone() {
            let (title, text, yes) = match &confirm {
                Confirm::LogIn(_, name) => {
                    ("Enter World", format!("Enter world with {name}?"), "Yes")
                }
                Confirm::Delete(_, name) => (
                    "Delete Character",
                    format!(
                        "Delete {name}? The server keeps a deleted character for a time before \
                         it is gone, and it can be restored until then."
                    ),
                    "Delete",
                ),
                Confirm::Restore(_, name) => {
                    ("Restore Character", format!("Restore {name}?"), "Restore")
                }
            };
            match message_box(p, ctx, title, &text, &[yes, "No"]) {
                Some(0) => {
                    self.confirm = None;
                    match confirm {
                        Confirm::LogIn(id, _) => {
                            out.character_actions.push(CharacterAction::LogOn(id));
                            *screen = Screen::Entering;
                        }
                        Confirm::Delete(id, _) => {
                            out.character_actions.push(CharacterAction::Delete(id));
                        }
                        Confirm::Restore(id, _) => {
                            out.character_actions.push(CharacterAction::Restore(id));
                        }
                    }
                }
                Some(_) => self.confirm = None,
                None => {}
            }
        }
    }

    /// The account's characters, a card each, scrolled with the wheel when they outrun the
    /// room: a click selects one, and a click on the selected one asks to log in with it once the
    /// server has finished with the data files.
    fn character_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
    ) {
        let k = p.scale;
        let card_h = 60.0 * k;
        let gap = 8.0 * k;
        if state.characters.is_empty() {
            // A list that has come and holds no one shows nothing; one still to come says so.
            let msg = if state.character_slots > 0 && state.failure.is_none() {
                return;
            } else if !state.connected && state.host.is_empty() {
                "No server: start with -a <account> -v <password> -h <host>."
            } else if let Some(f) = &state.failure {
                f.as_str()
            } else {
                "Loading characters..."
            };
            let text = TextStyle::new(Family::Body, 14.0, 0xFFFF_FFFF).edge(0xFF00_0000);
            for (i, line) in p.wrap(&text, msg, area.w).iter().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                p.text(&text, area.x, area.y + 22.0 * k * i as f32, line);
            }
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let content = (card_h + gap) * state.characters.len() as f32 - gap;
        let offset = kit::scroll(p, ctx, area, content, &mut self.list_scroll);
        let name_style = TextStyle::new(Family::Body, 18.0, 0xFFFF_FFFF).edge(0xFF00_0000);
        let info_style = TextStyle::new(Family::Body, 12.0, 0xFFC8_D8E8).edge(0xFF00_0000);
        let delete_style = info_style.colour(0xFFFF_9A6A);
        let level_style = TextStyle::new(Family::Numerals, 15.0, 0xFFE8_D8A8).edge(0xFF00_0000);
        let world = state.world.clone().unwrap_or_default();
        let ready = self.confirm.is_none();
        p.list.push_clip(area);
        for (i, c) in state.characters.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                area.x,
                area.y + (card_h + gap) * i as f32 - offset,
                area.w - 8.0 * k,
                card_h,
            );
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            let over = ready && ctx.over(&r) && ctx.input.hover(&area);
            let selected = i == self.selected;
            // The own card: lit when selected, a dark well where a portrait would sit, the
            // text past it.
            let own = p.halves(
                if selected || over {
                    "card.selected"
                } else {
                    "card.normal"
                },
                r,
                if selected || !over {
                    WHITE
                } else {
                    0xC0FF_FFFF
                },
            );
            let text_x = if own {
                let well = p
                    .art
                    .piece_value("card.portrait")
                    .filter(|v| v.len() == 4)
                    .unwrap_or_else(|| vec![27.0, 27.0, 109.0, 110.0]);
                let height = p.art.piece("card.normal.left", 1.0).map_or(136.0, |s| s.h);
                let s = r.h / height.max(1.0);
                let pw = Rect::new(
                    r.x + well[0] * s,
                    r.y + well[1] * s,
                    (well[2] - well[0]) * s,
                    (well[3] - well[1]) * s,
                );
                p.fill(pw, 0xFF19_1E28);
                // The character's heritage crest, where its looks are remembered.
                if let Some(crest) = state
                    .heritages
                    .get(&c.id)
                    .and_then(|h| crest_name(*h))
                    .and_then(|n| p.piece(&format!("crest.{n}")))
                {
                    let side = pw.w.min(pw.h) - 2.0 * k;
                    let cw = side * crest.w / crest.w.max(crest.h);
                    let ch = side * crest.h / crest.w.max(crest.h);
                    p.sprite(
                        &crest,
                        Rect::new(pw.x + (pw.w - cw) / 2.0, pw.y + (pw.h - ch) / 2.0, cw, ch),
                        WHITE,
                    );
                }
                pw.right() + 12.0 * k
            } else {
                r.x + 20.0 * k
            };
            if !own {
                p.fill(r, 0xC010_1830);
            }
            if (selected || over) && !own {
                let rim = if selected { 0xFF4A_B8FF } else { 0x804A_B8FF };
                p.outline(r, 2.0 * k, rim);
            }
            // A character held for deletion: the card dimmed red, its countdown running.
            let left = if c.delete_seconds > 0 {
                let seen = self
                    .deleting
                    .entry(c.id.0)
                    .or_insert((f64::from(c.delete_seconds), ctx.time));
                if (seen.0 - f64::from(c.delete_seconds)).abs() > 2.0 {
                    *seen = (f64::from(c.delete_seconds), ctx.time);
                }
                (seen.0 - (ctx.time - seen.1)).max(0.0)
            } else {
                0.0
            };
            if c.delete_seconds > 0 && own {
                p.fill(r.inset(3.0 * k), 0x40B0_2018);
            }
            // The level the character had when last seen, at the card's right, and the name in
            // the room it leaves.
            let right = r.right() - 18.0 * k;
            let level = state
                .levels
                .get(&c.id)
                .filter(|_| own)
                .map(|level| format!("Lv {level}"));
            let taken = level
                .as_ref()
                .map_or(0.0, |level| p.measure(&level_style, level) + 10.0 * k);
            let (name_style, name) = fit_name(p, name_style, &c.name, right - taken - text_x);
            let said = state.character_details.get(&c.id);
            if let Some(d) = said.filter(|_| own && c.delete_seconds == 0) {
                p.text(&name_style, text_x, r.y + 9.0 * k, &name);
                // Its banked offline experience bonus, at the right under its level.
                let mut right = right;
                let line = whereabouts(d, state.wall);
                if let Some((long, short, off)) = bonus_words(d) {
                    // The longer words where they leave the line at their left whole.
                    let room = right - text_x - p.measure(&info_style, &line) - 8.0 * k;
                    let bonus = if p.measure(&info_style, &long) <= room {
                        long
                    } else {
                        short
                    };
                    let colour = if off { 0xFF9A_A4B0 } else { 0xFF9A_E08C };
                    p.text_in(
                        &info_style.colour(colour),
                        Rect::new(r.x, r.y + 35.0 * k, right - r.x, 18.0 * k),
                        Align::Right,
                        &bonus,
                    );
                    right -= p.measure(&info_style, &bonus) + 8.0 * k;
                }
                let line = p.fit(&info_style, &line, right - text_x);
                p.text(&info_style, text_x, r.y + 35.0 * k, &line);
            } else if own && c.delete_seconds == 0 {
                // One line on the card: the name, centred on it.
                p.text_in(
                    &name_style,
                    Rect::new(text_x, r.y, r.right() - text_x, r.h),
                    Align::Left,
                    &name,
                );
            } else {
                p.text(&name_style, text_x, r.y + 8.0 * k, &name);
            }
            if c.delete_seconds > 0 {
                // A server that lists a pending deletion as one second left has not said how
                // long is left: say it is marked, with no clock.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let secs = left.ceil() as u64;
                let info = if c.delete_seconds <= 1 {
                    "Marked for deletion".to_owned()
                } else {
                    format!("Deleting in {}:{:02}", secs / 60, secs % 60)
                };
                p.text(&delete_style, text_x, r.y + 36.0 * k, &info);
            } else if !own {
                p.text(&info_style, text_x, r.y + 36.0 * k, &world);
            }
            if let Some(level) = &level {
                // Beside the name, over its bonus.
                let two = said.is_some_and(|d| bonus_words(d).is_some()) && c.delete_seconds == 0;
                let h = if two { 40.0 * k } else { r.h };
                p.text_in(
                    &level_style,
                    Rect::new(r.x, r.y, right - r.x, h),
                    Align::Right,
                    level,
                );
            }
            if over && ctx.input.clicked(&r) {
                // Logging in waits for the server to finish with the data files, as Enter does.
                let open = state.connect_phase == crate::ui::game::ConnectPhase::Ready;
                if selected && open && c.delete_seconds == 0 {
                    self.confirm = Some(Confirm::LogIn(c.id, c.name.clone()));
                } else {
                    self.selected = i;
                }
            }
        }
        p.list.pop_clip();
    }

    fn entering(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, state: &GameState) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        // In portal space the game's own notice says to wait.
        if state.teleporting {
            return;
        }
        p.fill(Rect::new(0.0, 0.0, sw, sh), 0x8000_0000);
        let r = Rect::new(
            sw / 2.0 - 220.0 * k,
            sh / 2.0 - 60.0 * k,
            440.0 * k,
            120.0 * k,
        );
        kit::panel(p, r, 0.95);
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        p.text_in(
            &text,
            Rect::new(r.x, r.y + 20.0 * k, r.w, 30.0 * k),
            Align::Centre,
            "Logging in...",
        );
        // The progress light running along a thin gauge.
        let track = Rect::new(r.x + 40.0 * k, r.y + 70.0 * k, r.w - 80.0 * k, 10.0 * k);
        let t = crate::ui::narrow((ctx.time * 0.6).fract());
        kit::gauge(p, track, t, 0xFF4A_B8FF);
        let _ = state;
    }

    /// The small print at the foot of every pre-game screen, and the version at the top left.
    fn footer(&self, p: &mut Painter<'_>, ctx: &Ctx<'_>, state: &GameState) {
        let k = p.scale;
        let (sw, sh) = p.screen;
        let small = TextStyle::new(Family::Body, 12.0, 0xFFE0_E0E0)
            .edge(ctx.colours.ui(colours::row::MENU_GLOW));
        let own = p.art.has_piece("window.tl");
        let version = version_line(own, state);
        if own {
            // Small and plain at the very foot, under the buttons.
            let plain = TextStyle::new(Family::Body, 11.0, 0xFFB8_B4AA);
            p.text(&plain, 25.0 * k, sh - 17.0 * k, &version);
        } else {
            p.text(&small, 25.0 * k, sh - 30.0 * k, &version);
        }
        if own {
            return;
        }
        let status = if state.connected {
            format!(
                "Connected to {}",
                state.world.clone().unwrap_or_else(|| state.host.clone())
            )
        } else if let Some(f) = &state.failure {
            f.clone()
        } else if state.host.is_empty() {
            "Offline".to_owned()
        } else {
            format!("Connecting to {}...", state.host)
        };
        let w = p.measure(&small, &status);
        p.text(&small, sw - w - 25.0 * k, sh - 30.0 * k, &status);
    }
}

/// Where the switch between full screen and a window stands: the top right of the screen.
#[must_use]
pub fn full_screen_switch_rect(p: &Painter<'_>) -> Rect {
    let k = p.scale;
    Rect::new(p.screen.0 - 190.0 * k, 22.0 * k, 150.0 * k, 30.0 * k)
}

/// The switch between full screen and a window, where the host can make the window full screen:
/// it says what a press makes the window, and the press sets the game's own full-screen setting,
/// as the options page's box does.
fn full_screen_switch(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    state: &GameState,
    out: &mut Outcome,
) {
    use pyreal_client_contract::options::{names, store};
    use pyreal_client_contract::view::PrefValue;
    let Some(full) = state.full_screen else {
        return;
    };
    let r = full_screen_switch_rect(p);
    let label = if full { "Windowed" } else { "Full Screen" };
    if kit::button(p, ctx, r, label, true) {
        let value = PrefValue::Bool(!full);
        store::set_value(names::DISPLAY_FULL_SCREEN, value.clone());
        out.requests
            .push(pyreal_client_contract::UiRequest::SetPreference(
                names::DISPLAY_FULL_SCREEN,
                value,
            ));
    }
}

/// Where getting in stands while character select cannot yet be used, centred in the lower band:
/// "Connecting..." or "Updating..." breathing in and out, and while the server sends the data
/// files, a bar of how much has come.
/// Why character select offers no Create once the server is ready, when it does not.
fn create_off_reason(state: &GameState, has_tables: bool) -> Option<&'static str> {
    if !has_tables {
        Some("The data files hold no character creation tables.")
    } else if state.character_slots > 0 && state.free_slot.is_none() {
        Some("Every character slot on this account is in use.")
    } else {
        None
    }
}

/// A line where the connection's progress shows, once the server is ready.
fn lobby_notice(p: &mut Painter<'_>, text: &str) {
    let k = p.scale;
    let (sw, sh) = p.screen;
    let band = sh - 110.0 * k;
    let style = TextStyle::new(Family::Body, 16.0, 0xFFF0_E6CC).edge(0xFF00_0000);
    p.text_in(
        &style,
        Rect::new(0.0, band + 18.0 * k, sw, 22.0 * k),
        Align::Centre,
        text,
    );
}

fn connect_status(p: &mut Painter<'_>, ctx: &Ctx<'_>, state: &GameState) {
    use crate::ui::game::ConnectPhase;
    if state.host.is_empty() {
        return;
    }
    let k = p.scale;
    let (sw, sh) = p.screen;
    let band = sh - 110.0 * k;
    let word = match state.connect_phase {
        ConnectPhase::Connecting => "Connecting...",
        ConnectPhase::Updating => "Updating...",
        ConnectPhase::Loading => "Loading...",
        ConnectPhase::Ready => return,
    };
    let breath = 0.55 + 0.45 * crate::ui::wave(ctx.time, std::f64::consts::TAU / 1.6);
    let style = TextStyle::new(Family::Heading, 20.0, with_alpha(0xFFF0_E6CC, breath))
        .edge(with_alpha(0xFF00_0000, breath));
    p.text_in(
        &style,
        Rect::new(0.0, band + 16.0 * k, sw, 26.0 * k),
        Align::Centre,
        word,
    );
    if let Some((got, all)) = state.patch_progress.filter(|(_, all)| *all > 0) {
        #[allow(clippy::cast_precision_loss)]
        let fill = (got as f32 / all as f32).clamp(0.0, 1.0);
        let w = 360.0 * k;
        let bar = Rect::new(sw / 2.0 - w / 2.0, band + 50.0 * k, w, 10.0 * k);
        if !kit::own_gauge(p, bar, fill, 0xFFE8_B84A) {
            p.fill(bar, 0x60FF_FFFF);
            p.fill(Rect::new(bar.x, bar.y, bar.w * fill, bar.h), 0xFFE8_B84A);
        }
    }
}

/// The crest drawn for heritage group `heritage`; the two Olthoi share one.
#[must_use]
pub fn crest_name(heritage: u32) -> Option<&'static str> {
    Some(match heritage {
        1 => "aluvian",
        2 => "gharundim",
        3 => "sho",
        4 => "viamontian",
        5 => "umbraen",
        6 => "gearknight",
        7 => "tumerok",
        8 => "lugian",
        9 => "empyrean",
        10 => "penumbraen",
        11 => "undead",
        12 | 13 => "olthoi",
        _ => return None,
    })
}

pub use pyreal_ui_kit::widgets::list_highlight;

/// A centred message with buttons that takes every press until it is answered; the index of the
/// one clicked.
pub fn message_box(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    title: &str,
    text: &str,
    buttons: &[&str],
) -> Option<usize> {
    dialog_box(p, ctx, title, text, buttons, true, 0)
}

/// A message with buttons, `offset` boxes down and right of the centre; the index of the one
/// clicked. A modal box dims the screen, takes every press, and answers Enter with its first
/// button; any other leaves the game playable around it. Escape answers the box in front with its
/// last button.
/// The room the own frame keeps under a box's contents, clear of its bottom plates.
fn dialog_plates(p: &Painter<'_>) -> f32 {
    if p.art.has_piece("window.tl") {
        22.0 * p.scale * kit::frame_scale(p)
    } else {
        0.0
    }
}

/// Where the game's box saying `text` stands, the `offset`th of those up at once: a box over
/// the middle of the screen, as tall as its words, each further one a little down and right.
#[must_use]
pub fn dialog_rect(p: &Painter<'_>, text: &str, offset: usize) -> Rect {
    let body = TextStyle::new(Family::Body, 14.0, 0xFFFF_FFFF);
    let lines = p.wrap(&body, text.trim(), (DIALOG_W - 90.0) * p.scale);
    dialog_rect_for(p, lines.len(), offset)
}

/// What a modal box dims everything under it by.
pub(crate) const MODAL_DIM: u32 = 0x5000_0000;

/// The box's width, in layout units.
const DIALOG_W: f32 = 520.0;

/// [`dialog_rect`] for `lines` lines of text.
fn dialog_rect_for(p: &Painter<'_>, lines: usize, offset: usize) -> Rect {
    let k = p.scale;
    let (sw, sh) = p.screen;
    let body = TextStyle::new(Family::Body, 14.0, 0xFFFF_FFFF);
    let w = DIALOG_W * k;
    let lh = p.line_height(&body);
    #[allow(clippy::cast_precision_loss)]
    let h = (kit::BODY_TOP + 24.0) * k + lh * lines as f32 + 60.0 * k + dialog_plates(p);
    #[allow(clippy::cast_precision_loss)]
    let shift = 24.0 * k * offset as f32;
    // Whole on the screen, however many are up.
    Rect::new(
        (sw / 2.0 - w / 2.0 + shift).min(sw - w).max(0.0),
        ((sh / 2.0 - h / 2.0 - sh * 0.12).max(0.0) + shift).min(sh - h),
        w,
        h,
    )
}

pub fn dialog_box(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    title: &str,
    text: &str,
    buttons: &[&str],
    modal: bool,
    offset: usize,
) -> Option<usize> {
    dialog_box_keyed(p, ctx, (title, text), buttons, modal, offset, 0).0
}

/// What starts each line of a list in a box's text.
pub(crate) const BULLET: &str = "\u{2022} ";

/// A box's `text` as its lines, each centred, or with how far in from the left it stands: text with
/// a list in it is set from the left, a list line's later lines under its first word.
fn dialog_lines(p: &Painter<'_>, body: &TextStyle, text: &str) -> Vec<(Option<f32>, String)> {
    let room = (DIALOG_W - 90.0) * p.scale;
    if !text.contains(BULLET) {
        let lines = p.wrap(body, text, room);
        return lines.into_iter().map(|l| (None, l)).collect();
    }
    let hang = p.measure(body, BULLET);
    let mut out = Vec::new();
    for para in text.split('\n') {
        let Some(item) = para.strip_prefix(BULLET) else {
            let lines = p.wrap(body, para, room);
            out.extend(lines.into_iter().map(|l| (Some(0.0), l)));
            continue;
        };
        for (n, l) in p.wrap(body, item, room - hang).into_iter().enumerate() {
            out.push(match n {
                0 => (Some(0.0), format!("{BULLET}{l}")),
                _ => (Some(hang), l),
            });
        }
    }
    out
}

/// [`dialog_box`] with Enter answering with button `enter` (when the box is modal), and where its
/// buttons were drawn, first to last.
pub fn dialog_box_keyed(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    (title, text): (&str, &str),
    buttons: &[&str],
    modal: bool,
    offset: usize,
    enter: usize,
) -> (Option<usize>, Vec<Rect>) {
    let k = p.scale;
    let (sw, sh) = p.screen;
    let body = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
    let lines = dialog_lines(p, &body, text.trim());
    let r = dialog_rect_for(p, lines.len(), offset);
    let w = r.w;
    let lh = p.line_height(&body);
    let plates = dialog_plates(p);
    if modal {
        p.fill(Rect::new(0.0, 0.0, sw, sh), MODAL_DIM);
        // Nothing under a modal box is in the pad's reach.
        ctx.input.nav.modal();
    }
    // A box in front of this one has the presses on it, and the keys.
    let front = ctx.input.questions_in_front();
    let under_modal = front.iter().any(|q| q.modal);
    let occluded = ctx.input.occluders.len();
    ctx.input
        .occluders
        .extend(front.iter().map(|q| match q.modal {
            true => Rect::new(0.0, 0.0, sw, sh),
            false => q.rect,
        }));
    let from = p.list.mark();
    let mut state = WindowState {
        open: true,
        pos: Some((r.x, r.y)),
        opened_at: ctx.time - 1.0,
        no_close: true,
        ..WindowState::default()
    };
    let win = kit::window(p, ctx, &mut state, title, (w / k, r.h / k), (r.x, r.y));
    let mut y = win.body.y + 8.0 * k;
    for (indent, l) in &lines {
        let x = match indent {
            Some(indent) => r.x + 45.0 * k + indent,
            None => r.x + w / 2.0 - p.measure(&body, l) / 2.0,
        };
        p.text(&body, x, y, l);
        y += lh;
    }
    // Wide enough for the longest label.
    let label = buttons.iter().map(|b| p.measure(&body, b));
    let bw = label.fold(120.0 * k, |w, l| w.max(l + 48.0 * k));
    let total = bw * buttons.len() as f32 + 10.0 * k * (buttons.len().saturating_sub(1)) as f32;
    let mut bx = r.x + w / 2.0 - total / 2.0;
    let by = r.bottom() - 46.0 * k - plates;
    ctx.input.nav.mark_box();
    let mut clicked = None;
    let mut drawn = Vec::with_capacity(buttons.len());
    for (i, label) in buttons.iter().enumerate() {
        let b = Rect::new(bx, by, bw, 30.0 * k);
        drawn.push(b);
        if kit::button(p, ctx, b, label, true) {
            clicked = Some(i);
        }
        // The pad's cancel answers with the last button: No to a question, OK to a notice.
        if i + 1 == buttons.len() {
            ctx.input.nav.cancel(b);
        }
        bx += bw + 10.0 * k;
    }
    ctx.input.nav.end_layer();
    ctx.input.occluders.truncate(occluded);
    if modal && !under_modal && ctx.input.take_key(vk::ENTER) {
        clicked = Some(enter.min(buttons.len() - 1));
    }
    if front.is_empty() && ctx.input.take_key(vk::ESCAPE) {
        clicked = Some(buttons.len() - 1);
    }
    if win.closed {
        clicked = Some(buttons.len() - 1);
    }
    if modal {
        // A modal box takes every press but one on a box in front of it.
        let (mx, my) = ctx.input.mouse;
        if !under_modal && !front.iter().any(|q| q.rect.contains(mx, my)) {
            ctx.input.pressed = [false; 3];
        }
        ctx.input.captured = true;
        ctx.hot = true;
    } else if r.contains(ctx.input.mouse.0, ctx.input.mouse.1) {
        ctx.hot = true;
    }
    // Still up next frame, it stands over what is drawn before it: a modal one over everything.
    if clicked.is_none() {
        ctx.input.questions.push(crate::ui::input::Question {
            rect: r,
            modal,
            buttons: drawn.clone(),
            quads: from..p.list.mark(),
        });
        if modal {
            ctx.input.popup_modal(p.screen);
        } else {
            ctx.input.popup(r);
        }
    }
    (clicked, drawn)
}

/// Where a character is and when it was last played, as its world says.
fn whereabouts(d: &pyreal_client_contract::pregame::ServedDetails, now: u64) -> String {
    let place = match (&d.town, d.indoors) {
        (Some(town), _) => Some(town.as_str()),
        (None, true) => Some("Indoors"),
        (None, false) => None,
    };
    let ago = d.last_played.map(|then| ago(then, now));
    match (place, ago) {
        (Some(p), Some(ago)) => format!("{p}  ·  {ago}"),
        (Some(p), None) => format!("{p}  ·  Never played"),
        (None, Some(ago)) => format!("Last played {ago}"),
        (None, None) => "Never played".to_owned(),
    }
}

/// How long before `now` `then` was, both in seconds since 1970, short for a card: "2h ago".
fn ago(then: u64, now: u64) -> String {
    let past = now.saturating_sub(then);
    match (past / 86_400, past / 3_600) {
        (0, 0) => format!("{}m ago", (past / 60).max(1)),
        (0, hours) => format!("{hours}h ago"),
        (1, _) => "yesterday".to_owned(),
        (days, _) => format!("{days}d ago"),
    }
}

/// A character's offline bonus as its card says it, at length and in short, and whether the
/// character has it switched off. `None` with the bonus on and nothing banked.
fn bonus_words(
    d: &pyreal_client_contract::pregame::ServedDetails,
) -> Option<(String, String, bool)> {
    let off = "Bonus Off".to_owned();
    match (d.bonus_off, d.bonus_seconds) {
        (true, 0) => Some((off.clone(), off, true)),
        (true, s) => {
            let short = format!("Bonus Off, {}", span(s));
            Some((format!("{short} banked"), short, true))
        }
        (false, 0) => None,
        (false, s) => {
            let short = format!("Bonus {}", span(s));
            let long = if d.bonus_percent > 0 {
                format!("Bonus +{}%, {}", d.bonus_percent, span(s))
            } else {
                short.clone()
            };
            Some((long, short, false))
        }
    }
}

/// A bonus's time: "2h 10m", "25m".
fn span(seconds: u32) -> String {
    match (seconds / 3_600, seconds % 3_600 / 60) {
        (0, m) => format!("{}m", m.max(1)),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The version the pre-game screens show is the running client's, as its host names it, and
    /// not the version of the interface's own library.
    #[test]
    fn character_select_says_why_create_is_off() {
        let open = GameState {
            character_slots: 5,
            free_slot: Some(1),
            ..GameState::default()
        };
        assert_eq!(create_off_reason(&open, true), None);
        assert!(create_off_reason(&open, false).is_some_and(|r| r.contains("creation tables")));
        let full = GameState {
            free_slot: None,
            ..open.clone()
        };
        assert!(create_off_reason(&full, true).is_some_and(|r| r.contains("slot")));
        // Before the list comes there is nothing to say about slots.
        assert_eq!(create_off_reason(&GameState::default(), true), None);
    }

    #[test]
    fn the_pre_game_version_line_shows_the_running_client_s_version() {
        let state = GameState {
            client_version: "9.8.7".into(),
            ..GameState::default()
        };
        assert_eq!(version_line(true, &state), "9.8.7");
        assert_eq!(version_line(false, &state), "Pyreal 9.8.7");
    }

    /// A scripted entry asked to make a character: what it sends over 600 frames from the
    /// lobby of an account holding `characters`, the characters made and those logged in.
    fn scripted_entry_with_clock(
        characters: &[&str],
        immediate: bool,
    ) -> (Vec<String>, Vec<ObjectId>) {
        scripted_entry_in(characters, immediate, crate::ui::game::ConnectPhase::Ready)
    }

    /// [`scripted_entry_with_clock`] with the server at `phase`.
    fn scripted_entry_in(
        characters: &[&str],
        immediate: bool,
        phase: crate::ui::game::ConnectPhase,
    ) -> (Vec<String>, Vec<ObjectId>) {
        scripted_entry_named(characters, immediate, phase, None, Some("Builder"))
    }

    /// A scripted entry naming `start` to log in (`-u`) and `create` to make (`-r`): what it
    /// sends over 600 frames, as [`scripted_entry_with_clock`].
    fn scripted_entry_named(
        characters: &[&str],
        immediate: bool,
        phase: crate::ui::game::ConnectPhase,
        start: Option<&str>,
        create: Option<&str>,
    ) -> (Vec<String>, Vec<ObjectId>) {
        use pyreal_client_contract::pregame::CharGenAction;
        use std::rc::Rc;
        let mut ui = crate::ui::HorizonUi::new(
            std::sync::Arc::new(crate::art::Art::empty()),
            crate::options::HorizonOptions {
                auto_login: true,
                immediate_entry: immediate,
                start_character: start.map(str::to_owned),
                create_character: create.map(str::to_owned),
                ..crate::options::HorizonOptions::default()
            },
        );
        ui.pregame.creation_source = Some((
            Rc::new(crate::ui::creation::tests::tables()),
            Rc::new(pyreal_chargen::CreationTexts::default()),
        ));
        let state = GameState {
            connected: true,
            connect_phase: phase,
            host: "127.0.0.1:9000".into(),
            world: Some("Test".into()),
            characters: characters
                .iter()
                .zip(1u32..)
                .map(|(n, i)| crate::ui::game::CharacterEntry {
                    id: ObjectId(0x5000_0000 + i),
                    name: (*n).into(),
                    delete_seconds: 0,
                })
                .collect(),
            free_slot: i32::try_from(characters.len()).ok(),
            ..GameState::default()
        };
        let mut list = crate::draw::DrawList::default();
        let mut input = crate::ui::input::InputFrame::default();
        let (mut made, mut logged) = (Vec::new(), Vec::new());
        for _ in 0..600 {
            let dt = if immediate { 0.0 } else { 1.0 / 60.0 };
            let out = ui.frame(&mut list, (1920.0, 1080.0), dt, &state, &mut input);
            input.next_frame();
            for r in out.requests {
                if let pyreal_client_contract::UiRequest::CharGenAction(
                    CharGenAction::SendCharGenResult(r),
                ) = r
                {
                    made.push(r.name.clone());
                }
            }
            for a in out.character_actions {
                if let CharacterAction::LogOn(id) = a {
                    logged.push(id);
                }
            }
        }
        (made, logged)
    }

    fn scripted_entry(characters: &[&str]) -> (Vec<String>, Vec<ObjectId>) {
        scripted_entry_with_clock(characters, false)
    }

    #[test]
    fn hosted_entry_uses_character_readiness_without_advancing_the_clock() {
        assert_eq!(
            scripted_entry_with_clock(&["Other", "+Builder"], true),
            (vec![], vec![ObjectId(0x5000_0002)])
        );
        assert_eq!(
            scripted_entry_with_clock(&["Other", "builder"], true),
            (vec![], vec![ObjectId(0x5000_0002)])
        );
        assert_eq!(
            scripted_entry_with_clock(&["Other"], true),
            (vec!["Builder".to_owned()], vec![])
        );
        assert_eq!(
            scripted_entry_with_clock(&[], true),
            (vec!["Builder".to_owned()], vec![])
        );
    }

    /// While the server is still sending the data files, a scripted entry neither logs in nor
    /// makes a character, as the buttons it presses wait.
    #[test]
    fn a_scripted_entry_waits_for_the_data_files_to_be_updated() {
        use crate::ui::game::ConnectPhase;
        for immediate in [false, true] {
            assert_eq!(
                scripted_entry_in(&["Builder"], immediate, ConnectPhase::Updating),
                (vec![], vec![])
            );
            assert_eq!(
                scripted_entry_in(&["Other"], immediate, ConnectPhase::Updating),
                (vec![], vec![])
            );
        }
        assert_eq!(
            scripted_entry_in(&["Builder"], false, ConnectPhase::Ready),
            (vec![], vec![ObjectId(0x5000_0001)])
        );
    }

    /// The account has no character of the name: it is made, once, and nothing is logged in
    /// meanwhile.
    #[test]
    fn a_scripted_entry_makes_its_character_when_the_account_has_none_of_that_name() {
        assert_eq!(
            scripted_entry(&["Other"]),
            (vec!["Builder".to_owned()], vec![])
        );
    }

    /// The account has it already: nothing is made, and it is the one logged in.
    #[test]
    fn a_scripted_entry_logs_in_the_character_to_make_when_the_account_has_it() {
        assert_eq!(
            scripted_entry(&["Other", "builder"]),
            (vec![], vec![ObjectId(0x5000_0002)])
        );
    }

    /// A privileged account's character is listed with a mark before its name. Whether the run
    /// is a playtest or not, the name to make finds it, so nothing is made a second time and it
    /// is the one logged in, and the name to log in finds it rather than the list's first.
    #[test]
    fn a_scripted_entry_finds_a_privileged_accounts_marked_character_by_its_name() {
        use crate::ui::game::ConnectPhase::Ready;
        for immediate in [false, true] {
            assert_eq!(
                scripted_entry_named(
                    &["Other", "+Builder"],
                    immediate,
                    Ready,
                    None,
                    Some("Builder")
                ),
                (vec![], vec![ObjectId(0x5000_0002)]),
                "made again (playtest: {immediate})"
            );
            assert_eq!(
                scripted_entry_named(
                    &["Other", "+Builder"],
                    immediate,
                    Ready,
                    Some("builder"),
                    None
                ),
                (vec![], vec![ObjectId(0x5000_0002)]),
                "logged in another (playtest: {immediate})"
            );
        }
    }

    /// Only the mark is set aside: a character whose name merely begins with the one named is
    /// not it, so the named one is made, and a name to log in falls back to the list's first.
    #[test]
    fn a_scripted_entry_does_not_take_a_longer_name_for_the_one_named() {
        use crate::ui::game::ConnectPhase::Ready;
        for immediate in [false, true] {
            assert_eq!(
                scripted_entry_named(&["+Builder2"], immediate, Ready, None, Some("Builder")),
                (vec!["Builder".to_owned()], vec![]),
                "playtest: {immediate}"
            );
            assert_eq!(
                scripted_entry_named(
                    &["Other", "+Builder2"],
                    immediate,
                    Ready,
                    Some("Builder"),
                    None
                ),
                (vec![], vec![ObjectId(0x5000_0001)]),
                "playtest: {immediate}"
            );
        }
    }

    #[test]
    fn a_card_says_where_a_character_is_and_when_it_was_last_played() {
        use pyreal_client_contract::pregame::ServedDetails;
        let day = 86_400;
        let at = |town: Option<&str>, indoors, last_played| ServedDetails {
            town: town.map(str::to_owned),
            indoors,
            last_played,
            ..ServedDetails::default()
        };
        let now = 100 * day;
        let says = |d: ServedDetails| super::whereabouts(&d, now);
        assert_eq!(
            says(at(Some("Shoushi"), true, Some(now - 3 * 3_600))),
            "Shoushi  ·  3h ago"
        );
        assert_eq!(
            says(at(None, true, Some(now - day))),
            "Indoors  ·  yesterday"
        );
        assert_eq!(
            says(at(None, false, Some(now - 9 * day))),
            "Last played 9d ago"
        );
        assert_eq!(says(at(None, false, None)), "Never played");
        assert_eq!(
            [30, 1_500, 7_200, 7_800].map(super::span),
            ["1m", "25m", "2h", "2h 10m"]
        );
    }

    #[test]
    fn a_card_says_what_the_offline_bonus_adds_and_when_the_character_has_it_off() {
        use pyreal_client_contract::pregame::ServedDetails;
        let says = |bonus_seconds, bonus_off, bonus_percent| {
            super::bonus_words(&ServedDetails {
                bonus_seconds,
                bonus_off,
                bonus_percent,
                ..ServedDetails::default()
            })
        };
        let s = String::from;
        assert_eq!(says(0, false, 75), None);
        assert_eq!(
            says(7_800, false, 0),
            Some((s("Bonus 2h 10m"), s("Bonus 2h 10m"), false))
        );
        assert_eq!(
            says(7_800, false, 75),
            Some((s("Bonus +75%, 2h 10m"), s("Bonus 2h 10m"), false))
        );
        assert_eq!(
            says(43_200, true, 75),
            Some((s("Bonus Off, 12h banked"), s("Bonus Off, 12h"), true))
        );
        assert_eq!(
            says(0, true, 75),
            Some((s("Bonus Off"), s("Bonus Off"), true))
        );
    }
}
