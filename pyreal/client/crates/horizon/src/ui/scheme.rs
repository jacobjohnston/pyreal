//! The interface's colour schemes: its own colours, the original game's interfaces' colours
//! ([`pyreal_ui_kit::scheme`]), each from the game's own panels of its time, and black and silver.

use pyreal_ui_kit::scheme::Scheme;

/// A colour scheme the player can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColourScheme {
    /// The interface's own teal stone and bronze.
    #[default]
    Horizon,
    /// End of Retail's panels: dark earth and gold (the panel grounds `0x06001421`, `0x0600128A`,
    /// `0x060022BA` and their gilt rules).
    ThroneOfDestiny,
    /// End of Retail's log-in and character list: night blue and gold (`0x0600195C` to
    /// `0x06001965`, `0x06004D26`).
    EmpyreanBlue,
    /// The 1999 to 2005 panels: gunmetal and blue steel with copper (`0x060019E5`, `0x06000FA8`,
    /// the spellbook's rows and its rust scroll bar).
    LugianBronze,
    /// The 1999 to 2005 log and log-in news: rust leather and gold (`0x06001115`, `0x060004BD`,
    /// `0x0600123A`).
    ClassicLeather,
    /// Black panels with silver frames, rules and headings, after the Virindi's cloaks and masks:
    /// not after the game's interface.
    VirindiSickle,
}

impl ColourScheme {
    pub const ALL: [Self; 6] = [
        Self::Horizon,
        Self::ThroneOfDestiny,
        Self::EmpyreanBlue,
        Self::LugianBronze,
        Self::ClassicLeather,
        Self::VirindiSickle,
    ];

