//! The replies as the server's source words them (`live` 4c5f9be1), with invented names.

use super::super::bank::{Act, Bank, Said};
use super::augs::{next_cost, Estimate};
use super::*;
use crate::ui::quiet::ServerAsk;
use pyreal_client_contract::journal::QuestTimerView;

const PLAYER: &str = "Corvane Ashmere";

const BANKED: [&str; 9] = [
    "[BANK] Your balances:",
    "[BANK] Pyreals: 1,482,350,900",
    "[BANK] Luminance: 148,220,450",
    "[BANK] Daily Transfer: 1,000 / 8,420,000 (+420,000 enlightenment)",
    "[BANK] Daily Receive: 0 / 8,000,000",
    "[BANK] Event Tokens [Dragon Coins] (non-transferable): 29",
    "[BANK] Conquest Coins (non-transferable): 6,271",
    "[BANK] Soul Fragments (non-transferable): 340",
    "[BANK] Legendary Keys: 12",
];

fn conquest() -> Conquest {
    Conquest {
        name: PLAYER.into(),
        ..Conquest::default()
    }
}

/// `c` reads `lines` as the answer to `ask`'s command `which`: each line has to be taken as part
/// of it. Whether they were read.
fn answer(c: &mut Conquest, ask: &'static ServerAsk, which: usize, lines: &[&str]) -> bool {
    let mut so_far: Vec<String> = Vec::new();
    for l in lines {
        assert!((ask.answers)(l, which, &so_far).is_some(), "{l}");
        so_far.push((*l).to_owned());
    }
    c.answered(Heard {
        ask,
        which,
        lines: &so_far,
        now: 0.0,
    })
}

/// Whether `text` ends `ask`'s answer, where it is part of it.
fn ends(ask: &ServerAsk, which: usize, text: &str) -> Option<bool> {
    (ask.answers)(text, which, &[])
}

#[test]
fn the_balances_are_read_whatever_order_they_come_in() {
    let mut back = BANKED;
    back.reverse();
    for order in [BANKED, back] {
        let mut c = conquest();
        assert!(answer(&mut c, &bank::ASK, 0, &order));
        let held: Vec<_> = c.bank.balances.iter().map(|b| b.unwrap_or(-1)).collect();
        // Trade notes have no balance: they go in as pyreals.
        assert_eq!(held, [1_482_350_900, 148_220_450, 6_271, 29, 340, 12, -1]);
        assert_eq!(c.bank.also.len(), 2, "the daily limits");
    }
    for l in [
        "[BANK] Withdrew 2 250,000 pyreal trade notes (500,000 pyreals). Balance: 5",
        "Deposited 5 pyreals",
        "[BANK] Inventory full. Created 0 trade notes.",
    ] {
        assert_eq!(ends(&bank::ASK, 0, l), None, "{l}");
    }
}

