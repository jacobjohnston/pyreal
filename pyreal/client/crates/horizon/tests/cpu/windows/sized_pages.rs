//! The pages of the windows the player sizes, filled as a busy character's are: at each window's
//! own size, its least, its widest and tall, their controls stay inside the window and off each
//! other.

use std::sync::Arc;

use pyreal_client_contract::journal::JournalPage;
use pyreal_client_contract::view::{
    AllegianceEntry, AllegianceRoster, ContractEntry, FriendEntry, SpellExamineView, SquelchEntry,
    TradeRow, TradeView,
};
use pyreal_client_model::cmd::admin::{Examinee, ItemFacts};
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::pieces::Pieces;
use pyreal_horizon::ui::death_recap::{CorpseState, Loss, Recap};
use pyreal_horizon::ui::game::{ExaminePane, Examined, GameState, Relation, Spell, Target};
use pyreal_horizon::ui::monsters::{LastCorpse, Loot, Monster, Place};
use pyreal_horizon::ui::panels::bug_report::{SentRow, Status};
use pyreal_horizon::ui::panels::info::Ask;
use pyreal_horizon::ui::panels::shop::{PlayerShopStage, PlayerShopView};
use pyreal_horizon::ui::panels::{sizes, JournalTab, WindowId};
use pyreal_horizon::ui::HorizonUi;
use pyreal_primitives::ObjectId;
use pyreal_ui_kit::nav::Kind;

use crate::Harness;

/// The largest screen they are looked at on.
const SCREEN: (f32, f32) = (2880.0, 1620.0);

const LONG: &str = "Incantation of Two Handed Combat Mastery Other";

/// A page of window `id`: what fills it, and how it is turned to.
pub(crate) struct Page {
    pub name: &'static str,
    pub id: WindowId,
    pub state: GameState,
    turn: Turn,
}

/// How a page is turned to once its window is open.
enum Turn {
    /// As many tabs along.
    Tabs(i32),
    Journal(JournalTab),
    With(fn(&mut Harness)),
    /// The row at this place in the window pressed.
    Row(f32, f32),
}

fn named(names: &[&str], n: usize) -> String {
    let name = names[n % names.len()];
    if n < names.len() {
        name.into()
    } else {
        format!("{name} {}", n / names.len() + 1)
    }
}

const NAMES: [&str; 6] = [
    "Aldren",
    "Seraphine of the Silver Lake",
    "Brannoc",
    "Isolde",
    "Fendor of Underground City",
    "Wynna",
];

fn caster() -> GameState {
    let mut state = super::components::many_rows();
    state.components[0].rows[2].name = "Scarab with a Name as Long as Any in the Game".into();
    state.world_services.era_ui.spell_level_eight = true;
    state.spells = (0..40)
        .map(|i| Spell {
            charge: None,
            id: 4000 + i,
            name: if i % 5 == 0 {
                LONG.into()
            } else {
                format!("Flame Bolt {i}")
            },
            school: 1,
            level: 1 + i % 8,
            ac_icon: 0,
            icon_power: 0,
            bitfield: 0,
            topic: None,
        })
        .collect();
    state.spell_tabs = vec![vec![4001, 4002]];
    state.spell_detail = Some((
        4016,
        SpellExamineView {
            name: LONG.into(),
            description: "Increases the target's Two Handed Combat skill by 45 points. \
                          Additional spells can be found in the schools of magic. The scholars \
                          of the Arcanum keep its words in the tower at Candeth Keep."
                .into(),
            school: 1,
            ..SpellExamineView::default()
        },
    ));
    state
}

fn researcher() -> GameState {
    GameState {
        spell_detail: None,
        ..super::research::in_world()
    }
}

