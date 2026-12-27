//! RynthSuite's Chat Translate (RynthAi's `Translate` folder): chat translated through Google
//! Cloud Translation, DeepL or LibreTranslate with the player's own key. Off by default, with no
//! key shipped: nothing leaves the client until the player turns it on and gives their key
//! ([`settings::Settings::ready`]). The host keeps the key ([`KeyAsk`]). The window has the log, a compose box, the channels and the
//! settings; `/ra translate` as RynthAi has it. The client sends the requests ([`engine::Call`]).

pub mod channels;
pub mod engine;
pub mod languages;
pub mod provider;
pub mod settings;

use std::path::{Path, PathBuf};

use pyreal_client_contract::UiRequest;
use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use self::channels::Channel;
use self::engine::{Answer, Direction, Engine, ECHO};
use self::provider::Provider;
use self::settings::Settings;
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

/// The typed boxes' keyboard ids.
pub const KEY_FIELD: u32 = 0x0C4B_2000;
pub const URL_FIELD: u32 = 0x0C4B_2001;
pub const COMPOSE_FIELD: u32 = 0x0C4B_2002;
pub const TELL_FIELD: u32 = 0x0C4B_2003;
pub const PREFIX_FIELD: u32 = 0x0C4B_2004;
pub const INTERVAL_FIELD: u32 = 0x0C4B_2005;
pub const TEST_FIELD: u32 = 0x0C4B_2006;

const TABS: [&str; 4] = ["Log", "Compose", "Channels", "Settings"];

/// The language picker open: which language it sets, and the box it hangs from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Receive,
    Send,
    Source,
    DefaultSend,
    ComposeChannel,
}

/// What is asked of the host's secret store, which holds the player's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAsk {
    Read,
    /// Keep this key; an empty one is forgotten.
    Keep(String),
}

/// The secret store's answer to a [`KeyAsk`]; an error is a sentence for the player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAnswer {
    Read(Result<Option<String>, String>),
    /// The key it was asked to keep, and whether it did.
    Kept(String, Result<(), String>),
}

