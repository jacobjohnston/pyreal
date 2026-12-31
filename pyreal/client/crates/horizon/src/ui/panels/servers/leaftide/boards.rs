//! The leaderboards, from the answers to `/top`: a heading, a line for each place
//! (`1: 4,204 - Name`), and on most boards the character's own place below them. The page is the
//! servers' shared one ([`crate::ui::panels::servers::boards`]).

use crate::ui::panels::servers::boards::{Board, Made, Rules};
use crate::ui::quiet::ServerAsk;

/// Asks for a board, by its place in [`BOARDS`].
pub static ASK: ServerAsk = ServerAsk {
    key: "top",
    reads: "Reading a leaderboard",
    commands: &[
        "/top qb",
        "/top level",
        "/top enl",
        "/top title",
        "/top augs",
        "/top attr",
        "/top deaths",
        "/top bank",
        "/top lum",
        "/top enlcoins",
        "/top wenlcoins",
        "/top pcoins",
        "/top mkeys",
        "/top lkeys",
        "/top pets",
        "/top shinies",
        "/top bond",
        "/top sumbond",
        "/top potency",
        "/top mutations",
        "/top summutations",
        "/top litters",
        "/top jails",
        "/top notguilty",
        "/top jailbreak",
    ],
    aliases: &[],
    // The server reads a board from its database, which can take a while.
    give_up: 20.0,
    rest: 10.0,
    answers: |text, which, so_far| RULES.answers(text, which, so_far),
};

const fn board(
    group: &'static str,
    name: &'static str,
    column: &'static [&'static str],
    heading: &'static str,
) -> Board {
    Board {
        name,
        group,
        heading,
        columns: column,
        lists: "Top 25",
    }
}

const CHARACTER: &str = "Character";
const BANK: &str = "Bank";
const PETS: &str = "Pets";
const JAIL: &str = "Jail";

/// Every board, in the order the window lists them.
static BOARDS: [Board; 25] = [
    board(
        CHARACTER,
        "Quest Bonus",
        &["Quests"],
        "Top 25 Players by Quest Bonus:",
    ),
    board(CHARACTER, "Level", &["Level"], "Top 25 Players by Level:"),
    board(
        CHARACTER,
        "Enlightenment",
        &["Times"],
        "Top 25 Players by Enlightenment:",
    ),
    board(
        CHARACTER,
        "Titles",
        &["Titles"],
        "Top 25 Players by Titles:",
    ),
    board(
        CHARACTER,
        "Augmentations",
        &["Count"],
        "Top 25 Players by Advanced Augmentations:",
    ),
    board(
        CHARACTER,
        "Raised Attributes",
        &["Points"],
        "Top 25 Players by Raised Attributes:",
    ),
    board(
        CHARACTER,
        "Deaths",
        &["Deaths"],
        "Top 25 Players by Deaths:",
    ),
    board(
        BANK,
        "Bank Value",
        &["Pyreals"],
        "Top 25 Players by Bank Value:",
    ),
    board(
        BANK,
        "Luminance",
        &["Luminance"],
        "Top 25 Players by Banked Luminance:",
    ),
    board(
        BANK,
        "Enlightened Coins",
        &["Coins"],
        "Top 25 Players by Banked Enlightened Coins:",
    ),
    board(
        BANK,
        "Weakly Enlightened Coins",
        &["Coins"],
        "Top 25 Players by Banked Weakly Enlightened Coins:",
    ),
    board(
        BANK,
        "Prestige Coins",
        &["Coins"],
        "Top 25 Players by Banked Prestige Coins:",
    ),
    board(
        BANK,
        "Mythical Keys",
        &["Keys"],
        "Top 25 Players by Banked Mythic Keys:",
    ),
    board(
        BANK,
        "Legendary Keys",
        &["Keys"],
        "Top 25 Players by Banked Legendary Keys:",
    ),
    board(
        PETS,
        "Pets",
        &["Pets"],
        "Top 25 Accounts by Pets Registered:",
    ),
    board(
        PETS,
        "Shinies",
        &["Shinies"],
        "Top 25 Accounts by Shinies Captured:",
    ),
    board(
        PETS,
        "Highest Bond",
        &["Bond"],
        "Top 25 Players by Highest Pet Bond Level:",
    ),
    board(
        PETS,
        "Total Bond",
        &["Bond"],
        "Top 25 Players by Sum of Pet Bond Levels:",
    ),
    board(
        PETS,
        "Highest Potency",
        &["Potency"],
        "Top 25 Players by Highest Pet Potency Level:",
    ),
    board(
        PETS,
        "Most Mutated",
        &["Mutations"],
        "Top 25 Players by Most Mutated Pet:",
    ),
    board(
        PETS,
        "Total Mutations",
        &["Mutations"],
        "Top 25 Players by Total Pet Mutations:",
    ),
    board(
        PETS,
        "Litters",
        &["Litters"],
        "Top 25 Accounts by Litters Bred:",
    ),
    board(
        JAIL,
        "Times Jailed",
        &["Times"],
        "Top 25 Characters by Times Jailed:",
    ),
    board(
        JAIL,
        "Not Guilty",
        &["Times"],
        "Top 25 Characters by Not Guilty (passed focus checks):",
    ),
    board(
        JAIL,
        "Fastest Escape",
        &["Time"],
        "Top 25 Players by Jail Escape Trial Completion Times:",
    ),
];