fn journal() -> GameState {
    let mut state = super::quest_timers::like_the_report();
    state.contracts = (0..14)
        .map(|n| ContractEntry {
            contract_id: n,
            name: if n % 3 == 0 {
                "Glenden Wood Invasion, the Shadows of Bitter Winter (Low)".into()
            } else {
                format!("Hunting Aun Ralirea {n}")
            },
            status: "Available in 14h 2m".into(),
            description: "The Shadow Lugians have taken the hill east of Holtburg. Drive them \
                          off and bring word to the Sentry who sent you. He waits at the gate by \
                          day and in the tavern by night, and pays in trade notes for each \
                          banner you carry back from the hill, up to five of them a day. Should the \
                          hill be quiet, look for their camp by the river to the north, where \
                          the chieftain keeps the banners they have taken from the town."
                .into(),
            contact: "Holtburg Sentry".into(),
            contact_location: Some("42.2N, 33.6E".into()),
            contact_at: Some((42.2, 33.6)),
            area_location: Some("41.4N, 35.0E".into()),
            area_at: Some((41.4, 35.0)),
            timed: "1h 12m".into(),
            ..ContractEntry::default()
        })
        .collect();
    let page = |n: u32| JournalPage {
        label: "Quest, Al-Arqas".into(),
        title: "Gharu'ndim relics for the Archmage of the Mite Maze".into(),
        notes: "Bring the three relics to Ayn Tayan in Al-Arqas.\nAsk the Archmage.".into(),
        page_number: n,
        location_set: true,
        ns: -31.4,
        ew: 13.2,
        hours: 20,
        timer_running: true,
        timer_stamp: 20_000.0,
        ..JournalPage::default()
    };
    state.journal.pages = (1..20).map(page).collect();
    state.journal.draft = page(2);
    state.journal.current_page = 2;
    state.journal.loaded = true;
    state.in_world = true;
    state.name = "Tester".into();
    state
}

fn allegiance() -> GameState {
    let member = |id: u32, name: String| AllegianceEntry {
        id: ObjectId(id),
        full_name: name.clone(),
        name,
        logged_in: id % 3 == 1,
        rank: 5,
        cp_tithed: 48_210_334,
        level: 274,
        heritage: "Gharu'ndim".into(),
        gender: 1,
        loyalty: 180,
        leadership: 160,
        sworn_seconds: 90 * 86_400,
        ..AllegianceEntry::default()
    };
    GameState {
        name: "Hiroshi the Cruel".into(),
        player_id: Some(ObjectId(2)),
        roster: AllegianceRoster {
            allegiance_name: "The Silver Lake Company".into(),
            total_members: 501,
            total_vassals: 115,
            own_cp_tithed: 48_210_334,
            subject: Some(member(2, "Hiroshi the Cruel".into())),
            player_rank_quality: 8,
            monarch: Some(member(1, "+Borin".into())),
            patron: Some(member(1, "+Borin".into())),
            vassals: (0..11)
                .map(|n| member(10 + n, named(&NAMES, n as usize)))
                .collect(),
            ..AllegianceRoster::default()
        },
        ..super::common::in_world()
    }
}

fn trade() -> GameState {
    let row = |n: u32| TradeRow {
        item: ObjectId(0x8000_0100 + n),
        name: if n.is_multiple_of(4) {
            "Greater Olthoi Celdon Breastplate of the Deep".into()
        } else {
            "Silver Sword".into()
        },
        icon: None,
        count: 1 + n % 3,
    };
    GameState {
        trade: Some(TradeView {
            open: true,
            partner_name: "Seraphine of the Silver Lake".into(),
            self_rows: (0..14).map(row).collect(),
            partner_rows: (20..34).map(row).collect(),
            accepted: true,
            acceptance_darkened: true,
            ..TradeView::default()
        }),
        ..super::common::in_world()
    }
}

