//! The commands an administrator can run from chat, for the interface's Admin window: every one a
//! server of this project answers from chat and does something with.

/// The window's grouping of the commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AdminGroup {
    Travel,
    Items,
    Players,
    Character,
    ServerProperties,
    Environment,
    Effects,
    Messages,
    World,
    Housing,
    Content,
    Inspect,
}

impl AdminGroup {
    /// The groups, in the order the window lists them.
    pub const ALL: [Self; 12] = [
        Self::Travel,
        Self::Items,
        Self::Players,
        Self::Character,
        Self::ServerProperties,
        Self::Environment,
        Self::Effects,
        Self::Messages,
        Self::World,
        Self::Housing,
        Self::Content,
        Self::Inspect,
    ];

    /// The group's name in the window.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Travel => "Travel",
            Self::Items => "Items",
            Self::Players => "Players",
            Self::Character => "Character",
            Self::ServerProperties => "Properties",
            Self::Environment => "Environment",
            Self::Effects => "Effects",
            Self::Messages => "Messages",
            Self::World => "World",
            Self::Housing => "Housing",
            Self::Content => "Content",
            Self::Inspect => "Inspect",
        }
    }
}

/// One command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdminCommand {
    /// The word after the `@`.
    pub verb: &'static str,
    pub group: AdminGroup,
    /// Whether it needs a second press: it is hard to undo or reaches other players.
    pub danger: bool,
    /// What goes after the word; empty for nothing.
    pub usage: &'static str,
    /// What it does.
    pub about: &'static str,
}

const fn c(
    verb: &'static str,
    group: AdminGroup,
    danger: bool,
    usage: &'static str,
    about: &'static str,
) -> AdminCommand {
    AdminCommand {
        verb,
        group,
        danger,
        usage,
        about,
    }
}

/// The command `verb` names, ignoring case as the server does.
#[must_use]
pub fn admin_command(verb: &str) -> Option<&'static AdminCommand> {
    ADMIN_COMMANDS
        .iter()
        .find(|c| c.verb.eq_ignore_ascii_case(verb))
}

/// Whether `verb` with nothing after it acts on what the server takes for the player's selection
/// or last appraisal, which is not always what the player has selected now.
#[must_use]
pub fn admin_needs_selection(verb: &str) -> bool {
    const ACTS_ON_THE_SELECTION: &[&str] = &[
        "additemspell",
        "bumpvelocity",
        "castspell",
        "contract",
        "crack",
        "de_s",
        "deathxp",
        "debugdamage",
        "debugemote",
        "debugmove",
        "debugspellbook",
        "delete",
        "direct_emote_select",
        "dist",
        "fellow-info",
        "forcelogoff",
        "forcelogout",
        "fumble",
        "generatordump",
        "getenchantments",
        "getinfo",
        "getproperty",
        "givemana",
        "grantitemxp",
        "lostest",
        "modifyattr",
        "modifyskill",
        "modifyvital",
        "monsterspell",
        "movetome",
        "propertydump",
        "pscript",
        "purchase-house",
        "qst",
        "regen",
        "remove-vitae",
        "removeenc",
        "removeinst",
        "removeitemspell",
        "resist-info",
        "setproperty",
        "showsession",
        "showstats",
        "showtier",
        "showvelocity",
        "smite",
        "targetloc",
        "trophies",
        "turnto",
        "usewith",
        "vendordump",
    ];
    ACTS_ON_THE_SELECTION
        .iter()
        .any(|v| v.eq_ignore_ascii_case(verb))
}

/// Whether `verb` should have the selection appraised first when there is one: those that need
/// it, and `@heal`, which falls back on the player alone.
#[must_use]
pub fn admin_uses_selection(verb: &str) -> bool {
    admin_needs_selection(verb) || verb.eq_ignore_ascii_case("heal")
}

/// What an item's appraisal tells of it, for the commands the examine window offers on it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemFacts {
    /// It is locked: a locked door or chest.
    pub locked: bool,
    /// It has a lock and no room inside: a door.
    pub door: bool,
    /// It is the player's own, in their pack or worn.
    pub carried: bool,
    /// It holds mana.
    pub mana: bool,
    /// It casts spells of its own.
    pub spells: bool,
    /// It gains levels from item XP.
    pub levels: bool,
}

/// The commands that act on an examined item and are worth offering on it, in the order the
/// examine window shows them.
#[must_use]
pub fn item_commands(f: ItemFacts) -> Vec<&'static AdminCommand> {
    let magic = f.mana || f.spells;
    [
        ("getinfo", true),
        ("propertydump", true),
        ("getenchantments", !f.locked && !f.door),
        ("crack", f.locked),
        ("movetome", !f.carried && !f.door),
        ("givemana", f.mana),
        ("grantitemxp", f.levels),
        ("additemspell", magic),
        ("removeitemspell", f.spells),
        ("delete", true),
    ]
    .into_iter()
    .filter(|(_, applies)| *applies)
    .filter_map(|(verb, _)| admin_command(verb))
    .collect()
}

