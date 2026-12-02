//! The Import Settings and Export Settings windows' side in the host: the files in the import
//! folder, the file picked read into its report, the import done and undone, and the export
//! written. Nothing changes until the player clicks Import or Export.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pyreal_plugin_api::{PolicyOrigin, WorldPolicy};

use super::bundle::{Part, WorldNames};
use super::export::{self, ExportKind};
use super::import::{self, Plan, Report, Undo};
use super::layout::Files;
use crate::automation::Native;

/// What the import window shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportView {
    /// The files in the import folder, by name.
    pub files: Vec<String>,
    pub picked: Option<String>,
    /// The report of the file picked, before anything is changed.
    pub report: Option<Report>,
    /// Why the file picked could not be read, or what was done.
    pub line: Option<String>,
    /// The import that can be undone, by its file.
    pub undo: Option<String>,
    /// The import folder, to show the player.
    pub folder: Option<PathBuf>,
    /// The character the import goes into, when one is logged in.
    pub into: Option<String>,
}

/// One part of an export, as the window lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRow {
    pub part: Part,
    pub label: String,
    pub count: String,
    pub ticked: bool,
}

/// What the export window shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExportView {
    pub from: String,
    pub kind: ExportKind,
    pub name: String,
    pub rows: Vec<ExportRow>,
    pub left_out: Vec<String>,
    pub never: String,
    /// Where the last export went, or why it failed.
    pub line: Option<String>,
    pub folder: Option<PathBuf>,
}

/// What the windows ask of the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesAsk {
    /// Read this file of the import folder into its report.
    Pick(String),
    Import,
    Undo,
    /// Forget the file picked.
    Cancel,
    Kind(ExportKind),
    Tick(Part, bool),
    Name(String),
    Export,
}

/// The windows' state in the host.
#[derive(Debug, Default)]
pub struct Desk {
    plan: Option<Plan>,
    report: Option<Report>,
    line: Option<String>,
    undo: Option<Undo>,
    /// Files that could not be read: how many times, and when each may be read again.
    refused: BTreeMap<String, (u32, f64)>,
    export_kind: ExportKind,
    ticks: Option<BTreeSet<Part>>,
    export_name: Option<String>,
    export_line: Option<String>,
}

/// What the character's settings and its world know of names.
#[derive(Debug)]
pub struct HostNames<'a> {
    pub native: Option<&'a Native>,
}

impl HostNames<'_> {
    fn catalogue(&self) -> Option<&pyreal_automation::Catalogue> {
        self.native
            .and_then(|n| n.catalogue.as_ref())
            .map(|(_, c)| c.as_ref())
    }

    fn items(&self) -> Vec<(u32, String)> {
        let Some((_, c)) = self.native.and_then(|n| n.built.as_ref()) else {
            return Vec::new();
        };
        c.equipped
            .iter()
            .chain(c.stowed.iter())
            .map(|i| (i.id, i.name.clone()))
            .chain(c.mana_sources.iter().map(|m| (m.id, m.name.clone())))
            .chain(c.restoratives.iter().map(|r| (r.id, r.name.clone())))
            .collect()
    }
}

impl WorldNames for HostNames<'_> {
    fn creature(&self, name: &str) -> Option<bool> {
        self.native
            .and_then(|n| n.weakness.shared.borrow().has_creature(name))
    }

    fn family(&self, name: &str) -> Option<bool> {
        self.catalogue().map(|c| !c.family_named(name).is_empty())
    }

    fn family_of_spell(&self, id: i64) -> Option<String> {
        let c = self.catalogue()?;
        let s = c.spells.get(&u32::try_from(id).ok()?)?;
        c.family(&s.family).map(|f| f.name.clone())
    }

    fn spell_of_family(&self, name: &str) -> Option<i64> {
        let c = self.catalogue()?;
        let key = c.family_named(name).into_iter().next()?;
        c.family(&key)?.spells.first().map(|s| i64::from(*s))
    }

    fn item_name(&self, id: i64) -> Option<String> {
        let id = u32::try_from(id)
            .ok()
            .or_else(|| i32::try_from(id).ok().map(|i| i as u32))?;
        self.items()
            .into_iter()
            .find(|(i, _)| *i == id)
            .map(|(_, n)| n)
    }

    fn item_id(&self, name: &str) -> Option<i64> {
        self.items()
            .into_iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(name))
            // A profile names items by the signed 32-bit number.
            .map(|(i, _)| i64::from(i as i32))
    }
}