fn examined(pane: ExaminePane, examinee: Examinee, admin: bool) -> GameState {
    let rows = |labels: &[&str]| -> Vec<(String, String, u8)> {
        labels
            .iter()
            .map(|l| ((*l).to_owned(), "250/250".to_owned(), 0))
            .collect()
    };
    let item = pane == ExaminePane::Item;
    let text = "Value: 5,000\nBurden: 50\n\nSpells: Frost Bolt VI, Blood Drinker VI, Hermetic \
                Link VI\n\nMana: 800 / 800.\n\nA wand of pale ice, said to have been cut from \
                the glacier above Silyun by the first of its keepers.";
    let id = ObjectId(0x8000_0042);
    GameState {
        is_admin: admin,
        target: Some(Target {
            id,
            name: "Frost Wand".into(),
            label: String::new(),
            relation: Relation::Hostile,
            health: None,
            level: None,
            icon: None,
            look: None,
            loot: None,
        }),
        examined: Some(Examined {
            id,
            pane,
            title: "Frost Wand of the Silver Lake".into(),
            runs: if item {
                vec![(text.into(), false, 0)]
            } else {
                Vec::new()
            },
            level: "180".into(),
            kind: (!item).then(|| "Fire Elemental".into()),
            rows: if item {
                Vec::new()
            } else {
                rows(&[
                    "Strength",
                    "Endurance",
                    "Coordination",
                    "Quickness",
                    "Focus",
                    "Self",
                    "Health",
                    "Stamina",
                    "Mana",
                ])
            },
            inscription: item.then(|| ("Kept for the winter.".into(), "Aldren".into())),
            inscription_editable: item,
            examinee,
            ..Examined::default()
        }),
        ..super::common::in_world()
    }
}

fn deaths(h: &mut Harness) {
    let killers = ["Olthoi Soldier", "Tusker Guard", "Mosswart Elder"];
    for n in 1..14_u32 {
        let killer = killers[n as usize % 3];
        let recap = Recap {
            number: u64::from(n),
            wall: 1_763_380_800 - u64::from(14 - n) * 86_400,
            named: Some(killer.into()),
            line: Some(format!("{killer} cleaves you in twain!")),
            health: (0_u8..61).map(|i| 1.0 - f32::from(i) / 60.0).collect(),
            loss: Some(Loss {
                items: vec!["312 Pyreals".into(), "Iron Kite Shield".into()],
                ..Loss::default()
            }),
            corpse: Some(CorpseState::Opened),
            ..Recap::default()
        };
        if let Some(before) = h.ui.windows.death_recap.last.replace(recap) {
            h.ui.windows.death_recap.earlier.push_front(before);
        }
    }
    h.ui.windows.show_journal_tab(JournalTab::Deaths);
}

fn sense(h: &mut Harness) {
    for name in ["Olthoi Soldier", "Gold Golem", "Portal to", "Doomshark"] {
        h.ui.windows.sense.add(name);
    }
    h.ui.windows.show_journal_tab(JournalTab::Sense);
}

fn spawns(h: &mut Harness) {
    let wall = 1_763_380_800;
    for n in 0..16_u32 {
        let name = format!("Drudge Prowler of the Mite Maze {n}");
        let loot = ["Peppermint Stick", "Brown Beans", "Leather Gauntlets"];
        let m = Monster {
            name: name.clone(),
            first_seen: wall - 3 * 86_400,
            last_seen: wall - u64::from(n),
            seen: 41,
            places: vec![Place {
                ns: 40.8,
                ew: 33.5,
                dungeon: None,
                times: 28,
                last: wall,
            }],
            kills: 37,
            paid_kills: 35,
            kill_xp: 35_000,
            corpses: 30,
            pyreals: 1_204,
            pyreal_corpses: 26,
            most_pyreals: 112,
            loot: loot
                .iter()
                .map(|l| Loot {
                    name: (*l).into(),
                    found: 9,
                    corpses: 9,
                })
                .collect(),
            last_corpse: Some(LastCorpse {
                at: wall - 120,
                place: Some((40.8, 33.5)),
                items: vec![("Pyreals".into(), 41)],
            }),
            ..Monster::default()
        };
        h.ui.windows.monsters.by_name.insert(name.to_lowercase(), m);
    }
    h.ui.windows.show_journal_tab(JournalTab::Spawns);
}

