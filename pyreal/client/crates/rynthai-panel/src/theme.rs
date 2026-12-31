//! The panel's colours: RynthAi's nine theme colours (its Background, Key face, Inset, Hairline,
//! Text, Muted, Faint, Accent and Highlight) and its Title bars. Under Pyreal's Theme they are the
//! own art's tones, which the colour scheme recolours as it does every window, so the panel
//! follows the scheme in use. Under Custom they are the player's eight colours, drawn as they are.
//! The activities' own colours are Pyreal's gold family ([`crate::icons::accent`]).

use pyreal_ui_kit::colours::{OWN_BODY, OWN_BRONZE, OWN_LIT_GOLD};
use pyreal_ui_kit::draw::Argb;
use pyreal_ui_kit::widgets::Ctx;

use crate::icons::{accent, alpha, mix};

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
    /// Title bars and table headers.
    pub title: Argb,
    /// Drawn in these colours themselves (Custom), not recoloured to the scheme.
    pub as_is: bool,
}

/// RynthAi's eight colours of the player's own, in the Interface tab's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Custom {
    pub accent: Argb,
    pub highlight: Argb,
    pub background: Argb,
    pub title_bars: Argb,
    pub buttons: Argb,
    pub borders: Argb,
    pub text: Argb,
    pub muted: Argb,
}

impl Custom {
    /// The colours in the rows' order.
    #[must_use]
    pub const fn all(&self) -> [Argb; 8] {
        [
            self.accent,
            self.highlight,
            self.background,
            self.title_bars,
            self.buttons,
            self.borders,
            self.text,
            self.muted,
        ]
    }

    /// The colours from the rows' order.
    #[must_use]
    pub const fn from_all(c: [Argb; 8]) -> Self {
        Self {
            accent: c[0],
            highlight: c[1],
            background: c[2],
            title_bars: c[3],
            buttons: c[4],
            borders: c[5],
            text: c[6],
            muted: c[7],
        }
    }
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
    /// The bars of the vitals and the target's health, in RynthAi's own red, green and blue.
    pub const HP: Argb = 0xFFEB_4E46;
    pub const ST: Argb = 0xFF56_C86D;
    pub const MN: Argb = 0xFF44_95EA;
    /// A low health's number.
    pub const HP_LOW: Argb = 0xFFF9_8075;
    /// Looting and the Report tab's mark.
    pub const GOLD: Argb = crate::icons::accent::GOLD;
    /// Buffing.
    pub const VIOLET: Argb = crate::icons::accent::VIOLET;
    pub const BLACK: Argb = 0xFF00_0000;
    pub const WHITE: Argb = 0xFFFF_FFFF;
}

impl Theme {
    /// The colours for this frame: the player's own under Custom, else Pyreal's Theme.
    #[must_use]
    pub fn of(ctx: &Ctx<'_>, custom: Option<&Custom>) -> Self {
        custom.map_or_else(
            || Self::pyreal(ctx.colours.text(), ctx.colours.dim()),
            Self::custom,
        )
    }

    /// Pyreal's Theme, with the scheme's `text` and `dim`: a window's own body for the ground,
    /// bronze hairlines and the lit gold accent, all recoloured to the scheme where drawn.
    #[must_use]
    pub fn pyreal(text: Argb, dim: Argb) -> Self {
        let bg = OWN_BODY;
        Self {
            bg,
            key: mix(bg, 0xFFFF_FFFF, 0.06),
            inset: mix(bg, 0xFF00_0000, 0.35),
            line: mix(bg, OWN_BRONZE, 0.35),
            text,
            dim,
            faint: mix(dim, bg, 0.3),
            accent: OWN_LIT_GOLD | 0xFF00_0000,
            hi: 0xFFE0_A246,
            title: mix(bg, 0xFF00_0000, 0.2),
            as_is: false,
        }
    }

    /// The player's own colours, drawn as they are.
    #[must_use]
    pub fn custom(c: &Custom) -> Self {
        let o = |c: Argb| c | 0xFF00_0000;
        let bg = o(c.background);
        let dim = o(c.muted);
        Self {
            bg,
            key: o(c.buttons),
            inset: mix(bg, 0xFF00_0000, 0.35),
            line: o(c.borders),
            text: o(c.text),
            dim,
            faint: mix(dim, bg, 0.3),
            accent: o(c.accent),
            hi: o(c.highlight),
            title: o(c.title_bars),
            as_is: true,
        }
    }

