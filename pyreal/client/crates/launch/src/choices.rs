//! What a world may be played with: which Modern set and which Classic set.

use std::path::{Path, PathBuf};

use pyreal_primitives::EraId;

use crate::datset::{DatOrigin, DatRole, DatSet, SetKind};
use crate::state::LauncherState;
use crate::world::World;

/// The Modern sets the Dereth client may be given on this world.
///
/// A world that does not ship its own gets the shared set (and any set the player has not
/// assigned), whether or not it updates its files over the network: the Dereth client keeps a
/// world's updates in that world's own overlay and never writes a set. One that ships its own gets
/// only its own private set, or a custom set matching what it published: never a set another world
/// might be using.
pub fn dat_sets_for(state: &LauncherState, world: &World) -> Vec<DatSet> {
    // A world that publishes no hash for its own files (the ones the launcher knows by their list
    // id) is matched by what its files report: any set of the player's that reports it, wherever
    // it came from, and none that does not.
    let by_iterations = world
        .dats
        .custom
        .as_ref()
        .filter(|c| c.sha256.is_none())
        .is_some();
    state
        .dat_sets
        .iter()
        .filter(|s| s.kind == SetKind::Modern)
        .filter(|s| match &s.origin {
            DatOrigin::World { slug } => slug == &world.slug,
            _ if by_iterations => set_matches(world, s).is_ok(),
            DatOrigin::Custom { sha256 } => world.dats.custom.as_ref().is_some_and(|c| {
                c.sha256
                    .as_deref()
                    .is_none_or(|h| h.eq_ignore_ascii_case(sha256))
            }),
            DatOrigin::Shared | DatOrigin::Unassigned => world.dats.custom.is_none(),
        })
        .cloned()
        .collect()
}

/// The files a world compares: those its server checks (GDLE's covers portal and cell; the ACE
/// family's the local file too), and of those only the ones the world says.
fn compared_roles(world: &World) -> &'static [DatRole] {
    if world.emulator == crate::world::Emulator::Gdle {
        &[DatRole::Portal, DatRole::Cell]
    } else {
        &[DatRole::Portal, DatRole::Cell, DatRole::Local]
    }
}

/// Whether `set` holds the files a world that ships its own wants: what each file reports equals
/// what the world's files report, file by file. Any set does for a world that ships none.
///
/// # Errors
/// What is wrong, for the player: which files differ, and where the world's own come from.
pub fn set_matches(world: &World, set: &DatSet) -> Result<(), String> {
    let Some(custom) = &world.dats.custom else {
        return Ok(());
    };
    let have = set.iterations();
    let c = have.compare(&custom.iterations, compared_roles(world));
    let later = custom.or_later && c.missing.is_empty() && c.older.is_empty();
    if c.matches() || later {
        return Ok(());
    }
    let mut out = format!(
        "Data files do not match {}. Found {}. {} requires {}.",
        world.name,
        have.label(),
        world.name,
        custom.iterations.label()
    );
    if let Some(note) = &custom.license_note {
        out.push(' ');
        out.push_str(note);
    }
    Err(out)
}

/// Why `world` can't be played over `set`, for the player: its server compares the files as a player
/// signs in, and closes the connection on any but its own. A ClassicACE server does so unless it is
/// set to send its files, which none is known to be. `None` where the files are the world's, or
/// nothing says they are not.
#[must_use]
pub fn files_refused(world: &World, set: &DatSet) -> Option<String> {
    set_matches(world, set).err()?;
    match world.emulator {
        crate::world::Emulator::Gdle => Some(
            "This server needs the February 2005 (ClassicDereth) files. Add them to your data \
             files folder, then click Rescan in Data Files."
                .to_owned(),
        ),
        crate::world::Emulator::ClassicAce => world.dats.custom.as_ref()?.license_note.clone(),
        _ => None,
    }
}

/// The set kept that holds the files `world` ships itself, when it ships its own.
#[must_use]
pub fn own_set<'a>(state: &'a LauncherState, world: &World) -> Option<&'a DatSet> {
    world.dats.custom.as_ref()?;
    state
        .dat_sets
        .iter()
        .find(|s| s.kind == SetKind::Modern && set_matches(world, s).is_ok())
}