fn bug_report(h: &mut Harness) {
    let v = &mut h.ui.windows.bug_report.view;
    v.can_send = true;
    v.kept_days = 90;
    v.crash_log = Some("24 November at 14:02".into());
    v.automation_logs = true;
    v.sent = (0..2)
        .map(|n| SentRow {
            id: format!("R-7Q3KXM2D{n}A"),
            date: "22 November 2026".into(),
            title: "Trees flicker near the Holtburg meeting hall at dusk".into(),
        })
        .collect();
    v.status = Status::Failed {
        message: "The Pyreal website did not respond. Check your connection and try again.".into(),
        retry: true,
    };
}

fn shop_of(h: &mut Harness, trade_shop: bool) {
    let rows = super::shop::rows();
    let rows = (0..12)
        .map(|n| {
            let mut r = rows[n as usize % rows.len()].clone();
            r.number = n + 1;
            if n % 4 == 1 {
                r.name = "Greater Olthoi Celdon Breastplate of the Deep".into();
            }
            r
        })
        .collect();
    let shop = PlayerShopView {
        shop: "Mira".into(),
        stage: PlayerShopStage::Ready,
        rows,
        pages: if trade_shop { 1 } else { 3 },
        pages_in: if trade_shop { 0 } else { 1 },
        trade_shop,
        more: if trade_shop { 7 } else { 0 },
    };
    h.ui.windows.set_player_shop(Some(shop), 0.0);
}

/// Each page of the windows sized since the Map, the Inventory and the Shop.
pub(crate) fn pages() -> Vec<Page> {
    use WindowId as W;
    let page = |name, id, state: &GameState, turn| Page {
        name,
        id,
        state: state.clone(),
        turn,
    };
    let caster = caster();
    let mut research = caster.clone();
    research.world_services.features.spell_research = true;
    let journal = journal();
    let world = super::common::in_world();
    let friends = GameState {
        friend_list: (0..15_u32)
            .map(|i| FriendEntry {
                id: ObjectId(0x5000_0100 + i),
                name: named(&NAMES, i as usize),
                online: i % 3 == 0,
            })
            .collect(),
        squelches: (0..15)
            .map(|i| SquelchEntry {
                name: named(&NAMES, i),
                account: i % 2 == 0,
            })
            .collect(),
        ..world.clone()
    };
    let mut fellows = super::fellowship_tools::on(None);
    let me = fellows.player_id.expect("the player");
    fellows.fellowship_view = Some(super::fellowship_tools::fellowship(&fellows, 9, me));
    let augmented = super::character::augmented();
    let creature = Examinee::Creature { attackable: true };
    let wand = Examinee::Item(ItemFacts {
        carried: true,
        mana: true,
        spells: true,
        levels: true,
        ..ItemFacts::default()
    });
    let mut all = vec![
        page("spells", W::Actions, &caster, Turn::Tabs(0)),
        page("spell-chosen", W::Actions, &caster, Turn::Row(120.0, 170.0)),
        page(
            "components",
            W::Actions,
            &caster,
            Turn::With(|h| h.ui.windows.ask(Ask::Components, -1.0)),
        ),
        page("create-spell", W::Actions, &research, Turn::Tabs(6)),
        page(
            "research",
            W::Actions,
            &researcher(),
            Turn::With(|h| {
                h.ui.windows.automation.view.scribe = Some(super::research::view());
                h.ui.windows.scribe.chosen = Some("Harm Other".into());
                h.ui.windows.open(WindowId::Scribe, -1.0);
            }),
        ),
        page(
            "contracts",
            W::Journal,
            &journal,
            Turn::Journal(JournalTab::Contracts),
        ),
        page(
            "contract-chosen",
            W::Journal,
            &journal,
            Turn::Row(80.0, 88.0),
        ),
        page(
            "notebook",
            W::Journal,
            &journal,
            Turn::Journal(JournalTab::Notebook),
        ),
        page(
            "timers",
            W::Journal,
            &journal,
            Turn::Journal(JournalTab::Timers),
        ),
        page("deaths", W::Journal, &journal, Turn::With(deaths)),
        page(
            "sense",
            W::Journal,
            &super::sense::near_olthoi(),
            Turn::With(sense),
        ),
        page("spawns", W::Journal, &journal, Turn::With(spawns)),
        page(
            "exploration",
            W::Journal,
            &super::exploration::told(super::exploration::world(), &[]),
            Turn::Journal(JournalTab::Exploration),
        ),
        page("fellowship", W::Social, &fellows, Turn::Tabs(0)),
        page("no-fellowship", W::Social, &world, Turn::Tabs(0)),
        page("friends", W::Social, &friends, Turn::Tabs(1)),
        page("squelch", W::Social, &friends, Turn::Tabs(2)),
        page("allegiance", W::Allegiance, &allegiance(), Turn::Tabs(0)),
        page("trade", W::Trade, &trade(), Turn::Tabs(0)),
        page(
            "examine-item",
            W::Examine,
            &examined(ExaminePane::Item, wand.clone(), false),
            Turn::Tabs(0),
        ),
        page(
            "examine-item-admin",
            W::Examine,
            &examined(ExaminePane::Item, wand, true),
            Turn::Tabs(0),
        ),
        page(
            "examine-creature",
            W::Examine,
            &examined(ExaminePane::Creature, creature, false),
            Turn::Tabs(0),
        ),
        page("auras", W::Augmentations, &augmented, Turn::Tabs(0)),
        page("augmentations", W::Augmentations, &augmented, Turn::Tabs(1)),
        page("bug-report", W::BugReport, &world, Turn::With(bug_report)),
        page(
            "player-shop",
            W::PlayerShop,
            &world,
            Turn::With(|h| shop_of(h, false)),
        ),
        page(
            "trade-shop",
            W::PlayerShop,
            &world,
            Turn::With(|h| shop_of(h, true)),
        ),
    ];
    let settings = [
        "settings-0",
        "settings-1",
        "settings-2",
        "settings-3",
        "settings-4",
        "settings-5",
        "settings-6",
    ];
    for (n, name) in (0..).zip(settings) {
        all.push(page(name, W::Options, &world, Turn::Tabs(n)));
    }
    all
}

