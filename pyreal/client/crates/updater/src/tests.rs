//! Releases made here, served from this computer and swapped in a scratch folder.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::fetch::{self, Web};
use crate::place::{Install, Kind, PROGRAM};
use crate::swap::{self, Found, Plan};
use crate::{in_use, sums, unpack, Source};
#[cfg(target_os = "linux")]
use crate::{Progress, Step, Updater};

/// A folder of this test's own, removed after it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("pyreal-updater-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// What the server does wrong, one answer at a time.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    /// Sends half of what it said and hangs up.
    Drop,
    /// Sends the whole file, whatever part was asked.
    Whole,
    Error,
}

/// Serves `files` by path, with `faults` done first to the archives; gives the address.
fn serve(files: BTreeMap<String, Vec<u8>>, faults: Vec<Fault>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let faults = Arc::new(Mutex::new(faults));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let first = lines.next().unwrap().unwrap();
            let path = first.split(' ').nth(1).unwrap().to_owned();
            let mut range = None;
            for line in lines.map_while(Result::ok).take_while(|l| !l.is_empty()) {
                let line = line.to_ascii_lowercase();
                if let Some(r) = line.strip_prefix("range: bytes=") {
                    let (a, b) = r.split_once('-').unwrap();
                    range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                }
            }
            let Some(body) = files.get(&path) else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            };
            let fault = range.and_then(|_| {
                let mut f = faults.lock().unwrap();
                (!f.is_empty()).then(|| f.remove(0))
            });
            let all = body.len();
            let (status, extra, part) = match (range, fault) {
                (_, Some(Fault::Error)) => ("500 Oops", String::new(), &body[..0]),
                (None, _) | (_, Some(Fault::Whole)) => ("200 OK", String::new(), &body[..]),
                (Some((a, _)), _) if a >= all => (
                    "416 No",
                    format!("Content-Range: bytes */{all}\r\n"),
                    &body[..0],
                ),
                (Some((a, b)), _) => {
                    let b = b.min(all - 1);
                    (
                        "206 Part",
                        format!("Content-Range: bytes {a}-{b}/{all}\r\n"),
                        &body[a..=b],
                    )
                }
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                part.len()
            );
            let sent = if fault == Some(Fault::Drop) {
                &part[..part.len() / 2]
            } else {
                part
            };
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(sent);
        }
    });
    base
}

fn web() -> Web {
    let mut web = Web::new("0.1.0", false);
    web.pause = Duration::ZERO;
    web
}

fn download(base: &str, paths: &[&str], to: &Path) -> Result<String, String> {
    let urls: Vec<String> = paths.iter().map(|p| format!("{base}{p}")).collect();
    fetch::file(
        &web(),
        &urls,
        to,
        &AtomicU64::new(0),
        &AtomicU64::new(0),
        &AtomicBool::new(false),
    )
}

fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    sums::hex(&Sha256::digest(bytes))
}

#[test]
fn a_download_carries_on_after_a_drop_an_error_and_a_whole_answer() {
    let dir = Scratch::new("fetch");
    let big: Vec<u8> = (0..20_000_003_u32).map(|i| (i % 251) as u8).collect();
    let base = serve(
        BTreeMap::from([("/a".into(), big.clone())]),
        vec![Fault::Drop, Fault::Error, Fault::Drop, Fault::Whole],
    );
    let to = dir.0.join("a");
    assert_eq!(download(&base, &["/a"], &to), Ok(sha(&big)));
    assert_eq!(std::fs::read(&to).unwrap(), big);
    // What is there already is not asked for again, and a part of it is carried on from.
    assert_eq!(download(&base, &["/a"], &to), Ok(sha(&big)));
    std::fs::write(&to, &big[..5_000_000]).unwrap();
    assert_eq!(download(&base, &["/gone", "/a"], &to), Ok(sha(&big)));
}

#[test]
fn a_download_that_brings_nothing_fails_in_words() {
    let dir = Scratch::new("fetch-fails");
    let base = serve(
        BTreeMap::from([("/a".into(), vec![1; 10])]),
        vec![Fault::Error; 50],
    );
    let to = dir.0.join("a");
    let said = download(&base, &["/a"], &to).unwrap_err();
    assert!(said.contains("internet connection"), "{said}");
    let said = download(&base, &["/gone"], &to).unwrap_err();
    assert!(said.contains("missing"), "{said}");
}

