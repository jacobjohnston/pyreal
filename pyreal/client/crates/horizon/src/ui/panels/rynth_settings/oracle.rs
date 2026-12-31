//! RynthOracle's rows: its own settings, kept in its file for the PC, the buttons beside them, and
//! the lines that say how things stand.

use pyreal_rynth_oracle::command::COMMANDS;
use pyreal_rynth_oracle::{ai, feed, time};

use super::Val;
use crate::ui::game::GameState;
use crate::ui::panels::rynth_oracle::state::Oracle;

/// Which of RynthOracle's settings a row sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OracleField {
    DailyList,
    HideReplies,
    AlertTimers,
    AlertAll,
    VoidWindow,
    WikiOn,
    WikiDaily,
    HideDone,
    AiOn,
    AiUrl,
    AiModel,
    /// The API key, in the computer's secret store: never read back into the row.
    AiKey,
}

impl OracleField {
    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::DailyList => "RynthOracle: the quest list's daily check",
            Self::HideReplies => "RynthOracle: its replies in chat",
            Self::AlertTimers => "RynthOracle: the timers' lines in chat",
            Self::AlertAll => "RynthOracle: which quests those lines are for",
            Self::VoidWindow => "RynthOracle: the Void window at login",
            Self::WikiOn => "RynthOracle: the wiki feed",
            Self::WikiDaily => "RynthOracle: the wiki feed's daily read",
            Self::HideDone => "RynthOracle: the Guide tab's Hide done",
            Self::AiOn => "RynthOracle: AI answers",
            Self::AiUrl => "RynthOracle: the AI provider's address",
            Self::AiModel => "RynthOracle: the AI provider's model",
            Self::AiKey => "RynthOracle: the API key, in the computer's secret store",
        }
    }

    pub(super) fn read(self, o: &Oracle) -> Val {
        let s = &o.settings;
        Val::Bool(match self {
            Self::DailyList => s.check_list_daily,
            Self::HideReplies => s.hide_replies,
            Self::AlertTimers => s.alert_timers,
            Self::AlertAll => s.alert_all,
            Self::VoidWindow => s.auto_void_window,
            Self::WikiOn => s.wiki_on,
            Self::WikiDaily => s.wiki_daily,
            Self::HideDone => s.guide_hide_done,
            Self::AiOn => s.ai_on,
            Self::AiUrl => return Val::Text(s.ai_url.clone()),
            Self::AiModel => return Val::Text(s.ai_model.clone()),
            Self::AiKey => return Val::Text(String::new()),
        })
    }

    pub(super) fn write(self, o: &mut Oracle, val: &Val) {
        let on = matches!(val, Val::Bool(true));
        let text = match val {
            Val::Text(t) => t.trim(),
            _ => "",
        };
        let s = &mut o.settings;
        match self {
            Self::DailyList => s.check_list_daily = on,
            Self::HideReplies => s.hide_replies = on,
            Self::AlertTimers => s.alert_timers = on,
            Self::AlertAll => s.alert_all = on,
            Self::VoidWindow => s.auto_void_window = on,
            Self::WikiDaily => s.wiki_daily = on,
            Self::HideDone => s.guide_hide_done = on,
            Self::AiUrl => text.clone_into(&mut s.ai_url),
            Self::AiModel => text.clone_into(&mut s.ai_model),
            // These save what they change themselves.
            Self::WikiOn => {
                o.set_wiki(on);
                return;
            }
            Self::AiOn => {
                o.set_ai(on);
                return;
            }
            Self::AiKey => {
                if !text.is_empty() {
                    o.keep_key(text);
                }
                return;
            }
        }
        o.save();
    }
}

/// What a button of RynthOracle's does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OraclePress {
    CheckList,
    BundledList,
    /// The quest list and the server's quest pack read from their files again.
    ReadFiles,
    ReadWiki,
    ClearKey,
}