#[test]
fn every_change_and_refusal_of_the_bank_is_known() {
    for text in [
        "Deposited 5 pyreals",
        "Deposited 750,000 pyreals worth of trade notes",
        "Deposited 1,000 pyreal peas",
        "Deposited 9 luminance",
        "Deposited 2 Dragon Coins",
        "Deposited all pyreals!",
        "Deposited all Pyreals, Trade Notes, Peas, Luminance, Conquest Coins, Soul Fragments, Event Tokens, and Keys!",
        "Withdrew 500,000 pyreals as (2 MMDs) and 7 remaining pyreals",
        "Withdrew 36 legendary keys - 1 25-use key(s), 1 10-use key(s), 1 single-use key(s)",
        "Withdrew 3 Conquest Coins (partial - insufficient pack space for remaining 4 Conquest Coins)",
        "Withdrew 8 soul fragments",
        "[BANK] Withdrew 2 250,000 pyreal trade notes (500,000 pyreals). Balance: 5",
        "Transferred 1,000 Luminance to Maelis Thorne (offline)",
        "Received 70 luminance from Maelis Thorne",
        "Received 2 Legendary Keys from Maelis Thorne",
    ] {
        assert_eq!((bank::RULES.said)(text), Some(Said::Moved), "{text}");
    }
    for text in [
        "Insufficient banked pyreals to transfer.",
        "Character 'Nobody Here' not found.",
        "Transfer failed: Pyreals to Nobody Here",
        "Daily transfer limit: You can transfer 5 more luminance today (limit: 10, already transferred: 5). Resets at midnight EST.",
        "Maelis Thorne can only receive 5 more luminance today (limit: 10, already received: 5). Resets at midnight EST.",
        "Failed to create Conquest Coins - check pack space. Withdrawal cancelled.",
        "You don't have enough legendary keys banked. Need 5 keys but only have 1.",
        "[BANK] Inventory full. Created 0 trade notes.",
    ] {
        assert_eq!((bank::RULES.said)(text), Some(Said::Refused), "{text}");
    }
    // The server cuts its seconds down to a whole number.
    let wait = "You must wait 3 more second(s) before using this bank command again.";
    assert_eq!((bank::RULES.said)(wait), Some(Said::Wait(4.0)));
    // Depositing everything says this for each kind that was not carried.
    for text in [
        "No legendary keys found to deposit",
        "Your Pyreals: 5",
        "Withdrew 5 apples",
        "Bank Commands:",
        "[BANK] Pyreals: 5",
    ] {
        assert_eq!((bank::RULES.said)(text), None, "{text}");
    }
}

#[test]
fn the_form_sends_the_bank_s_own_commands() {
    let mut b = Bank::new(&bank::RULES);
    b.read(&BANKED.map(str::to_owned));
    let place = |name: &str| {
        let mut all = bank::RULES.currencies.iter();
        all.position(|c| c.name == name).expect("a currency")
    };
    let mut form = |act, name: &str, amount: &str, to: &str| {
        (b.act, b.currency, b.amount, b.to) = (act, place(name), amount.into(), to.into());
        b.ready().ok().map(|m| (bank::RULES.command)(&m))
    };
    let (d, w, t) = (Act::Deposit, Act::Withdraw, Act::Send);
    let name = "Maelis Thorne";
    for (act, currency, amount, to, sends) in [
        (d, "Pyreals", "1,500", "", "/b d p 1500"),
        (d, "Luminance", "", "", "/b d l"),
        (d, "Conquest Coins", "", "", "/b d c"),
        (d, "Event Tokens (Dragon Coins)", "", "", "/b d e"),
        (d, "Soul Fragments", "", "", "/b d s"),
        (w, "Legendary Keys", "10", "", "/b w k 10"),
        (w, "Trade Notes", "10", "", "/b w n MMD 10"),
        (t, "Pyreals", "500", name, "/b t p 500 \"Maelis Thorne\""),
        (t, "Luminance", "5", name, "/b t l 5 \"Maelis Thorne\""),
        (t, "Legendary Keys", "2", name, "/b t k 2 \"Maelis Thorne\""),
    ] {
        assert_eq!(form(act, currency, amount, to).as_deref(), Some(sends));
    }
    for (act, currency) in [
        (w, "Luminance"),
        (d, "Trade Notes"),
        (t, "Conquest Coins"),
        (t, "Event Tokens (Dragon Coins)"),
        (t, "Soul Fragments"),
        (t, "Trade Notes"),
    ] {
        assert_eq!(form(act, currency, "1", name), None, "{currency}");
    }
}

#[test]
fn a_change_the_player_types_starts_the_bank_s_wait() {
    for line in [
        "/b d",
        "/B w p 5",
        "@bank transfer p 5 Maelis",
        "/bank deposit",
    ] {
        assert!(bank::moves(line), "{line}");
    }
    for line in [
        "/b",
        "/b b",
        "/bank balance",
        "/b D",
        "b d",
        "/bonus d",
        "/tell b, d",
    ] {
        assert!(!bank::moves(line), "{line}");
    }
}