/// The set a world page should start on: the one last used there if it may still be used, else
/// the first that matches.
pub fn default_set_for(state: &LauncherState, world: &World, last: Option<&str>) -> Option<String> {
    let sets = dat_sets_for(state, world);
    last.filter(|id| sets.iter().any(|s| s.id == *id))
        .map(str::to_owned)
        .or_else(|| sets.first().map(|s| s.id.clone()))
}

/// The data set a world's world is drawn from: the one it names ([`World::world_base`]), else its
/// era's ([`crate::eras::required_set`]).
pub fn required_set_for(world: &World) -> SetKind {
    match world
        .world_base
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("modern") => SetKind::Modern,
        Some("classic") => SetKind::Classic,
        Some("original") => SetKind::Original,
        _ => crate::eras::required_set(world.era.as_deref()),
    }
}

/// [`dat_dirs`] for a world: its base set required, as [`required_set_for`] says.
///
/// # Errors
/// [`MissingSet`] when the required set was not chosen.
pub fn dat_dirs_for(
    world: &World,
    modern: Option<&Path>,
    classic: Option<&Path>,
) -> Result<DatDirs, MissingSet> {
    match required_set_for(world) {
        SetKind::Classic => dat_dirs(Some(EraId::Infiltration.name()), modern, classic),
        SetKind::Original => dat_dirs(Some(EraId::Launch.name()), modern, classic),
        SetKind::Modern => dat_dirs(None, modern, classic),
    }
}

/// The kind of pair the Dereth client's second folder (`--classic-dat-dir`) takes on a world: the
/// Original set where its world is drawn from the 1999 files, the Classic set otherwise.
pub fn pair_kind_for(world: &World) -> SetKind {
    if required_set_for(world) == SetKind::Original {
        SetKind::Original
    } else {
        SetKind::Classic
    }
}

/// The pairs the Dereth client may be given on a world: every set of the kind it takes
/// ([`pair_kind_for`]). No world patches or ships them, so any world may read any of them.
pub fn classic_sets_for(state: &LauncherState, world: &World) -> Vec<DatSet> {
    let kind = pair_kind_for(world);
    state
        .dat_sets
        .iter()
        .filter(|s| s.kind == kind)
        .cloned()
        .collect()
}

/// The folders the Dereth client is started with: `--dat-dir` and, when there is one,
/// `--classic-dat-dir`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatDirs {
    pub dat_dir: PathBuf,
    pub classic_dat_dir: Option<PathBuf>,
}

/// Why a launch's data files do not do for the world's era.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingSet {
    /// No Modern set was chosen. Every world needs one: it is the world's own set for an era
    /// from Throne of Destiny on, and the interface's for an era before it.
    Modern,
    /// The era is before Throne of Destiny, and no Classic set was chosen.
    Classic,
    /// The era is Launch, and no Original set (the 1999 files) was chosen.
    Original,
}

impl core::fmt::Display for MissingSet {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            MissingSet::Modern => "Select the Modern data files for Pyreal.",
            MissingSet::Classic => {
                "This server uses an era before Throne of Destiny. Select both the Modern files and the Classic files (portal.dat and cell.dat)."
            }
            MissingSet::Original => {
                "This server runs the 1999 launch version. Select both the Modern files and the 1999 files (portal.dat and cell.dat)."
            }
        })
    }
}

