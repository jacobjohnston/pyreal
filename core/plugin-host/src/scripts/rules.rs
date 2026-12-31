//! What a RynthLua script may do: a written list of the host's operations, actions, client
//! commands and automation words. Anything the list does not name is refused, so an operation
//! added for plugins never reaches scripts by itself.

use pyreal_client_model::cmd::{interp, CommandHandler, CommandInterp};

use pyreal_plugin_api::BotFeature;

use crate::botwords::{LootWord, Word};

/// Something a script does only once the player has ticked it for that script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ability {
    Act,
    Talk,
    Items,
    Social,
    Logout,
}

impl Ability {
    /// Every one, in the order the player is asked.
    pub const ALL: [Self; 5] = [
        Self::Act,
        Self::Talk,
        Self::Items,
        Self::Social,
        Self::Logout,
    ];

    /// Its name in the host's store.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Act => "act",
            Self::Talk => "talk",
            Self::Items => "items",
            Self::Social => "social",
            Self::Logout => "logout",
        }
    }

    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }

    /// Its box in the question.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Act => "Act for you: move, fight, cast and use items",
            Self::Talk => "Talk to other players",
            Self::Items => "Give, drop, salvage, sell, buy or trade items",
            Self::Social => "Change your house, allegiance or fellowship",
            Self::Logout => "Log out",
        }
    }

    /// The end of "The script may not ...".
    #[must_use]
    pub const fn doing(self) -> &'static str {
        match self {
            Self::Act => "act for you",
            Self::Talk => "talk to other players",
            Self::Items => "give, drop, salvage, sell, buy or trade items",
            Self::Social => "change your house, allegiance or fellowship",
            Self::Logout => "log you out",
        }
    }
}

/// Who decides something a script asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Every script may.
    Free,
    /// The player's tick.
    Needs(Ability),
    /// Looked at more closely: by the action, the line or the word it carries.
    ByContent,
    /// No script may.
    Refused,
}

use Ability::{Act, Items, Logout, Social, Talk};
use Class::{ByContent, Free, Needs, Refused};

/// The class of a host operation; none for one the list does not name, which is refused.
#[must_use]
pub fn operation(op: &str) -> Option<Class> {
    Some(match op {
        "act.request" | "chat.send" | "automation.command" | "automation.set_option" => ByContent,
        "rynth.ended"
        | "rynth.huds"
        | "rynth.eat"
        | "rynth.combat_info"
        | "ui.immediate.icon"
        | "files.delete_data"
        | "console.print"
        | "events.subscribe"
        | "events.unsubscribe"
        | "events.bytes"
        | "chat.print"
        | "commands.add"
        | "commands.remove"
        | "task.timer"
        | "task.soon"
        | "task.cancel"
        | "task.budget_left"
        | "task.error"
        | "store.get"
        | "store.set"
        | "player.get"
        | "player.int"
        | "object.exists"
        | "object.get"
        | "object.distance"
        | "object.int"
        | "object.float"
        | "object.string"
        | "object.bool"
        | "object.int64"
        | "object.did"
        | "object.iid"
        | "object.health"
        | "object.appraisal"
        | "object.properties"
        | "inventory.items"
        | "inventory.open_container"
        | "inventory.free_slots"
        | "inventory.packs"
        | "vendor.info"
        | "trade.info"
        | "magic.spell"
        | "magic.find"
        | "magic.known"
        | "quests.list"
        | "quests.get"
        | "quests.flags"
        | "toolbar.get"
        | "files.package"
        | "files.package_list"
        | "files.data"
        | "files.data_list"
        | "files.save_data"
        | "nav.owner"
        | "nav.journey"
        | "nav.search"
        | "nav.knowledge"
        | "nav.known_portals"
        | "nav.known_places"
        | "nav.recalls"
        | "nav.sight"
        | "nav.sights"
        | "nav.walkable"
        | "nav.stand"
        | "nav.ray"
        | "nav.shot"
        | "nav.parse"
        | "meta.parse"
        | "profile.usd"
        | "text.match"
        | "session.info"
        | "automation.state"
        | "automation.option"
        | "automation.priority"
        | "automation.need_to_buff"
        | "automation.nav"
        | "automation.route_empty"
        | "automation.route_distance"
        | "automation.running"
        | "automation.give_kept"
        | "overlay.add"
        | "overlay.remove"
        | "overlay.clear"
        | "data.landblock"
        | "data.cell"
        | "policy.info"
        | "loot.load"
        | "loot.rules"
        | "loot.classify"
        | "loot.needs_appraisal"
        | "loot.salvage_combine"
        | "permissions.activation"
        | "permissions.has"
        | "world.find"
        | "world.selection"
        | "world.light"
        | "ui.immediate.frame"
        | "ui.immediate.texture"
        | "ui.immediate.release"
        | "ui.immediate.copy"
        | "host.info"
        | "host.has"
        | "time.clock"
        | "time.unix" => Free,
        "rynth.combat_take" | "rynth.combat_answer" => Needs(Act),
        "rynth.tell" => Needs(Talk),
        "automation.set" | "automation.take" | "automation.release" => Needs(Act),
        // No other plugin, client or computer; none of the game's own panels, keys or camera; no
        // incoming line hidden; and nothing of the meta runner's.
        "chat.hide"
        | "peers.send"
        | "services.offer"
        | "services.withdraw"
        | "services.reply"
        | "services.list"
        | "status.publish"
        | "status.read"
        | "status.read_all"
        | "status.subscribe"
        | "status.unsubscribe"
        | "retail_ui.set"
        | "retail_ui.reset"
        | "retail_ui.open"
        | "retail_ui.close"
        | "retail_ui.pages"
        | "bindings.of"
        | "bindings.check"
        | "files.publish_data"
        | "nav.show_journey"
        | "overlay.batch"
        | "world.light_floor"
        | "audio.play"
        | "ui.window"
        | "ui.hud"
        | "ui.get"
        | "ui.set"
        | "ui.close"
        | "ui.show"
        | "ui.drag"
        | "ui.toast"
        | "ui.camera"
        | "ui.status"
        | "automation.publish"
        | "automation.metas_cast"
        | "automation.metas_note"
        | "automation.metas_poll"
        | "automation.metas_publish"
        | "automation.metas_route"
        | "automation.metas_state"
        | "automation.metas_tell" => Refused,
        _ => return None,
    })
}