#[test]
fn only_luminance_that_no_line_explains_counts_as_earned() {
    let (mut c, mut asks) = (conquest(), Asks::default());
    let mut hear = |c: &mut Conquest, text: &str, now| c.hear(text, now, &mut asks);
    hear(&mut c, "[BANK] Luminance: 1,000,000", 0.0);
    assert_eq!((c.luminance.earned, c.luminance.per_hour()), (0, None));
    // 500 in, 200 out, and 300,000 earned beside them.
    hear(&mut c, "Deposited 700 luminance", 100.0);
    hear(&mut c, "Transferred 200 Luminance to Maelis", 200.0);
    hear(&mut c, "[BANK] Luminance: 1,300,500", 1_800.0);
    assert_eq!(c.luminance.earned, 300_000);
    assert_eq!(c.luminance.per_hour(), Some(600_000));
    // An augmentation paid from the bank, and 10 earned.
    hear(&mut c, "You have successfully increased your Creature augmentation by +1 (now at 26). You spent 1,000,000 banked luminance.", 1_900.0);
    hear(&mut c, "[BANK] Luminance: 300,510", 2_000.0);
    assert_eq!(c.luminance.earned, 300_010);
    // Spent in a way no line told of: never earned less.
    hear(&mut c, "[BANK] Luminance: 10", 2_100.0);
    assert_eq!(c.luminance.earned, 300_010);
}

const AUGS: [&str; 12] = [
    "---------------------------",
    "Advanced Augmentation Levels:",
    "Creature: 25  (+25 creature enchantments)",
    "Item: 5  (Impen +5 AL, Blood Drinker +2.5, Heart Seeker/Defender +5.00%)",
    "Life: 8  (Armor +8 AL, Protection +2.40%, Rending +2.73%)",
    "War: 12  (+6.00% war magic damage)",
    "Void: 0  (+0.00% void magic damage)",
    "Duration: 6  (+30% spell duration)",
    "Specialization: 4  (spec credit cap 74)",
    "Melee: 1  (+1 flat damage, +1.5% crit damage)",
    "Missile: 0  (+0 flat damage, +0.0% crit damage)",
    "Use /aug info for per-level effect details.",
];

#[test]
fn the_augmentations_are_read_in_the_server_s_words_and_a_gem_raises_one() {
    let (mut c, mut asks) = (conquest(), Asks::default());
    assert_eq!(c.longer().added.to_bits(), 0.0_f64.to_bits(), "not read");
    for _ in 0..2 {
        assert!(answer(&mut c, &augs::ASK, 0, &AUGS));
        assert_eq!(c.augs.augs.len(), 9);
    }
    let life = &c.augs.augs[2];
    assert_eq!(
        (life.name.as_str(), life.level, life.effect.as_str()),
        ("Life", 8, "Armor +8 AL, Protection +2.40%, Rending +2.73%")
    );
    assert!((c.longer().added - 0.3).abs() < 1e-9 && c.longer().over_time);
    let gem = "You have successfully increased your Duration augmentation by +5 (now at 11). You spent 7,000,000 banked luminance.";
    c.hear(gem, 9.0, &mut asks);
    assert_eq!(c.augs.level("Duration"), Some(11));
    // The effect and the balance changed too.
    assert!(asks.reading((&augs::ASK, 0)) && asks.reading((&bank::ASK, 0)));
}

#[test]
fn the_next_cost_is_what_players_were_charged() {
    // The three prices seen in the game.
    for (name, level, luminance, coins) in [
        ("Creature", 25, 6_229_500, 25),
        ("Item", 5, 3_102_375, 100),
        ("Melee", 1, 1_757_438, 50),
    ] {
        assert_eq!(next_cost(name, level), Some(Estimate { luminance, coins }));
    }
    // Each tier starts from its own multiple of the first.
    let at = |level| next_cost("Creature", level).expect("a price").luminance;
    assert_eq!(
        [0, 15, 30, 60, 65].map(at),
        [2_500_000, 6_000_000, 12_000_000, 30_000_000, 75_000_000]
    );
    assert!(at(14) < at(15) && at(59) < at(60) && at(64) < at(65));
    assert_eq!(next_cost("Summon", 1), None);
}