impl OraclePress {
    pub(super) const fn says(self) -> &'static str {
        match self {
            Self::CheckList => "checks GitHub for a newer quest list",
            Self::BundledList => "removes the downloaded quest list",
            Self::ReadFiles => "reads RynthOracle's quest files again",
            Self::ReadWiki => "reads the wiki pages edited since the last read",
            Self::ClearKey => "removes the saved API key",
        }
    }

    /// Why it can't be pressed now.
    pub(super) fn held(self, o: &Oracle) -> Option<&'static str> {
        match self {
            Self::CheckList if o.list_checking => Some("RynthOracle is checking now."),
            Self::BundledList if !o.catalog.downloaded => Some("The bundled list is in use."),
            Self::ReadWiki if !o.settings.wiki_on => Some("Turn the wiki feed on first."),
            Self::ReadWiki if o.wiki_running => Some("RynthOracle is reading the wiki now."),
            Self::ClearKey if o.key.is_none() => Some("No API key is saved."),
            _ => None,
        }
    }

    pub(super) fn run(self, o: &mut Oracle) {
        match self {
            Self::CheckList => o.check_list(),
            Self::BundledList => o.use_bundled_list(),
            Self::ReadFiles => o.load_catalog(),
            Self::ReadWiki => {
                o.read_wiki();
            }
            Self::ClearKey => o.keep_key(""),
        }
    }
}

/// What the live line `id` says now; a new line starts a paragraph.
pub(super) fn line(o: &Oracle, state: &GameState, id: &str) -> String {
    match id {
        "quests/quest-list/status" => quest_list(o),
        "quests/this-server/quest-pack" => quest_pack(o, state),
        "guide/ac-community-wiki/status" => wiki(o),
        "ask/ai-answers/what-is-sent" => what_is_sent(o),
        "ask/ai-answers/key-status" => {
            let says = if o.key.is_some() {
                "Your API key is saved in this computer's secret store."
            } else {
                "No API key is saved."
            };
            format!("{says}\n{}", o.key_message)
        }
        "about/rynthoracle/credits" => "Based on Oracle of Dereth by Advis Eveldan. Thank you!\n\
            github.com/advis61/OracleOfDereth (MIT license). The quest, augmentation, society, \
            title and marker lists are Advis's. RynthOracle is part of RynthSuite."
            .into(),
        "about/commands/list" => COMMANDS
            .iter()
            .map(|(command, says)| format!("{command}: {says}."))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn quest_list(o: &Oracle) -> String {
    let c = &o.catalog;
    let from = if c.downloaded {
        "the downloaded list"
    } else {
        "the bundled list"
    };
    let mut says = format!("{} retail quests from {from}.", c.retail_count);
    if o.list_checking {
        says.push_str("\nChecking for a newer list...");
    } else if let Some(at) = o.settings.last_list_check {
        let at = time::date_time(at, o.offset);
        says.push_str(&format!("\nLast checked {at}. {}", o.list_message));
    } else {
        says.push_str(&format!("\n{}", o.list_message));
    }
    says
}

fn quest_pack(o: &Oracle, state: &GameState) -> String {
    let world = state.world.as_deref().unwrap_or("No server");
    let c = &o.catalog;
    let mut says = match &c.pack {
        Some((name, from)) => {
            let count = c.server_count;
            format!("{world}: its quest pack is on ({count} {name} quests, {from}).")
        }
        None => format!("{world}: no quest pack, so retail quests only."),
    };
    if let Some((name, _)) = c.pack.as_ref().filter(|_| c.hidden_count > 0) {
        says.push_str(&format!(
            "\n{} retail quests are hidden: {name}'s /myquests can't show their flags.",
            c.hidden_count
        ));
    }
    if let Some(f) = &o.files {
        says.push_str(&format!(
            "\nA file of your own at {} takes the place of a server's quest pack.",
            f.pack("<server id>").display()
        ));
    }
    says
}

fn wiki(o: &Oracle) -> String {
    if o.settings.wiki_on {
        let lead = if o.wiki_running { "Reading: " } else { "" };
        return format!("{lead}{}", o.wiki_status);
    }
    format!(
        "The feed is off, and nothing is fetched. When on, RynthOracle reads {} The copy is saved on this computer.",
        feed::WHAT_IT_READS
    )
}

fn what_is_sent(o: &Oracle) -> String {
    let host = ai::host_of(&o.settings.ai_url);
    if host.is_empty() {
        return "That base URL isn't usable. It needs https://, or http:// to this computer."
            .into();
    }
    format!("AI answers send your question and the notes found for it to {host}. Nothing else is sent, and while they are off nothing leaves this computer.")
}
