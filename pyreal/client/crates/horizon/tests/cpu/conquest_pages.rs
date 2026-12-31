//! Conquest's own pages, filled by the lines its source writes, with invented names.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use pyreal_client_contract::journal::QuestTimerView;
use pyreal_client_contract::view::CharacterInfo;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::appraisals::Appraisals;
use pyreal_horizon::ui::game::{ChatLine, Examined, GameState, NextSkillCredit};
use pyreal_horizon::ui::panels::servers::asks::{Asks, Want};
use pyreal_horizon::ui::panels::servers::bank::Act;
use pyreal_horizon::ui::panels::servers::conquest::augs::Showing;
use pyreal_horizon::ui::panels::servers::conquest::quests::Filter;
use pyreal_horizon::ui::panels::servers::conquest::{
    self, Conquest, AUGMENTATIONS, BANK, LEADERBOARDS, QUESTS,
};
use pyreal_horizon::ui::panels::servers::shell::{Card, View};
use pyreal_horizon::ui::panels::servers::{About, Heard, Page, Server, Tab};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::plates::Longer;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

use crate::Harness;

/// Conquest's module, shared with the test.
#[derive(Debug, Clone)]
struct Shared(Rc<RefCell<Conquest>>);

impl Server for Shared {
    fn about(&self) -> &'static About {
        &conquest::ABOUT
    }
    fn tabs(&self) -> &'static [Tab] {
        self.0.borrow().tabs()
    }
    fn wants(&self, page: Page) -> Vec<Want> {
        self.0.borrow().wants(page)
    }
    fn page(&mut self, tab: usize, v: &mut View<'_, '_, '_>, r: Rect) {
        self.0.borrow_mut().page(tab, v, r);
    }
    fn cards(&self, state: &GameState, asks: &Asks) -> Vec<Card> {
        self.0.borrow().cards(state, asks)
    }
    fn pressed(&mut self, which: u32, v: &mut View<'_, '_, '_>) {
        self.0.borrow_mut().pressed(which, v);
    }
    fn answered(&mut self, heard: Heard<'_>) -> bool {
        self.0.borrow_mut().answered(heard)
    }
    fn typed(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().typed(line, now, asks);
    }
    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().hear(line, now, asks);
    }
    fn longer(&self) -> Longer {
        self.0.borrow().longer()
    }
    fn under_cards(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        self.0.borrow_mut().under_cards(v, r);
    }
    fn leads_to(&self, details: &Examined) -> Option<(f64, f64)> {
        self.0.borrow().leads_to(details)
    }
    fn assesses(
        &mut self,
        state: &GameState,
        book: &mut Appraisals,
        shown: bool,
        now: f64,
    ) -> (Vec<ObjectId>, Option<ObjectId>) {
        self.0.borrow_mut().assesses(state, book, shown, now)
    }
    fn follow(&mut self, state: &GameState, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().follow(state, now, asks);
    }
}

const BANKED: &str = "[BANK] Your balances:
[BANK] Pyreals: 1,482,350,900
[BANK] Luminance: 148,220,450
[BANK] Event Tokens [Dragon Coins] (non-transferable): 29
[BANK] Conquest Coins (non-transferable): 6,271
[BANK] Soul Fragments (non-transferable): 340
[BANK] Legendary Keys: 12";

const AUGS: &str = "---------------------------
Advanced Augmentation Levels:
Creature: 25  (+25 creature enchantments)
Item: 5  (Impen +5 AL, Blood Drinker +2.5, Heart Seeker/Defender +5.00%)
Life: 8  (Armor +8 AL, Protection +2.40%, Rending +2.73%)
War: 12  (+6.00% war magic damage)
Void: 0  (+0.00% void magic damage)
Duration: 6  (+30% spell duration)
Specialization: 4  (spec credit cap 74)
Melee: 1  (+1 flat damage, +1.5% crit damage)
Missile: 0  (+0 flat damage, +0.0% crit damage)
Use /aug info for per-level effect details.";