#[test]
fn the_perks_and_bonuses_are_read_and_a_wait_keeps_them() {
    let mut c = conquest();
    let perks = [
        "Damage: 4 (4 max)",
        "---------------------------",
        "Enlightenment Augmentations:",
        "Crit Damage Reduction: 0 (4 max)",
        "Imbue: 1 (10 max)",
    ];
    assert!(answer(&mut c, &augs::PERKS_ASK, 0, &perks));
    let read = |c: &Conquest| -> Vec<_> { c.augs.perks.iter().map(|p| (p.level, p.max)).collect() };
    assert_eq!(read(&c), [(4, 4), (0, 4), (1, 10)]);
    let wait = "Please wait 3s before using /enl augs again.";
    assert_eq!(ends(&augs::PERKS_ASK, 0, wait), Some(true));
    assert!(!answer(&mut c, &augs::PERKS_ASK, 0, &[wait]));
    assert_eq!(read(&c).len(), 3);
    assert!(c.augs.augs.is_empty(), "a perk is no augmentation");

    let bonuses = [
        "=== XP Bonuses ===",
        "Quest Bonus: 12.40% (1,240 quests)",
        "Enlightenment Bonus: 12.00% (Enlightenment 12)",
        "PK Dungeon Bonus: 0.00%",
        "Augmentation Bonus: 5.00% (kills only, 1 augs)",
        "Equipment Bonus: 10.00%",
        "Total Bonus (Kills): 42.75%",
        "Total Bonus (Quest/Lum): 37.13%",
    ];
    assert!(answer(&mut c, &augs::BONUS_ASK, 0, &bonuses));
    let quest = &c.augs.bonuses[0];
    assert_eq!(
        (
            quest.name.as_str(),
            quest.percent.as_str(),
            quest.note.as_str()
        ),
        ("Quest", "12.40%", "1,240 quests")
    );
    assert_eq!(c.augs.bonuses.len(), 5);
    assert_eq!(c.augs.total_kills.as_deref(), Some("42.75%"));
    assert_eq!(c.augs.total_quests.as_deref(), Some("37.13%"));
}

#[test]
fn a_board_is_read_with_the_player_s_own_rank_whatever_order_it_comes_in() {
    let lines = [
        "Top 25 Players by Quest Bonus:",
        "1: 5,682 - Tamsin Vale",
        "2: 5,611 - Orrick Dunmere",
        "...",
        "140: 1,240 - Corvane Ashmere (You)",
    ];
    let mut back = lines;
    back.reverse();
    for order in [lines, back] {
        let mut c = conquest();
        assert!(answer(&mut c, &boards::ASK, 0, &order));
        let t = c.boards.table(0).expect("a board");
        let names: Vec<_> = t.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Tamsin Vale", "Orrick Dunmere"]);
        assert_eq!(t.rows[0].values, ["5,682"]);
        let own = t.own.as_ref().expect("the player's own");
        assert_eq!((own.rank, own.name.as_str()), (140, PLAYER));
    }
    // Another board's heading is not this one's.
    assert_eq!(ends(&boards::ASK, 1, lines[0]), None);
}