/// What the examine window shows, for the commands it offers on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Examinee {
    Item(ItemFacts),
    /// A monster, or an NPC that cannot be attacked.
    Creature {
        attackable: bool,
    },
    /// A player, by name; `None` for the player's own character.
    Player {
        name: Option<String>,
    },
}

impl Default for Examinee {
    fn default() -> Self {
        Self::Item(ItemFacts::default())
    }
}

/// A command offered on what is examined, and the line it sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub command: &'static AdminCommand,
    /// The line: the command alone, or with the examined player's name.
    pub line: String,
    /// The server acts on its last appraisal, so the line goes after a fresh one.
    pub appraise: bool,
}

/// The commands worth offering on what is examined, in the order the examine window shows them.
#[must_use]
pub fn examined_commands(e: &Examinee) -> Vec<Offer> {
    let on_it = |verb: &str| {
        admin_command(verb).map(|command| Offer {
            command,
            line: format!("@{}", command.verb),
            appraise: admin_uses_selection(command.verb),
        })
    };
    match e {
        Examinee::Item(f) => item_commands(*f)
            .into_iter()
            .filter_map(|c| on_it(c.verb))
            .collect(),
        Examinee::Creature { attackable } => {
            let monster: &[&str] = &[
                "getinfo",
                "propertydump",
                "showstats",
                "resist-info",
                "deathxp",
                "trophies",
                "heal",
                "turnto",
                "movetome",
                "smite",
                "delete",
            ];
            let npc: &[&str] = &[
                "getinfo",
                "propertydump",
                "showstats",
                "vendordump",
                "heal",
                "turnto",
                "movetome",
                "delete",
            ];
            let verbs = if *attackable { monster } else { npc };
            verbs.iter().filter_map(|v| on_it(v)).collect()
        }
        Examinee::Player { name: None } => ["getinfo", "propertydump", "heal", "remove-vitae"]
            .iter()
            .filter_map(|v| on_it(v))
            .collect(),
        Examinee::Player { name: Some(name) } => {
            let named = |verb: &str| {
                admin_command(verb).map(|command| Offer {
                    command,
                    line: format!("@{} {name}", command.verb),
                    appraise: false,
                })
            };
            [
                on_it("getinfo"),
                on_it("propertydump"),
                on_it("heal"),
                named("teleto"),
                named("teletome"),
                named("telereturn"),
                on_it("remove-vitae"),
                named("gag"),
                named("ungag"),
                on_it("showsession"),
                named("forcelogout"),
                named("smite"),
            ]
            .into_iter()
            .flatten()
            .collect()
        }
    }
}

/// Whether `c` needs words after it, so the line is started for the administrator to finish.
#[must_use]
pub fn needs_words(c: &AdminCommand) -> bool {
    c.usage.starts_with('<')
}

