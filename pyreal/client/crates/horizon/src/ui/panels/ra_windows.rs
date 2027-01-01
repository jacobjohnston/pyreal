//! RynthAi's typed words that open or close a window (`/ra buttons`, `/ra spells`), and those that
//! ask the client for something a window's button gives (`/ra clearbusy`).

use pyreal_rynthai_panel as panel;

use super::rynth_settings::CorpseWord;
use super::{WindowId, Windows};
use crate::ui::game::GameState;
use crate::ui::Outcome;

/// The first words after `/ra` answered here.
pub const WORDS: [&str; 18] = [
    "buttons",
    "button",
    "spells",
    "miniremote",
    "remote",
    "hub",
    "quests",
    "itemhud",
    "huds",
    "daynight",
    "bar",
    "clearbusy",
    "owncorpse",
    "mycorpse",
    "atlas",
    // RynthAi's own maps window, whose place the Dungeon Atlas takes.
    "acmaps",
    // With `show` alone: their other words are Auto-Combat's and Auto-Buff's.
    "dfheight",
    "buffitems",
];

/// The word `text` types and what follows it, both lower case, when it is one of [`WORDS`].
#[must_use]
pub fn read(text: &str) -> Option<(&'static str, String)> {
    let mut words = text
        .trim()
        .strip_prefix(['/', '@'])?
        .split_whitespace()
        .map(str::to_ascii_lowercase);
    if words.next()? != "ra" {
        return None;
    }
    let first = words.next()?;
    let word = WORDS.into_iter().find(|w| *w == first)?;
    let rest = words.collect::<Vec<_>>().join(" ");
    let its_window = matches!(rest.as_str(), "show" | "open" | "panel" | "window");
    (its_window || !["dfheight", "buffitems"].contains(&word)).then_some((word, rest))
}

impl Windows {
    /// One of [`WORDS`], carried out: what to tell the player, or nothing when a window opening or
    /// closing says it.
    pub fn ra_window_word(
        &mut self,
        (word, rest): (&str, &str),
        state: &GameState,
        now: f64,
        out: &mut Outcome,
    ) -> Option<String> {
        match word {
            "clearbusy" => {
                out.requests
                    .push(pyreal_client_contract::UiRequest::ClearBusy);
                return None;
            }
            "owncorpse" | "mycorpse" => {
                let ask = match rest {
                    "" => CorpseWord::Where,
                    "go" => CorpseWord::Go,
                    "stop" => CorpseWord::Stop,
                    _ => return Some("/ra owncorpse takes go or stop.".to_owned()),
                };
                return Some(self.corpse_word(ask, state, now, out));
            }
            "atlas" | "acmaps" => {
                self.atlas_word(rest, now);
                return None;
            }
            "daynight" => return Some(self.day_night_word(rest, state)),
            "bar" => return Some(self.rynth_bar_word(rest)),
            "dfheight" => {
                self.open(WindowId::DirtyFighting, now);
                return None;
            }
            "buffitems" => {
                self.rynth_settings.show_tab("Buffing");
                self.open(WindowId::RynthSettings, now);
                return None;
            }
            _ => {}
        }
        let open = match word {
            "miniremote" | "remote" | "hub" => {
                self.is_open(WindowId::RynthAi) && self.remote_drawer_open()
            }
            "itemhud" | "huds" => self.show_item_counts,
            "quests" => self.is_open(WindowId::Journal),
            "spells" => self.is_open(WindowId::Actions),
            _ => self.is_open(WindowId::CommandButtons),
        };
        let show = match rest {
            // RynthAi's `/ra buttons` shows them, and its others toggle.
            "" => word.starts_with("button") || !open,
            "toggle" => !open,
            "show" | "open" | "on" => true,
            "hide" | "close" | "off" => false,
            _ => return Some(format!("/ra {word} takes show, hide or toggle.")),
        };
        if show == open {
            return None;
        }
        let id = match word {
            "miniremote" | "remote" | "hub" => {
                if show {
                    self.open(WindowId::RynthAi, now);
                }
                if self.remote_drawer_open() != show {
                    let mut o = panel::Output::default();
                    panel::drawers::toggle(&mut self.rynthai.state, panel::Drawer::Remote, &mut o);
                    self.rynthai.save();
                }
                return None;
            }
            "itemhud" | "huds" => {
                if let Some(why) = state.feature_refusal(super::item_counts::FEATURE) {
                    return Some(why);
                }
                out.settings.push(("item-counts".into(), show.to_string()));
                return Some(format!(
                    "Item Counts is {}.{}",
                    if show { "on" } else { "off" },
                    if show {
                        " Right-click an item in your inventory to count it on screen."
                    } else {
                        ""
                    }
                ));
            }
            "quests" => WindowId::Journal,
            "spells" => WindowId::Actions,
            _ => WindowId::CommandButtons,
        };
        if show {
            self.open(id, now);
        } else {
            self.close(id);
        }
        None
    }

    fn remote_drawer_open(&self) -> bool {
        let p = &self.rynthai.state.prefs;
        [p.left, p.right].contains(&Some(panel::Drawer::Remote))
    }
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn a_word_is_read_with_what_follows_it() {
        let read = |t| read(t).map(|(w, r)| format!("{w}|{r}"));
        assert_eq!(read("/ra Buttons Hide"), Some("buttons|hide".to_owned()));
        assert_eq!(read(" @ra clearbusy "), Some("clearbusy|".to_owned()));
        assert_eq!(
            read("/ra buffitems window"),
            Some("buffitems|window".to_owned())
        );
        assert_eq!(read("/ra buffitems on"), None);
        assert_eq!(read("/ra dfheight"), None);
        assert_eq!(read("/ra start"), None);
        assert_eq!(read("/vt spells"), None);
        assert_eq!(read("spells"), None);
    }
}
