//! A sample of RynthSort for tests and pictures: a character's packs, the sorter over them and a
//! server that takes nothing. Only with `test-support`.

use crate::rynth_sort::kinds::{self, Class};
use crate::rynth_sort::{
    Desk, GateInputs, JobAnswer, JobAnswers, JobKind, Observed, Packs, Screen, ScreenAsk,
    ScreenInputs, Selected, SortData, SortItem, SortMove, SortPack, SortRule, SortSlot, SortWorld,
};

/// The character, which is its main pack, and its side packs.
pub const ME: u32 = 0x5000_0001;
pub const SACK: u32 = 0x8000_0010;
pub const POUCH: u32 = 0x8000_0020;
pub const SATCHEL: u32 = 0x8000_0030;

/// Each item: its pack, its name, its kind and its stack. Their ids run on from
/// [`FIRST`], in this order.
pub const ITEMS: [(u32, &str, Class, u32); 16] = [
    (ME, "Healing Kit", kinds::HEALING_KIT, 1),
    (ME, "Sapphire", kinds::GEM, 1),
    (ME, "Mace", kinds::MELEE_WEAPON, 1),
    (ME, "Prismatic Taper", kinds::SPELL_COMPONENT, 320),
    (ME, "Salvaged Iron", kinds::SALVAGE, 1),
    (ME, "Bread", kinds::FOOD, 3),
    (ME, "Pyreal", kinds::MONEY, 24_500),
    (ME, "Bronze Helm", kinds::ARMOR, 1),
    (SACK, "Emerald", kinds::GEM, 1),
    (SACK, "Ruby", kinds::GEM, 1),
    (SACK, "Black Opal", kinds::GEM, 2),
    (SACK, "Apple", kinds::FOOD, 4),
    (POUCH, "Prismatic Taper", kinds::SPELL_COMPONENT, 1000),
    (POUCH, "Mana Stone", kinds::MANA_STONE, 1),
    (SATCHEL, "Salvaged Iron", kinds::SALVAGE, 1),
    (SATCHEL, "Copper Ring", kinds::JEWELRY, 1),
];
/// The first item's id.
pub const FIRST: u32 = 0x8000_0100;

struct Still(Packs);

impl SortWorld for Still {
    fn packs(&mut self) -> Option<Packs> {
        Some(self.0.clone())
    }

    fn gate(&mut self, _: i64) -> GateInputs {
        GateInputs::default()
    }

    fn send(&mut self, _: &SortMove) -> bool {
        false
    }

    fn observe(&mut self, _: &SortMove) -> Observed {
        Observed::default()
    }

    fn ask_jobs(&mut self, _: &Packs, wanted: &[JobKind], _: &str, _: i64) -> JobAnswers {
        let picks = |k: &JobKind| {
            let answer = JobAnswer::Picks {
                items: Default::default(),
                by: "Salvage.utl".to_owned(),
            };
            (*k, answer)
        };
        wanted.iter().map(picks).collect()
    }
}

/// The sorter over the sample packs.
pub struct SampleSort {
    pub desk: Desk,
    world: Still,
}

impl std::fmt::Debug for SampleSort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SampleSort").finish_non_exhaustive()
    }
}

fn packs() -> Packs {
    let inside = |pack: u32| {
        (FIRST..)
            .zip(ITEMS)
            .filter(|(_, (at, ..))| *at == pack)
            .map(|(id, (_, name, class, stack))| SortItem {
                id,
                name: name.into(),
                class,
                wcid: 0,
                stack,
                max_stack: stack.max(1),
            })
            .collect()
    };
    let pack = |id, name: &str, capacity| SortPack {
        id,
        name: name.into(),
        capacity,
        items: inside(id),
        column: 0,
    };
    let sides = [(SACK, "Sack"), (POUCH, "Pouch"), (SATCHEL, "Satchel")];
    let mut p = Packs {
        main: pack(ME, "", 102),
        sides: sides.map(|(id, name)| pack(id, name, 24)).to_vec(),
        slots: sides
            .map(|(id, _)| SortSlot {
                id,
                capacity: Some(24),
            })
            .to_vec(),
        ..Packs::default()
    };
    p.order_by_column(&sides.map(|(id, _)| id));
    p
}

/// Gems to the sack, components to the pouch, salvage and what is called Helm to the satchel, and
/// keys to a pack that is not carried.
#[must_use]
pub fn rules() -> Vec<SortRule> {
    vec![
        SortRule::of(1, &[kinds::GEM], &[]),
        SortRule::of(2, &[kinds::SPELL_COMPONENT, kinds::MANA_STONE], &[]),
        SortRule::of(3, &[kinds::SALVAGE], &["Helm"]),
        SortRule::of(9, &[kinds::KEY], &[]),
    ]
}

impl SampleSort {
    #[must_use]
    pub fn new(rules: Vec<SortRule>) -> Self {
        let data = SortData {
            rules,
            packs_fixed: true,
            ..SortData::default()
        };
        let mut s = Self {
            desk: Desk::new("Sample World", "Tester", data),
            world: Still(packs()),
        };
        s.desk.sorter.tick(&mut s.world, 0);
        s
    }

    /// Asks as the window does, then looks at the packs again at `now`, in milliseconds.
    pub fn ask(&mut self, ask: ScreenAsk, now: i64) {
        self.desk.ask(ask, &Selected::Nothing);
        self.desk.sorter.tick(&mut self.world, now);
    }

    #[must_use]
    pub fn screen(&self) -> Screen {
        let d = &self.desk;
        let input = ScreenInputs {
            character: &d.character,
            server: &d.server,
            layouts: d.layouts,
            ..ScreenInputs::default()
        };
        Screen::build(&d.sorter, &d.session, &input)
    }
}