/// How long a file that could not be read waits before it is read again, in seconds: the wait
/// a plugin's refused request takes, doubled for each time before.
#[must_use]
pub fn wait_after(times: u32) -> f64 {
    crate::import::REFUSED_WAIT * f64::from(1_u32 << times.saturating_sub(1).min(16))
}

/// The world, policy and settings the windows work with.
#[derive(Debug)]
pub struct Scene<'a> {
    pub native: Option<&'a Native>,
    pub world: &'a str,
    pub policy: &'a WorldPolicy,
    pub origin: &'a PolicyOrigin,
    /// The settings folder, for `export/`.
    pub settings: Option<&'a std::path::Path>,
}

impl Scene<'_> {
    fn files(&self) -> Option<&Files> {
        self.native.and_then(Native::files)
    }

    fn character(&self) -> Option<String> {
        self.native.map(|n| n.character.clone())
    }
}

impl Desk {
    /// The import window's view: `listed` are the host data folder's files, `folder` the import
    /// folder on the disk.
    #[must_use]
    pub fn import_view(
        &self,
        listed: &[String],
        folder: Option<PathBuf>,
        scene: &Scene<'_>,
    ) -> ImportView {
        let mut files: Vec<String> = listed
            .iter()
            .filter_map(|p| p.strip_prefix(crate::import::FOLDER))
            .filter(|p| !p.contains('/'))
            .map(str::to_owned)
            .collect();
        files.sort();
        ImportView {
            files,
            picked: self.plan.as_ref().map(|p| p.file.clone()),
            report: self.report.clone(),
            line: self.line.clone(),
            undo: self.undo.as_ref().map(|u| u.file.clone()),
            folder,
            into: scene.character().map(|c| format!("{c} on {}", scene.world)),
        }
    }

    /// The export window's view.
    #[must_use]
    pub fn export_view(&self, scene: &Scene<'_>) -> ExportView {
        let character = scene.character().unwrap_or_default();
        let empty = super::layout::Doc::default();
        let doc = scene.native.map_or(&empty, Native::doc);
        let sections = export::sections(doc);
        let ticks = self
            .ticks
            .clone()
            .unwrap_or_else(|| export::ticked_at_first(self.export_kind));
        let rows = self
            .export_kind
            .parts()
            .into_iter()
            .map(|p| {
                let n = export::count(&sections, p);
                let count = if p == Part::Shop {
                    format!("{n} {}", if n == 1 { "item" } else { "items" })
                } else {
                    n.to_string()
                };
                let label = if p == Part::Options && self.export_kind == ExportKind::Usd {
                    "Options, by their Virindi Tank names".to_owned()
                } else {
                    p.name().to_owned()
                };
                ExportRow {
                    part: p,
                    label,
                    count,
                    ticked: ticks.contains(&p),
                }
            })
            .collect();
        ExportView {
            from: format!("{character} on {}", scene.world),
            kind: self.export_kind,
            name: self
                .export_name
                .clone()
                .unwrap_or_else(|| export::offered_name(&character, self.export_kind)),
            rows,
            left_out: export::left_out(self.export_kind, &character),
            never: export::NEVER.to_owned(),
            line: self.export_line.clone(),
            folder: scene.settings.map(|s| s.join(export::FOLDER)),
        }
    }