const BONUSES: &str = "=== XP Bonuses ===
Quest Bonus: 12.40% (1,240 quests)
Enlightenment Bonus: 12.00% (Enlightenment 12)
PK Dungeon Bonus: 0.00%
Augmentation Bonus: 5.00% (kills only, 1 augs)
Equipment Bonus: 10.00%
Total Bonus (Kills): 42.75%
Total Bonus (Quest/Lum): 37.13%";

const PERKS: &str = "---------------------------
Enlightenment Augmentations:
Cleave: 0 (1 max)
Arrow Split: 0 (1 max)
Spell Chain: 1 (1 max)
Aetheria Surge: 0 (1 max)
Void Contagion: 0 (1 max)
Damage: 4 (4 max)
Damage Reduction: 2 (4 max)
Crit Damage: 3 (4 max)
Crit Damage Reduction: 0 (4 max)
Imbue: 1 (10 max)
Salvage: 0 (10 max)
Skill Credits: 0 (5 max)
Stamina Benediction: 0 (1 max)
Mana Benediction: 0 (1 max)
---------------------------";

const FELLOWSHIPS: &str = "[FSHIP]: Fellowships looking for members (tell any member 'xp' to join):
  - Night Shift (Leader: Tamsin Vale) [11/14] @ Tou-Tou v2
  - Bobo Runs (Leader: Brannoc Teague) [9/14] @ Abandoned Mines
  - Lum Farm, All Welcome (Leader: Isaura Fen) [13/14] @ Freebooter Keep Black Market v3
  - Casual (Leader: Unknown) [4/14]";

const LADDER: &str = "***** Top Ten 1v1 Players *****\n
  Rank #1 - Sable Wynn\n  Rank Points: 1,061\n  Total Matches: 31\n  Total Wins: 24
  Total Draws: 1\n  Total Losses: 6\n
  Rank #2 - Jorund Pike\n  Rank Points: 954\n  Total Matches: 32\n  Total Wins: 20
  Total Draws: 3\n  Total Losses: 9\n
  Rank #3 - Corvane Ashmere\n  Rank Points: 638\n  Total Matches: 26\n  Total Wins: 14
  Total Draws: 2\n  Total Losses: 10\n\n**********";

fn quest_bonus() -> String {
    let names = [
        "Tamsin Vale",
        "Orrick Dunmere",
        "Sable Wynn",
        "Hadrian Coyle",
        "Ysolde Marr",
        "Brannoc Teague",
        "Lirael Quist",
        "Jorund Pike",
        "Petra Oldcastle",
        "Ansel Rook",
        "Mirela Thorne",
        "Cuthbert Vane",
        "Isaura Fen",
        "Garrick Holm",
    ];
    let rows = names
        .iter()
        .zip(1..)
        .map(|(n, i)| format!("{i}: 5,{} - {n}", 690 - i * 8));
    let head = "Top 25 Players by Quest Bonus:".to_owned();
    let end = "...\n140: 1,240 - Corvane Ashmere (You)".to_owned();
    let lines: Vec<String> = std::iter::once(head).chain(rows).chain([end]).collect();
    lines.join("\n")
}

const CLOCK: f64 = 10_000.0;

/// Conquest's window, open in the world for an enlightened character of level 284.
pub(crate) struct Shown {
    pub h: Harness,
    pub state: GameState,
    pub c: Rc<RefCell<Conquest>>,
}

