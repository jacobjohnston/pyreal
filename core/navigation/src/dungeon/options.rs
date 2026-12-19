//! What the player sets of the dungeon patrol (`DungeonPatrolOptions`), and the watch that says
//! when a change to it should rebuild a running patrol (`PatrolSettingsWatch`). The options are
//! handed to each build as a value and never kept anywhere shared, so every build says what it
//! was built with. The defaults are the patrol as it was before there were settings, but for the
//! dead-end limit, which counts whole dead-end areas and is 10.

/// Which cells the patrol walks (`PatrolCoverage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum PatrolCoverage {
    /// Every cell it reaches but dead-end areas of up to `max_dead_end_cells` cells.
    #[default]
    WholeDungeon = 0,
    /// Only the loops and the corridors between junctions (the 2-core).
    LoopsOnly = 1,
    /// Every cell it reaches, every dead end included.
    Everything = 2,
    /// The whole dungeon's cells, walked only near enough that each is seen from a stop within
    /// `sight_meters`, on about the same level, with no wall between.
    Sweep = 3,
}

impl PatrolCoverage {
    /// Every coverage, in the order of their numbers.
    pub const ALL: [Self; 4] = [
        Self::WholeDungeon,
        Self::LoopsOnly,
        Self::Everything,
        Self::Sweep,
    ];

    /// The coverage of a number as a settings file keeps it, `None` for a number that names none
    /// (`Enum.IsDefined`).
    #[must_use]
    pub fn from_i32(v: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|c| *c as i32 == v)
    }
}

/// The player's settings of the dungeon patrol (`DungeonPatrolOptions`).
#[derive(Debug, Clone, Copy)]
pub struct DungeonPatrolOptions {
    pub coverage: PatrolCoverage,
    /// Dead-end areas this small, counted in cells, are left out, and the patrol turns round where
    /// a longer dead end has only this much left ahead. A room of `look_in_room_meters` or more is
    /// never left out. 0 leaves none out.
    pub max_dead_end_cells: i32,
    /// Lava and acid floor cells, known by their floor pictures, are kept out of the patrol.
    /// Cells marked by hand or sighted as pools are kept out either way.
    pub avoid_hazard_floors: bool,
    /// The known traps and listed lava and acid pools are walked over where there is no other way
    /// on; off, never, and the patrol ends before one that closes the way. Pyreal's own.
    pub traverse_traps: bool,
    /// Every point laid keeps at least this far from walls where there is room, in metres.
    pub wall_clearance: f64,
    /// A room at least this big across its cell centres, in metres, that the patrol only skirts
    /// or leaves by the doorway it came in by gets a walk to its middle and back.
    pub look_in_room_meters: f64,
    /// How far a monster notices the character, in metres, and so how far apart the patrol's
    /// lanes may be. Only the sweep reads it.
    pub sight_meters: f64,
}

impl DungeonPatrolOptions {
    pub const MAX_DEAD_END_CELLS_MIN: i32 = 0;
    pub const MAX_DEAD_END_CELLS_MAX: i32 = 30;
    pub const MAX_DEAD_END_CELLS_DEFAULT: i32 = 10;
    pub const WALL_CLEARANCE_MIN: f64 = 0.5;
    // 2026-12-14: 1.0 and 2.0 before. "At least this far from walls where there is room": a
    // bigger distance centres the walk in a corridor narrower than twice it and keeps it well off
    // the walls in open rooms. 2.5 m is about what a hand-made route through Crystalline (0x00C7,
    // the tightest corridors around) keeps, and it never cost a corridor.
    pub const WALL_CLEARANCE_MAX: f64 = 4.0;
    pub const WALL_CLEARANCE_DEFAULT: f64 = 2.5;
    pub const LOOK_IN_ROOM_MIN: f64 = 3.0;
    pub const LOOK_IN_ROOM_MAX: f64 = 40.0;
    pub const LOOK_IN_ROOM_DEFAULT: f64 = 10.0;
    pub const SIGHT_MIN: f64 = 5.0;
    pub const SIGHT_MAX: f64 = 60.0;
    pub const SIGHT_DEFAULT: f64 = 20.0;

    /// The defaults (`DungeonPatrolOptions.Default`).
    pub const DEFAULT: Self = Self {
        coverage: PatrolCoverage::WholeDungeon,
        max_dead_end_cells: Self::MAX_DEAD_END_CELLS_DEFAULT,
        avoid_hazard_floors: true,
        traverse_traps: false,
        wall_clearance: Self::WALL_CLEARANCE_DEFAULT,
        look_in_room_meters: Self::LOOK_IN_ROOM_DEFAULT,
        sight_meters: Self::SIGHT_DEFAULT,
    };