    /// Carry out `ask` at `now` (seconds): `read` gives a file of the import folder's bytes by
    /// its name. Answers whether the character's settings changed, so the engine reads them
    /// again.
    pub fn ask(
        &mut self,
        ask: FilesAsk,
        now: f64,
        scene: &Scene<'_>,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> bool {
        match ask {
            FilesAsk::Pick(name) => {
                self.plan = None;
                self.report = None;
                self.line = None;
                if name.contains(['/', '\\']) || name.starts_with('.') {
                    self.line = Some("That isn't a file in the import folder.".into());
                    return false;
                }
                if let Some((times, until)) = self.refused.get(&name).copied() {
                    if until > now {
                        let secs = (until - now).ceil();
                        self.line = Some(format!(
                            "This file could not be read {}. It can be tried again in {secs} seconds.",
                            if times == 1 { "once".to_owned() } else { format!("{times} times") }
                        ));
                        return false;
                    }
                }
                let Some(bytes) = read(&name) else {
                    self.line = Some("That file is no longer in the import folder.".into());
                    return false;
                };
                let names = HostNames {
                    native: scene.native,
                };
                match import::read(&name, &bytes, &names) {
                    Ok(plan) => {
                        let character = scene.character().unwrap_or_else(|| "No character".into());
                        self.report = Some(import::report(
                            &plan,
                            &character,
                            scene.world,
                            scene.policy,
                            scene.origin,
                            &names,
                        ));
                        self.plan = Some(plan);
                        self.refused.remove(&name);
                    }
                    Err(why) => {
                        let e = self.refused.entry(name).or_insert((0, 0.0));
                        e.0 += 1;
                        e.1 = now + wait_after(e.0);
                        self.line = Some(why);
                    }
                }
                false
            }
            FilesAsk::Cancel => {
                self.plan = None;
                self.report = None;
                self.line = None;
                false
            }
            FilesAsk::Import => {
                let (Some(plan), Some(f)) = (self.plan.take(), scene.files()) else {
                    self.line = Some("Log in with the character to import into first.".into());
                    return false;
                };
                let mut seed = super::seed::SeedFile::for_world(&f.root, &f.world);
                let seed_path = seed.path.clone();
                match import::apply(&plan, f, &mut seed, &seed_path) {
                    Ok(undo) => {
                        self.line = Some(format!(
                            "{} was imported. The file isn't changed; Pyreal keeps its own copy.",
                            plan.file
                        ));
                        self.undo = Some(undo);
                        self.report = None;
                        true
                    }
                    Err(e) => {
                        self.line = Some(format!("Nothing was imported: {e}"));
                        self.plan = Some(plan);
                        false
                    }
                }
            }
            FilesAsk::Undo => {
                let Some(undo) = self.undo.take() else {
                    return false;
                };
                match undo.restore() {
                    Ok(()) => {
                        self.line = Some(format!(
                            "The import of {} was undone. The settings are as they were before it.",
                            undo.file
                        ));
                        true
                    }
                    Err(e) => {
                        self.line = Some(format!("The import could not be undone: {e}"));
                        self.undo = Some(undo);
                        false
                    }
                }
            }
            FilesAsk::Kind(k) => {
                if k != self.export_kind {
                    self.export_kind = k;
                    self.ticks = None;
                    if let Some(n) = &mut self.export_name {
                        let stem = n.rsplit_once('.').map_or(n.as_str(), |(s, _)| s).to_owned();
                        *n = format!("{stem}.{}", k.extension());
                    }
                }
                false
            }
            FilesAsk::Tick(p, on) => {
                let t = self
                    .ticks
                    .get_or_insert_with(|| export::ticked_at_first(self.export_kind));
                if on {
                    t.insert(p);
                } else {
                    t.remove(&p);
                }
                false
            }
            FilesAsk::Name(n) => {
                self.export_name = Some(n.chars().filter(|c| !c.is_control()).take(80).collect());
                false
            }
            FilesAsk::Export => {
                let (Some(n), Some(settings)) = (scene.native, scene.settings) else {
                    self.export_line = Some("Log in with the character to export first.".into());
                    return false;
                };
                let ticks = self
                    .ticks
                    .clone()
                    .unwrap_or_else(|| export::ticked_at_first(self.export_kind));
                let names = HostNames { native: Some(n) };
                let text = export::text(n.doc(), self.export_kind, &ticks, &names);
                let name = self
                    .export_name
                    .clone()
                    .unwrap_or_else(|| export::offered_name(&n.character, self.export_kind));
                self.export_line = Some(
                    match export::save(
                        &settings.join(export::FOLDER),
                        &name,
                        self.export_kind,
                        &text,
                    ) {
                        Ok(p) => format!(
                            "Exported to {} in the export folder.",
                            p.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        Err(e) => format!("Nothing was exported: {e}"),
                    },
                );
                false
            }
        }
    }
}