/// The pages' art: one set of pieces for all.
pub(crate) fn art() -> &'static Arc<Art> {
    static ART: std::sync::OnceLock<Arc<Art>> = std::sync::OnceLock::new();
    ART.get_or_init(|| Arc::new(Art::new(Arc::new(Pieces::built_in()))))
}

/// `page` open at `scale` and `size`.
pub(crate) fn opened(page: &Page, scale: f32, size: Option<(f32, f32)>) -> Harness {
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(art()),
            HorizonOptions {
                rynthsuite: true,
                scale: Some(scale),
                ..HorizonOptions::default()
            },
        ),
        list: Default::default(),
        input: Default::default(),
        screen: SCREEN,
    };
    h.ui.windows.sizes.give(page.id, size);
    h.frame(&page.state);
    h.ui.windows.open(page.id, -1.0);
    h.frame(&page.state);
    match &page.turn {
        Turn::Tabs(0) => {}
        Turn::Tabs(n) => {
            let snap = h.input.nav.last.clone();
            let bar = snap.tabs_in(snap.layers.len()).expect("the tabs");
            h.input.pad.tab_step = Some((bar, *n));
        }
        Turn::Journal(tab) => h.ui.windows.show_journal_tab(*tab),
        Turn::With(with) => with(&mut h),
        Turn::Row(x, y) => {
            let r = window(&h, page.id);
            h.move_to(r.x + x * scale, r.y + y * scale);
            h.frame(&page.state);
            h.press();
            h.frame(&page.state);
            h.release();
            h.frame(&page.state);
            h.move_to(0.0, 0.0);
        }
    }
    for _ in 0..4 {
        h.frame(&page.state);
    }
    h
}

