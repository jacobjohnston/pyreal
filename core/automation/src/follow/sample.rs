//! A sample of Follow and Assist for tests and pictures: the sample character following Hamar, one
//! of the player's own characters in another client. Only with `test-support`.

use std::sync::Arc;

use pyreal_plugin_api::BotFeature;

use super::{follow_and_assist, FollowSettings, Mate, Party, Vitals};
use crate::sample::{Sample, DIFFICULTY, LOSS, ROMAN};
use crate::{Character, Command, Place, Status, Vital, VitalEffect, VitalSpell};

/// Hamar's object.
pub const LEADER: u32 = 0x5000_1001;
/// The landblock both stand in.
pub const CELL: u32 = 0xA9B4_0031;

/// Heal Other I to VII, ids 81 to 87, each taking its level's scarab, a Hyssop and a Red Taper.
#[must_use]
pub fn heals() -> Vec<VitalSpell> {
    ROMAN
        .iter()
        .zip(DIFFICULTY)
        .enumerate()
        .map(|(i, (roman, diff))| {
            let level = u32::try_from(i).unwrap_or(0) + 1;
            VitalSpell {
                id: 80 + level,
                name: format!("Heal Other {roman}"),
                level,
                difficulty: diff,
                mana: 10 * level,
                effect: VitalEffect::Restore {
                    vital: Vital::Health,
                    low: 10 * level,
                    high: 20 * level,
                },
                component_loss: LOSS[i],
            }
        })
        .collect()
}

/// `c` knowing the sample's heals on others too.
pub fn knowing_heals(c: &mut Character) {
    let heals = heals();
    let mut book = (*c.book).clone();
    for h in &heals {
        book.known.insert(h.id);
        book.formulas.insert(h.id, vec![h.level, 20, 63]);
    }
    book.catalogue = Arc::new((*book.catalogue).clone().with_other_vital_spells(heals));
    c.book = Arc::new(book);
}

/// Hamar at `(x, y)` in the sample's landblock with `health` of 400.
#[must_use]
pub fn hamar(x: f32, y: f32, health: u32) -> Mate {
    Mate {
        name: "Hamar".into(),
        id: Some(LEADER),
        place: Some(Place {
            cell: CELL,
            x,
            y,
            z: 0.0,
        }),
        in_view: true,
        vitals: Some(Vitals {
            health: (health, 400),
            stamina: (300, 300),
            mana: (200, 200),
        }),
        buffs: Some(Vec::new()),
        leads: true,
        fellow: false,
        fellowship_leader: false,
        local: true,
        quiet_for: None,
    }
}

/// The sample engine with Follow and Assist on, its character at the landblock's middle.
#[derive(Debug)]
pub struct FollowSample {
    pub sample: Sample,
    pub party: Party,
}

impl FollowSample {
    /// Follow and Assist on with `settings`, Hamar `metres` to the north at full health.
    #[must_use]
    pub fn new(settings: FollowSettings, metres: f32) -> Self {
        let mut sample = Sample::new(&[], 400);
        knowing_heals(&mut sample.character);
        let _ = sample
            .engine
            .set_feature(&mut sample.world, BotFeature::SelfBuff, false);
        for a in follow_and_assist::<Command>(settings) {
            sample.engine.add(a);
        }
        sample.world.obs.position = Some(Place {
            cell: CELL,
            x: 96.0,
            y: 96.0,
            z: 0.0,
        });
        let mut s = Self {
            sample,
            party: Party {
                mates: vec![hamar(96.0, 96.0 + metres, 400)],
            },
        };
        s.set();
        let _ = s
            .sample
            .engine
            .set_feature(&mut s.sample.world, BotFeature::Follow, true);
        s
    }

    /// The party as it stands, to the world.
    pub fn set(&mut self) {
        self.sample.set();
        self.sample.world.obs.party = Some(Arc::new(self.party.clone()));
    }

    /// Move the clock on `secs` and tick.
    pub fn after(&mut self, secs: f64) {
        self.set();
        self.sample.after(secs);
    }

    #[must_use]
    pub fn status(&self) -> Status {
        self.sample.status()
    }
}
