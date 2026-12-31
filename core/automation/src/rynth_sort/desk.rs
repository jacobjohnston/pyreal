//! One character's sorter with its window and its command: what each button and each `/rsort` does.

use super::command::{self, SortCommand, Verb};
use super::controller::{items, Event, Sorter};
use super::data::SortData;
use super::edits::{self, Edited, Entry, Session};
use super::jobs::{set_job, JobKind};
use super::layouts::LAYOUTS;
use super::packs::SortItem;
use super::plan::Scope;
use super::rules::SortRule;
use super::screen::ScreenAsk;
use super::selected::{self, Added, Selected};
use super::touch::Touch;

const NOT_IN_PACKS: &str = "That item isn't in your packs now.";

/// What a `/rsort` answers with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Open or close the window.
    Window,
    Done(String),
    Failed(String),
    /// It worked and was asked to say nothing.
    Quiet,
}

#[derive(Debug, Clone, Default)]
pub struct Desk {
    pub character: String,
    pub server: String,
    pub sorter: Sorter,
    pub session: Session,
    /// The Layouts sheet is open.
    pub layouts: bool,
}

impl Desk {
    #[must_use]
    pub fn new(server: &str, character: &str, data: SortData) -> Self {
        Self {
            character: character.to_owned(),
            server: server.to_owned(),
            sorter: Sorter::new(data),
            ..Self::default()
        }
    }

    fn save(&mut self) {
        self.sorter.events.push(Event::Save { backup: false });
    }

    fn say(&mut self, text: impl Into<String>) {
        self.session.say(text, false, self.sorter.now());
    }

    /// A rule change with its line and its Undo.
    fn edit(&mut self, change: impl FnOnce(&mut Vec<SortRule>, &super::packs::Packs) -> Edited) {
        let packs = self.sorter.packs.clone().unwrap_or_default();
        let now = self.sorter.now();
        let rules = &mut self.sorter.data.rules;
        if self.session.edit(rules, now, |r| change(r, &packs)) {
            self.save();
        }
    }

    fn item(&self, id: u32) -> Option<SortItem> {
        let packs = self.sorter.packs.as_ref()?;
        packs.find(id).map(|(_, i)| i.clone())
    }

    /// The item's name, or `or` while the client has none.
    fn name(&self, id: u32, or: &str) -> String {
        match self.item(id) {
            Some(i) if !i.name.is_empty() => i.name.to_string(),
            Some(_) => "the item".to_owned(),
            None => or.to_owned(),
        }
    }

    /// The selected item's name into side pack `pack`'s rules.
    fn add_selected(&mut self, pack: usize, selected: &Selected) -> Added {
        let mut added = None;
        self.edit(|rules, packs| {
            let a = selected::add(rules, packs, pack, selected);
            let done = Edited {
                changed: a.changed,
                text: a.text.clone(),
            };
            added = Some(a);
            done
        });
        added.unwrap_or(Added {
            changed: false,
            there: false,
            text: String::new(),
        })
    }

    /// Runs `/rsort words`.
    pub fn run(&mut self, words: &str, selected: &Selected) -> Reply {
        let c = SortCommand::parse(words);
        match c.verb {
            Verb::Window => Reply::Window,
            Verb::On | Verb::Off => {
                let on = c.verb == Verb::On;
                self.sorter.set_auto(on);
                if c.quiet {
                    Reply::Quiet
                } else {
                    Reply::Done(format!("Auto-sort {}", if on { "on" } else { "off" }))
                }
            }
            Verb::Sort(scope) => {
                self.sorter.start(scope);
                Reply::Done(command::started(scope).to_owned())
            }
            Verb::Unpack(pack) => {
                self.sorter.start(Scope::Unpack(pack));
                Reply::Done(command::unpacking(pack))
            }
            Verb::Back => {
                let count = self.sorter.put_back_count();
                let text = command::putting_back(count);
                if self.sorter.start(Scope::PutBack) {
                    Reply::Done(text)
                } else {
                    Reply::Failed(text)
                }
            }
            Verb::Add(None) => Reply::Failed(command::ADD_USAGE.to_owned()),
            Verb::Add(Some(pack)) => {
                let a = self.add_selected(pack, selected);
                if a.changed || a.there {
                    Reply::Done(a.text)
                } else {
                    Reply::Failed(a.text)
                }
            }
            Verb::Status => Reply::Done(self.status()),
            Verb::Help => Reply::Done(command::USAGE.to_owned()),
            Verb::Unknown(word) => Reply::Failed(command::unknown(&word)),
        }
    }

