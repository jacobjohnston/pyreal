//! The hotkeys carried out, the way the windows carry out the same things: the dashboard's Start,
//! Stop and switches through its own requests, windows opened and closed, chat lines sent for the
//! client's command interpreter. Also the answers to `/rc hotkey` and `/rc hotkeys`, which Pyreal
//! gives itself before a line goes on to the game.

use pyreal_client_contract::UiRequest;
use pyreal_rynthai_panel::{Key, Request};

use super::automation::AutomationRequest;
use super::{WindowId, Windows};
use crate::ui::game::GameState;
use crate::ui::hotkeys::{self, Does, HotkeyBinding, KeyCombo};
use crate::ui::Outcome;

/// Pyreal's own key bindings, each key with what it does, as the key bindings page has them:
/// what a hotkey on the same key takes from the game. `None` while they can't be read.
#[must_use]
pub fn game_keys(state: &GameState) -> Option<Vec<(KeyCombo, String)>> {
    let view = state.key_bindings.as_ref().filter(|k| !k.rows.is_empty())?;
    Some(
        view.rows
            .iter()
            .flat_map(|r| {
                r.keys
                    .iter()
                    .filter_map(|label| hotkeys::read_game_key(label))
                    .map(|c| (c, r.caption.clone()))
            })
            .collect(),
    )
}

/// The words after `/rc` in a chat line that is one of Pyreal's own `/rc` commands: `/rc hotkey`,
/// `/rc hotkeys`, those of RynthCore's bar, or `/rc` alone. `None` for any other line, which goes
/// on as it is.
#[must_use]
pub fn rc_words(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix('/')?;
    let (verb, args) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(v, a)| (v, a.trim()));
    if !verb.eq_ignore_ascii_case("rc") {
        return None;
    }
    let first = args.split_whitespace().next().unwrap_or("");
    (first.is_empty()
        || first.eq_ignore_ascii_case("hotkey")
        || first.eq_ignore_ascii_case("hotkeys")
        || bar_words(args).is_some())
    .then_some(args)
}

/// What RynthCore's `/rc resetbar` and `/rc ui bar...` ask of the bar, as `/ra bar` takes it.
fn bar_words(args: &str) -> Option<String> {
    let args = args.to_ascii_lowercase();
    let mut words = args.split_whitespace();
    match words.next()? {
        "resetbar" | "barreset" => Some("reset".to_owned()),
        "ui" => {
            let what = words.next()?.strip_prefix("bar")?;
            ["size", "rows", "icons", "layout"]
                .contains(&what)
                .then(|| format!("{what} {}", words.next().unwrap_or("status")))
        }
        _ => None,
    }
}

/// A line in the chat, from Pyreal.
fn say(out: &mut Outcome, text: String) {
    out.requests.push(UiRequest::DisplayChatText {
        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
        channel: pyreal_client_model::chat::text_type::DEFAULT,
        text,
    });
}

impl Windows {
    /// Each frame, after the windows: the hotkeys' file looked at, a capture let go once the
    /// Hotkeys tab is no longer shown, the hotkeys fired since the last frame carried out, and the
    /// `/rc` lines of the frame answered.
    pub fn follow_hotkeys(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        self.hotkeys.follow(now);
        let shown = self.is_open(WindowId::RynthSettings)
            && super::rynth_settings::tabs()
                .get(self.rynth_settings.tab)
                .is_some_and(|t| t.name == super::rynth_settings::HOTKEYS_TAB);
        if !shown {
            self.hotkeys.cancel_capture();
        }
        for b in std::mem::take(&mut self.hotkeys.fired) {
            self.run_hotkey(&b, state, now, out);
        }
        self.answer_rc(state, now, out);
    }

