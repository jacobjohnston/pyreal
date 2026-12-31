//! The arena's ladders, one message each: `***** Top Ten 1v1 Players *****`, then for each player
//! `Rank #1 - Name` and five counts, then a line of stars.

/// One player on a ladder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub rank: u32,
    pub name: String,
    pub points: i64,
    pub matches: i64,
    pub wins: i64,
    pub draws: i64,
    pub losses: i64,
}

/// The ladder a message gives, by the word the server titles it with, and its rows.
#[must_use]
pub fn read(text: &str) -> Option<(String, Vec<Row>)> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let kind = lines
        .next()?
        .strip_prefix("***** Top Ten ")?
        .strip_suffix(" Players *****")?;
    let mut rows: Vec<Row> = Vec::new();
    for line in lines {
        if let Some((rank, name)) = line
            .strip_prefix("Rank #")
            .and_then(|l| l.split_once(" - "))
        {
            rows.push(Row {
                rank: rank.parse().ok()?,
                name: name.to_owned(),
                ..Row::default()
            });
            continue;
        }
        let (Some((label, n)), Some(row)) = (line.split_once(": "), rows.last_mut()) else {
            continue;
        };
        let count = match label {
            "Rank Points" => &mut row.points,
            "Total Matches" => &mut row.matches,
            "Total Wins" => &mut row.wins,
            "Total Draws" => &mut row.draws,
            "Total Losses" => &mut row.losses,
            _ => continue,
        };
        *count = super::number(n)?;
    }
    Some((kind.to_owned(), rows))
}