    fn status(&self) -> String {
        let s = &self.sorter;
        let packs = s.packs.clone().unwrap_or_default();
        let held = match s.planner.view.held.len() {
            0 => String::new(),
            n => format!(", {n} left alone (you used them)"),
        };
        format!(
            "{}: auto-sort {}, {}; {} rules, {} side packs, main pack {}/{}{held}; moved {}, failed {} this session.",
            self.character,
            if s.data.settings.auto { "on" } else { "off" },
            s.status,
            s.data.rules.len(),
            packs.sides.len(),
            packs.main.items.len(),
            packs.capacity(0),
            s.moved,
            s.failed,
        )
    }

    /// Does what the window asks.
    pub fn ask(&mut self, ask: ScreenAsk, selected: &Selected) {
        let now = self.sorter.now();
        match ask {
            ScreenAsk::Auto(on) => self.sorter.set_auto(on),
            ScreenAsk::Sort(scope) => {
                let count = self.sorter.put_back_count();
                if !self.sorter.start(scope) {
                    return;
                }
                match scope {
                    Scope::PutBack => self.say(format!(
                        "Putting back {}; Auto-sort is off so nothing moves again.",
                        items(count)
                    )),
                    Scope::Unpack(_) => {
                        self.say("Emptying the side packs; Auto-sort is off so nothing moves back.")
                    }
                    _ => {}
                }
            }
            ScreenAsk::SendKind {
                pack,
                class,
                overflow,
            } => self.edit(|r, p| {
                if overflow {
                    edits::overflow_kind(r, p, pack, class)
                } else {
                    edits::send_kind(r, p, pack, class)
                }
            }),
            ScreenAsk::SendName {
                pack,
                text,
                overflow,
            } => self.edit(|r, p| {
                if overflow {
                    edits::overflow_name(r, p, pack, &text)
                } else {
                    edits::send_name(r, p, pack, &text)
                }
            }),
            ScreenAsk::SendItem { pack, item } => match self.item(item) {
                Some(i) => self.edit(|r, p| edits::send_item(r, p, pack, &i)),
                None => self.say(NOT_IN_PACKS),
            },
            ScreenAsk::MoveOnce { pack, item } => self.move_once(pack, item),
            ScreenAsk::AddSelected(pack) => {
                self.add_selected(pack, selected);
            }
            ScreenAsk::SetJob { pack, kind, mule } => self.set_job(pack, kind, &mule),
            ScreenAsk::RemoveChip { rule, entry } => {
                self.edit(|r, p| edits::remove_entry(r, p, rule, &entry));
            }
            ScreenAsk::TurnOn(rule) => self.edit(|r, _| edits::turn_on(r, rule)),
            ScreenAsk::Hold(item) => {
                self.sorter.touch.hold(item, now, Touch::Chosen);
                self.say(format!(
                    "{} is left alone for {} min.",
                    self.name(item, "It"),
                    self.sorter.data.settings.hold_mins
                ));
            }
            ScreenAsk::Release { item, say } => {
                self.sorter.touch.release(item);
                if say {
                    self.say(format!(
                        "RynthSort may move {} again.",
                        self.name(item, "it")
                    ));
                }
            }
            ScreenAsk::UseLayout(name) => {
                if let Some(l) = LAYOUTS.iter().find(|l| l.name == name) {
                    self.edit(|r, p| edits::use_layout(r, p, l));
                }
            }
            ScreenAsk::Undo => {
                if self.session.undo(&mut self.sorter.data.rules, now) {
                    self.save();
                }
            }
            ScreenAsk::DismissToast => self.session.toast = None,
            ScreenAsk::WantLayouts(open) => self.layouts = open,
            ScreenAsk::Dragged(item) => self.sorter.touch.dragged(item, now),
            ScreenAsk::Dropped(item) => self.sorter.touch.dropped(item, now),
            setting => self.set(setting),
        }
    }

