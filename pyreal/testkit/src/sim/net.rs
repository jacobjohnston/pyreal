//! The network between the simulated server and the client: latency, jitter, and answers lost or
//! late. Answers keep their order, as the game's ordered messages do.

use super::rng::Rng;

/// How the network treats the server's answers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Net {
    /// Added to every answer, in seconds.
    pub latency: f64,
    /// Up to this much more, in seconds.
    pub jitter: f64,
    /// The share of answers that never arrive.
    pub lost: f64,
    /// The share of answers held back, and by how long, in seconds.
    pub late: f64,
    pub late_by: f64,
}

impl Net {
    /// No delay of its own: the server's own timings only.
    pub const LOCAL: Self = Self {
        latency: 0.0,
        jitter: 0.0,
        lost: 0.0,
        late: 0.0,
        late_by: 0.0,
    };

    /// A home connection to a server across the country.
    pub const HOME: Self = Self {
        latency: 0.06,
        jitter: 0.03,
        lost: 0.0,
        late: 0.0,
        late_by: 0.0,
    };

    /// A poor connection: slow, uneven, one answer in fifty lost and one in twenty a second late.
    pub const POOR: Self = Self {
        latency: 0.2,
        jitter: 0.15,
        lost: 0.02,
        late: 0.05,
        late_by: 1.0,
    };

    /// The shaper a run hands its server's answers to: when each arrives, or `None` when lost.
    /// The run schedules an answer when the request comes, `delay` before the server sends it.
    pub fn shaper(self, seed: u64) -> crate::plugins::Shaper {
        let mut rng = Rng::new(seed, 0x004E_4554);
        // Recent answers by when the server sends them, and when each arrives.
        let mut sent: std::collections::VecDeque<(f64, f64)> = std::collections::VecDeque::new();
        Box::new(move |now, delay| {
            let send = now + delay;
            let mut at = send + self.latency;
            if self.jitter > 0.0 {
                at += rng.between(0.0, self.jitter);
            }
            if self.lost > 0.0 && rng.chance(self.lost) {
                return None;
            }
            if self.late > 0.0 && rng.chance(self.late) {
                at += self.late_by;
            }
            // In order: never before an answer the server sent earlier.
            for (s, a) in &sent {
                if *s <= send {
                    at = at.max(*a);
                }
            }
            sent.push_back((send, at));
            while sent.front().is_some_and(|(s, _)| *s < now - 10.0) || sent.len() > 256 {
                sent.pop_front();
            }
            Some(at)
        })
    }
}

impl Default for Net {
    fn default() -> Self {
        Self::LOCAL
    }
}