impl Shown {
    pub fn new(mut h: Harness) -> Self {
        let quest = |title: &str, name: &str, solves, wait: Option<f64>| QuestTimerView {
            name: name.into(),
            title: title.into(),
            solves,
            ready_at: wait.map(|w| CLOCK + w),
            ..QuestTimerView::default()
        };
        let mut info = CharacterInfo {
            enlightenment: Some(12),
            ..CharacterInfo::default()
        };
        // Every aura but the two that give skill credits, at full rank.
        for id in [333, 334, 335, 336, 338, 339, 340, 342, 343, 344] {
            info.aug_ints.insert(id, 6);
        }
        info.aug_ints.insert(365, 5);
        let mut state = GameState {
            in_world: true,
            connected: true,
            name: "Corvane Ashmere".into(),
            level: 284,
            xp_this: Some(1_640_178_229),
            xp_next: Some(3_905_186_307),
            next_skill_credit: NextSkillCredit::At {
                level: 285,
                credits: 1,
            },
            address: "conquest.example:9000".into(),
            wall: 1_798_160_400,
            clock: CLOCK,
            server_id: Some(conquest::ID.into()),
            character_info: Some(info),
            ..GameState::default()
        };
        state.journal.quests_known = true;
        state.journal.quests_read = Some(1_798_160_300);
        state.journal.quests = vec![
            quest("Darshmaul the Brutal", "darshmaulcompleted", 6, Some(-50.0)),
            quest("Forgotten One", "forgottenonekilled", 11, Some(-9.0)),
            quest("Ice Giants Kill Task", "icegiantskt", 9, Some(2_460.0)),
            quest("Uber Bobo", "uberbobocompleted", 7, Some(11_520.0)),
            quest("Tenebrous Subversion", "tenebrous", 2, Some(50_700.0)),
            quest("World Boss: Leafcull", "leafcullkilled", 2, Some(439_200.0)),
            quest("Thorsten's Tears", "thorstenstears", 3, Some(-1.0)),
            quest("pathwardencomplete", "pathwardencomplete", 1, None),
        ];
        h.frame(&state);
        let c = Rc::new(RefCell::new(Conquest::default()));
        h.ui.windows
            .server_window
            .fill(Box::new(Shared(Rc::clone(&c))));
        h.ui.windows.server_window.page = Page::Server;
        h.ui.windows.open(WindowId::Server, 0.0);
        h.frame(&state);
        Self { h, state, c }
    }

    /// The server says each line of `text` as a message, in one frame.
    pub fn says(&mut self, text: &str) {
        self.hears(text.lines());
    }

    fn hears<'a>(&mut self, lines: impl Iterator<Item = &'a str>) {
        self.state.new_chat = lines
            .map(|l| ChatLine {
                chat_type: 0,
                text: l.to_owned(),
                window: 0,
            })
            .collect();
        self.h.frame(&self.state);
        self.state.new_chat.clear();
    }

    /// Ten frames a second for `seconds`, each quiet ask answered as the server does; the commands
    /// asked.
    pub fn plays(&mut self, seconds: u32) -> Vec<String> {
        let mut sent = Vec::new();
        for _ in 0..seconds * 10 {
            let (h, state) = (&mut self.h, &self.state);
            let out = h.ui.frame(&mut h.list, h.screen, 0.1, state, &mut h.input);
            h.input.next_frame();
            sent.extend(self.answers(&out));
        }
        sent
    }

    fn answers(&mut self, out: &Outcome) -> Vec<String> {
        let sent = out.requests.iter().filter_map(|r| match r {
            UiRequest::ChatLine { text, .. } => Some(text.clone()),
            _ => None,
        });
        let sent: Vec<String> = sent.collect();
        for text in &sent {
            match text.as_str() {
                "/b" => self.says(BANKED),
                "/augs" => self.says(AUGS),
                "/enl augs" => self.says(PERKS),
                "/bonus" => self.says(BONUSES),
                "/top qb" => self.says(&quest_bonus()),
                "/arena rank 1v1" => self.hears(std::iter::once(LADDER)),
                "/fship list" => self.says(FELLOWSHIPS),
                "/myquests" => {
                    self.says("uberbobocompleted - 7 solves (1764000000)\"Uber Bobo\" -1 72000");
                }
                other => panic!("{other} has no answer here"),
            }
        }
        sent
    }

    pub fn turn(&mut self, page: Page) {
        let now = self.h.ui.time;
        self.h.ui.windows.server_window.show(page, now);
    }

    /// Clicks the middle of `r`; the commands asked for by it.
    pub fn click(&mut self, r: Rect) -> Vec<String> {
        self.h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.h.press();
        let pressed = self.h.frame(&self.state);
        self.h.release();
        let released = self.h.frame(&self.state);
        let mut sent = self.answers(&pressed);
        sent.extend(self.answers(&released));
        sent
    }
}