/// Chat Translate's state: its settings, the translator and the window.
#[derive(Debug, Default)]
pub struct Translate {
    dir: Option<PathBuf>,
    pub settings: Settings,
    pub engine: Engine,
    /// What the host's secret store is asked, for it to take.
    pub key_asks: Vec<KeyAsk>,
    /// The key as the store last had it, or was last asked to keep it.
    key_stored: String,
    key_reading: bool,
    /// The asks not answered yet.
    key_out: usize,
    /// The key's box is being typed in: the key is kept once that is done.
    key_typing: bool,
    /// The window's Settings tab was shown, which shows the key.
    key_shown: bool,
    who: Option<String>,
    tab: usize,
    pick: Option<(Pick, Rect)>,
    show_key: bool,
    compose: String,
    compose_channel: Option<Channel>,
    tell: String,
    test: String,
    scroll: f32,
    log_seen: usize,
    /// What the window drew this frame, for tests: its controls and its lines.
    pub controls: Vec<(String, Rect)>,
    pub texts: Vec<String>,
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Translate {
    /// The tooltip line naming where translated lines go.
    #[must_use]
    pub fn sent_to(&self) -> String {
        format!(
            "Messages are sent to {} for translation.",
            self.settings.provider.name()
        )
    }

    /// The Mini Remote's key: on, and its tooltip.
    #[must_use]
    pub fn remote(&self) -> (bool, String) {
        let s = &self.settings;
        let state = match s.why_not() {
            Some(why) => why,
            None => format!(
                "Enabled. Receive in {} and send in {}.",
                languages::name(&s.receive),
                languages::name(self.engine.send_language(s))
            ),
        };
        (s.ready(), format!("{state} {}", self.sent_to()))
    }

    fn save(&self) {
        if let Some(d) = &self.dir {
            self.settings.save(d);
        }
    }

    /// One frame: the settings read for `dir`, this frame's chat heard, the lines typed for it
    /// taken from the chat box, and the next request started. While RynthSuite is off (`on`
    /// false) nothing is heard or sent, and what was typed is said as it was.
    pub fn follow(
        &mut self,
        state: &GameState,
        dir: Option<&Path>,
        log: &mut crate::ui::chat::ChatLog,
        time: f64,
        on: bool,
        out: &mut Vec<UiRequest>,
    ) {
        if self.dir.as_deref() != dir {
            self.dir = dir.map(Path::to_path_buf);
            self.settings = dir.map(Settings::load).unwrap_or_default();
            self.engine.reset(&self.settings);
            self.key_asks.clear();
            self.key_stored.clear();
            self.key_reading = false;
        }
        self.follow_key(on);
        let wall = if state.wall > 0 {
            state.wall
        } else {
            now_unix()
        };
        let who = state
            .in_world
            .then(|| format!("{}|{}", state.address, state.name));
        if who != self.who {
            self.who = who;
            self.engine.reset(&self.settings);
        }
        let off = Settings {
            enabled: false,
            ..Settings::default()
        };
        let s = if on { &self.settings } else { &off };
        if state.in_world {
            for line in &state.new_chat {
                self.engine
                    .hear(s, &line.text, u32::from(line.chat_type), &state.name, time);
            }
        }
        log.take_speech = Engine::takes_typed(s);
        for (line, focus) in std::mem::take(&mut log.speech_taken) {
            self.engine.typed(s, &line, focus, wall);
        }
        self.engine.step(s, time, wall);
        out.append(&mut self.engine.said);
    }

    /// Asks the host to read the kept key once it is needed, and to keep one typed.
    fn follow_key(&mut self, on: bool) {
        let typing = std::mem::take(&mut self.key_typing);
        let shown = std::mem::take(&mut self.key_shown);
        let s = &mut self.settings;
        if s.key_unread() && self.key_stored.is_empty() {
            if on && (s.enabled || shown) && !self.key_reading && s.key_problem.is_empty() {
                self.key_reading = true;
                self.key_out += 1;
                self.key_asks.push(KeyAsk::Read);
            }
        } else if !typing && s.key != self.key_stored {
            self.key_stored.clone_from(&s.key);
            s.key_kept &= !s.key.is_empty();
            self.key_out += 1;
            self.key_asks.push(KeyAsk::Keep(s.key.trim().to_owned()));
        }
    }

    /// Whether the host's secret store still owes an answer.
    #[must_use]
    pub const fn key_waiting(&self) -> bool {
        self.key_out > 0
    }

    /// The host's answer to a [`KeyAsk`].
    pub fn key_answer(&mut self, a: KeyAnswer) {
        self.key_out = self.key_out.saturating_sub(1);
        let s = &mut self.settings;
        match a {
            KeyAnswer::Read(r) => {
                self.key_reading = false;
                match r {
                    // One typed meanwhile stands.
                    _ if !s.key.is_empty() => {}
                    Ok(Some(key)) => {
                        self.key_stored.clone_from(&key);
                        s.key = key;
                    }
                    Ok(None) => s.key_kept = false,
                    Err(why) => s.key_problem = why,
                }
            }
            KeyAnswer::Kept(key, Ok(())) => {
                s.key_kept = !key.is_empty();
                s.key_in_file.clear();
                s.key_problem.clear();
            }
            KeyAnswer::Kept(_, Err(why)) => {
                self.engine.last_error.clone_from(&why);
                s.key_problem = why;
            }
        }
        self.save();
    }

    /// The client's answer to a request.
    pub fn answer(&mut self, a: Answer, time: f64) {
        self.engine.answer(&self.settings, a, now_unix(), time);
    }

    /// `/ra translate` and its words, as RynthAi has it: the lines to say, and whether the window
    /// opens or closes.
    pub fn command(&mut self, words: &str) -> (Vec<String>, bool) {
        let args: Vec<&str> = words.split_whitespace().collect();
        let verb = args
            .first()
            .map_or_else(|| "status".to_owned(), |v| v.to_lowercase());
        let arg = args.get(1).copied().unwrap_or("");
        let mut said = Vec::new();
        let mut window = false;
        let s = &mut self.settings;
        match verb.as_str() {
            "on" => {
                s.enabled = true;
                s.key_problem.clear();
                said.push(match s.why_not() {
                    Some(why) => format!("{ECHO} Translation is enabled but unavailable. {why}"),
                    None => format!("{ECHO} Translation enabled. {}", self.status_line()),
                });
            }
            "off" => {
                s.enabled = false;
                said.push(format!("{ECHO} Translation disabled."));
            }
            "in" | "out" => {
                let v = match arg.to_lowercase().as_str() {
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => None,
                };
                if verb == "in" {
                    s.inbound = v.unwrap_or(!s.inbound);
                } else {
                    s.outbound = v.unwrap_or(!s.outbound);
                }
                said.push(format!(
                    "{ECHO} Incoming translation is {}. Outgoing translation is {}.",
                    if s.inbound { "enabled" } else { "disabled" },
                    if s.outbound { "enabled" } else { "disabled" }
                ));
            }
            "window" | "show" => window = true,
            "send" | "recv" | "receive" | "default" => {
                match languages::normalize(arg).filter(|c| *c != languages::AUTO) {
                    None => said.push(format!(
                        "{ECHO} Unknown language code {arg}. Supported codes: {}.",
                        languages::codes()
                    )),
                    Some(code) => {
                        match verb.as_str() {
                            "send" => code.clone_into(&mut self.engine.send_language),
                            "default" => code.clone_into(&mut s.default_send),
                            _ => code.clone_into(&mut s.receive),
                        }
                        said.push(format!("{ECHO} {}", self.status_line()));
                    }
                }
            }
            "swap" => {
                self.swap();
                said.push(format!("{ECHO} {}", self.status_line()));
            }
            "reset" => {
                self.engine.send_language = self.settings.default_send.clone();
                said.push(format!("{ECHO} {}", self.status_line()));
            }
            "test" => {
                let text = args.get(1..).unwrap_or_default().join(" ");
                if text.is_empty() {
                    said.push(format!(
                        "{ECHO} Enter /ra translate test followed by the text to translate."
                    ));
                } else if let Some(why) = self.settings.why_not() {
                    said.push(format!("{ECHO} {why}"));
                } else {
                    self.engine.test(&self.settings, &text, None);
                }
            }
            _ => {
                let on = if self.settings.ready() { "On" } else { "Off" };
                let err = if self.engine.last_error.is_empty() {
                    String::new()
                } else {
                    format!(" Last error: {}", self.engine.last_error)
                };
                said.push(format!("{ECHO} {on}. {}{err}", self.status_line()));
                said.push(format!("{ECHO} Use /ra translate with on, off, in, out, window, send, recv, default, swap, reset or test."));
            }
        }
        self.save();
        (said, window)
    }

    /// "Receive: en. Send: es (default es). Incoming: enabled. Outgoing: disabled. Service: ..."
    #[must_use]
    pub fn status_line(&self) -> String {
        let s = &self.settings;
        format!(
            "Receive: {}. Send: {} (default {}). Incoming: {}. Outgoing: {}. Service: {}.{}",
            s.receive,
            self.engine.send_language(s),
            s.default_send,
            if s.inbound { "enabled" } else { "disabled" },
            if s.outbound { "enabled" } else { "disabled" },
            s.provider.name(),
            if s.has_credentials() {
                ""
            } else {
                " No API key configured."
            }
        )
    }

    fn swap(&mut self) {
        let send = self.engine.send_language(&self.settings).to_owned();
        let receive = std::mem::replace(&mut self.settings.receive, send);
        self.engine.send_language = receive;
    }
}

impl Windows {
    /// The window's body, in RynthSuite's look.
    pub(super) fn translate_window(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, panel: Rect) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.rynthai.state.prefs.size;
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let mut ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        let mut focus = self.typing_field;
        self.translate.body(&mut ui, panel, &mut focus);
        self.typing_field = focus;
        ui.flush_text();
        let (controls, texts, tip) = ui.finish();
        self.translate.controls = controls;
        self.translate.texts = texts;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
    }
}