/// The folders for a launch, from the world's era and the sets chosen.
///
/// The Modern set is always required. An era before Throne of Destiny also requires the Classic
/// set, which its world is drawn from, with the Modern set beside it for the interface; for any
/// other era (and for no era) the Classic set is optional. The Modern set is `--dat-dir` and the
/// Classic set `--classic-dat-dir`.
///
/// # Errors
/// [`MissingSet`] when the required set was not chosen.
pub fn dat_dirs(
    era: Option<&str>,
    modern: Option<&Path>,
    classic: Option<&Path>,
) -> Result<DatDirs, MissingSet> {
    match crate::eras::required_set(era) {
        kind @ (SetKind::Classic | SetKind::Original) => {
            let missing = if kind == SetKind::Original {
                MissingSet::Original
            } else {
                MissingSet::Classic
            };
            let classic = classic.ok_or(missing)?;
            let dat_dir = modern.ok_or(MissingSet::Modern)?.to_path_buf();
            Ok(DatDirs {
                classic_dat_dir: (dat_dir != classic).then(|| classic.to_path_buf()),
                dat_dir,
            })
        }
        SetKind::Modern => {
            let dat_dir = modern.ok_or(MissingSet::Modern)?.to_path_buf();
            Ok(DatDirs {
                dat_dir,
                classic_dat_dir: classic.map(Path::to_path_buf),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datset::Iterations;

    #[test]
    fn every_world_needs_the_modern_set_and_an_era_before_throne_of_destiny_the_classic_one_too() {
        let (m, c) = (Path::new("/lib/modern"), Path::new("/lib/classic"));
        // The end of retail, or no era: the Modern set, with the Classic one beside it if chosen.
        for era in [None, Some("eor")] {
            assert_eq!(
                dat_dirs(era, Some(m), None),
                Ok(DatDirs {
                    dat_dir: m.into(),
                    classic_dat_dir: None
                })
            );
            assert_eq!(
                dat_dirs(era, Some(m), Some(c)),
                Ok(DatDirs {
                    dat_dir: m.into(),
                    classic_dat_dir: Some(c.into())
                })
            );
            assert_eq!(dat_dirs(era, None, Some(c)), Err(MissingSet::Modern));
        }
        // Before Throne of Destiny: the Classic set is required.
        let pre = Some("infiltration");
        assert_eq!(dat_dirs(pre, Some(m), None), Err(MissingSet::Classic));
        assert_eq!(
            dat_dirs(pre, Some(m), Some(c)),
            Ok(DatDirs {
                dat_dir: m.into(),
                classic_dat_dir: Some(c.into())
            })
        );
        assert_eq!(
            dat_dirs(pre, None, Some(c)),
            Err(MissingSet::Modern),
            "the Classic set alone does not start: the interface reads the later files"
        );
        assert_eq!(dat_dirs(pre, None, None), Err(MissingSet::Classic));
        // One folder holding both kinds is named once.
        assert_eq!(
            dat_dirs(pre, Some(m), Some(m)),
            Ok(DatDirs {
                dat_dir: m.into(),
                classic_dat_dir: None
            })
        );
    }

    #[test]
    fn classic_sets_are_offered_to_every_world_but_launch_which_is_offered_the_1999_sets() {
        let set = |id: &str, kind| DatSet {
            id: id.into(),
            path: PathBuf::from(id),
            kind,
            origin: DatOrigin::Unassigned,
            files: vec![],
            last_patched_by_server: None,
            created_by_launcher: false,
        };
        let s = LauncherState {
            dat_sets: vec![
                set("m", SetKind::Modern),
                set("c", SetKind::Classic),
                set("o", SetKind::Original),
            ],
            ..Default::default()
        };
        let mut w = World::new("eulmore", "Eulmore");
        let ids = |v: Vec<DatSet>| v.into_iter().map(|d| d.id).collect::<Vec<_>>();
        assert_eq!(ids(dat_sets_for(&s, &w)), ["m"]);
        assert_eq!(ids(classic_sets_for(&s, &w)), ["c"]);
        w.era = Some("infiltration".into());
        assert_eq!(ids(classic_sets_for(&s, &w)), ["c"]);
        w.era = Some("launch".into());
        assert_eq!(ids(dat_sets_for(&s, &w)), ["m"]);
        assert_eq!(ids(classic_sets_for(&s, &w)), ["o"]);
    }

    #[test]
    fn a_launch_world_needs_the_1999_set_beside_the_modern_one() {
        let (m, o) = (Path::new("/m"), Path::new("/o"));
        let mut w = World::new("x", "X");
        w.era = Some("launch".into());
        assert_eq!(required_set_for(&w), SetKind::Original);
        assert_eq!(dat_dirs_for(&w, Some(m), None), Err(MissingSet::Original));
        assert!(MissingSet::Original.to_string().contains("the 1999 files"));
        assert_eq!(
            dat_dirs_for(&w, Some(m), Some(o)),
            Ok(DatDirs {
                dat_dir: m.into(),
                classic_dat_dir: Some(o.into())
            })
        );
        assert_eq!(dat_dirs_for(&w, None, Some(o)), Err(MissingSet::Modern));
    }

    #[test]
    fn the_second_folder_is_the_1999_pair_for_launch_and_the_2005_pair_otherwise() {
        let mut w = World::new("x", "X");
        for (era, kind) in [
            (None, SetKind::Classic),
            (Some("eor"), SetKind::Classic),
            (Some("infiltration"), SetKind::Classic),
            (Some("launch"), SetKind::Original),
        ] {
            w.era = era.map(str::to_owned);
            assert_eq!(pair_kind_for(&w), kind, "{era:?}");
        }
        w.era = None;
        w.world_base = Some("Original".into());
        assert_eq!(pair_kind_for(&w), SetKind::Original, "the base it names");
    }

    /// A set whose files report `it`, with the given origin.
    fn set_reading(id: &str, origin: DatOrigin, it: Iterations) -> DatSet {
        let d = crate::datset::tests::tmp(&format!("choices-{id}"));
        crate::datset::tests::fake_set(&d, it);
        DatSet {
            id: id.into(),
            path: d.clone(),
            kind: SetKind::Modern,
            origin,
            files: crate::datset::tests::scan_dir(&d),
            last_patched_by_server: None,
            created_by_launcher: false,
        }
    }

    fn known_world(list_id: &str, name: &str) -> World {
        let mut w = World::new(crate::serverlist::slug_for(name), name);
        w.list_id = Some(list_id.into());
        crate::known::apply(&mut w);
        w
    }

    #[test]
    fn a_known_world_is_offered_only_the_sets_whose_files_report_its_own() {
        let customdm = Iterations {
            portal: Some(20044),
            cell: Some(20011),
            local: Some(20011),
            highres: Some(497),
        };
        let classicdereth = Iterations {
            portal: Some(2072),
            cell: Some(4),
            local: Some(994),
            highres: Some(497),
        };
        let s = LauncherState {
            dat_sets: vec![
                set_reading("eor", DatOrigin::Shared, Iterations::END_OF_RETAIL),
                set_reading("cdm", DatOrigin::Unassigned, customdm),
                set_reading("cd", DatOrigin::Unassigned, classicdereth),
            ],
            ..Default::default()
        };
        let ids = |v: Vec<DatSet>| v.into_iter().map(|d| d.id).collect::<Vec<_>>();
        let dekarutide = known_world("4db379b0-587a-4775-9b7f-879e0f15ba4b", "Dekarutide");
        assert_eq!(ids(dat_sets_for(&s, &dekarutide)), ["cdm"]);
        assert_eq!(
            default_set_for(&s, &dekarutide, Some("eor")).as_deref(),
            Some("cdm"),
            "a set that does not match is not kept as the choice"
        );
        // GDLE compares portal and cell only, so the local file's count does not matter.
        let seedsow = known_world("394C58D0-885D-466B-B17F-D7E0B96FE3E2", "Seedsow");
        assert_eq!(ids(dat_sets_for(&s, &seedsow)), ["cd"]);
        assert_eq!(files_refused(&seedsow, &s.dat_sets[2]), None);
        assert_eq!(own_set(&s, &seedsow).map(|d| d.id.as_str()), Some("cd"));
        assert!(own_set(&s, &World::new("coldeve", "Coldeve")).is_none());
        // An ordinary world is offered the shared set and the unassigned ones, as before.
        assert_eq!(
            ids(dat_sets_for(&s, &World::new("coldeve", "Coldeve"))),
            ["eor", "cdm", "cd"]
        );
        for d in &s.dat_sets {
            let _ = std::fs::remove_dir_all(&d.path);
        }
    }

    #[test]
    fn a_known_world_with_none_of_its_files_is_offered_nothing_and_a_wrong_set_is_refused() {
        let s = LauncherState {
            dat_sets: vec![set_reading(
                "eor2",
                DatOrigin::Shared,
                Iterations::END_OF_RETAIL,
            )],
            ..Default::default()
        };
        let shores = known_world("3f1f41ec-c7fd-4ed9-b47d-25b0d94219c1", "Unfamiliar Shores");
        assert!(dat_sets_for(&s, &shores).is_empty());
        assert_eq!(default_set_for(&s, &shores, None), None);
        let refusal = set_matches(&shores, &s.dat_sets[0]).unwrap_err();
        assert!(
            refusal.contains("2072/982/994/497")
                && refusal.contains("20044/20011/20011/497")
                && refusal.contains("CustomDM"),
            "{refusal}"
        );
        assert_eq!(set_matches(&World::new("a", "A"), &s.dat_sets[0]), Ok(()));
        // A GDLE world closes the connection on any files but its own; an ACE one may patch them.
        let seedsow = known_world("394C58D0-885D-466B-B17F-D7E0B96FE3E2", "Seedsow");
        let said = files_refused(&seedsow, &s.dat_sets[0]).unwrap();
        assert!(said.contains("February 2005 (ClassicDereth)"), "{said}");
        assert!(own_set(&s, &seedsow).is_none());
        let said = files_refused(&shores, &s.dat_sets[0]).unwrap();
        assert!(said.starts_with("Unfamiliar Shores needs"), "{said}");
        let destiny = known_world("0C4EEC44-a1cc-44b9-84b3-9df3e283e54b", "Dark Destiny");
        let said = files_refused(&destiny, &s.dat_sets[0]).unwrap();
        assert!(said.starts_with("Dark Destiny needs its own"), "{said}");
        let mut gdle = World::new("g", "G");
        gdle.emulator = crate::world::Emulator::Gdle;
        assert_eq!(files_refused(&gdle, &s.dat_sets[0]), None, "nothing said");
        let _ = std::fs::remove_dir_all(&s.dat_sets[0].path);
    }

    #[test]
    fn dark_destiny_takes_its_files_or_a_later_release_of_them() {
        let destiny = known_world("0c4eec44-a1cc-44b9-84b3-9df3e283e54b", "Dark Destiny");
        for (portal, cell, local, ok) in [
            (10084, 10009, Some(10002), true),
            (10091, 10012, Some(10002), true),
            (10083, 10009, Some(10002), false),
            (10084, 10009, None, false),
        ] {
            let files = Iterations {
                portal: Some(portal),
                cell: Some(cell),
                local,
                highres: Some(497),
            };
            let set = set_reading("dark-destiny", DatOrigin::Unassigned, files);
            assert_eq!(
                set_matches(&destiny, &set).is_ok(),
                ok,
                "{portal} {local:?}"
            );
            assert_eq!(files_refused(&destiny, &set).is_none(), ok);
            let _ = std::fs::remove_dir_all(&set.path);
        }
    }

    #[test]
    fn a_known_world_drawn_from_the_later_files_needs_the_modern_set_whatever_its_era() {
        let w = known_world("4db379b0-587a-4775-9b7f-879e0f15ba4b", "Dekarutide");
        assert_eq!(w.era.as_deref(), Some("infiltration"));
        assert_eq!(required_set_for(&w), SetKind::Modern);
        assert_eq!(
            dat_dirs_for(&w, None, Some(Path::new("/c"))),
            Err(MissingSet::Modern)
        );
        assert_eq!(
            dat_dirs_for(&w, Some(Path::new("/m")), Some(Path::new("/c"))),
            Ok(DatDirs {
                dat_dir: "/m".into(),
                classic_dat_dir: Some("/c".into())
            })
        );
        let mut plain = World::new("x", "X");
        plain.era = Some("infiltration".into());
        assert_eq!(required_set_for(&plain), SetKind::Classic);
    }
}