/// The class of an action (`act.request`), as [`operation`].
#[must_use]
pub fn action(name: &str) -> Option<Class> {
    Some(match name {
        "act.appraise"
        | "act.select"
        | "act.clear_selection"
        | "act.close_container"
        | "combat.stop"
        | "combat.cancel_attack"
        | "craft.recipes"
        | "nav.stop"
        | "nav.release"
        | "nav.plan"
        | "nav.path"
        | "nav.where"
        | "nav.rooms"
        | "vendor.close"
        | "trade.close"
        | "trade.decline"
        | "quests.refresh_flags" => Free,
        "act.use"
        | "act.use_on"
        | "character.raise_attribute"
        | "character.raise_skill"
        | "character.raise_vital"
        | "character.set_option"
        | "character.set_shortcut"
        | "character.train_skill"
        | "character.use_shortcut"
        | "combat.attack"
        | "combat.set_mode"
        | "items.inscribe"
        | "items.open_salvage"
        | "items.unwield"
        | "items.wield"
        | "magic.cast"
        | "nav.autorun"
        | "nav.face"
        | "nav.follow"
        | "nav.jump"
        | "nav.motion"
        | "nav.move_along"
        | "nav.move_to"
        | "nav.path_to"
        | "nav.sit"
        | "quests.abandon" => Needs(Act),
        // Within the character's own packs, or out of them.
        "items.move" | "items.split" | "items.merge" => ByContent,
        "act.confirm"
        | "items.drop"
        | "items.give"
        | "items.salvage"
        | "trade.accept"
        | "trade.add"
        | "trade.open"
        | "trade.reset"
        | "vendor.buy"
        | "vendor.fill_components"
        | "vendor.sell" => Needs(Items),
        // Any question the server puts, a swearing or a purchase among them.
        "social.answer" => ByContent,
        "social.fellowship_create"
        | "social.fellowship_dismiss"
        | "social.fellowship_leader"
        | "social.fellowship_openness"
        | "social.fellowship_quit"
        | "social.fellowship_recruit"
        | "social.friend_add"
        | "social.friend_remove" => Needs(Social),
        "session.select_character" | "session.logout" | "session.quit" => Needs(Logout),
        "bindings.capture" | "bindings.bind" | "bindings.unbind" | "files.import" | "net.fetch"
        | "services.call" => Refused,
        _ => return None,
    })
}

/// Server commands that only ask.
const SERVER_READS: [&str; 2] = ["myquests", "pop"];

/// The class of a line sent to the game, whose verb `table` reads as the client will.
#[must_use]
pub fn line(table: &CommandInterp, verb: Option<(&str, &str)>) -> Class {
    let Some((verb, args)) = verb else {
        return Needs(Talk);
    };
    match table.lookup(verb) {
        Some(e) => e.handler.map_or(Free, |h| command(h, args)),
        // What a server's own command does is not known here: one may move items or money.
        None if SERVER_READS.contains(&verb) => Free,
        None => Needs(Items),
    }
}