#[test]
fn a_board_s_wait_keeps_the_ranks_read_before() {
    let mut c = conquest();
    let list = [
        "Top 25 Players by Banked Luminance:",
        "1: 9 - Corvane Ashmere (You)",
    ];
    assert!(answer(&mut c, &boards::ASK, 4, &list));
    let wait = "You must wait 39 more second(s) before using /top lum again.";
    assert_eq!(ends(&boards::ASK, 4, wait), Some(true));
    assert_eq!(ends(&boards::ASK, 0, wait), None, "each board has its own");
    assert!(!answer(&mut c, &boards::ASK, 4, &[wait]));
    assert_eq!(c.boards.standing(4).map(|r| r.rank), Some(1));
    // An empty board, and one whose rank the server cannot tell.
    let none = "[TOP] No data available for this leaderboard yet.";
    assert!(answer(&mut c, &boards::ASK, 7, &[none]));
    assert_eq!(c.boards.table(7).map(|t| t.rows.len()), Some(0));
    let deaths = [
        "Top 25 Players by Death Count:",
        "1: 812 - Brannoc Teague",
        "[TOP] Unable to determine your rank on this leaderboard.",
    ];
    assert!(answer(&mut c, &boards::ASK, 6, &deaths));
    assert_eq!(c.boards.standing(6), None);
}

#[test]
fn an_arena_ladder_is_read_from_its_one_message() {
    let text = "***** Top Ten 1v1 Players *****\n\n  Rank #1 - Sable Wynn\n  Rank Points: 1,061\n  Total Matches: 31\n  Total Wins: 24\n  Total Draws: 1\n  Total Losses: 6\n\n  Rank #2 - Corvane Ashmere\n  Rank Points: 54\n  Total Matches: 32\n  Total Wins: 20\n  Total Draws: 3\n  Total Losses: 9\n\n**********\n";
    let mut c = conquest();
    assert_eq!(ends(&boards::ASK, 8, text), Some(true));
    assert_eq!(ends(&boards::ASK, 9, text), None);
    assert!(answer(&mut c, &boards::ASK, 8, &[text]));
    let t = c.boards.table(8).expect("a ladder");
    assert_eq!(t.rows[0].name, "Sable Wynn");
    assert_eq!(t.rows[0].values, ["1,061", "31", "24", "1", "6"]);
    assert_eq!(c.boards.standing(8).map(|r| r.rank), Some(2));
    let empty = "***** Top Ten tugak Players *****\n\n**********\n";
    assert_eq!(ends(&boards::ASK, 11, empty), Some(true));
    assert!(answer(&mut c, &boards::ASK, 11, &[empty]));
    assert_eq!(c.boards.table(11).map(|t| t.rows.len()), Some(0));
}

#[test]
fn each_board_has_a_command_and_the_server_s_other_words_for_it() {
    assert_eq!(boards::ASK.commands.len(), boards::RULES.boards.len());
    assert_eq!(boards::ASK.typed_by("/TOP Augmentations"), Some(5));
    assert_eq!(boards::ASK.typed_by("/top"), None);
}

#[test]
fn the_fellowship_list_is_read_and_joined_by_the_server_s_own_word() {
    let finder = &fellowships::FINDER;
    let lines = [
        "  - Night Shift (Leader: Tamsin Vale) [11/14] @ Tou-Tou v2",
        "[FSHIP]: Fellowships looking for members (tell any member 'xp' to join):",
        "  - Odd (Leader: Nobody) [1/99] (Leader: Ansel Rook) [4/14]",
        "  - Quiet (Leader: Unknown) [2/14]",
    ]
    .map(str::to_owned);
    for l in &lines {
        assert_eq!(ends(finder.ask, 0, l), Some(false), "{l}");
    }
    let list = (finder.read)(&lines).expect("a list");
    assert_eq!(list.len(), 3);
    assert_eq!(
        (list[0].leader.as_str(), list[0].members),
        ("Tamsin Vale", Some((11, 14)))
    );
    assert_eq!(list[0].place, "Tou-Tou v2");
    // A name written to look like a row does not choose whom the join asks.
    assert_eq!(
        (list[1].leader.as_str(), list[1].members),
        ("Ansel Rook", Some((4, 14)))
    );
    assert_eq!(list[2].leader, "", "the player types a member's name");
    assert_eq!(
        (finder.join)(&list[0], &list[0].leader),
        "/tell Tamsin Vale, xp"
    );
    let none = "[FSHIP]: No fellowships are currently looking for members.";
    assert_eq!(ends(finder.ask, 0, none), Some(true));
    assert_eq!((finder.read)(&[none.to_owned()]), Some(Vec::new()));
}