#[test]
fn only_the_key_s_own_signature_passes() {
    let (secret, public) = sums::new_key().unwrap();
    let (_, other) = sums::new_key().unwrap();
    let signature = sums::sign(b"sums", &secret).unwrap();
    let check = |bytes: &[u8], sig: &str, key: &str| sums::verify(bytes, sig.as_bytes(), key);
    assert_eq!(check(b"sums", &format!("{signature}\n"), &public), Ok(()));
    assert!(check(b"sums.", &signature, &public).is_err());
    assert!(check(b"sums", &signature, &other).is_err());
    assert!(check(b"sums", "", &public).is_err());
    assert!(check(b"sums", "zz", &public).is_err());
    assert!(check(b"sums", &signature, "").is_err());
    assert_eq!(sums::fingerprint_of(&secret), Ok(public.clone()));
    // Cut short, one digit changed in the public half or in the signature, or a part of another's.
    assert!(check(b"sums", &signature[..3000], &public).is_err());
    for at in [10, signature.len() - 10] {
        let digit = if &signature[at..=at] == "0" { "1" } else { "0" };
        let mut changed = signature.clone();
        changed.replace_range(at..=at, digit);
        assert!(check(b"sums", &changed, &public).is_err());
    }
    let (stranger, _) = sums::new_key().unwrap();
    let theirs = sums::sign(b"sums", &stranger).unwrap();
    let mixed = format!("{}{}", &signature[..1952 * 2], &theirs[1952 * 2..]);
    assert!(check(b"sums", &mixed, &public).is_err());
}

/// A tarball as `cargo xtask package` writes one.
fn tarball(files: &[(&str, &str, u32)]) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    for (name, text, mode) in files {
        let mut head = [0u8; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[100..107].copy_from_slice(format!("{mode:07o}").as_bytes());
        head[124..135].copy_from_slice(format!("{:011o}", text.len()).as_bytes());
        head[156] = if name.ends_with('/') { b'5' } else { b'0' };
        gz.write_all(&head).unwrap();
        gz.write_all(text.as_bytes()).unwrap();
        gz.write_all(&vec![0; text.len().next_multiple_of(512) - text.len()])
            .unwrap();
    }
    gz.write_all(&[0; 1024]).unwrap();
    gz.finish().unwrap()
}

fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn folder(root: &Path) -> Install {
    Install {
        kind: Kind::Folder,
        root: root.to_path_buf(),
        program: PROGRAM.into(),
    }
}

#[test]
fn a_release_unpacks_without_its_top_folder_and_nothing_leaves_it() {
    let dir = Scratch::new("unpack");
    let install = folder(&dir.0);
    let new = dir.0.join("new");
    let program = format!("Pyreal/{PROGRAM}");
    for (name, bytes) in [
        (
            "r.tar.gz",
            tarball(&[
                ("Pyreal/", "", 0o755),
                (&program, "program", 0o755),
                ("Pyreal/licenses/a.txt", "a", 0o644),
            ]),
        ),
        (
            "r.zip",
            zipped(&[(&program, "program"), ("Pyreal/licenses/a.txt", "a")]),
        ),
    ] {
        let archive = dir.0.join(name);
        std::fs::write(&archive, bytes).unwrap();
        let files = unpack::release(&archive, &new, &install).unwrap();
        assert_eq!(
            files,
            [PathBuf::from(PROGRAM), PathBuf::from("licenses/a.txt")]
        );
        assert_eq!(read(&new.join(PROGRAM)).as_deref(), Some("program"));
        assert_eq!(read(&new.join("licenses/a.txt")).as_deref(), Some("a"));
    }
    for odd in ["Pyreal/../../x", "/etc/x", "../x"] {
        for (name, bytes) in [
            ("o.tar.gz", tarball(&[(odd, "x", 0o644)])),
            ("o.zip", zipped(&[(odd, "x")])),
        ] {
            let archive = dir.0.join(name);
            std::fs::write(&archive, bytes).unwrap();
            assert!(unpack::release(&archive, &new, &install).is_err(), "{odd}");
        }
    }
    let archive = dir.0.join("cut.tar.gz");
    let whole = tarball(&[(&program, &"program".repeat(1000), 0o755)]);
    std::fs::write(&archive, &whole[..whole.len() / 2]).unwrap();
    assert!(unpack::release(&archive, &new, &install).is_err());
}