/// The class of one of the client's own commands.
fn command(handler: CommandHandler, args: &str) -> Class {
    use CommandHandler as H;
    let words = interp::find_all_words(args);
    let sub = words.first().map_or("", String::as_str);
    let sub_is = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(sub));
    match handler {
        H::Age
        | H::Birth
        | H::Clist
        | H::Day
        | H::Emotes
        | H::Endurance
        | H::Framerate
        | H::Help
        | H::Hslist
        | H::Index
        | H::Loc
        | H::Messagetypes
        | H::Moon
        | H::Version => Free,
        H::AllegianceBroadcast
        | H::ChannelShortcut
        | H::Emote
        | H::General
        | H::Guild
        | H::Lfg
        | H::Olthoi
        | H::Reply
        | H::Retell
        | H::Roleplay
        | H::Say
        | H::Society
        | H::Speaker
        | H::Tell
        | H::Trade => Needs(Talk),
        H::AllegianceHometown
        | H::Die
        | H::HouseRecall
        | H::Lifestone
        | H::Sepaku
        | H::MansionRecall
        | H::Marketplace
        | H::Pkarena
        | H::Pklarena
        | H::Pklite => Needs(Act),
        H::House if sub_is(&["recall", "re", "mansion_recall", "alleg_recall", "ma"]) => Needs(Act),
        H::Allegiance
        | H::Consent
        | H::Corpse
        | H::Friends
        | H::FriendsAdd
        | H::FriendsRemove
        | H::House
        | H::Motd
        | H::Permit
        | H::Squelch
        | H::Unsquelch => Needs(Social),
        H::Fillcomps => Needs(Items),
        // The player's own settings of the client.
        H::Afk
        | H::Chat
        | H::Clouds
        | H::Filter
        | H::Fog
        | H::Join
        | H::Leave
        | H::Lockui
        | H::Notell
        | H::Off
        | H::On
        | H::Render
        | H::Sense
        | H::Title
        | H::Tod
        | H::Travel
        | H::Unfilter
        | H::Waypoint
        | H::Weather => Needs(Act),
        H::Loadautoui
        | H::Loadfile
        | H::Loadui
        | H::Log
        | H::MinReport
        | H::PerfCapture
        | H::Report
        | H::Saveautoui
        | H::Saveui => Refused,
    }
}

/// The class of a bot's command word (`/vt`, `/ra`, `/mt`, `/ub`). [`Free`] still goes by the
/// automation's own rule of who may ask it.
#[must_use]
pub fn word(word: &Word) -> Class {
    match word {
        Word::MetaLine(line) => runner_line(line),
        Word::Window(line) if crate::botwords::window_word_acts(line) => Needs(Act),
        Word::Get(_)
        | Word::GetSetting(_)
        | Word::Noted(_)
        | Word::Window(_)
        | Word::Help
        | Word::RouteWay
        | Word::VendorOption(_, None)
        | Word::BuffsLeftOut => Free,
        Word::Vendor(_)
        | Word::VendorOption(..)
        | Word::AutoTrade(_)
        | Word::TradeShop(_)
        | Word::AutoConfirm(_)
        | Word::Profile(_) => Needs(Items),
        Word::Loot(LootWord::SalvageCarried(_)) => Needs(Items),
        Word::Loot(LootWord::Set(key, _) | LootWord::Now(key)) if loses_items(key) => Needs(Items),
        Word::Setting(key, _) if loses_items(key) => Needs(Items),
        _ => Needs(Act),
    }
}

/// Whether the setting or pass named `key` gives, sells or destroys the player's items.
fn loses_items(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["salvage", "salv", "sell", "vendor", "trade", "give", "drop"]
        .iter()
        .any(|w| key.contains(w))
}

/// Whether feature `f`, on, loses items: Auto-Sell sells what is carried and Auto-Loot salvages what
/// it takes. Switching it on needs the tick for items too.
#[must_use]
pub const fn feature_loses_items(f: BotFeature) -> bool {
    matches!(f, BotFeature::VendorTrip | BotFeature::Loot)
}

/// Whether `word` sets off such a feature or chooses what it goes by, and so needs that tick too.
#[must_use]
pub fn word_loses_items(word: &Word) -> bool {
    match word {
        Word::Set(f, on) => *on && feature_loses_items(*f),
        Word::LootLoad(_) | Word::Loot(LootWord::ChestRun(true)) => true,
        _ => false,
    }
}

/// The class of a VTank option set (`automation.set_option`).
#[must_use]
pub fn option(name: &str) -> Class {
    if loses_items(name) {
        Needs(Items)
    } else {
        Needs(Act)
    }
}