impl Translate {
    fn body(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect, focus: &mut u32) {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let before = self.settings.clone();
        let mut y = panel.y;
        // On, incoming and outgoing.
        let third = (panel.w - 2.0 * gap) / 3.0;
        let on_r = Rect::new(panel.x, y, third, ctl);
        let enabled = self.settings.enabled;
        if let Some(v) = flat::check(ui, "enabled", on_r, "Translate Chat", enabled, Look::Plain) {
            self.settings.enabled = v;
            // Turning it on reads a key that could not be read before again.
            self.settings.key_problem.clear();
        }
        if ui.ctx.over_quiet(&on_r) {
            let mut lines = vec![
                "Translate chat through the service configured under Settings using your own API key."
                    .to_owned(),
                self.sent_to(),
            ];
            if let Some(why) = self.settings.why_not() {
                lines.push(why);
            }
            let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
            ui.tip("Translate Chat", &refs);
        }
        let in_r = Rect::new(on_r.right() + gap, y, third, ctl);
        if let Some(v) = flat::check(
            ui,
            "incoming",
            in_r,
            "Incoming",
            self.settings.inbound,
            Look::Plain,
        ) {
            self.settings.inbound = v;
        }
        if ui.ctx.over_quiet(&in_r) {
            ui.tip(
                "Incoming",
                &[
                    "Translate incoming messages into your selected receive language.",
                    &self.sent_to(),
                ],
            );
        }
        let out_r = Rect::new(in_r.right() + gap, y, third, ctl);
        if let Some(v) = flat::check(
            ui,
            "outgoing",
            out_r,
            "Outgoing",
            self.settings.outbound,
            Look::Plain,
        ) {
            self.settings.outbound = v;
        }
        if ui.ctx.over_quiet(&out_r) {
            let raw = format!(
                "Start a message with {} to send it without translation.",
                self.settings.raw_prefix
            );
            ui.tip(
                "Outgoing",
                &[
                    "Translate outgoing messages before sending them on selected channels.",
                    &raw,
                    &self.sent_to(),
                ],
            );
        }
        y += ctl + gap;
        // The languages.
        let lang_w = (panel.w - 4.0 * gap - ctl - ui.px(70.0)) / 2.0;
        let recv_r = Rect::new(panel.x, y, lang_w, ctl);
        let recv = format!("Receive: {}", languages::name(&self.settings.receive));
        if flat::dropdown(ui, "receive", recv_r, &recv, Look::Plain) {
            self.pick = Some((Pick::Receive, recv_r));
        }
        let swap_r = Rect::new(recv_r.right() + gap, y, ctl, ctl);
        if flat::key_tip(
            ui,
            "swap",
            swap_r,
            "<>",
            Look::Plain,
            "Swap\nExchange the send and receive languages.",
        ) {
            self.swap();
        }
        let send_r = Rect::new(swap_r.right() + gap, y, lang_w, ctl);
        let send = format!(
            "Send: {}",
            languages::name(self.engine.send_language(&self.settings))
        );
        if flat::dropdown(ui, "send", send_r, &send, Look::Plain) {
            self.pick = Some((Pick::Send, send_r));
        }
        let def_r = Rect::new(
            send_r.right() + gap,
            y,
            panel.right() - send_r.right() - gap,
            ctl,
        );
        if flat::key_tip(
            ui,
            "default",
            def_r,
            "Default",
            Look::Plain,
            "Default\nRestore the default send language.",
        ) {
            self.engine.send_language = self.settings.default_send.clone();
        }
        y += ctl + gap;
        // The state.
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let state = match self.settings.why_not() {
            Some(why) => why,
            None => format!(
                "Translated: {}. Characters sent: {}. Pending: {}.",
                self.engine.translated,
                self.engine.chars_sent,
                self.engine.pending()
            ),
        };
        ui.text_clipped(dim, panel.x, y, ui.px(flat::ROW_H), &state, panel);
        y += ui.px(flat::ROW_H);
        if !self.engine.last_error.is_empty() {
            let warn = ui.style(Face::Narrow11, t.accent, 0.0);
            let e = format!("Last error: {}", self.engine.last_error);
            ui.text_clipped(warn, panel.x, y, ui.px(flat::ROW_H), &e, panel);
            y += ui.px(flat::ROW_H);
        }
        let tabs_r = Rect::new(panel.x, y, panel.w, ctl);
        if let Some(i) = flat::tabs(ui, "tab", tabs_r, &TABS, Some(self.tab), None) {
            self.tab = i;
            self.pick = None;
        }
        let area = Rect::new(
            panel.x,
            tabs_r.bottom() + gap,
            panel.w,
            panel.bottom() - tabs_r.bottom() - gap,
        );
        match self.tab {
            0 => self.log_tab(ui, area),
            1 => self.compose_tab(ui, area, focus),
            2 => self.channels_tab(ui, area),
            _ => self.settings_tab(ui, area, focus),
        }
        self.picker(ui, panel);
        if self.settings != before {
            self.settings.normalize();
            self.save();
        }
    }