    /// The options with every value in range, for a profile edited by hand or a setting sent from
    /// elsewhere (`Clamped`). A value that is not a finite number takes its default.
    #[must_use]
    pub fn clamped(&self) -> Self {
        let clamp =
            |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Self {
            coverage: self.coverage,
            max_dead_end_cells: self
                .max_dead_end_cells
                .clamp(Self::MAX_DEAD_END_CELLS_MIN, Self::MAX_DEAD_END_CELLS_MAX),
            avoid_hazard_floors: self.avoid_hazard_floors,
            traverse_traps: self.traverse_traps,
            wall_clearance: clamp(
                self.wall_clearance,
                Self::WALL_CLEARANCE_MIN,
                Self::WALL_CLEARANCE_MAX,
                Self::WALL_CLEARANCE_DEFAULT,
            ),
            look_in_room_meters: clamp(
                self.look_in_room_meters,
                Self::LOOK_IN_ROOM_MIN,
                Self::LOOK_IN_ROOM_MAX,
                Self::LOOK_IN_ROOM_DEFAULT,
            ),
            sight_meters: clamp(
                self.sight_meters,
                Self::SIGHT_MIN,
                Self::SIGHT_MAX,
                Self::SIGHT_DEFAULT,
            ),
        }
    }

    /// A coverage's name as the patrol's lines say it (`CoverageName`).
    #[must_use]
    pub const fn coverage_name(c: PatrolCoverage) -> &'static str {
        match c {
            PatrolCoverage::LoopsOnly => "loops only",
            PatrolCoverage::Everything => "everything",
            PatrolCoverage::Sweep => "sweep",
            PatrolCoverage::WholeDungeon => "whole dungeon",
        }
    }

    /// The options in one line, for the patrol's "main route from" line (`Describe`).
    #[must_use]
    pub fn describe(&self) -> String {
        let mut spurs = if self.coverage == PatrolCoverage::Everything {
            String::new()
        } else {
            format!(", skip dead ends <= {}", self.max_dead_end_cells)
        };
        if self.coverage == PatrolCoverage::Sweep {
            spurs += &format!(", sight {} m", decimals(self.sight_meters, 0, 1));
        }
        format!(
            "coverage {}{spurs}, lava/acid floors {}, walls {} m, look into rooms >= {} m",
            Self::coverage_name(self.coverage),
            if self.avoid_hazard_floors {
                "avoided"
            } else {
                "walked"
            },
            decimals(self.wall_clearance, 1, 2),
            decimals(self.look_in_room_meters, 0, 1),
        )
    }
}

