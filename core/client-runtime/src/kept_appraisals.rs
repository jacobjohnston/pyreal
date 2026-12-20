//! The kept assessments' file: read when a character comes into the world, written once a change
//! has rested and when the character leaves.
//!
//! What is kept, and for how long, is `pyreal_client_model::appraisal_store`'s.

use crate::app::App;
use crate::platform::files;
use crate::shell::Shell;

impl<S: Shell> App<S> {
    /// The file the character in the world keeps its assessments in, in the settings folder.
    fn kept_appraisals_file(&self) -> Option<std::path::PathBuf> {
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
    fn account_appraisals_file(&self) -> Option<std::path::PathBuf> {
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
        let world = &mut self.objects.world;
        world.appraisal.kept.wall = wall;
        world.appraisal.kept.now = now;
        if world.appraisal.kept.file != file {
            world.close_kept_appraisals();
        }
        if let Some((path, bytes)) = world.appraisal.kept.pending.take() {
            write(&path, &bytes);
        }
        match file {
            Some(f) if world.appraisal.kept.file.is_none() => {
                let bytes = files::read(&f).ok();
                world.load_kept_appraisals(f, bytes.as_deref(), wall, now);
            }
            Some(f) if world.appraisal.kept.save_due(now) => {
                let bytes = world.kept_appraisals_bytes();
                write(&f, &bytes);
            }
            _ => {}
        }
        // The account's storage's, the same way.
        world.appraisal.account.wall = wall;
        world.appraisal.account.now = now;
        if world.appraisal.account.file != account {
            world.close_account_appraisals();
        }
        if let Some((path, bytes)) = world.appraisal.account.pending.take() {
            write(&path, &bytes);
        }
        match account {
            Some(f) if world.appraisal.account.file.is_none() => {
                let bytes = files::read(&f).ok();
                world.load_account_appraisals(f, bytes.as_deref(), wall, now);
            }
            Some(f) if world.appraisal.account.save_due(now) => {
                let bytes = world.account_appraisals_bytes();
                write(&f, &bytes);
            }
            _ => {}
        }
    }
}

fn write(path: &std::path::Path, bytes: &[u8]) {
    let written = path
        .parent()
        .map_or(Ok(()), files::make_dirs)
        .and_then(|()| files::write(path, bytes));
    if let Err(error) = written {
        tracing::warn!(%error, "the kept assessments could not be saved");
    }
}