/// An install of version 0.1.0 with the player's own files in it, and 0.2.0 ready beside it.
fn ready(name: &str) -> (Scratch, Plan) {
    let dir = Scratch::new(name);
    let root = dir.0.join("Pyreal");
    for (name, text) in [
        (PROGRAM, "old program"),
        ("base-pack.dat", "old pack"),
        ("README.txt", "old readme"),
        ("client_portal.dat", "mine"),
        ("UserPreferences.ini", "mine"),
        ("plugins/mine/plugin.toml", "mine"),
    ] {
        put(&root.join(name), text);
    }
    let install = folder(&root);
    let new = install.work_dir().join(swap::NEW_DIR);
    let names = [PROGRAM, "base-pack.dat", "README.txt", "licenses/new.txt"];
    for name in names {
        put(&new.join(name), &format!("new {name}"));
    }
    let plan = Plan::new(
        &install,
        "0.1.0",
        "0.2.0",
        names.iter().map(PathBuf::from).collect(),
    );
    plan.save().unwrap();
    (dir, plan)
}

fn assert_mine_is_untouched(root: &Path) {
    for name in [
        "client_portal.dat",
        "UserPreferences.ini",
        "plugins/mine/plugin.toml",
    ] {
        assert_eq!(read(&root.join(name)).as_deref(), Some("mine"), "{name}");
    }
}

fn assert_old(root: &Path) {
    assert_eq!(read(&root.join(PROGRAM)).as_deref(), Some("old program"));
    assert_eq!(
        read(&root.join("base-pack.dat")).as_deref(),
        Some("old pack")
    );
    assert_eq!(
        read(&root.join("README.txt")).as_deref(),
        Some("old readme")
    );
    assert_eq!(read(&root.join("licenses/new.txt")), None);
    assert_mine_is_untouched(root);
}

fn assert_new(root: &Path) {
    for name in [PROGRAM, "base-pack.dat", "README.txt", "licenses/new.txt"] {
        assert_eq!(read(&root.join(name)), Some(format!("new {name}")));
    }
    assert_mine_is_untouched(root);
}

/// This test program, which ends well or with a failure.
fn ends(well: bool) -> std::io::Result<std::process::Child> {
    Command::new(std::env::current_exe()?)
        .arg(if well { "--list" } else { "--no-such-switch" })
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
}

const SOON: Duration = Duration::from_millis(300);
const LATER: Duration = Duration::from_secs(30);

#[test]
fn a_swap_replaces_the_release_s_files_and_leaves_the_player_s() {
    let (_dir, plan) = ready("swap");
    let root = plan.install.root.clone();
    let mark = plan.install.work_dir().join("started");
    let ok = swap::finish_using(&plan, SOON, LATER, |_| {
        assert_new(&root);
        // The new client's first screen.
        std::fs::write(&mark, b"")?;
        ends(true)
    });
    assert!(ok);
    assert_new(&root);
    assert_eq!(swap::found(&plan.install, "0.2.0"), Found::Updated);
    swap::clean(&plan.install);
    assert!(!plan.install.work_dir().exists());
}

#[test]
fn a_new_version_that_ends_as_it_starts_is_swapped_back() {
    let (_dir, plan) = ready("rollback");
    let starts = AtomicUsize::new(0);
    let ok = swap::finish_using(&plan, SOON, LATER, |_| {
        // The new one fails; the old one is started after it.
        ends(starts.fetch_add(1, Ordering::Relaxed) > 0)
    });
    assert!(!ok);
    assert_eq!(starts.load(Ordering::Relaxed), 2);
    assert_old(&plan.install.root);
    let Found::Failed(why) = swap::found(&plan.install, "0.1.0") else {
        panic!("the old client is not told");
    };
    assert!(why.contains("closed as it started"), "{why}");
}

