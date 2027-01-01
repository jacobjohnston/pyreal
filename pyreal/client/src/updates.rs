//! Installing the newer release [`crate::update_check`] found, over the copy this client runs from
//! ([`pyreal_updater`]): where it comes from, and the notice's words for how far it is.

use pyreal_horizon::front_door::{UpdateNotice, UpdateStage};
use pyreal_launch::update::{self, Release};
use pyreal_updater::{Source, Step, Updater};

use crate::update_check::{SOURCE_URL, VERSION};

/// Where the website keeps the releases' files, as a release build names it; none in a local
/// build.
const DOWNLOADS_URL: Option<&str> = option_env!("PYREAL_BUILD_DOWNLOADS_URL");

/// The fingerprint of the key releases are signed with, as a release build names it. Without one
/// nothing is installed from here, and the notice opens the download page.
const UPDATE_KEY: Option<&str> = option_env!("PYREAL_BUILD_UPDATE_KEY");

/// This build's place to update from.
fn source() -> Option<Source> {
    if cfg!(any(target_os = "macos", windows, target_os = "linux")) {
        Source::new(DOWNLOADS_URL, SOURCE_URL, UPDATE_KEY)
    } else {
        None
    }
}

/// The updates of this copy, for a build that installs them: first a swap that stopped halfway is
/// undone, so this is called before the client reads any file it came with.
#[must_use]
pub fn open() -> Option<Updater> {
    let source = source()?;
    let exe = std::env::current_exe().ok()?;
    let dir = pyreal_desktop::folders::default_settings_dir(
        <crate::Pyreal as pyreal_desktop::Product>::SETTINGS_DIR_NAME,
    )?;
    // Without a hold the swap would not wait for this client to close, so it installs nothing.
    let hold = pyreal_updater::enter(&exe, &dir, VERSION)?;
    Some(Updater::open(&exe, Some(source), VERSION, Some(hold)))
}

/// The notice of `release` with the update as far as `updater` has it.
#[must_use]
pub fn notice(release: &Release, updater: Option<&Updater>) -> UpdateNotice {
    let stage = match updater.map(|u| (u, u.step(&release.version))) {
        None => UpdateStage::Page,
        Some((u, Step::Idle)) => match u.can_install() {
            Ok(()) => UpdateStage::Offered,
            Err(_) => UpdateStage::Page,
        },
        Some((_, Step::Downloading { percent })) => UpdateStage::Downloading { percent },
        Some((_, Step::Preparing)) => UpdateStage::Preparing,
        Some((_, Step::Stopping)) => UpdateStage::Stopping,
        Some((_, Step::Ready)) => UpdateStage::Ready,
        Some((_, Step::Failed { why, again })) => UpdateStage::Failed { why, again },
    };
    UpdateNotice {
        version: update::shown(&release.version),
        stage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A build with no key keeps the button that opens the download page, and one with a key
    /// offers the update where it can write.
    #[test]
    fn the_notice_offers_the_update_only_where_it_can_be_installed() {
        let release = Release {
            version: "0.7.0-preview.2".into(),
            url: String::new(),
            prerelease: true,
        };
        let n = notice(&release, None);
        assert_eq!(n.version, "0.7.0 Preview 2");
        assert_eq!(n.stage, UpdateStage::Page);
        let dir = std::env::temp_dir().join(format!("pyreal-updates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = Source::new(Some("https://dl.example.com"), None, Some("ab"));
        let at = |exe: std::path::PathBuf| Updater::open(&exe, source.clone(), "0.6.5", None);
        let here = at(dir.join("pyreal"));
        assert_eq!(notice(&release, Some(&here)).stage, UpdateStage::Offered);
        let gone = at(dir.join("no folder").join("pyreal"));
        assert_eq!(notice(&release, Some(&gone)).stage, UpdateStage::Page);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