#[test]
fn each_page_asks_once_for_what_it_shows_and_nothing_goes_on_a_timer() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.turn(Page::Overview);
    // The quests were read at sign-in, under a minute ago.
    assert_eq!(s.plays(8), ["/b"]);
    s.turn(QUESTS);
    assert!(s.plays(4).is_empty());
    s.turn(AUGMENTATIONS);
    assert_eq!(s.plays(14), ["/augs", "/bonus", "/b"]);
    s.turn(BANK);
    assert_eq!(s.plays(6), ["/b"]);
    s.turn(LEADERBOARDS);
    assert_eq!(s.plays(8), ["/top qb"]);
    assert_eq!(s.c.borrow().boards.standing(0).map(|r| r.rank), Some(140));
    s.turn(LEADERBOARDS);
    assert!(s.plays(20).is_empty(), "a board rests its minute");
    s.turn(Page::Server);
    assert!(s.plays(90).is_empty());
}

#[test]
fn the_quests_page_shows_what_the_filter_and_the_search_take() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.turn(QUESTS);
    s.plays(1);
    let rows = |s: &Shown| s.c.borrow().quests.rows_drawn.clone();
    assert_eq!(rows(&s).len(), 8);
    assert_eq!(rows(&s)[3], "Ice Giants Kill Task | In 41m");
    assert_eq!(rows(&s)[7], "pathwardencomplete | Done");
    let button = |s: &Shown, f| {
        let c = s.c.borrow();
        let mut all = c.quests.filters_drawn.iter();
        all.find(|(x, _)| *x == f).expect("a filter").1
    };
    let ready = button(&s, Filter::Ready);
    s.click(ready);
    s.plays(1);
    assert_eq!(rows(&s).len(), 3);
    let all = button(&s, Filter::All);
    s.click(all);
    s.c.borrow_mut().quests.find = "bobo".into();
    s.plays(1);
    assert_eq!(rows(&s), ["Uber Bobo | In 3h 12m"]);
}

#[test]
fn the_enlightenment_view_asks_for_its_perks_when_it_is_chosen() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.turn(AUGMENTATIONS);
    s.plays(14);
    let at = s.c.borrow().augs.views_drawn[1];
    assert_eq!(at.0, Showing::Enlightenment);
    let mut sent = s.click(at.1);
    sent.extend(s.plays(10));
    assert_eq!(sent, ["/enl augs", "/b"]);
    assert_eq!(s.c.borrow().augs.perks.len(), 14);
    assert_eq!(s.c.borrow().augs.view, Showing::Enlightenment);
    let c = s.c.borrow();
    let needs = conquest::enlighten::needs(&s.state, &c.bank);
    let met: Vec<_> = needs.iter().map(|n| (n.what.as_str(), n.met)).collect();
    assert_eq!(met[0], ("Level 300", false));
    assert_eq!(met[1], ("1,300 banked Conquest Coins", true));
    assert_eq!(met[2], ("13,000,000 banked luminance", true));
    assert!(met.iter().any(|(w, m)| w.contains("aura") && *m));
    assert!(
        !met.iter().any(|(w, _)| w.contains("society")),
        "from the 31st"
    );
}

#[test]
fn the_duration_augmentations_reach_the_debuff_timers() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.turn(AUGMENTATIONS);
    s.plays(8);
    let longer = s.h.ui.hud.plates.longer;
    assert!((longer.added - 0.3).abs() < 1e-9 && longer.over_time);
    // Another server has no such rule.
    s.state.server_id = None;
    s.h.frame(&s.state);
    assert_eq!(s.h.ui.hud.plates.longer, Longer::default());
}