#[test]
fn a_swap_waits_for_the_clients_to_close_and_changes_nothing_when_one_does_not() {
    let (dir, mut plan) = ready("open");
    let lock = dir.0.join("running.lock");
    plan.lock = Some(lock.clone());
    let client = in_use::InUse::hold(&lock, SOON).unwrap();
    assert!(!swap::finish_using(&plan, SOON, LATER, |_| ends(true)));
    assert_old(&plan.install.root);
    assert_eq!(
        swap::found(&plan.install, "0.1.0"),
        Found::Ready("0.2.0".into())
    );
    let waiting = std::thread::spawn(move || {
        std::thread::sleep(SOON);
        drop(client);
    });
    assert!(swap::finish_using(&plan, LATER, LATER, |_| ends(true)));
    waiting.join().unwrap();
    assert_new(&plan.install.root);
}

#[test]
fn a_client_knows_whether_another_runs() {
    let dir = Scratch::new("alone");
    let lock = dir.0.join("running/x.lock");
    let mut first = in_use::InUse::hold(&lock, SOON).unwrap();
    assert!(first.alone());
    let second = in_use::InUse::hold(&lock, SOON).unwrap();
    assert!(!first.alone());
    drop(second);
    assert!(first.alone());
    assert!(
        in_use::closed(&lock, SOON).is_err(),
        "the first still holds it"
    );
}

/// Stopped after any number of its moves, going forward or back, the install comes back whole.
#[test]
fn a_swap_stopped_anywhere_is_undone_by_the_next_start() {
    let names = ["base-pack.dat", "README.txt", "licenses/new.txt"];
    for moves in 0..=5 {
        for undone in [false, true] {
            let (_dir, plan) = ready("halfway");
            let (root, work) = (plan.install.root.clone(), plan.install.work_dir());
            let (new, old) = (work.join("new"), work.join("old"));
            put(&work.join("swapping"), "");
            put(&old.join(PROGRAM), "old program");
            let mut steps: Vec<(PathBuf, PathBuf)> = Vec::new();
            for name in names {
                if root.join(name).exists() {
                    steps.push((root.join(name), old.join(name)));
                }
                steps.push((new.join(name), root.join(name)));
            }
            assert_eq!(steps.len(), 5);
            for (from, to) in &steps[..moves] {
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::rename(from, to).unwrap();
            }
            if undone && moves >= 2 {
                // The first file is back already, and the undoing stopped there.
                std::fs::rename(root.join(names[0]), new.join(names[0])).unwrap();
                std::fs::rename(old.join(names[0]), root.join(names[0])).unwrap();
            }
            swap::recover(&plan.install, "0.1.0").unwrap();
            assert_old(&root);
            assert!(!swap::halfway(&plan.install));
            assert!(matches!(
                swap::found(&plan.install, "0.1.0"),
                Found::Failed(_)
            ));
        }
    }
    // Once the program is the new one, all of it is.
    let (_dir, plan) = ready("halfway-done");
    put(&plan.install.work_dir().join("swapping"), "");
    swap::recover(&plan.install, "0.2.0").unwrap();
    assert_eq!(swap::found(&plan.install, "0.2.0"), Found::Updated);
}

#[test]
fn an_update_left_by_another_version_is_thrown_away() {
    let (_dir, plan) = ready("stale");
    assert_eq!(swap::found(&plan.install, "0.3.0"), Found::Nothing);
    assert!(!plan.install.work_dir().exists());
}

