//! Salvage Multiple Materials at Once starts on: a character whose option the world has off gets
//! it turned on, unless the player turned it off here. That choice is kept for each character in a
//! small file, since the world's own default is off and reads the same.

use std::path::{Path, PathBuf};

use pyreal_client_contract::options::sheet;
use pyreal_client_contract::view::PlayerOption;
use pyreal_client_contract::UiRequest;

use crate::ui::game::GameState;

const OPTION: PlayerOption = PlayerOption::SalvageMultiple;

/// Whether the player turned the option off, and where that is kept.
#[derive(Debug, Default)]
pub struct SalvageMultiple {
    turned_off: bool,
    /// The option as it last read since the character entered the world.
    seen: Option<bool>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
}

impl SalvageMultiple {
    /// The choice of character `name` on the world at `address`, read from `dir` once per
    /// character. With no folder it lasts until the next character.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        self.turned_off = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .is_some_and(|t| t.trim() == "off");
        self.seen = None;
        self.loaded_for = Some(key);
    }

    /// Turn the option on as the character enters the world, and note the player's own changes
    /// of it, from the settings, a key or a plugin.
    pub fn follow(&mut self, state: &GameState, requests: &mut Vec<UiRequest>) {
        let offered = sheet::row_of_option(OPTION).is_some_and(|r| r.needs.met(state.era.as_ref()))
            && (!state.wire_1999 || super::options::option_on_1999_wire(OPTION));
        if !state.options_known || !offered {
            self.seen = None;
            return;
        }
        let on = state.option(OPTION);
        match (self.seen.replace(on), on) {
            (Some(true), false) => self.keep(true),
            (_, true) => self.keep(false),
            (None, false) if !self.turned_off => {
                requests.push(UiRequest::SetPlayerOption(OPTION, true));
            }
            _ => {}
        }
    }

    /// Out of the world: the next to enter is looked at afresh.
    pub fn left_world(&mut self) {
        self.seen = None;
    }

    fn keep(&mut self, turned_off: bool) {
        if self.turned_off == turned_off {
            return;
        }
        self.turned_off = turned_off;
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, if turned_off { "off\n" } else { "on\n" }));
        if let Err(e) = written {
            tracing::warn!("the salvage setting was not kept: {e}");
        }
    }
}

/// The file a character's choice is kept in, beside its marks.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    super::marks::file_name(address, name).replacen("horizon-marks-", "horizon-salvage-", 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(name: &str, on: bool) -> GameState {
        GameState {
            in_world: true,
            options_known: true,
            name: name.into(),
            address: "127.0.0.1:9000".into(),
            options: vec![(OPTION, on)],
            ..GameState::default()
        }
    }

    /// What is asked as `state`'s character is followed for a frame.
    fn follow(s: &mut SalvageMultiple, dir: &Path, state: &GameState) -> Vec<UiRequest> {
        let mut asked = Vec::new();
        s.load_for(Some(dir), &state.address, &state.name);
        s.follow(state, &mut asked);
        asked
    }

    #[test]
    fn it_starts_on_and_stays_off_once_the_player_turns_it_off() {
        let dir = std::env::temp_dir().join(format!("pyreal-salvage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let turn_on = [UiRequest::SetPlayerOption(OPTION, true)];
        let (off, on) = (world("Tester", false), world("Tester", true));

        let mut s = SalvageMultiple::default();
        assert_eq!(follow(&mut s, &dir, &off), turn_on);
        assert!(follow(&mut s, &dir, &off).is_empty(), "asked once");
        assert!(follow(&mut s, &dir, &on).is_empty());
        // Not saved by the world before the client closed: asked again the next time.
        let mut s = SalvageMultiple::default();
        assert_eq!(follow(&mut s, &dir, &off), turn_on);
        assert!(follow(&mut s, &dir, &on).is_empty());
        // The player turns it off, and it stays off over a new log in and a new start.
        assert!(follow(&mut s, &dir, &off).is_empty());
        s.left_world();
        assert!(follow(&mut s, &dir, &off).is_empty());
        let mut s = SalvageMultiple::default();
        assert!(follow(&mut s, &dir, &off).is_empty());
        // Another character has its own.
        assert_eq!(follow(&mut s, &dir, &world("Other", false)), turn_on);
        // On again, it is no longer the player's choice to have it off.
        assert!(follow(&mut s, &dir, &off).is_empty());
        assert!(follow(&mut s, &dir, &on).is_empty());
        let mut s = SalvageMultiple::default();
        assert_eq!(follow(&mut s, &dir, &off), turn_on);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_asked_before_the_options_come_or_in_a_world_without_it() {
        let dir = Path::new("/nonexistent");
        let mut s = SalvageMultiple::default();
        let mut state = world("Tester", false);
        state.options_known = false;
        assert!(follow(&mut s, dir, &state).is_empty());
        state.options_known = true;
        state.era = Some(pyreal_primitives::EraFeatures {
            salvaging: false,
            ..pyreal_primitives::EraFeatures::ALL
        });
        assert!(follow(&mut s, dir, &state).is_empty());
        state.era = Some(pyreal_primitives::EraFeatures::INFILTRATION);
        state.wire_1999 = true;
        assert!(follow(&mut s, dir, &state).is_empty());
        state.wire_1999 = false;
        assert_eq!(follow(&mut s, dir, &state).len(), 1);
    }
}