#[test]
fn the_next_enlightenment_costs_what_the_planner_says() {
    let rules = pyreal_client_runtime::known_servers::facts(Some(ID));
    let says = rules.enlightenment.as_ref().expect("rules").asks_also;
    for n in [1, 13, 24, 25, 49, 50, 75, 100] {
        let (coins, luminance) = enlighten::cost(n);
        let says = says(n).expect("a cost");
        assert!(
            says.contains(&format!("costs {} Conquest Coins", commas(coins))),
            "{says}"
        );
        #[allow(clippy::cast_precision_loss)]
        let millions = luminance as f64 / 1_000_000.0;
        assert!(says.contains(&format!("{millions} million")), "{says}");
    }
    let nth = [1, 2, 3, 11, 13, 21, 31, 42].map(enlighten::nth);
    assert_eq!(
        nth,
        ["1st", "2nd", "3rd", "11th", "13th", "21st", "31st", "42nd"]
    );
}

fn quest(title: &str, name: &str, ready_at: Option<f64>) -> QuestTimerView {
    QuestTimerView {
        name: name.to_owned(),
        title: title.to_owned(),
        solves: 2,
        ready_at,
        ..QuestTimerView::default()
    }
}

#[test]
fn the_quests_are_sorted_by_when_they_can_be_done() {
    let list = [
        quest("Uber Bobo", "bobo", Some(150.0)),
        quest("A one time errand", "errand", None),
        quest("Ice Giants", "icegiants", Some(120.0)),
        quest("Thorsten's Tears", "tears", Some(90.0)),
        quest("Darshmaul", "darshmaul", Some(f64::NEG_INFINITY)),
    ];
    let titles = |filter, find| -> Vec<String> {
        let rows = quests::rows(&list, filter, find, 100.0);
        rows.into_iter().map(|r| r.title).collect()
    };
    let all = [
        "Darshmaul",
        "Thorsten's Tears",
        "Ice Giants",
        "Uber Bobo",
        "A one time errand",
    ];
    assert_eq!(titles(quests::Filter::All, ""), all);
    assert_eq!(
        titles(quests::Filter::Waiting, ""),
        ["Ice Giants", "Uber Bobo"]
    );
    assert_eq!(titles(quests::Filter::Done, ""), ["A one time errand"]);
    assert_eq!(
        titles(quests::Filter::All, " ICEG "),
        ["Ice Giants"],
        "by its name"
    );
    assert_eq!(quests::counts(&list, 100.0), [2, 2, 1]);
}

#[test]
fn the_quests_read_at_sign_in_are_not_asked_for_again_within_their_minute() {
    let (mut c, mut asks) = (conquest(), Asks::default());
    let mut state = GameState::default();
    c.follow(&state, 10.0, &mut asks);
    let key = (&quests::ASK, 0);
    assert!(asks.wait(key, 10.0) <= 0.0);
    state.journal.quests_read = Some(1_000);
    c.follow(&state, 20.0, &mut asks);
    assert_eq!(asks.read_at(key), Some(20.0));
    assert!(asks.wait(key, 21.0) > 50.0);
    let read = |l: &str| quests::read(&[l.to_owned()]);
    assert!(
        read("bobo - 4 solves (1764000000)\"Uber Bobo\" -1 604800") && read("Quest list is empty.")
    );
    let wait = "[MyQuests] This command may only be run once every 60 seconds.";
    assert_eq!(ends(&quests::ASK, 0, wait), Some(true));
    assert!(!read(wait));
}