/// The class of a line the client's meta runner carries out (`/ub use ...`): a script's goes to it
/// only when this says so.
#[must_use]
pub fn runner_line(line: &str) -> Class {
    let mut words = line.trim_start_matches('/').split_whitespace();
    let verb = words.next().unwrap_or_default().to_ascii_lowercase();
    let first = words.next().unwrap_or_default().to_ascii_lowercase();
    match (verb.as_str(), first.as_str()) {
        ("mt", "exit" | "quit" | "logout" | "logoff") => Needs(Logout),
        (_, "echo" | "myquests" | "count" | "closestportal") => Free,
        (_, "fellow") => Needs(Social),
        // An expression, a line for later or a question's answer would carry anything past here.
        (_, "mexec" | "delay" | "prepclick") => Refused,
        (_, f) if f.starts_with("give") || f.starts_with("drop") => Needs(Items),
        (_, f)
            if ["use", "select", "cast", "loot", "jump", "sjump", "tapjump"]
                .iter()
                .any(|s| f.starts_with(s)) =>
        {
            Needs(Act)
        }
        (_, "combatstate" | "face" | "close" | "portal" | "portalp") => Needs(Act),
        _ => Refused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names in quotes at the start of a match arm in `text`.
    fn arms(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        for l in text.lines() {
            let l = l.trim();
            let l = l.strip_prefix("| ").unwrap_or(l);
            if !l.starts_with('"') {
                continue;
            }
            for name in l.split('"').skip(1).step_by(2) {
                if name.contains('.')
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c == b'.' || c == b'_')
                {
                    out.push(name.to_owned());
                }
            }
        }
        out
    }

    /// Every operation of the host, those it answers without a line in the schema too, and every
    /// action has a class.
    #[test]
    fn every_operation_and_action_has_a_class() {
        let mut names: Vec<String> = pyreal_plugin_api::schema::OPS
            .iter()
            .map(|o| o.name.to_owned())
            .collect();
        names.extend(arms(include_str!("../calls.rs")));
        names.extend(arms(include_str!("../actions.rs")));
        names.extend(arms(include_str!("../session.rs")));
        assert!(names.len() > 200, "{}", names.len());
        let without: Vec<&String> = names
            .iter()
            .filter(|n| operation(n).is_none() && action(n).is_none())
            .filter(|n| !pyreal_plugin_api::event::is_known(pyreal_plugin_api::Game::Dereth, n))
            .collect();
        assert_eq!(without, Vec::<&String>::new());
        assert_eq!(operation("thing.new"), None);
    }

    fn of(text: &str) -> Class {
        line(
            &CommandInterp::new(),
            pyreal_client_runtime::frame_hook::command_verb(text)
                .as_ref()
                .map(|(v, a)| (v.as_str(), *a)),
        )
    }

    #[test]
    fn a_line_goes_by_what_it_does() {
        for (text, class) in [
            ("hello", Needs(Talk)),
            ("/tell Someone, hi", Needs(Talk)),
            ("/f here", Needs(Talk)),
            ("/a here", Needs(Talk)),
            ("/ls", Needs(Act)),
            ("/house recall", Needs(Act)),
            ("/house storage add Someone", Needs(Social)),
            ("/house boot_all", Needs(Social)),
            ("/house open", Needs(Social)),
            ("/permit add Someone", Needs(Social)),
            ("/consent remove Someone", Needs(Social)),
            ("/allegiance boot Someone", Needs(Social)),
            ("/age", Free),
            ("/myquests", Free),
            ("/bank transfer 1000 Someone", Needs(Items)),
            ("/loadfile x", Refused),
            ("/saveautoui", Refused),
        ] {
            assert_eq!(of(text), class, "{text}");
        }
    }

    #[test]
    fn a_word_that_loses_items_needs_the_tick_for_it() {
        let read = |l: &str| {
            let words: Vec<String> = l.split_whitespace().map(str::to_owned).collect();
            word(&crate::botwords::read(&words[0], &words[1..]).expect(l))
        };
        for (l, class) in [
            ("ub usei Spirit on Essence", Needs(Act)),
            ("mt give Sword to Someone", Needs(Items)),
            ("ub givep Sword to Someone", Needs(Items)),
            ("mt drop Sword", Needs(Items)),
            ("mt logoff", Needs(Logout)),
            ("ub mexec actiontrygiveitem[1,2]", Refused),
            ("ub delay 1 /mt drop Sword", Refused),
            ("ub autosalvage force", Needs(Items)),
            ("vt start", Needs(Act)),
            ("vt opt get enablecombat", Free),
        ] {
            assert_eq!(read(l), class, "{l}");
        }
    }
}