    /// The eight colours as `art` draws them: what Custom starts from, and what the Interface tab
    /// shows under Pyreal's Theme.
    #[must_use]
    pub fn shown(&self, art: &pyreal_ui_kit::art::Art) -> Custom {
        let fill = |c: Argb| if self.as_is { c } else { art.fill_colour(c) };
        let text = |c: Argb| if self.as_is { c } else { art.text_colour(c) };
        Custom {
            accent: fill(self.accent),
            highlight: fill(self.hi),
            background: fill(self.bg),
            title_bars: fill(self.title),
            buttons: fill(self.key),
            borders: fill(self.line),
            text: text(self.text),
            muted: text(self.dim),
        }
    }

    /// The colours that are the scheme's own already (its text, dimmed and faint), which a fill
    /// or a picture leaves as they are.
    #[must_use]
    pub const fn scheme_own(&self) -> [Argb; 3] {
        [self.text, self.dim, self.faint]
    }

    /// Whether a fill in `colour` is drawn as it is: every colour under Custom, and the scheme's
    /// own colours under Pyreal's Theme.
    #[must_use]
    pub fn fills_as_is(&self, colour: Argb) -> bool {
        self.as_is
            || self
                .scheme_own()
                .iter()
                .any(|c| (c ^ colour) & 0x00FF_FFFF == 0)
    }

    /// `colour` as text in `art`: under a silver trim the theme's golds take the trim, as Pyreal's
    /// own lit gold does; every other colour, and every colour under Custom, as it is.
    #[must_use]
    pub fn text_colour(&self, art: &pyreal_ui_kit::art::Art, colour: Argb) -> Argb {
        let rgb = colour & 0x00FF_FFFF;
        let gold = [
            self.accent,
            self.hi,
            accent::VIOLET,
            accent::VIOLET_LIGHT,
            accent::RED,
            accent::RED_LIGHT,
            accent::GOLD,
        ]
        .iter()
        .any(|c| c & 0x00FF_FFFF == rgb);
        match art.scheme() {
            Some(s) if gold && !self.as_is && s.cool_trim() => art.fill_colour(colour),
            _ => colour,
        }
    }

    /// `c` with its alpha set to `a`, as RynthAi's `A()`.
    #[must_use]
    pub fn a(c: Argb, a: f32) -> Argb {
        alpha(c, a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pyreal_s_theme_stands_on_a_window_s_body_and_custom_is_drawn_as_set() {
        let t = Theme::pyreal(0xFFFF_FFFF, 0xFFC8_C4BA);
        assert_eq!(t.bg, OWN_BODY);
        assert_eq!(t.accent, OWN_LIT_GOLD | 0xFF00_0000);
        assert!(!t.as_is);
        let c = Custom::from_all([1, 2, 3, 4, 5, 6, 7, 8].map(|n| 0xFF00_0000 | n));
        assert_eq!(Custom::from_all(c.all()), c);
        let t = Theme::custom(&c);
        assert!(t.as_is);
        assert_eq!(
            [t.accent, t.hi, t.bg, t.title, t.key, t.line, t.text, t.dim],
            c.all()
        );
    }

    #[test]
    fn under_a_silver_trim_the_golds_take_the_trim_and_red_stays() {
        let silver = pyreal_ui_kit::scheme::Scheme {
            ground: 0xFF16_1719,
            ground_light: 0xFF4A_4D54,
            trim: 0xFFA4_A9B2,
            trim_light: 0xFFF0_F3F8,
            text: 0xFFF2_F4F7,
            dim: 0xFFA2_A7B0,
            heading: 0xFFE2_E7EF,
            heading_edge: 0xFF00_0000,
            log: 0xFF0D_0E10,
        };
        let art = pyreal_ui_kit::art::Art::empty().with_scheme(Some(silver));
        let t = Theme::pyreal(0xFFFF_FFFF, 0xFFC8_C4BA);
        for gold in [t.accent, t.hi, accent::RED] {
            let c = t.text_colour(&art, gold);
            let [r, _, b] = [16, 8, 0].map(|s| (c >> s) & 0xFF);
            assert!(r.abs_diff(b) < 24, "{gold:08X} became {c:08X}");
        }
        assert_eq!(t.text_colour(&art, 0xFFFF_8A8A), 0xFFFF_8A8A);
        let plain = pyreal_ui_kit::art::Art::empty();
        assert_eq!(t.text_colour(&plain, t.hi), t.hi);
        let mine = Theme::custom(&Custom::from_all([t.hi; 8]));
        assert_eq!(mine.text_colour(&art, t.hi), t.hi);
    }
}
