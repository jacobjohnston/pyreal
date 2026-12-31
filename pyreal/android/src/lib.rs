//! The Android app's library: the entry point NativeActivity loads, which chooses the folders and
//! starts the client.
//!
//! **Depends on** the desktop client (`pyreal-client`), which it runs, the desktop host
//! (`pyreal-desktop`), which it hands the activity, the engine (`pyreal-engine`), told where the
//! window is, and the input (`pyreal-input`), given the on-screen keyboard. **Used by** the APK
//! alone, which `package.sh` puts together.
//!
//! **Must never** hold anything of the game or its interface: it is apart from the client only
//! because an entry point exported unmangled needs what the workspace's lints forbid.
//!
//! Android has no command line and no home folder. The settings are in the app's internal storage
//! (`$XDG_CONFIG_HOME/pyreal`); the game files and the base art pack are in its external folder, where
//! `adb push` reaches them (`files/dat` and `files/base-pack.dat`), and errors and panics go to
//! `startup.log` beside them.
#![cfg(target_os = "android")]

use std::io::Write;

use pyreal_desktop::AndroidApp;

// NativeActivity's glue calls this by name, so it is exported unmangled.
#[no_mangle]
fn android_main(app: AndroidApp) {
    let internal = app
        .internal_data_path()
        .unwrap_or_else(|| "/data/local/tmp".into());
    let external = app.external_data_path().unwrap_or_else(|| internal.clone());
    let log_path = external.join("startup.log");
    let log = |line: &str| {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            let _ = writeln!(f, "{line}");
        }
    };
    log("android_main: starting Pyreal");
    std::env::set_var("HOME", &internal);
    std::env::set_var("XDG_CONFIG_HOME", internal.join("config"));
    std::env::set_var("PYREAL_BASE_PACK", external.join("base-pack.dat"));
    // Saved passwords in the app's private storage (`passwords` module).
    passwords::install(internal.join("passwords"));
    // Adreno 750 (Legion Tab): its driver loses the device on the ray-query pipelines, so they stay
    // off (Pyreal's own switch for a driver that mishandles them: no lamp shadows).
    std::env::set_var("PYREAL_NO_RAY_QUERIES", "1");
    std::panic::set_hook(Box::new({
        let log_path = log_path.clone();
        move |info| {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)
            {
                let _ = writeln!(f, "panic: {info}");
            }
        }
    }));
    // A game keeps the screen on while it is in front (the tablet's sleep timer turned it off).
    app.set_window_flags(
        pyreal_desktop::WindowManagerFlags::KEEP_SCREEN_ON,
        pyreal_desktop::WindowManagerFlags::empty(),
    );
    // Where the window is now, for the presentation to make its surface again on a new one.
    let _ = pyreal_engine::gpu::ANDROID_WINDOW.set(Box::new({
        let app = app.clone();
        move || app.native_window().map(|w| w.ptr().cast())
    }));
    // The on-screen keyboard, shown while a text box has the keyboard (the shell's text focus).
    let _ = pyreal_input::SOFT_KEYBOARD.set(Box::new({
        let app = app.clone();
        move |show| {
            if show {
                app.show_soft_input(true);
            } else {
                app.hide_soft_input(true);
            }
        }
    }));
    let _ = pyreal_desktop::ANDROID_APP.set(app);
    // --log-file: the full log beside the settings (pyreal.log), since Android drops stderr.
    let argv = vec![
        "--dat-dir".to_owned(),
        external.join("dat").to_string_lossy().into_owned(),
        "--log-file".to_owned(),
    ];
    log(&format!("android_main: arguments {argv:?}"));
    match std::panic::catch_unwind(|| pyreal_client::android_entry::run_from(argv)) {
        Ok(Ok(())) => log("android_main: Pyreal ended"),
        Ok(Err(e)) => log(&format!("android_main: Pyreal stopped: {e}")),
        Err(_) => log("android_main: Pyreal panicked (see the panic line above)"),
    }
}

/// The saved passwords, in a file in the app's private storage (no other app
/// reads it), since Android has no secret store the keyring crate reaches. Each line a name and its
/// secret, both in hex.
///
/// TODO: they are not encrypted. A rooted device, or `adb` with a debuggable build, reads them. A
/// key in Android's Keystore (`AndroidKeyStore`, reached over JNI) would close that; passwords
/// saved before then have to be read once in this form and written again. Worth deciding before
/// the app goes to players.
mod passwords {
    use std::any::Any;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    use keyring::credential::{
        Credential, CredentialApi, CredentialBuilder, CredentialBuilderApi, CredentialPersistence,
    };

    static FILE: OnceLock<PathBuf> = OnceLock::new();
    static LOCK: Mutex<()> = Mutex::new(());

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn unhex(s: &str) -> Option<Vec<u8>> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
            .collect()
    }

    fn load() -> BTreeMap<String, Vec<u8>> {
        let Some(path) = FILE.get() else {
            return BTreeMap::new();
        };
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once(' ')?;
                Some((String::from_utf8(unhex(k)?).ok()?, unhex(v)?))
            })
            .collect()
    }

    fn save(map: &BTreeMap<String, Vec<u8>>) -> keyring::Result<()> {
        let Some(path) = FILE.get() else {
            return Ok(());
        };
        let text: String = map
            .iter()
            .map(|(k, v)| format!("{} {}\n", hex(k.as_bytes()), hex(v)))
            .collect();
        // Beside it first, then in its place: Android may end the app at any moment.
        let new = path.with_extension("new");
        std::fs::write(&new, text)
            .and_then(|()| std::fs::rename(&new, path))
            .map_err(|e| keyring::Error::PlatformFailure(Box::new(e)))
    }

    #[derive(Debug)]
    struct Saved(String);

    impl CredentialApi for Saved {
        fn set_secret(&self, secret: &[u8]) -> keyring::Result<()> {
            let _held = LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut map = load();
            map.insert(self.0.clone(), secret.to_vec());
            save(&map)
        }

        fn get_secret(&self) -> keyring::Result<Vec<u8>> {
            let _held = LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            load().remove(&self.0).ok_or(keyring::Error::NoEntry)
        }

        fn delete_credential(&self) -> keyring::Result<()> {
            let _held = LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut map = load();
            if map.remove(&self.0).is_none() {
                return Err(keyring::Error::NoEntry);
            }
            save(&map)
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    #[derive(Debug)]
    struct Store;

    impl CredentialBuilderApi for Store {
        fn build(
            &self,
            _target: Option<&str>,
            service: &str,
            user: &str,
        ) -> keyring::Result<Box<Credential>> {
            Ok(Box::new(Saved(format!("{service}\u{1f}{user}"))))
        }

        fn as_any(&self) -> &dyn Any {
            self
        }

        fn persistence(&self) -> CredentialPersistence {
            CredentialPersistence::UntilDelete
        }
    }

    /// The keyring crate's store from now on: the file `path`.
    pub fn install(path: PathBuf) {
        let _ = FILE.set(path);
        keyring::set_default_credential_builder(Box::new(Store) as Box<CredentialBuilder>);
    }
}