pub static RULES: Rules = Rules {
    boards: &BOARDS,
    ask: &ASK,
    heading: r"^Top \d+ (?:Players|Accounts|Characters) by .+:\s*$",
    // A score is a number, or a time such as "4m 12s".
    row: r"^(?<rank>\d+): (?<v1>[\d,]+|(?:\d+m )?\d+s)(?: (?:pets|shinies))? - (?<name>.+)$",
    own: r"^Your placement \(live\): #(?<rank>[\d,]+) - Score: (?<v1>.+?) \((?<name>.+)\)$",
    also: r"^\(Showing .+\)$",
    none: r"^(?:\[TOP\] No (?:entries on this leaderboard|pet registrations|shiny captures) .+|No (?:shinies captured|pet registrations|jail escape completions) yet!)$",
    refused: r"^\[TOP\] Unknown leaderboard\.",
    note: "",
    made: Made::new(),
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::servers::boards::read;

    fn at(command: &str) -> usize {
        ASK.commands.iter().position(|c| *c == command).unwrap()
    }

    /// Takes `lines` as the answer to `command`; whether the last of them ended it, and the board.
    fn answer(command: &str, lines: &[&str]) -> (bool, crate::ui::panels::servers::boards::Table) {
        let (mut so_far, mut ended) = (Vec::new(), false);
        for l in lines {
            ended = (ASK.answers)(l, at(command), &so_far).unwrap_or_else(|| panic!("{l}"));
            so_far.push((*l).to_owned());
        }
        (ended, read(&RULES, &so_far, "Wren").expect("a board"))
    }

    #[test]
    fn a_board_is_read_with_your_place_under_it() {
        let (_, t) = answer(
            "/top bank",
            &[
                "Top 25 Players by Bank Value:",
                "1: 9,204,551,000 - Borin the Bold",
                "2: 88 - Asha - the Second",
                "(Showing accounts active in the last 30 days.)",
                "Your placement (live): #1,204 - Score: 12 (Wren)",
            ],
        );
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0].values, ["9,204,551,000"]);
        assert_eq!(t.rows[1].name, "Asha - the Second");
        let own = t.own.expect("a place");
        assert_eq!((own.rank, own.values[0].as_str()), (1204, "12"));
    }

    #[test]
    fn times_and_counts_are_scores_too() {
        let head = "Top 25 Players by Jail Escape Trial Completion Times:";
        let rows = ["1: 4m 12s - Borin", "2: 58s - Asha"];
        let (_, t) = answer("/top jailbreak", &[head, rows[0], rows[1]]);
        assert_eq!(t.rows[0].values, ["4m 12s"]);
        assert_eq!(t.rows[1].values, ["58s"]);
        let head = "Top 25 Accounts by Shinies Captured:";
        let (_, t) = answer("/top shinies", &[head, "1: 31 shinies - Wren"]);
        assert_eq!(t.rows[0].values, ["31"]);
        assert!(t.rows[0].you);
    }

    #[test]
    fn an_empty_board_ends_at_once() {
        for (command, says) in [
            ("/top litters", "[TOP] No entries on this leaderboard yet."),
            ("/top pets", "No pet registrations yet!"),
            ("/top jailbreak", "No jail escape completions yet!"),
        ] {
            let (ended, t) = answer(command, &[says]);
            assert!(ended && t.rows.is_empty(), "{command}");
        }
    }

    #[test]
    fn another_board_s_lines_and_chatter_are_not_the_answer() {
        let says = |text| (ASK.answers)(text, at("/top deaths"), &[]);
        assert_eq!(says("Top 25 Players by Deaths:"), Some(false));
        assert_eq!(says("Top 25 Players by Level:"), None);
        assert_eq!(says("1: 5 - Borin"), None, "a row needs its heading");
        let so_far = ["Top 25 Players by Deaths:".to_owned()];
        assert_eq!((ASK.answers)("Hello", 0, &so_far), None);
    }

    #[test]
    fn every_board_has_its_own_command_and_heading() {
        assert_eq!(ASK.commands.len(), BOARDS.len());
        for (i, a) in BOARDS.iter().enumerate() {
            for b in &BOARDS[i + 1..] {
                assert_ne!(a.heading, b.heading);
                assert!(!b.heading.starts_with(a.heading));
            }
        }
        assert_eq!(
            BOARDS[at("/top enlcoins")].heading,
            "Top 25 Players by Banked Enlightened Coins:"
        );
        assert_eq!(BOARDS[at("/top bond")].name, "Highest Bond");
        assert_eq!(BOARDS[at("/top jails")].name, "Times Jailed");
    }
}
