//! The kept assessments' file: read when a character comes into the world, written once a change
//! has rested and when the character leaves. A save is copied a few answers a frame and written on
//! a thread of its own.
//!
//! What is kept, and for how long, is `pyreal_client_model::appraisal_store`'s.

use pyreal_client_model::appraisal_store::{Owner, Save};
use pyreal_client_model::World;

use crate::app::App;
use crate::background::Queue;
use crate::platform::files;
use crate::shell::Shell;

impl<S: Shell> App<S> {
    /// The file the character in the world keeps its assessments in, in the settings folder.
    pub(crate) fn kept_appraisals_file(&self) -> Option<std::path::PathBuf> {
        self.objects.world.player?;
        let dir = self
            .cfg
            .preferences_file
            .parent()
            .filter(|d| !d.as_os_str().is_empty())?;
        let character = self
            .host_state
            .entered_character
            .as_deref()
            .filter(|s| !s.is_empty())?;
        let address = format!("{}:{}", self.cfg.host, self.cfg.port);
        Some(dir.join(pyreal_client_model::appraisal_store::file_name(
            &address, character,
        )))
    }

    /// The file the account's storage's assessments are in, while an interface keeps them.
    pub(crate) fn account_appraisals_file(&self) -> Option<std::path::PathBuf> {
        let world = &self.objects.world;
        if !world.appraisal.account_kept {
            return None;
        }
        let character = self.kept_appraisals_file()?;
        let account = Some(world.player_system.account.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.cfg.account);
        if account.is_empty() {
            return None;
        }
        let address = format!("{}:{}", self.cfg.host, self.cfg.port);
        Some(
            character.with_file_name(pyreal_client_model::appraisal_store::account_file_name(
                &address, account,
            )),
        )
    }

    /// Read, write and switch the kept assessments' file as the character comes and goes.
    /// `closing`: the client is shutting down, so what is owed is written now.
    pub(crate) fn service_kept_appraisals(&mut self, closing: bool) {
        // The client's own clock's: the system's, or a run's that keeps its own time.
        let wall = self.clock.unix_time().map_or(0, |d| d.as_secs());
        let now = self.timer.local_time;
        let (file, account) = if closing {
            (None, None)
        } else {
            (self.kept_appraisals_file(), self.account_appraisals_file())
        };
        let (world, saves) = (&mut self.objects.world, &mut self.kept_saves);
        world.appraisal.kept.wall = wall;
        world.appraisal.kept.now = now;
        if world.appraisal.kept.file != file {
            world.close_appraisals(Owner::Character);
        }
        hand_on(world.appraisal.kept.pending.take(), saves);
        match file {
            Some(f) if world.appraisal.kept.file.is_none() => {
                // The last save of this very file may still be on its way.
                saves.finish();
                let bytes = files::read(&f).ok();
                world.load_kept_appraisals(f, bytes.as_deref(), wall, now);
            }
            Some(_) => save(world, Owner::Character, now, saves),
            None => {}
        }
        // The account's storage's, the same way.
        world.appraisal.account.wall = wall;
        world.appraisal.account.now = now;
        if world.appraisal.account.file != account {
            world.close_appraisals(Owner::Account);
        }
        hand_on(world.appraisal.account.pending.take(), saves);
        match account {
            Some(f) if world.appraisal.account.file.is_none() => {
                saves.finish();
                let bytes = files::read(&f).ok();
                world.load_account_appraisals(f, bytes.as_deref(), wall, now);
            }
            // One file's save at a time.
            Some(_) if world.appraisal.kept.saving.is_none() => {
                save(world, Owner::Account, now, saves);
            }
            _ => {}
        }
        if closing {
            saves.finish();
        }
    }
}

/// This frame's part of the save `owner`'s file is owed, if it is, begun once the one before is
/// written.
fn save(world: &mut World, owner: Owner, now: f64, saves: &mut Queue<Save>) {
    let store = match owner {
        Owner::Character => &world.appraisal.kept,
        Owner::Account => &world.appraisal.account,
    };
    if store.saving.is_none() && (!store.save_due(now) || saves.busy()) {
        return;
    }
    world.save_appraisals(owner);
    let store = match owner {
        Owner::Character => &mut world.appraisal.kept,
        Owner::Account => &mut world.appraisal.account,
    };
    hand_on(store.pending.take(), saves);
}

fn hand_on(save: Option<Save>, saves: &mut Queue<Save>) {
    if let Some(save) = save {
        saves.send(save, "kept-assessments", |save, _| write(&save));
    }
}

fn write(save: &Save) {
    let made = save.file.parent().map_or(Ok(()), files::make_dirs);
    if let Err(error) = made.and_then(|()| files::write(&save.file, save.to_bytes())) {
        tracing::warn!(%error, "the kept assessments could not be saved");
    }
}
