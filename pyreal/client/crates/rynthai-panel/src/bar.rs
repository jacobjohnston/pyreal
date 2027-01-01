//! RynthCore's bar as the player has it (RynthCore's `BarLayout`): shown or not, folded, and how
//! its icons fill rows, or columns on a vertical one.

/// The most rows, and the fewest and the most icons a row's limit may say.
pub const MOST_ROWS: u8 = 6;
pub const PER_ROW: (u8, u8) = (2, 30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    /// Shown or hidden; `None` until the player first opens RynthSuite, which shows it, or says.
    pub shown: Option<bool>,
    /// Folded to its grip and its arrow.
    pub folded: bool,
    /// Its icons stand top to bottom, and the two numbers count columns and icons per column.
    pub vertical: bool,
    rows: u8,
    /// The most icons a row holds; 0 for no limit.
    most: u8,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            shown: None,
            folded: false,
            vertical: false,
            rows: 1,
            most: 0,
        }
    }
}

impl Bar {
    #[must_use]
    pub const fn is_shown(&self) -> bool {
        matches!(self.shown, Some(true))
    }

    #[must_use]
    pub const fn rows(&self) -> u8 {
        self.rows
    }

    /// The most icons a row holds, or `None` for no limit.
    #[must_use]
    pub const fn most(&self) -> Option<u8> {
        match self.most {
            0 => None,
            n => Some(n),
        }
    }

    pub fn set_rows(&mut self, rows: u8) {
        self.rows = rows.clamp(1, MOST_ROWS);
    }

    /// 0 for no limit.
    pub fn set_most(&mut self, most: u8) {
        self.most = match most {
            0 => 0,
            n => n.clamp(PER_ROW.0, PER_ROW.1),
        };
    }

    /// A row more or fewer.
    pub fn step_rows(&mut self, up: bool) {
        self.set_rows(if up {
            self.rows.saturating_add(1)
        } else {
            self.rows.saturating_sub(1)
        });
    }

    /// The limit one up or down, with no limit above the highest: down from none is one fewer
    /// than a row of `icons` holds now.
    pub fn step_most(&mut self, up: bool, icons: usize) {
        let to = match (self.most, up) {
            (0, true) => 0,
            (0, false) => u8::try_from(self.per_row(icons))
                .unwrap_or(PER_ROW.1)
                .saturating_sub(1)
                .max(PER_ROW.0),
            (n, true) if n >= PER_ROW.1 => 0,
            (n, true) => n + 1,
            (n, false) => (n - 1).max(PER_ROW.0),
        };
        self.set_most(to);
    }

    /// How many of `icons` stand in a row: shared evenly by the rows, up to the limit, which can
    /// make more rows.
    #[must_use]
    pub fn per_row(&self, icons: usize) -> usize {
        let even = icons.div_ceil(usize::from(self.rows)).max(1);
        self.most().map_or(even, |n| even.min(usize::from(n)))
    }

    /// Where icon `i` of `icons` stands, in icons across and down.
    #[must_use]
    pub fn cell(&self, i: usize, icons: usize) -> (usize, usize) {
        let n = self.per_row(icons);
        if self.vertical {
            (i / n, i % n)
        } else {
            (i % n, i / n)
        }
    }

    /// Its rows, limit and direction as RynthCore writes them: `2,0` or `2,0,v`.
    #[must_use]
    pub fn layout_text(&self) -> String {
        let v = if self.vertical { ",v" } else { "" };
        format!("{},{}{v}", self.rows, self.most)
    }

    /// Reads [`Self::layout_text`]; one it can't read changes nothing.
    pub fn read_layout(&mut self, text: &str) {
        let mut parts = text.split(',').map(str::trim);
        let mut number = || parts.next().and_then(|n| n.parse::<u8>().ok());
        let (Some(rows), Some(most)) = (number(), number()) else {
            return;
        };
        self.set_rows(rows);
        self.set_most(most);
        self.vertical = parts.next() == Some("v");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(rows: u8, most: u8) -> Bar {
        let mut b = Bar::default();
        b.set_rows(rows);
        b.set_most(most);
        b
    }

    #[test]
    fn icons_fill_the_rows_as_rynthcores_do() {
        for (rows, most, icons, per_row) in [
            (1, 0, 11, 11),
            (2, 0, 11, 6),
            (3, 0, 11, 4),
            (6, 0, 11, 2),
            // The limit makes more rows than were asked for.
            (1, 4, 11, 4),
            (2, 30, 11, 6),
            (6, 0, 0, 1),
        ] {
            assert_eq!(bar(rows, most).per_row(icons), per_row, "{rows},{most}");
        }
        let mut b = bar(2, 0);
        assert_eq!(
            [b.cell(0, 11), b.cell(5, 11), b.cell(6, 11)],
            [(0, 0), (5, 0), (0, 1)]
        );
        b.vertical = true;
        assert_eq!([b.cell(5, 11), b.cell(6, 11)], [(0, 5), (1, 0)]);
    }

    #[test]
    fn the_numbers_step_and_stop_as_rynthcores_do() {
        let mut b = bar(9, 1);
        assert_eq!((b.rows(), b.most()), (6, Some(2)));
        b.step_rows(true);
        b.step_most(false, 11);
        assert_eq!((b.rows(), b.most()), (6, Some(2)));
        let mut b = bar(1, 30);
        b.step_rows(false);
        b.step_most(true, 11);
        assert_eq!((b.rows(), b.most()), (1, None));
        b.step_most(true, 11);
        assert_eq!(b.most(), None);
        b.step_most(false, 11);
        assert_eq!(b.most(), Some(10));
    }

    #[test]
    fn its_layout_reads_back_and_nonsense_changes_nothing() {
        for text in ["1,0", "3,7", "2,30,v"] {
            let mut b = Bar::default();
            b.read_layout(text);
            assert_eq!(b.layout_text(), text);
        }
        let mut b = bar(3, 7);
        for text in ["", "2", "two,3", "-1,0"] {
            b.read_layout(text);
            assert_eq!(b, bar(3, 7), "{text}");
        }
    }
}