/// The commands, by group.
pub const ADMIN_COMMANDS: &[AdminCommand] = {
    use AdminGroup::{
        Character as Ch, Content as Co, Effects as Ef, Environment as En, Housing as Ho,
        Inspect as In, Items as It, Messages as Me, Players as Pl, ServerProperties as Pr,
        Travel as Tr, World as Wo,
    };
    &[
        c(
            "home",
            Tr,
            false,
            "[1-9]",
            "Go to your sanctuary or a recall slot",
        ),
        c(
            "save",
            Tr,
            false,
            "[1-9]",
            "Set your sanctuary or a recall slot",
        ),
        c("teleto", Tr, false, "<player>", "Teleport to a player"),
        c(
            "teletome",
            Tr,
            false,
            "<player>",
            "Teleport a player to you",
        ),
        c(
            "telereturn",
            Tr,
            false,
            "<player>",
            "Return a player to where they were",
        ),
        c(
            "tele",
            Tr,
            false,
            "[name] <lng> <lat>",
            "Teleport to map coordinates",
        ),
        c(
            "teleallto",
            Tr,
            true,
            "[player]",
            "Teleport every player to a player or you",
        ),
        c(
            "telepoi",
            Tr,
            false,
            "<POI or list>",
            "Teleport to a point of interest",
        ),
        c(
            "teleloc",
            Tr,
            false,
            "cell [x y z] (qw qx qy qz)",
            "Teleport to a location as @loc gives it",
        ),
        c(
            "telexyz",
            Tr,
            false,
            "cell x y z qx qy qz qw",
            "Teleport to a location, its cell in decimal",
        ),
        c(
            "teletype",
            Tr,
            false,
            "0-22",
            "Teleport to a saved position type",
        ),
        c("setposition", Tr, false, "1-27", "Save a position type"),
        c("listpositions", Tr, false, "", "List your saved positions"),
        c(
            "teledist",
            Tr,
            false,
            "<distance>",
            "Jump a distance ahead of the last spawn",
        ),
        c(
            "teledungeon",
            Tr,
            false,
            "<name or landblock>",
            "Teleport to a dungeon",
        ),
        c("delete", It, true, "", "Delete the selected object"),
        c("regen", It, false, "", "Regenerate the selected generator"),
        c(
            "crack",
            It,
            false,
            "[. to open it too]",
            "Crack the examined locked object",
        ),
        c(
            "create",
            It,
            false,
            "<wcid or class> (amount) (palette) (shade)",
            "Spawn in the world",
        ),
        c(
            "createliveops",
            It,
            false,
            "<wcid or class> (amount) (lifespan) (palette) (shade)",
            "Spawn with a lifespan",
        ),
        c(
            "createnamed",
            It,
            false,
            "<wcid or class> <count> <name>",
            "Spawn with a name",
        ),
        c(
            "ci",
            It,
            false,
            "<wcid or class> (amount) (palette) (shade)",
            "Create in your pack",
        ),
        c(
            "cm",
            It,
            false,
            "<material> (structure) (workmanship) (num)",
            "Make a salvage bag",
        ),
        c(
            "cisalvage",
            It,
            false,
            "<material> (structure) (workmanship) (num)",
            "Make a salvage bag",
        ),
        c(
            "cirand",
            It,
            false,
            "type (num, default 10, max 50)",
            "Random objects in your pack",
        ),
        c(
            "ciloot",
            It,
            false,
            "<tier> (items)",
            "Random loot in your pack",
        ),
        c(
            "ciaetheria",
            It,
            false,
            "[color] [set] [surge] [level]",
            "Aetheria in your pack",
        ),
        c(
            "lootgen",
            It,
            false,
            "<wcid or class> <tier>",
            "Generate one loot item",
        ),
        c("makeiou", It, false, "<wcid>", "Put an IOU in your pack"),
        c("weapons", It, false, "", "Test weapons in your pack"),
        c("inv", It, false, "", "Sample items, foci and containers"),
        c("splits", It, false, "", "Stackable test items"),
        c("comps", It, false, "", "Spell components"),
        c("food", It, false, "", "Food"),
        c("currency", It, false, "", "Currency"),
        c(
            "equiptest",
            It,
            false,
            "",
            "Simulate equipping an item, replacing all others",
        ),
        c("movetome", It, false, "", "Move the examined object to you"),
        c(
            "grantitemxp",
            It,
            false,
            "<amount>",
            "Item XP to the examined item",
        ),
        c(
            "givemana",
            It,
            false,
            "<amount>",
            "Mana to the examined object",
        ),
        c(
            "additemspell",
            It,
            false,
            "<spell id>",
            "Add a spell to the examined item",
        ),
        c(
            "removeitemspell",
            It,
            false,
            "<spell id>",
            "Remove a spell from the examined item",
        ),
        c(
            "usewith",
            It,
            false,
            "guid",
            "Use an object on the examined object",
        ),
        c("gag", Pl, false, "<character>", "Gag a character"),
        c("ungag", Pl, false, "<character>", "Remove a gag"),
        c(
            "boot",
            Pl,
            true,
            "[account or char or iid] who (, reason)",
            "Boot from the game",
        ),
        c(
            "ban",
            Pl,
            true,
            "<account> <days> <hours> <minutes> (reason)",
            "Ban an account",
        ),
        c("unban", Pl, false, "<account>", "Remove a ban"),
        c("banlist", Pl, false, "", "List the bans"),
        c(
            "finger",
            Pl,
            false,
            "[[-a] character] [-m account]",
            "Find a character's account, or the reverse",
        ),
        c("rename", Pl, true, "<current>, <new>", "Rename a character"),
        c(
            "bestow",
            Pl,
            true,
            "<name> <level>",
            "Set an Advocate's level",
        ),
        c(
            "remove",
            Pl,
            true,
            "<character>",
            "Remove from the Advocates",
        ),
        c(
            "copychar",
            Pl,
            true,
            "<existing>, <new>",
            "Copy a character into your list",
        ),
        c("listplayers", Pl, false, "", "List the players connected"),
        c("forcelogout", Pl, true, "(name)", "Force a log off"),
        c("forcelogoff", Pl, true, "(name)", "Force a log off"),
        c(
            "showsession",
            Pl,
            false,
            "",
            "The examined player's address and session",
        ),
        c(
            "bornagain",
            Pl,
            true,
            "deletedCharID(, newName)(, account)",
            "Restore a deleted character",
        ),
        c(
            "deletecharacter",
            Pl,
            true,
            "[character]",
            "Delete a character for good",
        ),
        c(
            "set-characteraccess",
            Pl,
            true,
            "character (level)",
            "Set a character's access",
        ),
        c(
            "set-accountaccess",
            Pl,
            true,
            "account (level)",
            "Set an account's access",
        ),
        c(
            "watchmen",
            Pl,
            false,
            "(level)",
            "List accounts by staff level",
        ),
        c(
            "attackable",
            Ch,
            false,
            "on or off",
            "Whether monsters attack you",
        ),
        c(
            "adminvision",
            Ch,
            false,
            "on, off, toggle, check",
            "See admin-only objects",
        ),
        c(
            "cloak",
            Ch,
            false,
            "on, off, player, creature",
            "Your cloaking",
        ),
        c("neversaydie", Ch, false, "[on or off]", "Your immortality"),
        c(
            "portal_bypass",
            Ch,
            false,
            "",
            "Toggle the portal restriction bypass",
        ),
        c("mrt", Ch, false, "", "Toggle the housing boundary bypass"),
        c(
            "buff",
            Ch,
            false,
            "[name] [maxLevel]",
            "Buff you or a player",
        ),
        c("fellowbuff", Ch, false, "[name]", "Buff a fellowship"),
        c(
            "run",
            Ch,
            false,
            "on, off, toggle, check",
            "A temporary run boost",
        ),
        c("god", Ch, false, "", "Raise your stats above the maximum"),
        c("ungod", Ch, false, "", "Restore your mortal stats"),
        c(
            "smite",
            Ch,
            true,
            "[all or player]",
            "Kill the target, or all monsters in range",
        ),
        c(
            "heal",
            Ch,
            false,
            "",
            "Restore you or the selected creature",
        ),
        c("pk", Ch, false, "npk, pk, pkl, free", "Your PK state"),
        c("pktimer", Ch, false, "", "Set your PK timer to now"),
        c(
            "faction",
            Ch,
            false,
            "none, ch, ew, rb (rank)",
            "Your faction",
        ),
        c("sticky", Ch, false, "off or on", "Keep your items on death"),
        c(
            "morph",
            Ch,
            false,
            "<wcid or class> [character]",
            "Change your body's form",
        ),
        c("dispel", Ch, false, "", "Remove all your enchantments"),
        c("fumble", Ch, false, "", "Make the selected object fumble"),
        c(
            "grantxp",
            Ch,
            false,
            "[name] <amount>",
            "XP to you or a player",
        ),
        c(
            "grantluminance",
            Ch,
            false,
            "[name] <amount>",
            "Luminance to you or a player",
        ),
        c("spendallxp", Ch, false, "", "Spend all your XP"),
        c("delevel", Ch, true, "<new level>", "Lower your level"),
        c(
            "setvital",
            Ch,
            false,
            "<vital> <value or +-delta>",
            "Set one of your vitals",
        ),
        c("sethealth", Ch, false, "<value>", "Set your health"),
        c("harmself", Ch, true, "", "Set all your vitals to 1"),
        c("addspell", Ch, false, "<spell id>", "Add to your spellbook"),
        c(
            "removespell",
            Ch,
            false,
            "<spell id>",
            "Remove from your spellbook",
        ),
        c("addallspells", Ch, false, "", "Add every spell"),
        c("addtitle", Ch, false, "[title id]", "Add a title"),
        c("addalltitles", Ch, false, "", "Add every title"),
        c(
            "qst",
            Ch,
            false,
            "(fellow) [list, bestow, erase]",
            "The selected target's quest flags",
        ),
        c(
            "contract",
            Ch,
            false,
            "[list, bestow, erase]",
            "The selected target's contracts",
        ),
        c(
            "enable-aetheria",
            Ch,
            false,
            "",
            "Enable your aetheria slots",
        ),
        c(
            "remove-vitae",
            Ch,
            false,
            "",
            "Remove the examined player's vitae",
        ),
        c(
            "requirecomps",
            Ch,
            false,
            "on or off",
            "Whether spells need components",
        ),
        c(
            "safecomps",
            Ch,
            false,
            "on or off",
            "Whether components burn",
        ),
        c("fast", Ch, false, "", "Speed enchantments on you"),
        c("slow", Ch, false, "", "Slowing enchantments on you"),
        c("rip", Ch, false, "", "Kill you"),
        c("setcoin", Ch, false, "<value>", "Coin display debug"),
        c("barbershop", Ch, false, "", "Open the barber"),
        c(
            "castspell",
            Ch,
            false,
            "<spell id>",
            "Cast on the examined object",
        ),
        c(
            "monsterspell",
            Ch,
            false,
            "(target guid)",
            "The examined creature casts a spell",
        ),
        c("portalstorm", Ch, true, "0-3", "A portal storm on you"),
        c(
            "modifyvital",
            Ch,
            true,
            "<Health, Stamina, Mana> <delta>",
            "Change the examined object's maximum vital",
        ),
        c(
            "modifyskill",
            Ch,
            true,
            "<skill> <delta>",
            "Change the examined object's skill",
        ),
        c(
            "modifyattr",
            Ch,
            true,
            "<attribute> <delta>",
            "Change the examined object's attribute",
        ),
        c(
            "getproperty",
            Ch,
            false,
            "<property>",
            "Read a property of the examined object",
        ),
        c(
            "setproperty",
            Ch,
            true,
            "<property> <value>",
            "Write a property of the examined object",
        ),
        c("showprops", Pr, false, "", "List the server's properties"),
        c(
            "fetchbool",
            Pr,
            false,
            "<name>",
            "Read a yes-or-no property",
        ),
        c(
            "modifybool",
            Pr,
            true,
            "<name> <true or false>",
            "Write a yes-or-no property",
        ),
        c(
            "fetchlong",
            Pr,
            false,
            "<name>",
            "Read a whole number property",
        ),
        c(
            "modifylong",
            Pr,
            true,
            "<name> <value>",
            "Write a whole number property",
        ),
        c(
            "fetchdouble",
            Pr,
            false,
            "<name>",
            "Read a decimal property",
        ),
        c(
            "modifydouble",
            Pr,
            true,
            "<name> <value>",
            "Write a decimal property",
        ),
        c("fetchstring", Pr, false, "<name>", "Read a text property"),
        c(
            "modifystring",
            Pr,
            true,
            "<name> <value>",
            "Write a text property",
        ),
        c(
            "modifypropertydesc",
            Pr,
            true,
            "<STRING, BOOL, DOUBLE, LONG> <name> <text>",
            "Describe a property",
        ),
        c(
            "resyncproperties",
            Pr,
            true,
            "",
            "Resync the properties database",
        ),
        c(
            "setlbenviron",
            En,
            false,
            "(effect name or id, or list)",
            "This landblock's environment; blank resets",
        ),
        c(
            "setglobalenviron",
            En,
            true,
            "(effect name or id, or list)",
            "Every landblock's environment; blank resets",
        ),
        c(
            "playsound",
            Ef,
            false,
            "<sound> (volume) (guid)",
            "Play a sound",
        ),
        c("effect", Ef, false, "<effect> (scale)", "Play an effect"),
        c(
            "animation",
            Ef,
            false,
            "<MotionCommand> (target guid)",
            "Play an animation",
        ),
        c(
            "pscript",
            Ef,
            false,
            "<script>",
            "Play a script on the examined object",
        ),
        c(
            "gamecast",
            Me,
            false,
            "<message>",
            "Tell everyone, with a prefix",
        ),
        c(
            "gamecastemote",
            Me,
            false,
            "<message>",
            "Tell everyone, the exact text",
        ),
        c(
            "we",
            Me,
            false,
            "<message>",
            "Tell everyone, the exact text",
        ),
        c(
            "gamecastlocal",
            Me,
            false,
            "<message>",
            "Tell the whole server",
        ),
        c(
            "gamecastlocalemote",
            Me,
            false,
            "<message>",
            "Tell players in chat range, the exact text",
        ),
        c(
            "de_n",
            Me,
            false,
            "<name>, <text>",
            "Exact text to a named player",
        ),
        c(
            "direct_emote_name",
            Me,
            false,
            "<name>, <text>",
            "Exact text to a named player",
        ),
        c(
            "de_s",
            Me,
            false,
            "<text>",
            "Exact text to the selected player",
        ),
        c(
            "direct_emote_select",
            Me,
            false,
            "<text>",
            "Exact text to the selected player",
        ),
        c(
            "world",
            Wo,
            true,
            "[open, close] <boot>",
            "Open or close the world",
        ),
        c("shutdown", Wo, true, "(message)", "Begin the shutdown"),
        c("cancel-shutdown", Wo, false, "", "Stop the shutdown"),
        c(
            "set-shutdown-interval",
            Wo,
            false,
            "0-99999",
            "The shutdown's delay, in seconds",
        ),
        c("stop-now", Wo, true, "", "Shut down at once"),
        c(
            "save-world",
            Wo,
            false,
            "",
            "Save everything and keep running",
        ),
        c(
            "event",
            Wo,
            false,
            "[start, stop, disable, enable, clear, status] (name)",
            "An event's state",
        ),
        c("save-now", Wo, false, "", "Save your session"),
        c(
            "loadalllandblocks",
            Wo,
            true,
            "",
            "Load every landblock; not for a live world",
        ),
        c(
            "clearphysicscaches",
            Wo,
            true,
            "",
            "Clear the physics caches",
        ),
        c("forcegc", Wo, true, "", "Force a garbage collection"),
        c(
            "forcegc2",
            Wo,
            true,
            "",
            "Force a compacting garbage collection",
        ),
        c(
            "database-shard-cache-pbrt",
            Wo,
            true,
            "",
            "Player biota cache retention",
        ),
        c(
            "database-shard-cache-npbrt",
            Wo,
            true,
            "",
            "Non-player biota cache retention",
        ),
        c("adminhouse", Ho, true, "<subcommand>", "Manage houses"),
        c(
            "purchase-house",
            Ho,
            false,
            "",
            "Buy the house of the examined covenant crystal",
        ),
        c(
            "setpurchasetime",
            Ho,
            false,
            "",
            "Set your house purchase time",
        ),
        c("barrier-test", Ho, false, "", "House barrier debug"),
        c(
            "import-json",
            Co,
            true,
            "<type> <wcid or all>",
            "Import JSON content",
        ),
        c(
            "import-sql",
            Co,
            true,
            "<type> <wcid or all>",
            "Import SQL content",
        ),
        c(
            "import-sql-folders",
            Co,
            true,
            "<wcid or all>",
            "Import weenie SQL recursively",
        ),
        c("export-json", Co, false, "<type> <id>", "Export JSON"),
        c(
            "export-json-folders",
            Co,
            false,
            "<wcid>",
            "Export JSON by type folders",
        ),
        c("export-sql", Co, false, "<type> <id>", "Export SQL"),
        c(
            "export-sql-folders",
            Co,
            false,
            "<wcid>",
            "Export SQL by type folders",
        ),
        c(
            "createinst",
            Co,
            false,
            "<wcid or class>, -p <guid> -c <wcid>, <wcid> <start guid>",
            "Spawn a landblock instance",
        ),
        c("removeinst", Co, true, "", "Remove the examined instance"),
        c(
            "addenc",
            Co,
            false,
            "<wcid or class>",
            "Add an encounter in this outdoor cell",
        ),
        c("removeenc", Co, true, "", "Remove the examined encounter"),
        c(
            "nudge",
            Co,
            false,
            "[guid] <dir> <amount>",
            "Adjust an instance's position",
        ),
        c(
            "rotate",
            Co,
            false,
            "[guid] <dir or 0-360>",
            "Rotate an instance",
        ),
        c(
            "rotate-x",
            Co,
            false,
            "<degrees>",
            "Rotate an instance on x",
        ),
        c(
            "rotate-y",
            Co,
            false,
            "<degrees>",
            "Rotate an instance on y",
        ),
        c(
            "rotate-z",
            Co,
            false,
            "<degrees>",
            "Rotate an instance on z",
        ),
        c("clearcache", Co, true, "", "Clear the database caches"),
        c(
            "generate-classnames",
            Co,
            false,
            "",
            "Generate WeenieClassName.cs",
        ),
        c(
            "vloc2loc",
            Co,
            false,
            "<landblock>",
            "LOCs from the VLOCS dataset",
        ),
        c("reload-landblock", Co, true, "", "Reload this landblock"),
        c(
            "reload-dat-overlay",
            Co,
            true,
            "[folder] [landblock XXYY ...]",
            "Reread the overlay and rebuild its landblocks",
        ),
        c(
            "reload-loot-tables",
            Co,
            true,
            "(profile folder)",
            "Reload the loot tables",
        ),
        c(
            "import-treasure",
            Co,
            true,
            "<death or wielded> <id or all>",
            "Import loot table SQL",
        ),
        c("allstats", In, false, "", "All the server's stats"),
        c("serverstatus", In, false, "", "The server's stats"),
        c("serverperformance", In, false, "", "Performance stats"),
        c(
            "landblockperformance",
            In,
            false,
            "",
            "Landblock performance",
        ),
        c("landblockstats", In, false, "", "Landblock performance"),
        c("lbgroupstats", In, false, "", "Landblock group stats"),
        c("gcstatus", In, false, "", "Garbage collection stats"),
        c("myiid", In, false, "", "Your instance id"),
        c("time", In, false, "", "The game's time"),
        c("trophies", In, false, "", "The target's trophy drops"),
        c("deathxp", In, false, "", "The examined creature's XP value"),
        c("idlist", In, false, "", "The next object id"),
        c("show-allegiances", In, false, "", "Allegiance chains"),
        c(
            "getenchantments",
            In,
            false,
            "",
            "Enchantments on the examined item",
        ),
        c("netstats", In, false, "", "Network stats"),
        c(
            "echo",
            In,
            false,
            "\"text\" [ChatMessageType]",
            "Echo to yourself",
        ),
        c("echoflags", In, false, "[type] [int]", "Echo flags"),
        c("chatdump", In, false, "", "A thousand lines of text"),
        c("movement", In, false, "<test>", "Movement test"),
        c("MoveTo", In, false, "(distance)", "Move-to-object test"),
        c(
            "propertydump",
            In,
            false,
            "",
            "The examined object's properties",
        ),
        c("whoami", In, false, "", "Your ids"),
        c("gps", In, false, "", "Your location"),
        c(
            "myloc",
            In,
            false,
            "",
            "Your location, as the server sees it",
        ),
        c("dist", In, false, "", "The distance to the examined object"),
        c(
            "targetloc",
            In,
            false,
            "(guid)",
            "The examined object's location",
        ),
        c("dungeonname", In, false, "", "The name of this dungeon"),
        c("turnto", In, false, "", "Turn the examined creature to you"),
        c(
            "debugmove",
            In,
            false,
            "on or off",
            "Movement debug for the examined object",
        ),
        c(
            "lostest",
            In,
            false,
            "",
            "Visibility to the examined object",
        ),
        c("showstats", In, false, "", "The examined creature's stats"),
        c("knownobjs", In, false, "(guid or target)", "Known objects"),
        c(
            "visibleobjs",
            In,
            false,
            "(guid or target)",
            "Visible objects",
        ),
        c(
            "knownplayers",
            In,
            false,
            "(guid or target)",
            "Known players",
        ),
        c(
            "visibleplayers",
            In,
            false,
            "(guid or target)",
            "Visible players",
        ),
        c(
            "visibletargets",
            In,
            false,
            "(guid or target)",
            "A monster's visible targets",
        ),
        c(
            "retaliatetargets",
            In,
            false,
            "(guid or target)",
            "Retaliate targets",
        ),
        c(
            "destructionqueue",
            In,
            false,
            "(guid or target)",
            "The destruction queue",
        ),
        c(
            "debugemote",
            In,
            false,
            "",
            "Emote debug for the examined object",
        ),
        c(
            "debugdamage",
            In,
            false,
            "attack, defense, all, on, off",
            "Damage information",
        ),
        c("debugchess", In, false, "", "Chess history"),
        c("debugboard", In, false, "", "Chess board"),
        c(
            "auditobjectmaint",
            In,
            false,
            "",
            "Physics object leak check",
        ),
        c("testdeathitems", In, false, "", "Death item selection test"),
        c("fellow-info", In, false, "", "Fellowship debug"),
        c("fellow-dist", In, false, "", "The distance to your fellows"),
        c(
            "generatordump",
            In,
            false,
            "",
            "The selected generator's properties",
        ),
        c(
            "vendordump",
            In,
            false,
            "",
            "The selected vendor's properties",
        ),
        c("damagehistory", In, false, "", "Damage history"),
        c(
            "resist-info",
            In,
            false,
            "",
            "The examined creature's resistances",
        ),
        c("debugspell", In, false, "", "Spell projectile debug"),
        c("recordcast", In, false, "", "Record casting keypresses"),
        c(
            "getinfo",
            In,
            false,
            "",
            "The examined object's basic information",
        ),
        c("testaim", In, false, "<test>", "Aim motion test"),
        c(
            "showvelocity",
            In,
            false,
            "",
            "The examined object's velocity",
        ),
        c(
            "bumpvelocity",
            In,
            false,
            "",
            "Bump the examined object's velocity",
        ),
        c("check-collision", In, false, "", "Collision check"),
        c("showtier", In, false, "", "The examined monster's tier"),
        c("tiermobs", In, false, "<tier>", "The monsters of a tier"),
        c(
            "debugspellbook",
            In,
            false,
            "",
            "The examined object's spellbook",
        ),
        c("trywield", In, false, "<test> <test>", "Wield test"),
        c(
            "show-wielded-treasure",
            In,
            false,
            "<wcid>",
            "A creature's wielded treasure table",
        ),
        c(
            "databasequeueinfo",
            In,
            false,
            "",
            "Database queue information",
        ),
        c(
            "databaseperftest",
            In,
            true,
            "(biotas per test)",
            "Database performance test",
        ),
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_command_is_listed_twice_and_each_says_what_it_does() {
        for (i, a) in ADMIN_COMMANDS.iter().enumerate() {
            assert!(!a.about.is_empty(), "{} says nothing", a.verb);
            assert!(
                !a.verb.contains(' '),
                "{} cannot be reached: the server splits a line on spaces",
                a.verb
            );
            assert!(
                ADMIN_COMMANDS[i + 1..]
                    .iter()
                    .all(|b| !b.verb.eq_ignore_ascii_case(a.verb)),
                "{} is listed twice",
                a.verb
            );
        }
    }

    #[test]
    fn every_command_reaches_the_server_as_it_is_typed() {
        use crate::cmd::{CommandInterp, CommandOutcome, TalkFocus};
        let mut interp = CommandInterp::new();
        for a in ADMIN_COMMANDS {
            let line = format!("@{}", a.verb);
            assert_eq!(
                interp.on_chat_command(&line, 1, TalkFocus::Say),
                CommandOutcome::ForwardVerbatim(line),
                "the client would answer it itself"
            );
        }
    }

    #[test]
    fn what_acts_on_the_selection_is_in_the_table() {
        for verb in ["delete", "smite", "forcelogout", "propertydump", "heal"] {
            assert!(admin_command(verb).is_some(), "{verb}");
            assert!(admin_uses_selection(verb), "{verb}");
        }
        assert!(!admin_needs_selection("heal"), "alone it heals the player");
        assert!(!admin_uses_selection("teleto"));
    }

    #[test]
    fn an_item_is_offered_only_the_commands_that_act_on_it() {
        let verbs = |f| {
            item_commands(f)
                .into_iter()
                .map(|c| c.verb)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            verbs(ItemFacts {
                carried: true,
                ..ItemFacts::default()
            }),
            ["getinfo", "propertydump", "getenchantments", "delete"],
            "a plain item in the pack"
        );
        let chest = verbs(ItemFacts {
            locked: true,
            ..ItemFacts::default()
        });
        assert!(chest.contains(&"crack") && chest.contains(&"movetome"));
        let door = verbs(ItemFacts {
            locked: true,
            door: true,
            ..ItemFacts::default()
        });
        assert!(door.contains(&"crack"));
        assert!(!door.contains(&"movetome"), "a door stays where it is");
        let wand = verbs(ItemFacts {
            carried: true,
            mana: true,
            spells: true,
            levels: true,
            ..ItemFacts::default()
        });
        for verb in ["givemana", "grantitemxp", "additemspell", "removeitemspell"] {
            assert!(wand.contains(&verb), "{verb}");
        }
        assert!(!verbs(ItemFacts::default()).contains(&"crack"));
    }

    #[test]
    fn every_item_command_acts_on_what_was_examined() {
        let chest = ItemFacts {
            locked: true,
            ..ItemFacts::default()
        };
        let wand = ItemFacts {
            mana: true,
            spells: true,
            levels: true,
            ..ItemFacts::default()
        };
        let mut offered = item_commands(chest);
        offered.extend(item_commands(wand));
        offered.sort_by_key(|c| c.verb);
        offered.dedup_by_key(|c| c.verb);
        assert_eq!(offered.len(), 10, "none of the item commands is missing");
        for c in offered {
            assert!(admin_needs_selection(c.verb), "{}", c.verb);
        }
        let words = |verb| admin_command(verb).is_some_and(needs_words);
        assert!(words("givemana") && words("additemspell"));
        assert!(!words("crack") && !words("delete"));
    }

    #[test]
    fn a_monster_an_npc_and_a_player_are_each_offered_their_own_commands() {
        let lines = |e: Examinee| {
            examined_commands(&e)
                .into_iter()
                .map(|o| o.line)
                .collect::<Vec<_>>()
        };
        let monster = lines(Examinee::Creature { attackable: true });
        for line in ["@getinfo", "@heal", "@smite", "@deathxp", "@delete"] {
            assert!(monster.iter().any(|l| l == line), "{line}");
        }
        let npc = lines(Examinee::Creature { attackable: false });
        assert!(npc.iter().any(|l| l == "@vendordump"));
        assert!(
            !npc.iter().any(|l| l == "@smite"),
            "an NPC cannot be killed"
        );
        let other = lines(Examinee::Player {
            name: Some("+Sir Alba".into()),
        });
        for line in [
            "@teleto +Sir Alba",
            "@teletome +Sir Alba",
            "@gag +Sir Alba",
            "@smite +Sir Alba",
            "@remove-vitae",
        ] {
            assert!(other.iter().any(|l| l == line), "{line} in {other:?}");
        }
        let me = lines(Examinee::Player { name: None });
        assert!(me.iter().any(|l| l == "@heal"));
        assert!(
            !me.iter()
                .any(|l| l.starts_with("@smite") || l.starts_with("@tele")),
            "{me:?}"
        );
    }

    #[test]
    fn a_line_naming_its_player_goes_without_an_appraisal() {
        let offers = examined_commands(&Examinee::Player {
            name: Some("Lark".into()),
        });
        for o in &offers {
            let named = o.line.ends_with(" Lark");
            assert_eq!(o.appraise, !named, "{}", o.line);
            assert!(
                named || admin_uses_selection(o.command.verb),
                "{} acts on nothing",
                o.line
            );
        }
    }

    #[test]
    fn a_command_is_found_by_its_word_in_any_case() {
        assert_eq!(admin_command("TELETO").map(|c| c.verb), Some("teleto"));
        assert_eq!(admin_command("moveto").map(|c| c.verb), Some("MoveTo"));
        assert!(admin_command("no-such-command").is_none());
    }
}
