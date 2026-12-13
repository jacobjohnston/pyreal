//! DreamWeave's level chart past the experience table's last level (275). The server grows each
//! level's step by the ratio of the table's last two steps, as an exact fraction, until a total
//! would pass half of `i64::MAX`. The game's own table ends at 275, so past it the character panel
//! would show no experience owed; this is the server's rule, so the panel reads what it will ask.

/// The server's ceiling for a total.
pub const TOTAL_CAP: u64 = (i64::MAX / 2).unsigned_abs();

/// `retail` and the levels after it, up to level `upto` or the cap, whichever comes first. A
/// table of fewer than three levels, or one whose last step is 0, is left as it is; a flat or
/// shrinking tail repeats its last step.
#[must_use]
pub fn extend(retail: &[u64], upto: usize, cap: u64) -> Vec<u64> {
    let mut chart = retail.to_vec();
    let [.., a, b, c] = retail else {
        return chart;
    };
    let (step, before) = (c.saturating_sub(*b), b.saturating_sub(*a));
    if step == 0 {
        return chart;
    }
    let (num, den) = if before == 0 || step <= before {
        (1, 1)
    } else {
        (u128::from(step), u128::from(before))
    };
    let (mut total, mut step) = (*c, step);
    while chart.len() <= upto {
        let next = u64::try_from(u128::from(step) * num / den)
            .unwrap_or(u64::MAX)
            .max(step);
        if next > cap - total.min(cap) {
            break;
        }
        total += next;
        step = next;
        chart.push(total);
    }
    chart
}

/// The experience into `level` and the level's span on DreamWeave's chart, for a character at or
/// past the table's last level; `None` below it, or at the chart's top.
#[must_use]
pub fn past_table(retail: &[u64], total: u64, level: u32) -> Option<(u64, u64)> {
    let level = usize::try_from(level).ok()?;
    if retail.len() < 3 || level + 1 < retail.len() {
        return None;
    }
    let chart = extend(retail, level + 1, TOTAL_CAP);
    let (this, next) = (*chart.get(level)?, *chart.get(level + 1)?);
    Some((total.saturating_sub(this), next - this))
}

#[cfg(test)]
mod tests {
    use super::{extend, past_table, TOTAL_CAP};

    /// The game's table to 275, of which only the last three totals count here.
    fn retail() -> Vec<u64> {
        let mut t = vec![0; 273];
        t.extend([184_493_669_177, 187_835_858_847, 191_226_310_247]);
        t
    }

    #[test]
    fn the_chart_past_275_is_the_server_s() {
        let chart = extend(&retail(), 2_000, TOTAL_CAP);
        let (s275, s274) = (3_390_451_400_u128, 3_342_189_670_u128);
        assert_eq!(u128::from(chart[276] - chart[275]), s275 * s275 / s274);
        assert_eq!(chart[344], 593_567_252_692);
        assert_eq!(chart[345], 602_816_527_434);
        assert!(chart.len() > 1_000 && *chart.last().unwrap() <= TOTAL_CAP);
        assert!(chart
            .windows(3)
            .skip(274)
            .all(|w| w[2] - w[1] >= w[1] - w[0]));
        assert_eq!(
            extend(&[0, 10, 20], 9, 50),
            [0, 10, 20, 30, 40, 50],
            "a flat tail"
        );
        assert_eq!(extend(&[0, 10], 9, 50), [0, 10], "too short");
    }

    #[test]
    fn a_level_344_character_is_owed_what_the_server_asks() {
        // A report's character: AC's own panel read -409,077,230,943.
        let total = 600_303_541_190;
        let (into, span) = past_table(&retail(), total, 344).expect("past the table");
        assert_eq!(span - into, 2_512_986_244);
        let (into, span) = past_table(&retail(), 191_226_310_247, 275).expect("at 275 it goes on");
        assert_eq!((into, span), (0, 3_439_410_036));
        assert_eq!(past_table(&retail(), 5, 200), None, "inside the table");
        assert_eq!(past_table(&[], 5, 300), None, "no table yet");
        assert_eq!(past_table(&retail(), 0, 100_000), None, "the chart's top");
    }
}