/// The sizes looked at: a window's own, its least, its widest, and as narrow but tall.
pub(crate) fn shapes(id: WindowId) -> [(&'static str, Option<(f32, f32)>); 4] {
    let (w, h) = sizes::least(id).expect("the player sizes it");
    [
        ("own", None),
        ("least", Some((w, h))),
        ("wide", Some((9000.0, h))),
        ("tall", Some((w, 950.0))),
    ]
}

/// Where window `id` stands.
pub(crate) fn window(h: &Harness, id: WindowId) -> Rect {
    let k = h.ui.layout_scale(h.screen);
    h.ui.windows
        .rects(k)
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
        .expect("the window is open")
}

/// The controls in sight of page `id`, those that run past the window, and those that stand on
/// another they do not hold whole, by more than tabs and a number's minus and plus lap.
fn faults(h: &Harness, id: WindowId) -> (usize, Vec<String>) {
    let (r, lap) = (window(h, id), 5.0 * h.ui.layout_scale(h.screen));
    let nav = &h.input.nav.last;
    let own = nav.layers.iter().position(|l| l.rect == r);
    let own = own.expect("the window is a panel") + 1;
    let seen: Vec<Rect> = nav
        .targets
        .iter()
        .filter(|t| t.layer == own)
        .filter_map(|t| t.clip.map_or(Some(t.rect), |c| t.rect.intersect(&c)))
        .filter(|t| t.w > 1.0 && t.h > 1.0)
        .collect();
    let inside = |a: &Rect, b: &Rect| {
        a.x >= b.x - 0.5
            && a.y >= b.y - 0.5
            && a.right() <= b.right() + 0.5
            && a.bottom() <= b.bottom() + 0.5
    };
    let mut found = Vec::new();
    for (i, a) in seen.iter().enumerate() {
        if !inside(a, &r) {
            found.push(format!("{a:?} past {r:?}"));
        }
        for b in &seen[i + 1..] {
            let over = a.intersect(b).is_some_and(|o| o.w > lap && o.h > lap);
            if over && !inside(a, b) && !inside(b, a) {
                found.push(format!("{a:?} on {b:?}"));
            }
        }
    }
    (seen.len(), found)
}

/// The buttons of page `id` outside its lists: one another covers by half is not among the pad's
/// stops.
fn buttons(h: &Harness, id: WindowId) -> usize {
    let (r, k) = (window(h, id), h.ui.layout_scale(h.screen));
    let nav = &h.input.nav.last;
    let own = nav.layers.iter().position(|l| l.rect == r);
    let own = own.expect("the window is a panel") + 1;
    nav.targets
        .iter()
        .filter(|t| t.layer == own && t.clip.is_none() && t.kind == Kind::Plain)
        .filter(|t| t.rect.h >= 21.0 * k && t.rect.h <= 30.0 * k)
        .count()
}

fn stand_apart_at(scale: f32) {
    let mut wrong = Vec::new();
    for page in pages() {
        let all = buttons(&opened(&page, scale, None), page.id);
        for (shape, size) in shapes(page.id) {
            let h = opened(&page, scale, size);
            let (seen, found) = faults(&h, page.id);
            assert!(seen > 0, "{} {shape}: nothing in it", page.name);
            let shown = buttons(&h, page.id);
            if shown != all {
                wrong.push(format!("{} {shape}: {shown} buttons of {all}", page.name));
            }
            for f in found {
                wrong.push(format!("{} {shape}: {f}", page.name));
            }
        }
    }
    assert!(wrong.is_empty(), "at {scale}:\n{}", wrong.join("\n"));
}

#[test]
fn each_page_s_controls_stay_inside_the_window_and_apart_at_each_size() {
    stand_apart_at(1.0);
}

#[test]
fn and_at_a_larger_interface_scale() {
    stand_apart_at(1.5);
}