impl Default for DungeonPatrolOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Equal as the record compares its numbers (`double.Equals`), where two not-a-numbers are
/// equal.
fn same(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

impl PartialEq for DungeonPatrolOptions {
    fn eq(&self, o: &Self) -> bool {
        self.coverage == o.coverage
            && self.max_dead_end_cells == o.max_dead_end_cells
            && self.avoid_hazard_floors == o.avoid_hazard_floors
            && self.traverse_traps == o.traverse_traps
            && same(self.wall_clearance, o.wall_clearance)
            && same(self.look_in_room_meters, o.look_in_room_meters)
            && same(self.sight_meters, o.sight_meters)
    }
}

/// `v` written with at least `min` and at most `max` decimals, a midpoint rounded away from
/// zero, as the format strings `0.#` and `0.0#` write it.
pub(crate) fn decimals(v: f64, min: usize, max: usize) -> String {
    let scale = 10f64.powi(i32::try_from(max).unwrap_or(0));
    let r = (v * scale).round() / scale;
    let mut s = format!("{r:.max$}");
    if s.contains('.') {
        let keep = s.find('.').map_or(0, |d| d + 1 + min);
        while s.len() > keep && s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// Notices that a patrol setting changed while a patrol runs and says when to rebuild it, which
/// is once the new settings have stayed put for [`Self::SETTLE_MS`] (`PatrolSettingsWatch`). The settings
/// panel saves on every click of a step, and a rebuild per click would start the lap over each
/// time.
#[derive(Debug, Clone, Default)]
pub struct PatrolSettingsWatch {
    built: Option<DungeonPatrolOptions>,
    pending: Option<DungeonPatrolOptions>,
    pending_since: i64,
}

impl PatrolSettingsWatch {
    pub const SETTLE_MS: i64 = 1000;

    /// The settings the running patrol was built with, `None` before one is built (`Built`).
    #[must_use]
    pub const fn built(&self) -> Option<&DungeonPatrolOptions> {
        self.built.as_ref()
    }

    /// The patrol was built with `options` (`MarkBuilt`).
    pub fn mark_built(&mut self, options: DungeonPatrolOptions) {
        self.built = Some(options);
        self.pending = None;
    }

    /// Whether `current` differs from what the patrol was built with and has not changed for
    /// [`Self::SETTLE_MS`] (`ShouldRebuild`).
    pub fn should_rebuild(&mut self, current: &DungeonPatrolOptions, now_ms: i64) -> bool {
        if self.built.is_none_or(|b| *current == b) {
            self.pending = None;
            return false;
        }
        if self.pending.is_none_or(|p| *current != p) {
            self.pending = Some(*current);
            self.pending_since = now_ms;
            return false;
        }
        now_ms - self.pending_since >= Self::SETTLE_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_clamping() {
        let d = DungeonPatrolOptions::default();
        assert_eq!(d, DungeonPatrolOptions::DEFAULT);
        assert_eq!(d.coverage, PatrolCoverage::WholeDungeon);
        assert_eq!(d.max_dead_end_cells, 10);
        assert!(d.avoid_hazard_floors);
        let wild = DungeonPatrolOptions {
            coverage: PatrolCoverage::Sweep,
            max_dead_end_cells: 99,
            avoid_hazard_floors: false,
            traverse_traps: true,
            wall_clearance: 9.0,
            look_in_room_meters: -4.0,
            sight_meters: 200.0,
        }
        .clamped();
        assert_eq!(wild.max_dead_end_cells, 30);
        // The most is 4 m since the floor map (2026-12-14); it was 2 m.
        assert!((wild.wall_clearance - 4.0).abs() < 1e-9);
        assert!((wild.look_in_room_meters - 3.0).abs() < 1e-9);
        assert!((wild.sight_meters - 60.0).abs() < 1e-9);
        let nan = DungeonPatrolOptions {
            wall_clearance: f64::NAN,
            ..DungeonPatrolOptions::DEFAULT
        };
        // The default is 2.5 m since the floor map (2026-12-14); it was 1.0 m.
        assert!((nan.clamped().wall_clearance - 2.5).abs() < 1e-9);
        assert_eq!(
            nan, nan,
            "a not-a-number equals itself as the record compares it"
        );
        assert_eq!(PatrolCoverage::from_i32(3), Some(PatrolCoverage::Sweep));
        assert_eq!(PatrolCoverage::from_i32(7), None);
    }

    #[test]
    fn describe_reads_as_the_original() {
        // The default walls are 2.5 m since the floor map (2026-12-14); they read "walls 1.0 m".
        assert_eq!(
            DungeonPatrolOptions::DEFAULT.describe(),
            "coverage whole dungeon, skip dead ends <= 10, lava/acid floors avoided, walls 2.5 m, look into rooms >= 10 m"
        );
        let s = DungeonPatrolOptions {
            coverage: PatrolCoverage::Sweep,
            sight_meters: 25.0,
            wall_clearance: 1.125,
            look_in_room_meters: 12.5,
            avoid_hazard_floors: false,
            ..DungeonPatrolOptions::DEFAULT
        };
        assert_eq!(
            s.describe(),
            "coverage sweep, skip dead ends <= 10, sight 25 m, lava/acid floors walked, walls 1.13 m, look into rooms >= 12.5 m"
        );
        let e = DungeonPatrolOptions {
            coverage: PatrolCoverage::Everything,
            ..DungeonPatrolOptions::DEFAULT
        };
        assert!(e.describe().starts_with("coverage everything, lava"));
    }

    // PatrolSettingsTests.RebuildWhenSettled.
    #[test]
    fn a_change_rebuilds_once_it_has_settled_for_a_second() {
        let mut w = PatrolSettingsWatch::default();
        let a = DungeonPatrolOptions::DEFAULT;
        let b = DungeonPatrolOptions {
            max_dead_end_cells: 5,
            ..a
        };
        let c = DungeonPatrolOptions {
            max_dead_end_cells: 6,
            ..a
        };
        assert!(!w.should_rebuild(&b, 0), "no patrol built yet");
        w.mark_built(a);
        assert!(!w.should_rebuild(&a, 100), "unchanged");
        assert!(
            !w.should_rebuild(&b, 1000),
            "changed: wait for it to settle"
        );
        assert!(!w.should_rebuild(&b, 1999), "still within 1 s");
        assert!(
            !w.should_rebuild(&c, 2100),
            "changed again: the wait starts over"
        );
        assert!(!w.should_rebuild(&c, 3000), "0.9 s after the last change");
        assert!(w.should_rebuild(&c, 3100), "1 s unchanged: rebuild");
        w.mark_built(c);
        assert!(!w.should_rebuild(&c, 5000), "rebuilt with it");
        assert!(!w.should_rebuild(&b, 6000), "changed");
        assert!(
            !w.should_rebuild(&c, 6500),
            "changed back before it settled"
        );
        assert!(!w.should_rebuild(&c, 9000), "still nothing");
    }
}
