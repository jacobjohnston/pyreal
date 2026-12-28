//! Effects Method: how vapour, fire, liquid and clouds are drawn, one choice for all of them.
//!
//! [`Method::Original`] draws retail's pictures, [`Method::Enhanced`] the looks that march through
//! nothing, and [`Method::Volumetric`] those with the marches that are kept beside them. The
//! renderer holds the choice for what it draws ([`crate::renderer::Renderer::effects`]); the
//! particles ([`crate::particles::Particles::method`]), the flames
//! ([`crate::flames::Flames::method`]) and the sky ([`crate::atmosphere::Atmosphere::method`]) hold
//! their own copy for what they gather, and all four are set together.

/// How vapour, fire, liquid and clouds are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Method {
    /// Retail's pictures.
    Original,
    /// The looks that march through nothing.
    Enhanced,
    /// The enhanced looks, and a march where one is kept.
    #[default]
    Volumetric,
}

impl Method {
    /// The methods, least first.
    pub const ALL: [Method; 3] = [Method::Original, Method::Enhanced, Method::Volumetric];

    /// The name the options and the viewer use.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Method::Original => "Original",
            Method::Enhanced => "Enhanced",
            Method::Volumetric => "Volumetric",
        }
    }

    /// The method a name or its number stands for.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        let word = word.trim();
        Self::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(word))
            .or_else(|| Self::from_index(word.parse().ok()?))
    }

    /// The method stored as `index`: 0 Original, 1 Enhanced, 2 Volumetric.
    #[must_use]
    pub fn from_index(index: i32) -> Option<Self> {
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    /// The number the method is stored as.
    #[must_use]
    pub fn index(self) -> i32 {
        self as i32
    }

    /// Whether retail's pictures are drawn.
    #[must_use]
    pub fn original(self) -> bool {
        self == Method::Original
    }

    /// Whether an enhanced look is drawn: every method but the original.
    #[must_use]
    pub fn enhanced(self) -> bool {
        self != Method::Original
    }

    /// Whether a march that is kept is drawn.
    #[must_use]
    pub fn marched(self) -> bool {
        self == Method::Volumetric
    }
}

#[cfg(test)]
mod tests {
    use super::Method;

    #[test]
    fn a_method_round_trips_by_name_and_by_number() {
        for m in Method::ALL {
            assert_eq!(Method::parse(m.name()), Some(m));
            assert_eq!(Method::parse(&m.index().to_string()), Some(m));
            assert_eq!(Method::from_index(m.index()), Some(m));
        }
        assert_eq!(Method::parse("enhanced"), Some(Method::Enhanced));
        assert_eq!(Method::parse("3"), None);
        assert_eq!(Method::parse("marched"), None);
    }

    #[test]
    fn only_volumetric_marches_and_only_original_is_retails() {
        assert!(Method::Volumetric.marched() && !Method::Enhanced.marched());
        assert!(Method::Original.original() && !Method::Original.enhanced());
        assert!(Method::Enhanced.enhanced() && Method::Volumetric.enhanced());
        assert_eq!(Method::default(), Method::Volumetric);
    }
}