/// The whole of it, from a release on a server to an update that waits for a restart, and what
/// each wrong release does.
#[cfg(target_os = "linux")]
#[test]
fn a_signed_release_is_made_ready_and_a_wrong_one_is_refused() {
    let (secret, key) = sums::new_key().unwrap();
    let says = |v: &str| format!("#!/bin/sh\necho 'pyreal {v}'\n");
    let file = crate::place::release_file("0.2.0").unwrap();
    let release = |program: &str, listed: Option<&[u8]>, secret: &str| {
        let tar = tarball(&[("Pyreal/pyreal", program, 0o755)]);
        let sums = format!("{}  {file}\n", sha(listed.unwrap_or(&tar)));
        let signature = sums::sign(sums.as_bytes(), secret).unwrap();
        BTreeMap::from([
            (format!("/v0.2.0/{file}"), tar),
            ("/v0.2.0/SHA256SUMS".to_owned(), sums.into_bytes()),
            ("/v0.2.0/SHA256SUMS.sig".to_owned(), signature.into_bytes()),
        ])
    };
    let (stranger, _) = sums::new_key().unwrap();
    for (files, want) in [
        (release(&says("0.2.0"), None, &secret), Ok(())),
        (release(&says("0.2.0"), None, &stranger), Err("checked")),
        (release(&says("0.2.0"), Some(b"x"), &secret), Err("damaged")),
        (
            release(&says("0.1.9"), None, &secret),
            Err("does not start"),
        ),
        (
            release("#!/bin/sh\nexit 1\n", None, &secret),
            Err("does not start"),
        ),
    ] {
        let dir = Scratch::new("prepare");
        put(&dir.0.join("pyreal"), "old");
        let install = folder(&dir.0);
        let source = Source {
            bases: vec![serve(files, Vec::new())],
            key: key.clone(),
        };
        let got = crate::prepare(
            &install,
            &source,
            &web(),
            "0.1.0",
            "0.2.0",
            &Progress::default(),
        );
        match want {
            Ok(()) => {
                got.unwrap();
                let u = Updater::open(&dir.0.join("pyreal"), Some(source), "0.1.0", None);
                assert_eq!(u.step("0.2.0"), Step::Ready);
                assert_eq!(u.step("0.3.0"), Step::Idle, "a newer one is downloaded");
            }
            Err(words) => {
                let said = got.unwrap_err();
                assert!(said.contains(words), "{said}");
                assert!(!install.work_dir().join("new").exists());
            }
        }
        assert_eq!(read(&dir.0.join("pyreal")).as_deref(), Some("old"));
    }
}

/// A program held open to write when it is first started, as one begun by another thread holds it,
/// starts once it is let go.
#[cfg(target_os = "linux")]
#[test]
fn a_new_version_still_held_by_another_program_starts_once_let_go() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new("held");
    let program = dir.0.join("pyreal");
    put(&program, "#!/bin/sh\necho 'pyreal 0.2.0'\n");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let held = std::fs::File::options().write(true).open(&program).unwrap();
    let refused = Command::new(&program).spawn().unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::ExecutableFileBusy);
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
    });
    assert_eq!(unpack::says_version(&program, "0.2.0"), Ok(()));
    letting_go.join().unwrap();
}

#[test]
fn a_build_with_no_key_or_address_offers_nothing() {
    let site = Some("https://dl.example.com/");
    assert_eq!(Source::new(site, None, None), None);
    assert_eq!(Source::new(site, None, Some(" ")), None);
    assert_eq!(Source::new(None, Some(""), Some("ab")), None);
    let both = Source::new(site, Some("https://example.com/r"), Some("ab")).unwrap();
    assert_eq!(
        both.at("0.2.0", "x.zip"),
        [
            "https://dl.example.com/v0.2.0/x.zip",
            "https://example.com/r/releases/download/v0.2.0/x.zip"
        ]
    );
}

#[test]
fn a_mac_app_is_replaced_beside_itself_and_not_from_a_disk_image() {
    let app = Install::of(Path::new("/Applications/Pyreal.app/Contents/MacOS/Pyreal")).unwrap();
    assert_eq!(app.kind, Kind::Bundle);
    assert_eq!(app.root, Path::new("/Applications/Pyreal.app"));
    assert_eq!(app.work_dir(), Path::new("/Applications/.Pyreal-update"));
    let moved = "/private/var/folders/x/T/AppTranslocation/A/d/Pyreal.app/Contents/MacOS/Pyreal";
    assert_eq!(
        Install::of(Path::new(moved)),
        Err(crate::place::Blocked::NotInstalled)
    );
    // A build's bare program is a folder's, whatever it is on.
    let bare = Install::of(Path::new("/work/target/release/pyreal")).unwrap();
    assert_eq!(bare.kind, Kind::Folder);
}

#[cfg(target_os = "macos")]
#[test]
fn only_an_app_with_a_signer_can_be_matched() {
    let signed = "designated => identifier \"x\" and anchor apple generic and certificate \
                  leaf[subject.OU] = ABC\n";
    assert!(unpack::signer(signed).is_some_and(|r| r.starts_with("identifier")));
    assert_eq!(unpack::signer("# designated => cdhash H\"c9ef\"\n"), None);
    assert_eq!(unpack::signer("designated => cdhash H\"c9ef\"\n"), None);
}

