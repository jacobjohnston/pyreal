//! RynthAi's Pets tab and the Mini Remote's pet line as the client keeps them: each pet essence
//! carried with its role and its three stat lines, the pet out with the time it has left, the
//! healing and cosmetic pets' settings and what they do now. The Items window shows the tab and
//! changes it through [`super::items::PetChange`].

use pyreal_automation::combat::stats::{PetReads, PetStats};
use pyreal_automation::{PetCare, PetEntry};

use super::Native;

/// One essence carried, with its stats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetRow {
    pub entry: PetEntry,
    pub stats: PetStats,
}

/// The character's pet out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetOutView {
    pub id: u32,
    /// Its name without the owner's ("Fire Banshee" of "Alba's Fire Banshee").
    pub name: String,
    /// Its whole name.
    pub whole: String,
    /// The seconds it has left and its whole lifespan, once its appraisal told them.
    pub left: Option<u32>,
    pub lifespan: Option<u32>,
    /// The seconds since it was first seen.
    pub out_for: u32,
}

/// The Pets tab as it stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetsTab {
    pub rows: Vec<PetRow>,
    pub out: Option<PetOutView>,
    /// The Mini Remote's pet line: the essence's name and "Out", "Healing", "Ready" or "Empty".
    pub line: Option<(String, &'static str)>,
    pub heal_status: String,
    pub cosmetic_status: String,
    pub care: PetCare,
}

/// Where the pet out was first seen and what its appraisal said, in frame time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PetLife {
    pub id: u32,
    pub seen: f64,
    /// When its time runs out, and its whole lifespan, once known.
    pub ends: Option<f64>,
    pub lifespan: Option<u32>,
    /// The frame time it was last read at.
    pub now: f64,
}

impl PetLife {
    /// The life of the pet `id` as read at `now`, with `(lifespan, left)` from its appraisal.
    pub(super) fn read(
        was: Option<Self>,
        id: u32,
        now: f64,
        (lifespan, left): (Option<u32>, Option<u32>),
    ) -> Self {
        let mut l = was.filter(|l| l.id == id).unwrap_or(Self {
            id,
            seen: now,
            ends: None,
            lifespan: None,
            now,
        });
        l.now = now;
        // The first time left the server tells anchors the count down.
        if l.ends.is_none() {
            if let Some(left) = left {
                l.ends = Some(now + f64::from(left));
                l.lifespan = Some(lifespan.unwrap_or(left).max(left));
            }
        }
        l
    }
}

/// Whole seconds of `secs`, none below zero.
fn whole(secs: f64) -> u32 {
    u32::try_from(pyreal_primitives::num::to_i64_f64(secs.max(0.0).round())).unwrap_or(0)
}

/// The Mini Remote's pet line: the pet out, else how the next essence stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetRemote {
    pub out: Option<PetOutView>,
    /// The essence's name and "Out", "Healing", "Ready" or "Empty".
    pub line: Option<(String, &'static str)>,
    /// Auto-Combat summons combat pets.
    pub summon: bool,
}

impl Native {
    /// The pet out as the Pets tab and the Mini Remote show it.
    fn pet_out(&self, out: Option<&pyreal_automation::PetOut>) -> Option<PetOutView> {
        let p = out?;
        let prefix = format!("{}'s ", self.character);
        let name = p.name.strip_prefix(&prefix).unwrap_or(&p.name).to_owned();
        let life = self.pet_life.filter(|l| l.id == p.id);
        Some(PetOutView {
            id: p.id,
            name,
            whole: p.name.clone(),
            left: life.and_then(|l| l.ends.map(|e| whole(e - l.now))),
            lifespan: life.and_then(|l| l.lifespan),
            out_for: life.map_or(0, |l| whole(l.now - l.seen)),
        })
    }

    /// The Mini Remote's pet line, while the field is read.
    #[must_use]
    pub fn pet_remote(&self) -> PetRemote {
        let summon = self.combat.settings().summon;
        let Some(field) = self.field() else {
            return PetRemote {
                summon,
                ..PetRemote::default()
            };
        };
        let now = self.combat.pets_now(field);
        PetRemote {
            out: self.pet_out(now.out.as_ref().map(|(p, _)| p)),
            line: now.line,
            summon,
        }
    }

    /// The Pets tab as it stands, with a character in the world and the field read.
    #[must_use]
    pub fn pets_tab(&self) -> Option<PetsTab> {
        let field = self.field()?;
        let now = self.combat.pets_now(field);
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let rows = now
            .essences
            .into_iter()
            .map(|entry| {
                let reads = self
                    .pet_reads
                    .iter()
                    .find(|r| r.id == entry.device.id)
                    .cloned()
                    .unwrap_or_else(|| PetReads {
                        id: entry.device.id,
                        name: entry.device.name.clone(),
                        ..PetReads::default()
                    });
                PetRow {
                    stats: PetStats::read(&reads, unix),
                    entry,
                }
            })
            .collect();
        let out = self.pet_out(now.out.as_ref().map(|(p, _)| p));
        Some(PetsTab {
            rows,
            out,
            line: now.line,
            heal_status: now.heal_status,
            cosmetic_status: now.cosmetic_status,
            care: self.combat.settings().pet_care,
        })
    }

    /// What `/ra pets` asked of the Items window since the last call: `show`, `hide` or
    /// `toggle`.
    pub fn take_pets_window(&mut self) -> Option<String> {
        self.pets_window.take()
    }

    /// Whether `/ra ammo show` asked for the Settings window since the last call.
    pub fn take_ammo_window(&mut self) -> bool {
        std::mem::take(&mut self.ammo_window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pets_time_left_counts_down_from_the_first_the_server_told() {
        let l = PetLife::read(None, 7, 10.0, (None, None));
        assert_eq!((l.seen, l.ends), (10.0, None));
        let l = PetLife::read(Some(l), 7, 12.0, (Some(300), Some(290)));
        assert_eq!((l.ends, l.lifespan), (Some(302.0), Some(300)));
        let l = PetLife::read(Some(l), 7, 20.0, (Some(300), Some(250)));
        assert_eq!(l.ends, Some(302.0), "anchored once");
        assert_eq!(whole(l.ends.unwrap_or(0.0) - l.now), 282);
        let l = PetLife::read(Some(l), 8, 21.0, (None, None));
        assert_eq!((l.id, l.seen, l.ends), (8, 21.0, None), "a new pet");
    }
}
