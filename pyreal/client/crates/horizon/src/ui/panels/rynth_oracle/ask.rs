//! The Ask tab: a question looked up in RynthOracle's own notes and, once the player turns it on,
//! put to an AI provider of theirs with the notes found.

use std::thread::JoinHandle;

use pyreal_rynth_oracle::ai;
use pyreal_rynth_oracle::ask::{corpus, Hit, Index, Opens};
use pyreal_rynth_oracle::command::GuideList;
use pyreal_rynthai_panel::flat::Entry;
use pyreal_rynthai_panel::theme::fixed;

use super::page::Page;
use super::state::{Oracle, WebAsk};
use super::QUESTION;
use crate::ui::panels::translate::KeyAsk;

/// The AI's part of an answer.
#[derive(Debug, Default)]
enum Reply {
    #[default]
    None,
    Waiting(u64),
    Said(String),
    Failed(String),
}

/// The notes a revision of the quest list and of the guide make.
type Notes = (u32, u32);

/// The tab's own state.
#[derive(Debug, Default)]
pub struct AskPage {
    typed: String,
    asked: String,
    hits: Vec<Hit>,
    index: Option<(Notes, Index)>,
    build: Option<(Notes, JoinHandle<Index>)>,
    /// The question waits for the notes.
    pending: bool,
    reply: Reply,
    questions: u64,
}

impl AskPage {
    /// The notes are made again.
    pub fn rebuild(&mut self) {
        self.index = None;
        self.build = None;
        self.pending = true;
    }

    /// The provider's answer; one to an earlier question is dropped.
    pub fn answered(&mut self, id: u64, result: Result<(u16, String), String>) {
        if !matches!(self.reply, Reply::Waiting(x) if x == id) {
            return;
        }
        let parsed = result.and_then(|(status, text)| ai::parse_reply(status, &text));
        self.reply = match parsed {
            Ok(says) => Reply::Said(says),
            Err(why) => Reply::Failed(why),
        };
    }

    /// Whether the provider's answer is still to come.
    pub const fn waits(&self) -> bool {
        matches!(self.reply, Reply::Waiting(_))
    }
}

impl Oracle {
    /// Makes the notes on a thread of their own when what they are of changed, and answers a
    /// question that waited for them. Nothing is made before the first question.
    pub(super) fn ask_tick(&mut self) {
        if self.ask_page.index.is_none() && !self.ask_page.pending {
            return;
        }
        let of = (self.catalog.revision, self.guide_revision);
        let p = &mut self.ask_page;
        if p.build.as_ref().is_some_and(|(_, b)| b.is_finished()) {
            if let Some((of, b)) = p.build.take() {
                p.index = b.join().ok().map(|i| (of, i)).or(p.index.take());
            }
        }
        let fresh = p.index.as_ref().is_some_and(|(at, _)| *at == of);
        if fresh {
            if std::mem::take(&mut p.pending) {
                self.look_up();
            }
        } else if p.build.is_none() {
            let notes = corpus(&self.catalog, &self.guide);
            p.build = Some((of, std::thread::spawn(move || Index::new(notes))));
        }
    }

    pub fn ask(&mut self, question: &str) {
        let p = &mut self.ask_page;
        p.asked = question.trim().into();
        p.hits.clear();
        p.reply = Reply::None;
        p.pending = !p.asked.is_empty();
        self.ask_tick();
    }

    fn look_up(&mut self) {
        let p = &mut self.ask_page;
        let Some((_, index)) = p.index.as_ref().filter(|_| !p.asked.is_empty()) else {
            return;
        };
        p.hits = index.search(&p.asked);
        let s = &self.settings;
        if !s.ai_on || p.hits.is_empty() {
            return;
        }
        let Some(url) = ai::endpoint(&s.ai_url) else {
            p.reply = Reply::Failed("The base URL isn't usable.".into());
            return;
        };
        let Some(key) = self.key.clone() else {
            p.reply = Reply::Failed(
                "Save your API key first, on the Ask page of RynthSuite Settings.".into(),
            );
            return;
        };
        p.questions += 1;
        p.reply = Reply::Waiting(p.questions);
        self.outbox.push(WebAsk::Ai {
            id: p.questions,
            url,
            key,
            body: ai::body(&s.ai_model, &p.asked, &p.hits),
        });
    }