    fn log_tab(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let t = ui.t;
        let row_h = ui.px(flat::ROW_H);
        let ctl = ui.px(flat::CONTROL_H);
        let clear_r = Rect::new(area.right() - ui.px(70.0), area.y, ui.px(70.0), ctl);
        if flat::key(ui, "clear", clear_r, "Clear", Look::Plain) {
            self.engine.log.clear();
        }
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let n = self.engine.log.len();
        ui.text(
            dim,
            area.x,
            area.y,
            ctl,
            &format!("{n} messages. Hover over a translation to see the original."),
        );
        let list = Rect::new(
            area.x,
            area.y + ctl + ui.px(4.0),
            area.w,
            area.h - ctl - ui.px(4.0),
        );
        if n == 0 {
            ui.text(dim, list.x, list.y, row_h, "No translations yet.");
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: two hundred lines at most.
        let content = row_h * n as f32;
        // Newest at the foot, as chat is: a new line scrolls to it.
        if n != self.log_seen {
            self.log_seen = n;
            self.scroll = f32::MAX;
        }
        flat::scroll(ui, "log", list, content, &mut self.scroll);
        let w = list.w - ui.px(flat::SCROLL_W + 4.0);
        let top = list.y - self.scroll;
        ui.flush_text();
        ui.p.list.push_clip(list);
        for (i, e) in self.engine.log.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: two hundred lines at most.
            let y = top + row_h * i as f32;
            if y + row_h < list.y || y > list.bottom() {
                continue;
            }
            let (tag, colour) = match (e.direction, e.error.is_empty()) {
                (_, false) if e.translated.is_empty() => ("ERR", t.accent),
                (Direction::In, _) => ("IN", t.text),
                (Direction::Out, _) => ("OUT", t.text),
                (Direction::Test, _) => ("TEST", t.dim),
            };
            let ch = e
                .channel
                .map_or_else(String::new, |c| format!("[{}] ", c.name()));
            let who = if e.speaker.is_empty() {
                String::new()
            } else {
                format!("{}: ", e.speaker)
            };
            let body = if e.translated.is_empty() {
                &e.error
            } else {
                &e.translated
            };
            let line = format!("{tag}  {ch}{who}{body}");
            let style = ui.style(Face::Narrow11, colour, 0.0);
            let band = Rect::new(list.x, y, w, row_h);
            ui.text_clipped(style, list.x + ui.px(2.0), y, row_h, &line, band);
            if ui.ctx.over_quiet(&band) {
                let from = if e.from.is_empty() {
                    "?"
                } else {
                    e.from.as_str()
                };
                let said = format!("Original: {}", e.original);
                let langs = format!("{from} to {}", e.to);
                let mut lines = vec![said.as_str(), langs.as_str()];
                if !e.error.is_empty() {
                    lines.push(&e.error);
                }
                ui.tip("Translated Message", &lines);
            }
        }
        ui.flush_text();
        ui.p.list.pop_clip();
    }