    /// One hotkey carried out.
    fn run_hotkey(&mut self, b: &HotkeyBinding, state: &GameState, now: f64, out: &mut Outcome) {
        let combo = b.combo;
        if b.is_command() {
            let line = b.command.trim();
            if !line.is_empty() {
                out.chat.push(line.to_owned());
            }
            return;
        }
        let Some(a) = hotkeys::find(&b.action) else {
            return;
        };
        let Ok(does) = a.does else {
            return;
        };
        match does {
            Does::Run => {
                let view = self.rynthai_view(state, now);
                match view.run_not {
                    Some(why) => say(
                        out,
                        format!("The hotkey {combo} can't start or stop the macro now. {why}"),
                    ),
                    None => self.rynthai_request(state, now, Request::Run(!view.run.runs()), out),
                }
            }
            Does::Switch(key) => {
                let view = self.rynthai_view(state, now);
                let switch = match key {
                    Key::Combat => Some(view.combat),
                    Key::Buffing => Some(view.buffing),
                    Key::Navigation => Some(view.navigation),
                    Key::Looting => Some(view.looting),
                    Key::Meta => Some(view.meta),
                    Key::Sort => view.sort,
                    Key::Hunt => Some(view.hunt),
                    Key::Patrol => Some(view.patrol_start),
                    Key::Camp => Some(view.camp),
                };
                match switch {
                    None => say(out, format!("The hotkey {combo} has no {} here.", a.name)),
                    Some(s) => match s.not {
                        Some(why) => {
                            say(
                                out,
                                format!("The hotkey {combo} can't do {} now. {why}", a.name),
                            );
                        }
                        None => self.rynthai_request(state, now, Request::Switch(key, !s.on), out),
                    },
                }
            }
            Does::Rebuff(on) => self.rynthai_request(state, now, Request::ForceRebuff(on), out),
            Does::Chat(line) => {
                if a.has_param() && b.command.trim().is_empty() {
                    say(
                        out,
                        format!(
                            "The hotkey {combo} has no {} picked. Edit it in Settings on the Hotkeys tab.",
                            a.param.unwrap_or_default().to_lowercase()
                        ),
                    );
                } else {
                    out.chat.push(hotkeys::chat_for(line, b));
                }
            }
            Does::Window(id) => {
                if self.offers(id) {
                    self.toggle(id, now);
                } else {
                    say(
                        out,
                        format!("The hotkey {combo} can't open that window here."),
                    );
                }
            }
            Does::PluginPanel => self.automation.request(AutomationRequest::PluginPanel),
        }
    }

    /// The frame's `/rc hotkey` and `/rc hotkeys` lines, typed or sent by a hotkey, answered here
    /// and taken out of what goes on to the game.
    fn answer_rc(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        let mut asked = Vec::new();
        out.requests.retain(|r| match r {
            UiRequest::ChatLine { text, .. } => match rc_words(text) {
                Some(words) => {
                    asked.push(words.to_owned());
                    false
                }
                None => true,
            },
            _ => true,
        });
        out.chat.retain(|line| match rc_words(line) {
            Some(words) => {
                asked.push(words.to_owned());
                false
            }
            None => true,
        });
        if asked.is_empty() {
            return;
        }
        let keys = game_keys(state);
        for words in asked {
            let (first, rest) = words
                .split_once(char::is_whitespace)
                .map_or((words.as_str(), ""), |(f, r)| (f, r.trim()));
            if let Some(bar) = bar_words(&words) {
                let said = self.rynth_bar_word(&bar);
                say(out, said);
            } else if first.eq_ignore_ascii_case("hotkeys") {
                self.open(WindowId::RynthSettings, now);
                self.rynth_settings
                    .show_tab(super::rynth_settings::HOTKEYS_TAB);
            } else if first.eq_ignore_ascii_case("hotkey") {
                for line in self.hotkeys.command(rest, keys.as_deref()) {
                    say(out, line);
                }
            } else {
                say(
                    out,
                    "Pyreal answers /rc hotkey, /rc hotkeys and /rc resetbar. /rc hotkey alone says how to use it."
                        .to_owned(),
                );
            }
        }
    }
}