#[cfg(target_os = "macos")]
#[test]
fn an_app_is_exchanged_whole_and_exchanged_back() {
    for well in [true, false] {
        let dir = Scratch::new("bundle");
        let root = dir.0.join("Pyreal.app");
        let install = Install::of(&root.join("Contents/MacOS/Pyreal")).unwrap();
        put(&install.program_path(), "old");
        let new = install.program_in(&install.work_dir().join("new"));
        put(&new, "new");
        let plan = Plan::new(&install, "0.1.0", "0.2.0", Vec::new());
        plan.save().unwrap();
        let first = AtomicBool::new(true);
        let ok = swap::finish_using(&plan, SOON, LATER, |_| {
            ends(well || !first.swap(false, Ordering::Relaxed))
        });
        assert_eq!(ok, well);
        let want = if well { "new" } else { "old" };
        assert_eq!(read(&install.program_path()).as_deref(), Some(want));
    }
}

/// A released app named by `PYREAL_TRIAL_APP`, in a disk image made here, unpacks for a copy of
/// itself; one that was changed, or another signer's install, is refused.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "an instrument: set PYREAL_TRIAL_APP to a released Pyreal.app"]
fn a_released_app_unpacks_from_its_disk_image() {
    let Some(app) = std::env::var_os("PYREAL_TRIAL_APP") else {
        return;
    };
    let run = |program: &str, args: &[&std::ffi::OsStr]| {
        let out = Command::new(program).args(args).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{program}: {said}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let dir = Scratch::new("released");
    let root = dir.0.join("Applications/Pyreal.app");
    let staged = dir.0.join("image/Pyreal.app");
    for to in [&root, &staged] {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        // Clones, which take no room.
        run("/bin/cp", &["-Rc".as_ref(), app.as_ref(), to.as_os_str()]);
    }
    let install = Install::of(&root.join("Contents/MacOS/Pyreal")).unwrap();
    let said = run(
        install.program_path().to_str().unwrap(),
        &["--version".as_ref()],
    );
    let version = said.lines().next().unwrap().replace("pyreal ", "");
    std::fs::create_dir_all(install.work_dir()).unwrap();
    let new = install.work_dir().join(swap::NEW_DIR);
    let image = |name: &str| {
        let to = install.work_dir().join(name);
        run(
            "/usr/bin/hdiutil",
            &[
                "create".as_ref(),
                "-quiet".as_ref(),
                "-format".as_ref(),
                "UDRO".as_ref(),
                "-srcfolder".as_ref(),
                dir.0.join("image").as_os_str(),
                to.as_os_str(),
            ],
        );
        to
    };
    let good = image("good.dmg");
    assert_eq!(unpack::release(&good, &new, &install), Ok(Vec::new()));
    assert_eq!(
        unpack::says_version(&install.program_in(&new), &version),
        Ok(())
    );
    let plan = Plan::new(&install, "0.1.0", &version, Vec::new());
    plan.save().unwrap();
    assert!(swap::finish_using(&plan, SOON, LATER, |_| ends(true)));
    run(
        "/usr/bin/codesign",
        &[
            "--verify".as_ref(),
            "--deep".as_ref(),
            "--strict".as_ref(),
            root.as_os_str(),
        ],
    );
    // A notice changed after signing.
    let resources = staged.join("Contents/Resources");
    std::fs::write(resources.join("added.txt"), "x").unwrap();
    let changed = image("changed.dmg");
    let why = unpack::release(&changed, &new, &install).unwrap_err();
    assert!(why.contains("codesign"), "{why}");
    // An install with no signer takes no app.
    let bare = Install::of(&dir.0.join("Bare/Pyreal.app/Contents/MacOS/Pyreal")).unwrap();
    std::fs::create_dir_all(bare.program_path().parent().unwrap()).unwrap();
    std::fs::copy(std::env::current_exe().unwrap(), bare.program_path()).unwrap();
    std::fs::create_dir_all(bare.work_dir()).unwrap();
    let new = bare.work_dir().join(swap::NEW_DIR);
    assert!(unpack::release(&good, &new, &bare).is_err());
}