    fn set(&mut self, ask: ScreenAsk) {
        let sides: Vec<u32> = match &self.sorter.packs {
            Some(p) => p.sides.iter().map(|p| p.id).collect(),
            None => Vec::new(),
        };
        let s = &mut self.sorter.data.settings;
        let before = s.clone();
        match ask {
            ScreenAsk::SettleSecs(n) => s.settle_secs = n,
            ScreenAsk::HoldMins(n) => s.hold_mins = n,
            ScreenAsk::GapMs(n) => s.gap_ms = n,
            ScreenAsk::SortInCombat(on) => s.sort_in_combat = on,
            ScreenAsk::OrderInPacks(on) => s.order_in_packs = on,
            ScreenAsk::KindFirst(on) => s.kind_first = on,
            ScreenAsk::HandyFront(on) => s.handy_front = on,
            ScreenAsk::Handy {
                entry: Entry::Kind(c),
                add,
            } => {
                if add {
                    s.handy.add_class(c);
                } else {
                    s.handy.classes.retain(|x| *x != c);
                }
            }
            ScreenAsk::Handy {
                entry: Entry::Name(n),
                add,
            } => {
                if add {
                    s.handy.add_name(&n);
                } else {
                    s.handy.names.retain(|x| *x != n);
                }
            }
            ScreenAsk::Fold { pack: 0, folded } => s.main_collapsed = folded,
            ScreenAsk::Fold { pack, folded } => {
                s.set_collapsed(pack, folded);
            }
            ScreenAsk::FoldAll(folded) => {
                for id in sides {
                    s.set_collapsed(id, folded);
                }
            }
            _ => return,
        }
        s.clamp();
        if *s != before {
            self.save();
        }
    }

    fn move_once(&mut self, pack: usize, item: u32) {
        let (Some(packs), Some(it)) = (self.sorter.packs.clone(), self.item(item)) else {
            self.say(NOT_IN_PACKS);
            return;
        };
        let dest = packs.pack(pack).map_or(0, |p| p.id);
        if !self.sorter.start_send(item, dest) {
            self.say("That pack isn't carried now.");
            return;
        }
        let to = match pack {
            0 => "the main pack".to_owned(),
            n => packs.label(n),
        };
        let name = if it.name.is_empty() {
            "The item"
        } else {
            &it.name
        };
        self.say(match self.sorter.data.settings.hold_mins {
            0 => format!(
                "{name} goes to {to} now. Leaving items alone is off, so a sort may move it back."
            ),
            mins => format!("{name} goes to {to} now and is left alone for {mins} min."),
        });
    }

    fn set_job(&mut self, pack: usize, kind: Option<JobKind>, mule: &str) {
        let Some(packs) = self.sorter.packs.clone() else {
            return;
        };
        if !set_job(&mut self.sorter.data.jobs, &packs, pack, kind, mule) {
            self.say("Nothing changed.");
            return;
        }
        self.save();
        let at = packs.label(pack);
        let mule = match mule.trim() {
            "" => "a mule",
            name => name,
        };
        self.say(match kind {
            Some(JobKind::Salvage) => format!(
                "{at} now takes what RynthAi's loot profile marks Salvage. Nothing has moved yet."
            ),
            Some(JobKind::Sell) => format!(
                "{at} now takes what RynthAi's AutoVendor would sell. Nothing has moved yet."
            ),
            Some(JobKind::Mule) => format!(
                "{at} now holds what RynthAi's AutoTrade would give {mule}. Nothing has moved yet."
            ),
            None => format!("{at} has no job now: only its rules."),
        });
    }
}