    /// Its name in the settings.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Horizon => "Horizon",
            Self::ThroneOfDestiny => "Throne of Destiny",
            Self::EmpyreanBlue => "Empyrean Blue",
            Self::LugianBronze => "Lugian Bronze",
            Self::ClassicLeather => "Classic Leather",
            Self::VirindiSickle => "Virindi Sickle",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Horizon => "horizon",
            Self::ThroneOfDestiny => "throne-of-destiny",
            Self::EmpyreanBlue => "empyrean-blue",
            Self::LugianBronze => "lugian-bronze",
            Self::ClassicLeather => "classic-leather",
            Self::VirindiSickle => "virindi-sickle",
        }
    }

    /// The scheme a settings file's word names, or its word before it was renamed.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        match word.trim() {
            "midnight" => Some(Self::EmpyreanBlue),
            "classic-steel" => Some(Self::LugianBronze),
            w => Self::ALL.into_iter().find(|s| s.word() == w),
        }
    }

    /// Its colours; none for the interface's own.
    #[must_use]
    pub fn scheme(self) -> Option<Scheme> {
        Some(match self {
            Self::Horizon => return None,
            Self::ThroneOfDestiny => Scheme {
                ground: 0xFF30_2619,
                ground_light: 0xFF64_5038,
                trim: 0xFFB0_8D4E,
                trim_light: 0xFFF2_D58C,
                text: 0xFFF3_EBD8,
                dim: 0xFFA9_9A80,
                heading: 0xFFF0_DCA4,
                heading_edge: 0xFF1C_1208,
                log: 0xFF2E_2614,
            },
            Self::EmpyreanBlue => Scheme {
                ground: 0xFF18_2C4A,
                ground_light: 0xFF3E_5A82,
                trim: 0xFFB8_964E,
                trim_light: 0xFFF4_DC94,
                text: 0xFFE6_ECF5,
                dim: 0xFF8D_9AB0,
                heading: 0xFFF2_DDA2,
                heading_edge: 0xFF0A_1220,
                log: 0xFF13_223A,
            },
            Self::LugianBronze => Scheme {
                ground: 0xFF35_3340,
                ground_light: 0xFF74_7888,
                trim: 0xFFA0_603C,
                trim_light: 0xFFE8_A878,
                text: 0xFFFF_FFFF,
                dim: 0xFFB4_B0BC,
                heading: 0xFFF4_ECE4,
                heading_edge: 0xFF00_0000,
                log: 0xFF2C_2A33,
            },
            Self::ClassicLeather => Scheme {
                ground: 0xFF52_2410,
                ground_light: 0xFF92_5430,
                trim: 0xFFC4_9A48,
                trim_light: 0xFFFC_E49A,
                text: 0xFFF6_EAD2,
                dim: 0xFFC4_A88C,
                heading: 0xFFFF_E6A0,
                heading_edge: 0xFF2A_0E04,
                log: 0xFF53_1E08,
            },
            Self::VirindiSickle => Scheme {
                ground: 0xFF16_1719,
                ground_light: 0xFF4A_4D54,
                trim: 0xFFA4_A9B2,
                trim_light: 0xFFF0_F3F8,
                text: 0xFFF2_F4F7,
                dim: 0xFFA2_A7B0,
                heading: 0xFFE2_E7EF,
                heading_edge: 0xFF00_0000,
                log: 0xFF0D_0E10,
            },
        })
    }

    /// The log window's ground at `opacity`.
    #[must_use]
    pub fn log_ground(scheme: Option<&Scheme>, opacity: f32) -> crate::draw::Argb {
        crate::draw::with_alpha(scheme.map_or(0xFF10_1010, |s| s.log), opacity)
    }

    /// The text colours it draws with.
    #[must_use]
    pub fn colours(self) -> pyreal_ui_kit::colours::Colours {
        self.scheme().map_or_else(Default::default, |s| {
            pyreal_ui_kit::colours::Colours::for_scheme(&s)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_other_scheme_fills_every_colour_and_horizon_keeps_its_own() {
        assert!(ColourScheme::Horizon.scheme().is_none());
        assert_eq!(ColourScheme::default(), ColourScheme::Horizon);
        let mut grounds = Vec::new();
        for c in ColourScheme::ALL.into_iter().skip(1) {
            let s = c.scheme().expect("every scheme but Horizon has colours");
            for (slot, colour) in s.slots() {
                assert_eq!(colour >> 24, 0xFF, "{} {slot} is opaque", c.name());
            }
            for (slot, colour) in s.slots().into_iter().filter(|(n, _)| *n != "heading edge") {
                assert_ne!(colour & 0x00FF_FFFF, 0, "{} {slot} is set", c.name());
            }
            assert_ne!(s.ground, s.trim, "{}", c.name());
            grounds.push(s.ground);
        }
        grounds.sort_unstable();
        grounds.dedup();
        assert_eq!(
            grounds.len(),
            ColourScheme::ALL.len() - 1,
            "each scheme has its own ground"
        );
    }

    #[test]
    fn each_scheme_is_named_and_read_back_by_its_word() {
        for c in ColourScheme::ALL {
            assert_eq!(ColourScheme::from_word(c.word()), Some(c));
            assert!(!c.name().is_empty());
        }
        assert_eq!(ColourScheme::from_word("plaid"), None);
        assert_eq!(
            ColourScheme::from_word("midnight"),
            Some(ColourScheme::EmpyreanBlue),
            "a file from before the rename keeps its scheme"
        );
        assert_eq!(
            ColourScheme::from_word("classic-steel"),
            Some(ColourScheme::LugianBronze)
        );
        assert_eq!(
            ColourScheme::log_ground(None, 1.0),
            0xFF10_1010,
            "Horizon's log keeps its ground"
        );
        let leather = ColourScheme::ClassicLeather.scheme();
        assert_eq!(
            ColourScheme::log_ground(leather.as_ref(), 1.0),
            leather.map(|s| s.log).unwrap()
        );
    }

    #[test]
    fn virindi_sickle_is_dark_and_cool_and_turns_the_cream_and_gold_text_silver() {
        use std::sync::Arc;
        let s = ColourScheme::VirindiSickle
            .scheme()
            .expect("Virindi Sickle has colours");
        let bright = |c: u32| {
            let [r, g, b] = [16, 8, 0].map(|k| f32::from(((c >> k) & 0xFF) as u8));
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        assert!(
            bright(s.ground) < 30.0 && bright(s.log) < 30.0,
            "black panels"
        );
        assert!(
            bright(s.trim) > 140.0 && bright(s.trim_light) > 220.0,
            "silver trim"
        );
        for c in [s.ground, s.trim, s.trim_light, s.heading] {
            let [r, b] = [16, 0].map(|k| i32::from(((c >> k) & 0xFF) as u8));
            assert!((r - b).abs() <= 0x10, "{c:08X} is grey, not warm");
        }
        assert!(
            bright(s.text) - bright(s.ground) > 180.0,
            "the text reads on the ground"
        );
        assert!(
            bright(s.dim) - bright(s.ground) > 100.0,
            "dim text reads too"
        );
        assert!(s.cool_trim());
        for c in ColourScheme::ALL.into_iter().skip(1) {
            if c != ColourScheme::VirindiSickle {
                assert!(!c.scheme().unwrap().cool_trim(), "{} is warm", c.name());
            }
        }
        let own = crate::art::Art::new(Arc::new(crate::pieces::Pieces::built_in()));
        let silver = own.with_scheme(Some(s));
        let steel = own.with_scheme(ColourScheme::LugianBronze.scheme());
        assert_eq!(silver.text_colour(0xFFEE_E1C5), s.heading);
        assert_eq!(
            silver.text_colour(0xFFF5_EBD2),
            s.heading,
            "the compass letters' cream"
        );
        assert_eq!(
            silver.text_colour(0x80FF_D878),
            0x8000_0000 | (s.trim_light & 0x00FF_FFFF)
        );
        assert_eq!(silver.text_colour(0xFFFF_FFFF), s.text);
        assert_eq!(
            silver.text_colour(0xFFC8_1E22),
            0xFFC8_1E22,
            "a strong colour stays"
        );
        assert_eq!(
            steel.text_colour(0xFFEE_E1C5),
            0xFFEE_E1C5,
            "a warm scheme keeps cream"
        );
        assert_eq!(own.text_colour(0xFFEE_E1C5), 0xFFEE_E1C5);
    }

    #[test]
    fn a_scheme_recolours_the_windows_pieces_and_leaves_the_tinted_and_lit_ones() {
        use std::sync::Arc;
        let own = crate::art::Art::new(Arc::new(crate::pieces::Pieces::built_in()));
        let picture = |art: &crate::art::Art, name: &str| {
            art.piece_picture(name).expect(name).levels.remove(0)
        };
        for scheme in [ColourScheme::LugianBronze, ColourScheme::VirindiSickle] {
            let other = own.with_scheme(scheme.scheme());
            for name in [
                "window.fill",
                "window.top",
                "button.normal.mid",
                "tab.selected.mid",
            ] {
                assert_ne!(
                    picture(&own, name),
                    picture(&other, name),
                    "{name} recoloured in {}",
                    scheme.name()
                );
            }
            for name in ["gauge.fill", "ring.outer", "cross.glow"] {
                assert_eq!(
                    picture(&own, name),
                    picture(&other, name),
                    "{name} kept in {}",
                    scheme.name()
                );
            }
        }
    }
}