#[test]
fn the_social_window_asks_for_the_fellowships_as_it_opens() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.h.ui.windows.close(WindowId::Server);
    s.h.ui.windows.open(WindowId::Social, 0.0);
    assert_eq!(s.plays(6), ["/fship list"]);
}

#[test]
fn the_bank_s_buttons_wait_after_a_change_the_player_typed() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.turn(BANK);
    s.plays(6);
    let deposits = |s: &mut Shown| {
        let at = {
            let c = s.c.borrow();
            let found = c.bank.controls.iter().find(|c| c.0 == "Deposit Everything");
            found.expect("the button").1
        };
        s.h.move_to(at.x + at.w / 2.0, at.y + at.h / 2.0);
        s.h.press();
        let pressed = s.h.frame(&s.state);
        s.h.release();
        let released = s.h.frame(&s.state);
        [pressed, released]
            .iter()
            .flat_map(|o| o.chat.clone())
            .count()
    };
    let now = s.h.ui.time;
    s.h.ui.windows.server_window.typed("/b d p 5", now);
    assert_eq!(deposits(&mut s), 0, "the server would refuse it");
    s.plays(6);
    assert_eq!(deposits(&mut s), 1);
}

/// Each page, for a person to look at beside the mockup.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_conquest_s_pages_for_a_person_to_look_at() {
    let Some(dir) = crate::server_shots::folder() else {
        return;
    };
    let (h, art) = crate::server_shots::drawn();
    let mut s = Shown::new(h);
    let shot = |s: &mut Shown, art: &Arc<Art>, dir: &Path, id, name: &str| {
        s.plays(1);
        let r = crate::server_shots::window(&s.h, id);
        let file = dir.join(format!("conquest-{name}.png"));
        crate::ui_shots::write_part(&file, &s.h, art, Some(r));
    };
    let on = WindowId::Server;
    s.turn(BANK);
    shot(&mut s, &art, &dir, on, "bank-reading");
    s.plays(6);
    s.turn(LEADERBOARDS);
    s.plays(8);
    shot(&mut s, &art, &dir, on, "leaderboards");
    s.c.borrow_mut().boards.board = 8;
    s.turn(LEADERBOARDS);
    s.plays(8);
    shot(&mut s, &art, &dir, on, "arena");
    s.turn(AUGMENTATIONS);
    s.plays(14);
    shot(&mut s, &art, &dir, on, "augmentations");
    let at = s.c.borrow().augs.views_drawn[1].1;
    s.click(at);
    s.plays(10);
    shot(&mut s, &art, &dir, on, "enlightenment");
    s.turn(QUESTS);
    shot(&mut s, &art, &dir, on, "quests");
    s.turn(BANK);
    s.plays(180);
    s.says("[BANK] Luminance: 148,450,450");
    s.says(
        "Deposited 412,000 luminance\nWithdrew 25 Conquest Coins\nReceived 500,000 Pyreals from Maelis Thorne",
    );
    s.plays(6);
    {
        let mut c = s.c.borrow_mut();
        let b = &mut c.bank;
        (b.act, b.amount, b.to) = (Act::Send, "500,000".into(), "Maelis Thorne".into());
    }
    s.plays(1);
    let button = |s: &Shown| {
        let c = s.c.borrow();
        c.bank
            .controls
            .iter()
            .find(|c| c.0 == "Transfer")
            .map(|c| c.1)
    };
    let r = button(&s).expect("the form's button");
    s.click(r);
    shot(&mut s, &art, &dir, on, "bank");
    s.turn(Page::Overview);
    s.plays(6);
    shot(&mut s, &art, &dir, on, "overview");
    s.turn(Page::Server);
    shot(&mut s, &art, &dir, on, "server");
    s.h.ui.windows.close(WindowId::Server);
    s.h.ui.windows.open(WindowId::Social, 0.0);
    s.plays(6);
    shot(&mut s, &art, &dir, WindowId::Social, "finder");
}