    fn compose_tab(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, focus: &mut u32) {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let mut y = area.y;
        let send = languages::name(self.engine.send_language(&self.settings));
        let note = format!("Enter a message in any language. Pyreal translates it into {send} and sends it on the selected channel.");
        ui.text_clipped(dim, area.x, y, ui.px(flat::ROW_H), &note, area);
        y += ui.px(flat::ROW_H) + gap;
        let channel = self.compose_channel.unwrap_or(Channel::Fellowship);
        let ch_r = Rect::new(area.x, y, ui.px(140.0), ctl);
        if flat::dropdown(ui, "compose channel", ch_r, channel.name(), Look::Plain) {
            self.pick = Some((Pick::ComposeChannel, ch_r));
        }
        if channel == Channel::Tell {
            let tell_r = Rect::new(
                ch_r.right() + gap,
                y,
                area.right() - ch_r.right() - gap,
                ctl,
            );
            flat::entry(
                ui,
                "tell",
                tell_r,
                &mut self.tell,
                focus,
                TELL_FIELD,
                flat::Entry {
                    hint: "Recipient name (leave blank to reply)",
                    ..flat::Entry::words()
                },
            );
        }
        y += ctl + gap;
        let ready = self.settings.why_not();
        let look = ready.as_deref().map_or(Look::Plain, Look::Off);
        let msg_r = Rect::new(area.x, y, area.w, ctl);
        let enter = flat::entry(
            ui,
            "compose",
            msg_r,
            &mut self.compose,
            focus,
            COMPOSE_FIELD,
            flat::Entry {
                max: 200,
                hint: "Your message",
                ..flat::Entry::words()
            },
        );
        y += ctl + gap;
        let key_w = ui.px(140.0);
        let send_r = Rect::new(area.x, y, key_w, ctl);
        let sent = flat::key(ui, "compose send", send_r, "Translate and Send", look);
        if ui.ctx.over_quiet(&send_r) {
            ui.tip(
                "Translate and Send",
                &[
                    "Translate the message and send it on the selected channel.",
                    &self.sent_to(),
                ],
            );
        }
        if (sent || enter) && ready.is_none() {
            self.engine
                .compose(&self.settings, channel, &self.tell, &self.compose);
            self.compose.clear();
        }
        let preview_r = Rect::new(send_r.right() + gap, y, key_w, ctl);
        if flat::key(ui, "compose preview", preview_r, "Preview Only", look) {
            self.engine.test(&self.settings, &self.compose, None);
        }
        if ui.ctx.over_quiet(&preview_r) {
            ui.tip(
                "Preview Only",
                &[
                    "Preview the translation in chat and on the Log tab without sending it.",
                    &self.sent_to(),
                ],
            );
        }
    }

