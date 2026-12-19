//! Compile the Windows resources: the application icon and the version ([`build_version`]).
//!
//! The icon has to be a linked resource rather than a file the client loads, because Explorer,
//! the taskbar and Alt-Tab all read it straight out of the executable before any of our code runs.
//! The other two platforms need no build step either: X11 takes the icon from the window, which
//! `pyreal/desktop/src/platform/window.rs` sets from `assets/pyreal-256.png`, and macOS takes it from the
//! application bundle that `cargo xtask bundle-macos` builds out of `assets/Pyreal.icon` -- a
//! binary run straight out of `target/` is not a bundle there and has no icon, which is the
//! platform's own rule.
//!
//! Change the icon in `assets/pyreal.svg` and run `assets/render-icon.py`.
//!
//! It also names the commit the client is built from ([`build_commit`]) and its build hash
//! ([`build_hash`]).

use std::path::{Path, PathBuf};

#[path = "build_hash.rs"]
mod build_hash;
#[path = "build_version.rs"]
mod build_version;

fn main() {
    if build_commit() | build_hash() {
        watch_head();
    }
    println!("cargo:rustc-check-cfg=cfg(gpu)");
    if std::env::var_os("CARGO_FEATURE_WGPU").is_some() {
        println!("cargo:rustc-cfg=gpu");
    }
    println!("cargo:rerun-if-changed=assets/pyreal.rc");
    println!("cargo:rerun-if-changed=assets/pyreal.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        // The resource script names `pyreal.ico` as its sibling, and the two resource compilers
        // disagree about what a relative name is relative to: the `rc.exe`/`llvm-rc` path runs
        // with the script's own directory as its working directory, the `windres` path (the GNU
        // targets) runs in the crate root. Passing `assets/` as an include directory is what
        // makes the name resolve under both, so a `-gnu` build links the same icon a `-msvc`
        // build does rather than failing on a file it cannot find.
        let assets: PathBuf = [env!("CARGO_MANIFEST_DIR"), "assets"].iter().collect();
        embed_resource::compile(
            "assets/pyreal.rc",
            embed_resource::ParamsIncludeDirs([assets]),
        )
        .manifest_optional()
        .expect("the icon resource must compile");
        version_resource();
        main_stack();
    }
}

/// The main thread's stack, bytes: what Linux and macOS give a program's main thread.
///
/// Windows gives it 1 MB, which 0.5.3's start-up outgrew on a Radeon RX 6800 with Direct3D's
/// removal record on (a reset that week): "thread 'main' has overflowed its stack" before the
/// first frame, while 1.5 MB was already enough.
const MAIN_STACK: u32 = 8 << 20;

/// [`MAIN_STACK`] for the client's executable, under either Windows linker.
fn main_stack() {
    let arg = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        format!("/STACK:{MAIN_STACK}")
    } else {
        format!("-Wl,--stack,{MAIN_STACK}")
    };
    println!("cargo:rustc-link-arg-bin=pyreal={arg}");
}

/// The version resource, written into `OUT_DIR` from the package version and the licence's
/// copyright line, and compiled on its own.
fn version_resource() {
    let licence: PathBuf = [env!("CARGO_MANIFEST_DIR"), "..", "..", "LICENSE"]
        .iter()
        .collect();
    println!("cargo:rerun-if-changed={}", licence.display());
    let text = std::fs::read_to_string(&licence).unwrap_or_default();
    let script = build_version::resource_script(
        env!("CARGO_PKG_VERSION"),
        &build_version::copyright_line(&text),
    );
    let out: PathBuf = [
        std::env::var("OUT_DIR").expect("OUT_DIR"),
        "pyreal_version.rc".into(),
    ]
    .iter()
    .collect();
    std::fs::write(&out, script).expect("the version resource must be written");
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_optional()
        .expect("the version resource must compile");
}

/// `git` in the crate's folder: its trimmed output, or `None` where git cannot say.
fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// The commit the client is built from, as `@report` and `--version` name it:
/// `PYREAL_BUILD_COMMIT` when the packaging names it, else the checkout's own `HEAD` where git can
/// say, so a client built straight from a checkout names its commit too. Whether it asked git.
fn build_commit() -> bool {
    println!("cargo:rerun-if-env-changed=PYREAL_BUILD_COMMIT");
    if std::env::var_os("PYREAL_BUILD_COMMIT").is_some() {
        return false;
    }
    if let Some(commit) = git(&["rev-parse", "--short=12", "HEAD"]) {
        println!("cargo:rustc-env=PYREAL_BUILD_COMMIT={commit}");
    }
    true
}

/// The build hash the performance panel shows ([`build_hash::pick`]), empty without one.
/// Whether it asked git.
fn build_hash() -> bool {
    println!("cargo:rerun-if-env-changed={}", build_hash::ENV);
    let given = std::env::var(build_hash::ENV).ok();
    let mut asked = false;
    let hash = build_hash::pick(given.as_deref(), || {
        asked = true;
        git(&build_hash::GIT_ARGS)
    });
    println!(
        "cargo:rustc-env={}={}",
        build_hash::ENV,
        hash.unwrap_or_default()
    );
    asked
}

/// Built again when `HEAD` moves: `HEAD`, its log (written whenever `HEAD` moves, a commit on its
/// branch too), the branch it names and the packed branches, where each is a file.
fn watch_head() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "logs/HEAD", "packed-refs"]
        .into_iter()
        .map(str::to_owned)
        .chain(branch)
    {
        if let Some(path) = git(&["rev-parse", "--git-path", &name]) {
            let path = here.join(path);
            if path.is_file() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
}
