//! Where an installed client is, what it is made of, and whether it can be replaced there.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// What an install is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A Mac app bundle, replaced whole.
    Bundle,
    /// A folder the release was unpacked into, which can hold the player's own files too.
    Folder,
}

/// Why an update can't be installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// The build names no place to download from, or no key.
    NotOffered,
    /// The Mac runs the app from a disk image, or from the place it moves an app to that was never
    /// dragged out of its download.
    NotInstalled,
    /// The player can't write where the client is.
    ReadOnly,
}

/// An installed client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Install {
    pub kind: Kind,
    /// The app bundle, or the folder the program is in.
    pub root: PathBuf,
    /// The program's path below `root`.
    pub program: PathBuf,
}

/// The bundle or folder `exe` is the program of.
#[must_use]
pub fn root_of(exe: &Path) -> PathBuf {
    bundle_of(exe).unwrap_or_else(|| exe.parent().unwrap_or(Path::new(".")).to_path_buf())
}

/// The bundle `exe` is the program of, `X.app` for `X.app/Contents/MacOS/X`.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent().filter(|d| d.ends_with("Contents/MacOS"))?;
    let app = macos.parent()?.parent()?;
    app.extension()
        .is_some_and(|x| x == "app")
        .then(|| app.to_path_buf())
}

impl Install {
    /// The install `exe` is the program of.
    ///
    /// # Errors
    /// What stops it.
    pub fn of(exe: &Path) -> Result<Self, Blocked> {
        let root = root_of(exe);
        let kind = if bundle_of(exe).is_some() {
            Kind::Bundle
        } else {
            Kind::Folder
        };
        if exe
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
        {
            return Err(Blocked::NotInstalled);
        }
        let program = exe
            .strip_prefix(&root)
            .map_err(|_| Blocked::ReadOnly)?
            .to_path_buf();
        Ok(Self {
            kind,
            root,
            program,
        })
    }

    /// Whether the player can write where the client is; trying is the only sure test.
    ///
    /// # Errors
    /// What stops it.
    pub fn writable(&self) -> Result<(), Blocked> {
        let work = self.work_dir();
        if work.is_dir() {
            return Ok(());
        }
        match std::fs::create_dir(&work) {
            Ok(()) => {
                let _ = std::fs::remove_dir(&work);
                Ok(())
            }
            Err(e)
                if self.kind == Kind::Bundle
                    && e.kind() == std::io::ErrorKind::ReadOnlyFilesystem =>
            {
                Err(Blocked::NotInstalled)
            }
            Err(_) => Err(Blocked::ReadOnly),
        }
    }

    /// The folder an update is prepared in: on the install's own disk, so its files move into
    /// place whole.
    #[must_use]
    pub fn work_dir(&self) -> PathBuf {
        match self.kind {
            Kind::Folder => self.root.join(".pyreal-update"),
            Kind::Bundle => {
                let name = self.root.file_stem().unwrap_or_default().to_string_lossy();
                self.root.with_file_name(format!(".{name}-update"))
            }
        }
    }

    /// The installed program.
    #[must_use]
    pub fn program_path(&self) -> PathBuf {
        self.root.join(&self.program)
    }

    /// The program of a release unpacked in `dir`.
    #[must_use]
    pub fn program_in(&self, dir: &Path) -> PathBuf {
        match self.kind {
            Kind::Folder => dir.join(PROGRAM),
            Kind::Bundle => dir.join("Pyreal.app/Contents/MacOS/Pyreal"),
        }
    }
}

/// The program's name in a release that is a folder.
pub const PROGRAM: &str = if cfg!(windows) {
    "Pyreal.exe"
} else {
    "pyreal"
};

/// The name of this system's file of the release `version`, as `cargo xtask package` names it.
#[must_use]
pub fn release_file(version: &str) -> Option<String> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(format!("Pyreal-{version}-macos-aarch64.dmg"))
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some(format!("pyreal-{version}-windows-x86_64.zip"))
    } else if cfg!(target_os = "linux") {
        let arch = std::env::consts::ARCH;
        Some(format!("pyreal-{version}-linux-{arch}.tar.gz"))
    } else {
        None
    }
}