    fn channels_tab(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let row_h = ui.px(22.0);
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let note =
            "Listen translates incoming messages. Send translates outgoing messages. Private channels are off by default.";
        ui.text_clipped(dim, area.x, area.y, ui.px(flat::ROW_H), note, area);
        let mut y = area.y + ui.px(flat::ROW_H) + gap;
        let keys = [
            ("listen all", "Listen on All"),
            ("listen none", "Listen on None"),
            ("send all", "Send on All"),
            ("send none", "Send on None"),
            ("defaults", "Defaults"),
        ];
        #[allow(clippy::cast_precision_loss)] // LINT-OK: five keys.
        let kw = (area.w - gap * (keys.len() - 1) as f32) / keys.len() as f32;
        let all = Channel::ALL.iter().fold(0, |m, c| m | c.bit());
        for (i, (name, label)) in keys.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: five keys.
            let r = Rect::new(area.x + i as f32 * (kw + gap), y, kw, ctl);
            if flat::key(ui, name, r, label, Look::Plain) {
                match *name {
                    "listen all" => self.settings.listen = all,
                    "listen none" => self.settings.listen = 0,
                    "send all" => self.settings.send = all,
                    "send none" => self.settings.send = 0,
                    _ => {
                        self.settings.listen = settings::default_listen();
                        self.settings.send = settings::default_send();
                    }
                }
            }
        }
        y += ctl + gap;
        let head = Rect::new(area.x, y, area.w, ui.px(flat::ROW_H));
        let (listen_x, send_x) = (area.x + area.w * 0.5, area.x + area.w * 0.75);
        flat::table_head(
            ui,
            head,
            &[
                ("Channel", area.x + ui.px(4.0)),
                ("Listen", listen_x),
                ("Send", send_x),
            ],
        );
        y = head.bottom();
        let text = ui.style(Face::Narrow11, t.text, 0.0);
        for (i, c) in Channel::ALL.iter().enumerate() {
            let band = Rect::new(area.x, y, area.w, row_h);
            if band.bottom() > area.bottom() + 0.5 {
                break;
            }
            flat::table_row(ui, band, i, flat::RowMark::default());
            ui.text(text, area.x + ui.px(4.0), y, row_h, c.name());
            let box_h = ui.px(18.0);
            let by = y + (row_h - box_h) / 2.0;
            if let Some(v) = flat::check(
                ui,
                &format!("listen {}", c.name()),
                Rect::new(listen_x, by, box_h, box_h),
                "",
                self.settings.listens(*c),
                Look::Plain,
            ) {
                self.settings.listen = if v {
                    self.settings.listen | c.bit()
                } else {
                    self.settings.listen & !c.bit()
                };
            }
            if let Some(v) = flat::check(
                ui,
                &format!("send {}", c.name()),
                Rect::new(send_x, by, box_h, box_h),
                "",
                self.settings.sends(*c),
                Look::Plain,
            ) {
                self.settings.send = if v {
                    self.settings.send | c.bit()
                } else {
                    self.settings.send & !c.bit()
                };
            }
            if *c == Channel::Local && ui.ctx.over_quiet(&band) {
                ui.tip("Local", &["Local speech includes NPC dialogue. Translating it uses more of your service quota."]);
            }
            y += row_h;
        }
    }

    #[allow(clippy::too_many_lines)]
    fn settings_tab(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, focus: &mut u32) {
        let t = ui.t;
        let (gap, ctl) = (ui.px(6.0), ui.px(flat::CONTROL_H));
        let label_w = ui.px(120.0);
        let dim = ui.style(Face::Narrow11, t.dim, 0.0);
        let text = ui.style(Face::Narrow11, t.text, 0.0);
        let mut y = area.y;
        let field_x = area.x + label_w;
        let field_w = area.right() - field_x;
        // The service.
        ui.text(text, area.x, y, ctl, "Service");
        let names: Vec<&str> = Provider::ALL.iter().map(|p| p.name()).collect();
        let chosen = Provider::ALL
            .iter()
            .position(|p| *p == self.settings.provider);
        let prov_r = Rect::new(field_x, y, field_w, ctl);
        if let Some(i) = flat::segments(ui, "provider", prov_r, &names, chosen, None) {
            self.settings.provider = Provider::ALL[i];
        }
        if ui.ctx.over_quiet(&prov_r) {
            let about = match self.settings.provider {
                Provider::Google => "Enter your Google Cloud Translation API key.",
                Provider::DeepL => "Enter your DeepL API key. Free plan keys end in :fx.",
                Provider::Libre => {
                    "Use your own LibreTranslate server or enter an API key for libretranslate.com."
                }
            };
            ui.tip("Service", &[about, &self.sent_to()]);
        }
        y += ctl + gap;
        // The key.
        self.key_shown = true;
        self.key_typing = *focus == KEY_FIELD;
        ui.text(text, area.x, y, ctl, "API Key");
        let show_w = ui.px(64.0);
        let key_r = Rect::new(field_x, y, field_w - show_w - gap, ctl);
        let hint = if self.settings.provider == Provider::Libre {
            "API key, if required by your server"
        } else {
            "Your API key"
        };
        if self.show_key || *focus == KEY_FIELD {
            flat::entry(
                ui,
                "key",
                key_r,
                &mut self.settings.key,
                focus,
                KEY_FIELD,
                flat::Entry {
                    max: 200,
                    hint,
                    ..flat::Entry::words()
                },
            );
        } else {
            let masked: String = if self.settings.key.is_empty() {
                String::new()
            } else {
                "*".repeat(self.settings.key.chars().count().min(24))
            };
            flat::field(ui, key_r, &masked, false, false, true, false);
            if masked.is_empty() {
                let faint = ui.style(Face::Narrow11, t.faint, 0.0);
                ui.text(faint, key_r.x + ui.px(6.0), key_r.y, key_r.h, hint);
            }
            if ui.hit("key", key_r, true).click {
                *focus = KEY_FIELD;
            }
        }
        if ui.ctx.over_quiet(&key_r) {
            ui.tip(
                "API Key",
                &[
                    "Enter your own API key for the selected service. Pyreal does not include one.",
                    "Pyreal stores the API key in your system password store alongside saved passwords.",
                ],
            );
        }
        if let Some(v) = flat::check(
            ui,
            "show key",
            Rect::new(key_r.right() + gap, y, show_w, ctl),
            "Show",
            self.show_key,
            Look::Plain,
        ) {
            self.show_key = v;
        }
        y += ctl + gap;
        // The address.
        ui.text(text, area.x, y, ctl, "Address");
        let url_r = Rect::new(field_x, y, field_w, ctl);
        let default = self.settings.provider.default_url(&self.settings.key);
        flat::entry(
            ui,
            "url",
            url_r,
            &mut self.settings.url,
            focus,
            URL_FIELD,
            flat::Entry {
                max: 200,
                hint: default,
                ..flat::Entry::words()
            },
        );
        if ui.ctx.over_quiet(&url_r) {
            ui.tip(
                "Address",
                &[
                    "Leave blank to use the service's default address.",
                    "Enter the address of your LibreTranslate server, such as http://localhost:5000.",
                    provider::NOT_SECURE,
                ],
            );
        }
        y += ctl + gap;
        // The languages.
        let half = (field_w - gap) / 2.0;
        ui.text(text, area.x, y, ctl, "Incoming Source Language");
        let src_r = Rect::new(field_x, y, half, ctl);
        if flat::dropdown(
            ui,
            "source",
            src_r,
            &languages::name(&self.settings.inbound_source),
            Look::Plain,
        ) {
            self.pick = Some((Pick::Source, src_r));
        }
        if ui.ctx.over_quiet(&src_r) {
            ui.tip("Incoming Source Language", &["Use Auto-detect for multilingual channels. Select a language to treat all incoming messages as written in that language."]);
        }
        let def_r = Rect::new(src_r.right() + gap, y, half, ctl);
        let def = format!(
            "Default send language: {}",
            languages::name(&self.settings.default_send)
        );
        if flat::dropdown(ui, "default send", def_r, &def, Look::Plain) {
            self.pick = Some((Pick::DefaultSend, def_r));
        }
        if ui.ctx.over_quiet(&def_r) {
            ui.tip("Default Send Language", &["Use this language for outgoing messages at login. Change it for the current session in Chat Translate or Mini Remote."]);
        }
        y += ctl + gap;
        // What it does.
        let checks = [
            ("skip own", "Skip my own messages", self.settings.skip_own),
            (
                "echo in",
                "Show translations in chat",
                self.settings.echo_inbound,
            ),
            (
                "echo out",
                "Show my original message after sending",
                self.settings.echo_outbound,
            ),
            (
                "original",
                "Send the original if translation fails",
                self.settings.original_on_error,
            ),
        ];
        for (i, (name, label, on)) in checks.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: four switches.
            let (col, row) = ((i % 2) as f32, (i / 2) as f32);
            let r = Rect::new(
                area.x + col * (area.w / 2.0),
                y + row * (ctl + gap),
                area.w / 2.0 - gap,
                ctl,
            );
            if let Some(v) = flat::check(ui, name, r, label, on, Look::Plain) {
                match name {
                    "skip own" => self.settings.skip_own = v,
                    "echo in" => self.settings.echo_inbound = v,
                    "echo out" => self.settings.echo_outbound = v,
                    _ => self.settings.original_on_error = v,
                }
            }
            if name == "echo in" && ui.ctx.over_quiet(&r) {
                ui.tip("Show Translations in Chat", &["Display each translation in the same chat tab as the original message. Translations also appear on the Log tab."]);
            }
        }
        y += 2.0 * (ctl + gap);
        ui.text(text, area.x, y, ctl, "Translation Bypass Prefix");
        let prefix_r = Rect::new(field_x, y, ui.px(60.0), ctl);
        flat::entry(
            ui,
            "prefix",
            prefix_r,
            &mut self.settings.raw_prefix,
            focus,
            PREFIX_FIELD,
            flat::Entry {
                max: 4,
                ..flat::Entry::words()
            },
        );
        if ui.ctx.over_quiet(&prefix_r) {
            ui.tip(
                "Translation Bypass Prefix",
                &["Start a message with this prefix to skip translation. The prefix is removed before sending."],
            );
        }
        let ms_label_x = prefix_r.right() + gap * 2.0;
        ui.text(text, ms_label_x, y, ctl, "Minimum Request Interval");
        let ms_r = Rect::new(area.right() - ui.px(90.0), y, ui.px(90.0), ctl);
        let mut ms = self.settings.min_interval_ms.to_string();
        flat::entry(
            ui,
            "interval",
            ms_r,
            &mut ms,
            focus,
            INTERVAL_FIELD,
            flat::Entry::figures().with_unit("ms"),
        );
        if let Ok(v) = ms.trim().parse::<u32>() {
            if *focus == INTERVAL_FIELD {
                self.settings.min_interval_ms = v;
            }
        }
        y += ctl + gap;
        // A test.
        let test_r = Rect::new(area.x, y, area.w - ui.px(80.0) - gap, ctl);
        let enter = flat::entry(
            ui,
            "test",
            test_r,
            &mut self.test,
            focus,
            TEST_FIELD,
            flat::Entry {
                max: 200,
                hint: "Test message",
                ..flat::Entry::words()
            },
        );
        let ready = self.settings.why_not();
        let go_r = Rect::new(test_r.right() + gap, y, ui.px(80.0), ctl);
        if (flat::key(
            ui,
            "test go",
            go_r,
            "Test",
            ready.as_deref().map_or(Look::Plain, Look::Off),
        ) || enter)
            && ready.is_none()
        {
            self.engine.test(&self.settings, &self.test, None);
        }
        if ui.ctx.over_quiet(&go_r) {
            ui.tip(
                "Test",
                &[
                    "Translate the test message into the send language and display the result in chat.",
                    &self.sent_to(),
                ],
            );
        }
        y += ctl + gap;
        ui.text_clipped(dim, area.x, y, ui.px(flat::ROW_H), "All characters share these settings. The chat font does not support some scripts, including Chinese, Thai and Arabic.", area);
    }

    /// The language or channel list open, over the window.
    fn picker(&mut self, ui: &mut Ui<'_, '_, '_>, panel: Rect) {
        let Some((pick, anchor)) = self.pick else {
            return;
        };
        let rows: Vec<(String, String)> = if pick == Pick::ComposeChannel {
            Channel::ALL
                .iter()
                .map(|c| (c.name().to_owned(), String::new()))
                .collect()
        } else {
            let auto = pick == Pick::Source;
            languages::LANGUAGES
                .iter()
                .filter(|(c, _)| auto || *c != languages::AUTO)
                .map(|(c, n)| ((*n).to_owned(), (*c).to_owned()))
                .collect()
        };
        // Two columns where the list is long, so it fits the window.
        let cols = if rows.len() > 16 { 2 } else { 1 };
        let per = rows.len().div_ceil(cols);
        let row_h = ui.px(flat::MENU_ROW);
        let col_w = ui.px(150.0);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: thirty rows at most.
        let (w, h) = (
            col_w * cols as f32 + ui.px(10.0),
            row_h * per as f32 + ui.px(10.0),
        );
        let x = anchor.x.min(panel.right() - w).max(panel.x);
        let y = if anchor.bottom() + h <= panel.bottom() {
            anchor.bottom() + ui.px(2.0)
        } else {
            (panel.bottom() - h).max(panel.y)
        };
        let r = Rect::new(x, y, w, h);
        ui.flush_text();
        flat::popup(ui, r);
        let current = match pick {
            Pick::Receive => self.settings.receive.clone(),
            Pick::Send => self.engine.send_language(&self.settings).to_owned(),
            Pick::Source => self.settings.inbound_source.clone(),
            Pick::DefaultSend => self.settings.default_send.clone(),
            Pick::ComposeChannel => self
                .compose_channel
                .unwrap_or(Channel::Fellowship)
                .name()
                .to_owned(),
        };
        let mut clicked = None;
        for (i, (label, code)) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: thirty rows at most.
            let (cx, cy) = ((i / per) as f32, (i % per) as f32);
            let ir = Rect::new(
                x + ui.px(5.0) + cx * col_w,
                y + ui.px(5.0) + cy * row_h,
                col_w,
                row_h,
            );
            let on = if code.is_empty() {
                *label == current
            } else {
                *code == current
            };
            if flat::menu_row(ui, &format!("pick {label}"), ir, label, on, Look::Plain) {
                clicked = Some(i);
            }
        }
        ui.flush_text();
        if let Some(i) = clicked {
            let (label, code) = &rows[i];
            match pick {
                Pick::Receive => code.clone_into(&mut self.settings.receive),
                Pick::Send => code.clone_into(&mut self.engine.send_language),
                Pick::Source => code.clone_into(&mut self.settings.inbound_source),
                Pick::DefaultSend => code.clone_into(&mut self.settings.default_send),
                Pick::ComposeChannel => self.compose_channel = Channel::parse(label),
            }
            self.pick = None;
        } else if (ui.ctx.input.pressed[0] || ui.ctx.input.pressed[1])
            && !ui.ctx.input.hover(&r)
            && !ui.ctx.input.hover(&anchor)
        {
            self.pick = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ra_translate_turns_it_on_and_off_and_sets_the_languages() {
        let mut tr = Translate::default();
        let (said, _) = tr.command("on");
        assert!(said[0].contains("enabled but unavailable"), "{said:?}");
        tr.settings.key = "k".into();
        let (said, _) = tr.command("send fr");
        assert!(said[0].contains("Send: fr"), "{said:?}");
        let (said, _) = tr.command("send zz");
        assert!(said[0].contains("Unknown language code zz"), "{said:?}");
        tr.command("swap");
        assert_eq!(
            (
                tr.settings.receive.as_str(),
                tr.engine.send_language.as_str()
            ),
            ("fr", "en")
        );
        assert!(tr.command("window").1);
        tr.command("off");
        assert!(!tr.settings.enabled);
        assert!(!tr.remote().0);
        assert!(tr
            .remote()
            .1
            .ends_with("Messages are sent to Google Cloud Translation for translation."));
    }
}
