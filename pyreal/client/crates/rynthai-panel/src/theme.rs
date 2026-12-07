//! The panel's colours, taken from the skin: RynthAi's nine theme colours (its Background, Key
//! face, Inset, Hairline, Text, Muted, Faint, Accent and Highlight) read from the kit's palette and
//! text colours, so the panel follows the skin in use. The activities' own colours are Pyreal's
//! gold family ([`crate::icons::accent`]).

use pyreal_ui_kit::draw::Argb;
use pyreal_ui_kit::widgets::Ctx;

use crate::icons::{alpha, mix};

/// The colours a frame is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub bg: Argb,
    pub key: Argb,
    pub inset: Argb,
    pub line: Argb,
    pub text: Argb,
    pub dim: Argb,
    pub faint: Argb,
    pub accent: Argb,
    pub hi: Argb,
}

/// RynthAi's fixed colours for what the activity line says, in Pyreal's family.
pub mod fixed {
    use pyreal_ui_kit::draw::Argb;

    /// Combat and healing (RynthAi's red text).
    pub const HP_TEXT: Argb = crate::icons::accent::RED;
    /// Stamina (RynthAi's green), and a good frame rate.
    pub const ST_TEXT: Argb = crate::icons::accent::GREEN;
    /// Mana (RynthAi's blue).
    pub const MN_TEXT: Argb = 0xFFB8_C8E0;
    /// Looting and the report key's mark.
    pub const GOLD: Argb = crate::icons::accent::GOLD;
    /// Buffing.
    pub const VIOLET: Argb = crate::icons::accent::VIOLET;
    pub const BLACK: Argb = 0xFF00_0000;
    pub const WHITE: Argb = 0xFFFF_FFFF;
}

impl Theme {
    /// The skin's colours for this frame.
    #[must_use]
    pub fn of(palette: &pyreal_ui_kit::palette::Palette, ctx: &Ctx<'_>) -> Self {
        let bg = palette.panel | 0xFF00_0000;
        let text = ctx.colours.text();
        let dim = ctx.colours.dim();
        let rule = if palette.check_rule >> 24 == 0 {
            palette.label
        } else {
            palette.check_rule
        };
        Self {
            bg,
            // The skin's button face, lifted off the ground where the two are too near to tell.
            key: if near(palette.button, bg) {
                mix(bg, text, 0.1)
            } else {
                palette.button | 0xFF00_0000
            },
            inset: mix(bg, 0xFF00_0000, 0.35),
            line: mix(bg, rule, 0.35),
            text,
            dim,
            faint: mix(dim, bg, 0.3),
            accent: palette.label_lit | 0xFF00_0000,
            hi: palette.pip_lit | 0xFF00_0000,
        }
    }

    /// `c` with its alpha set to `a`, as RynthAi's `A()`.
    #[must_use]
    pub fn a(c: Argb, a: f32) -> Argb {
        alpha(c, a)
    }
}

/// Whether two colours are within a few steps of each other in every channel.
fn near(a: Argb, b: Argb) -> bool {
    [16u32, 8, 0].iter().all(|s| {
        let (x, y) = ((a >> s) & 0xFF, (b >> s) & 0xFF);
        x.abs_diff(y) < 10
    })
}