    fn open_note(&mut self, h: &Hit) {
        match &h.note.opens {
            Opens::Quest(flag) => {
                let flag = flag.clone();
                self.show_quest(&flag, &h.note.title);
            }
            Opens::Guide(title) => {
                self.show_guide(GuideList::All, Some(format!("w:{title}")));
            }
            Opens::Contract(title) => {
                self.show_guide(GuideList::Contracts, Some(format!("c:{title}")));
            }
        }
    }

    /// AI answers turned on or off; off drops the answer shown or waited for.
    pub fn set_ai(&mut self, on: bool) {
        self.settings.ai_on = on;
        self.save();
        if !on {
            self.ask_page.reply = Reply::None;
        }
    }

    /// Keeps the player's key in the secret store; an empty one removes it.
    pub fn keep_key(&mut self, key: &str) {
        self.key_message.clear();
        self.key_waits = true;
        self.outbox
            .push(WebAsk::Key(KeyAsk::Keep(key.trim().into())));
        if key.is_empty() {
            self.key = None;
            self.ask_page.reply = Reply::None;
        }
    }
}

impl Page<'_, '_, '_, '_> {
    pub fn ask(&mut self) {
        self.o.want_key();
        self.o.ask_tick();
        let t = self.t();
        let mut typed = std::mem::take(&mut self.o.ask_page.typed);
        let kind = Entry {
            max: 300,
            ..Entry::filter("A question about a quest")
        };
        let entered = self.entry("question", QUESTION, 360.0, &mut typed, kind, "Ask who starts a quest, where, what it gives or how often it repeats. Press Enter or Ask.");
        if self.key("ask", "Ask", "") || entered {
            self.o.ask(&typed);
        }
        self.o.ask_page.typed = typed;
        self.end_row();
        let from = if self.o.guide.is_empty() {
            "the quest list"
        } else {
            "the quest list and the quest guide"
        };
        let count = self.o.ask_page.index.as_ref().map(|(_, i)| i.len());
        let says = match count {
            Some(n) => {
                format!("Searches RynthOracle's own notes on this computer: {n} ({from}).")
            }
            None => format!("Searches RynthOracle's own notes on this computer ({from})."),
        };
        self.para(t.dim, &says);
        if self.o.settings.ai_on {
            let host = ai::host_of(&self.o.settings.ai_url);
            let to = if host.is_empty() {
                "the provider"
            } else {
                &host
            };
            self.para(
                fixed::GOLD,
                &format!("AI answers on: each question and its notes are sent to {to}."),
            );
        } else {
            self.para(
                t.dim,
                "AI answers are off. The gear above opens their settings.",
            );
        }
        self.answers();
    }

    fn answers(&mut self) {
        let t = self.t();
        if self.o.ask_page.asked.is_empty() {
            return;
        }
        self.gap(6.0);
        if self.o.ask_page.pending {
            self.line(t.dim, "Reading the notes...");
            return;
        }
        let reply = std::mem::take(&mut self.o.ask_page.reply);
        let mut cancel = false;
        match &reply {
            Reply::None => {}
            Reply::Waiting(_) => {
                self.say(fixed::GOLD, "Asking the AI...");
                cancel = self.key("ask cancel", "Cancel", "");
                self.end_row();
            }
            Reply::Said(says) => {
                self.line(
                    fixed::GOLD,
                    "AI answer (from the notes below; check it in game):",
                );
                for l in says.lines() {
                    self.para(t.text, l);
                }
                self.gap(6.0);
            }
            Reply::Failed(why) => self.para(fixed::HP_TEXT, why),
        }
        self.o.ask_page.reply = if cancel { Reply::None } else { reply };
        let hits = std::mem::take(&mut self.o.ask_page.hits);
        if hits.is_empty() {
            self.para(t.text, "Nothing in RynthOracle's notes matches that. Try a quest's name, an NPC, an item or a place.");
        }
        let mut open = None;
        for (i, h) in hits.iter().enumerate() {
            let tab = if matches!(h.note.opens, Opens::Quest(_)) {
                "Quests"
            } else {
                "Guide"
            };
            if self.key(
                &format!("answer {i}"),
                &h.note.title,
                &format!("Opens it in the {tab} tab."),
            ) {
                open = Some(i);
            }
            self.say(t.dim, &h.note.section);
            self.end_row();
            if !h.snippet.is_empty() {
                self.para(t.text, &h.snippet);
            }
            self.gap(4.0);
        }
        if let Some(h) = open.and_then(|i| hits.get(i)) {
            self.o.open_note(h);
        }
        self.o.ask_page.hits = hits;
    }
}
