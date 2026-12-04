//! The simulation's random numbers: SplitMix64, one stream per part of the world, each from the
//! run's seed, so a seed gives the same run at every speed.

/// A seeded stream of random numbers.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// The stream `stream` of the run seeded `seed`: streams of one seed don't follow each other.
    #[must_use]
    pub fn new(seed: u64, stream: u64) -> Self {
        let mut r = Self(seed ^ stream.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        r.next_u64();
        r
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0.0..1.0`.
    pub fn unit(&mut self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let v = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        v
    }

    /// True with probability `p`.
    pub fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    /// A number in `lo..=hi`.
    pub fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    /// A whole number in `lo..=hi`.
    pub fn int(&mut self, lo: u32, hi: u32) -> u32 {
        if hi <= lo {
            return lo;
        }
        let span = u64::from(hi - lo) + 1;
        lo + u32::try_from(self.next_u64() % span).unwrap_or(0)
    }

    /// One of `n` choices.
    pub fn pick(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        usize::try_from(self.next_u64() % (n as u64)).unwrap_or(0)
    }
}

/// The game's chance that `skill` beats `difficulty` (ACE's `SkillCheck.GetSkillChance`): 0.03 a
/// point for attacks, defences and kits, 0.07 for magic.
#[must_use]
pub fn skill_chance(skill: f64, difficulty: f64, factor: f64) -> f64 {
    (1.0 - 1.0 / (1.0 + pyreal_primitives::num::math::exp(factor * (skill - difficulty))))
        .clamp(0.0, 1.0)
}

/// Per point for an attack, a defence or a kit.
pub const COMBAT_FACTOR: f64 = 0.03;
/// Per point for a cast and a resist.
pub const MAGIC_FACTOR: f64 = 0.07;
