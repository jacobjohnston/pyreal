//! RynthVision's dungeon light: where it lights, how brightly, and what it says of itself. It
//! raises the ambient light the world is drawn with and never lowers it.

/// The game's own ambient light in a dungeon, as a share of full.
const DUNGEON_LEVEL: f32 = 0.2;

pub const STRENGTH: (u32, u32) = (0, 100);
pub const DEFAULT_STRENGTH: u32 = 40;

/// The light's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    White,
    Torch,
    Moon,
}

impl Tone {
    /// In the settings window's order.
    pub const ALL: [Self; 3] = [Self::White, Self::Torch, Self::Moon];

    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Torch => "torch",
            Self::Moon => "moon",
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| t.word().eq_ignore_ascii_case(word))
    }

    /// `0xRRGGBB`.
    #[must_use]
    pub const fn colour(self) -> u32 {
        match self {
            Self::White => 0x00FF_FFFF,
            Self::Torch => 0x00FF_D8A8,
            Self::Moon => 0x00C8_D8FF,
        }
    }
}

/// Where the character is, as the game picks its ambient light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    #[default]
    Nowhere,
    Outdoors,
    /// A room that sees outside.
    Building,
    Dungeon,
}

impl Place {
    /// The place of `cell`, which sees outside or not.
    #[must_use]
    pub const fn of(cell: u32, seen_outside: bool) -> Self {
        if cell >> 16 == 0 {
            Self::Nowhere
        } else if cell & 0xFFFF < 0x100 {
            Self::Outdoors
        } else if seen_outside {
            Self::Building
        } else {
            Self::Dungeon
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Nowhere => "not in the world",
            Self::Outdoors => "outdoors",
            Self::Building => "in a building",
            Self::Dungeon => "in a dungeon",
        }
    }
}

/// Where the light lights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    #[default]
    Dungeons,
    Indoors,
    Everywhere,
}

impl Scope {
    /// In the settings window's order.
    pub const ALL: [Self; 3] = [Self::Dungeons, Self::Indoors, Self::Everywhere];

    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Dungeons => "dungeons",
            Self::Indoors => "indoors",
            Self::Everywhere => "everywhere",
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "dungeon" | "dungeons" => Self::Dungeons,
            "indoor" | "indoors" | "inside" => Self::Indoors,
            "everywhere" | "all" | "always" => Self::Everywhere,
            _ => return None,
        })
    }

    /// Whether the light lights `place`.
    #[must_use]
    pub const fn lights(self, place: Place) -> bool {
        match place {
            Place::Nowhere => false,
            Place::Dungeon => true,
            Place::Building => !matches!(self, Self::Dungeons),
            Place::Outdoors => matches!(self, Self::Everywhere),
        }
    }
}

/// The light as the player set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Light {
    pub on: bool,
    /// 0 for the game's own dungeon, 100 for every wall fully lit.
    pub strength: u32,
    pub tone: Tone,
    pub scope: Scope,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            on: false,
            strength: DEFAULT_STRENGTH,
            tone: Tone::White,
            scope: Scope::Dungeons,
        }
    }
}

impl Light {
    /// The floor under the world's ambient light at `place`, `0xRRGGBB`; 0 for none.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub fn floor(&self, place: Place) -> u32 {
        if !self.on || self.strength == 0 || !self.scope.lights(place) {
            return 0;
        }
        let level = DUNGEON_LEVEL + (1.0 - DUNGEON_LEVEL) * self.strength.min(100) as f32 / 100.0;
        let channel = |shift: u32| {
            let c = ((self.tone.colour() >> shift) & 0xFF) as f32;
            ((c * level).round().clamp(0.0, 255.0) as u32) << shift
        };
        channel(16) | channel(8) | channel(0)
    }

    /// Its settings in a line, for the chat.
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "Dungeon light {}: strength {}%, {}, {}.",
            if self.on { "on" } else { "off" },
            self.strength,
            self.scope.word(),
            self.tone.word()
        )
    }

    /// What it does at `place`, `ambient` the world's light without it and with it.
    #[must_use]
    pub fn status(&self, place: Place, ambient: Option<(u32, u32)>) -> String {
        if !self.on {
            return format!("Off. Strength {}%, {}.", self.strength, self.scope.word());
        }
        if place == Place::Nowhere {
            return "On, and waiting for a character in the world.".to_owned();
        }
        if !self.scope.lights(place) {
            return format!(
                "On for {}. It isn't lighting here ({}).",
                self.scope.word(),
                place.words()
            );
        }
        let levels = ambient.map_or_else(String::new, |(own, lit)| {
            format!(": ambient light {}% to {}%", percent(own), percent(lit))
        });
        format!("Lighting {}{levels}.", place.words())
    }
}

/// A colour's brightest channel, in percent.
fn percent(rgb: u32) -> u32 {
    let most = ((rgb >> 16) & 0xFF).max((rgb >> 8) & 0xFF).max(rgb & 0xFF);
    (most * 100 + 127) / 255
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Light = Light {
        on: true,
        strength: DEFAULT_STRENGTH,
        tone: Tone::White,
        scope: Scope::Dungeons,
    };

    #[test]
    fn the_light_reaches_the_places_its_scope_names() {
        assert_eq!(Place::of(0x0000_0101, false), Place::Nowhere);
        assert_eq!(Place::of(0xA9B4_0021, false), Place::Outdoors);
        assert_eq!(Place::of(0xA9B4_0121, true), Place::Building);
        assert_eq!(Place::of(0x01A3_0121, false), Place::Dungeon);
        let lit = |scope: Scope| {
            [Place::Outdoors, Place::Building, Place::Dungeon].map(|p| scope.lights(p))
        };
        assert_eq!(lit(Scope::Dungeons), [false, false, true]);
        assert_eq!(lit(Scope::Indoors), [false, true, true]);
        assert_eq!(lit(Scope::Everywhere), [true, true, true]);
    }

    #[test]
    fn strength_runs_from_the_games_own_dungeon_to_full() {
        // 40 gives 52 percent, as RynthVision's does.
        assert_eq!(ON.floor(Place::Dungeon), 0x0085_8585);
        assert_eq!(
            Light {
                strength: 100,
                ..ON
            }
            .floor(Place::Dungeon),
            0x00FF_FFFF
        );
        assert_eq!(Light { strength: 0, ..ON }.floor(Place::Dungeon), 0);
        assert_eq!(Light { on: false, ..ON }.floor(Place::Dungeon), 0);
        assert_eq!(ON.floor(Place::Outdoors), 0);
        let torch = Light {
            strength: 100,
            tone: Tone::Torch,
            ..ON
        };
        assert_eq!(torch.floor(Place::Dungeon), 0x00FF_D8A8);
    }

    #[test]
    fn it_says_what_it_does_here() {
        assert_eq!(
            ON.status(Place::Dungeon, Some((0x33_3333, 0x85_8585))),
            "Lighting in a dungeon: ambient light 20% to 52%."
        );
        assert_eq!(
            ON.status(Place::Outdoors, None),
            "On for dungeons. It isn't lighting here (outdoors)."
        );
        assert_eq!(
            ON.summary(),
            "Dungeon light on: strength 40%, dungeons, white."
        );
    }
}
