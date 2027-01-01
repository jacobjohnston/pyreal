//! What is known about DreamWeave, for the window's Server tab: RynthSuite's server card
//! (`RynthDreamWeave/ServerData.cs`), from the server's public source and the public server list.

/// The server in a sentence.
pub const SUMMARY: &str = "A PvE server built on end-of-retail Throne of Destiny and pushed as \
                           far as it goes, led by its lore, with class abilities, a crafting \
                           system of its own and a wiki kept up to date.";

/// Who hands out the tokens of Nalicana's auras (its patch notes of 2026-09-08, which keep the
/// auras' retail prices).
pub const NALICANA_S_TOKENS: &str = "Token-Steward Ilsaneth beside her sells the tokens.";

/// What the server has.
pub const FACTS: [&str; 15] = [
    "Class abilities: trainers sell ability tokens for class ability points.",
    "Mods on armor, clothing and jewelry that change how they work.",
    "Facets: several builds for each character, and a PK facet.",
    "A bank for pyreals, luminance, legendary keys and promissory and trade notes.",
    "A mule for the account's items, shared with the characters you choose, that fights beside you outside town.",
    "A player market to browse, list and buy items.",
    "Realms and instances that come and go.",
    "The Drift Network, a hall of linked drift-doors, and the retail Town Network.",
    "Threads dungeons and treasure map dig sites.",
    "PvP arenas for 1v1, 2v2 and the Tugak Brawl, and battlegrounds, with ratings.",
    "Leaderboards for levels, the bank, class ability points, quest stamps, Threads, Knots, titles, deaths, the Proving Grounds' trials, the arena ladders and mules.",
    "Experience, luminance and augmentations of the server's own.",
    "Experience bonuses from gear, augmentations, alternate characters and time away.",
    "Fast tick: spells released sooner, quicker drinking and melee that sticks to its target.",
    "A web character sheet you can publish.",
];

/// The player commands, each with what it does.
pub const COMMANDS: [(&str, &str); 31] = [
    ("/bank", "Deposits, withdraws, moves and shows banked money. /b d deposits everything."),
    ("/mule", "Calls your mule. In town it opens your storage, and elsewhere it fights beside you. Also sets who can use it."),
    ("/mk", "Resumes mule duels after a loss. /mk off suspends them for the rest of the hour after the loss."),
    ("/market", "Browses, lists and buys items on the market."),
    ("/abilities", "Manages your class abilities."),
    ("/cavoucher", "Buys a class ability token with ability points, or refunds an unused one."),
    ("/facet", "Shows your facets. /facet followed by a number switches build, and /facet pk goes to the PK facet."),
    ("/mods", "Lists the mods on what you wear."),
    ("/aug", "Lists augmentations: /aug xp, /aug lum or /aug custom."),
    ("/dn", "Recalls to the Drift Network. Moving too far stops it."),
    ("/tn", "Recalls to the retail Town Network."),
    ("/realm", "Says which realm and instance you are in."),
    ("/exitinst", "Leaves the instance you are in."),
    ("/dd", "Shows the Threads dungeon's progress."),
    ("/digsite", "Shows the dig site you are at. /digsite bail ends one you dug."),
    ("/rrtm", "Moves a treasure map's dig site to the one nearest you."),
    ("/arena", "The PvP arena: join a match, pick a template, see your status, rating and the top players."),
    ("/top", "Shows a leaderboard. Alone, it lists them."),
    ("/xp", "Shows your experience progress."),
    ("/quests", "Shows your quest stamps."),
    ("/bonus", "Lists every experience bonus you have and their total."),
    ("/offlinebonus", "Shows your offline bonus time and whether it is being spent or banked. /offlinebonus off keeps the time for later, and /offlinebonus on spends it again."),
    ("/lph", "Shows luminance per hour since login, or since /lph start."),
    ("/pickupspeed", "Shows your pick-up speed bonus, quest bonuses included."),
    ("/fasttick", "Turns fast tick on or off, or shows it."),
    ("/dotdamage", "Shows or hides the chat line of each damage over time tick."),
    ("/summondamage", "Shows or hides a chat line for each hit your pets land."),
    ("/summonattackontarget", "Sends your pets after the monster you last hit, or stops it."),
    ("/relaria", "Turns Aun Relaria's repeat-kill aura on or off: /relaria aura on."),
    ("/charsheet", "Publishes a web character sheet, or takes it down."),
    ("/fi", "Sends the monsters and NPCs nearby again, for those you can't see. Once a minute."),
];

/// The server's own places on the web.
pub const LINKS: [(&str, &str); 3] = [
    ("Website", "https://www.acdreamweave.com"),
    ("Wiki", "https://wiki.acdreamweave.com"),
    ("Discord", "https://discord.gg/p2h3yca4BD"),
];

/// The server's guides and news: each page's button, address and tooltip.
pub const GUIDES: [(&str, &str, &str); 3] = [
    (
        "Guides",
        "https://www.acdreamweave.com/guides",
        "Opens DreamWeave's guides in your browser: where to start, each class, and the places to go as you level.",
    ),
    (
        "What's New",
        "https://www.acdreamweave.com/guides/whats-new",
        "Opens the guide to what DreamWeave adds to Asheron's Call in your browser.",
    ),
    (
        "Patch Notes",
        "https://wiki.acdreamweave.com/index.php/Patch_notes",
        "Opens the notes for each DreamWeave update on its wiki in your browser, newest first.",
    ),
];

#[cfg(test)]
mod tests {
    use super::{COMMANDS, FACTS, GUIDES, LINKS, SUMMARY};

    #[test]
    fn the_card_is_in_plain_sentences_and_its_links_are_https() {
        let all = FACTS
            .iter()
            .copied()
            .chain(COMMANDS.iter().map(|(_, d)| *d))
            .chain(GUIDES.iter().map(|(_, _, tip)| *tip))
            .chain([SUMMARY]);
        for t in all {
            assert!(t.ends_with('.'), "{t}");
            assert!(!t.contains('\u{2014}') && !t.contains(" - "), "{t}");
        }
        for (c, _) in COMMANDS {
            assert!(c.starts_with('/') && !c.contains(' '), "{c}");
        }
        assert!(LINKS.iter().all(|(_, u)| u.starts_with("https://")));
        assert!(GUIDES.iter().all(|(_, u, _)| u.starts_with("https://")));
    }
}
