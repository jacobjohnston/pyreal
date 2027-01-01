//! A whole update between real programs: this one, copied with a version written after its end,
//! stands in for the client. It downloads a release from this computer, restarts into it, and is
//! put back when the new version fails or its files can't be replaced.
//!
//! Windows and Linux only: a Mac release is a signed app, which a test can't make.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use pyreal_updater::{place, sums, swap, Source, Step, Updater, FINISH_ARG};

/// Names the trial's folder to the stand-in, and to the programs it starts.
const DIR: &str = "PYREAL_TRIAL_DIR";
const MARK: &[u8] = b"\nTRIAL VERSION ";
const PATIENCE: Duration = Duration::from_secs(90);

fn main() -> ExitCode {
    if let Some(dir) = std::env::var_os(DIR) {
        return client(Path::new(&dir));
    }
    if cfg!(not(any(windows, target_os = "linux"))) {
        println!("whole updates: not on this system");
        return ExitCode::SUCCESS;
    }
    for (name, test) in [
        ("an update is installed and started", updated as fn()),
        ("a new version that fails is put back", put_back),
        ("a second client holds the update off", held_off),
        #[cfg(windows)]
        ("a file another program holds puts it all back", file_held),
    ] {
        println!("{name} ...");
        test();
        println!("{name} ... ok");
    }
    ExitCode::SUCCESS
}

// The stand-in.

/// What is written after this program's own end: its version, and a word for how it behaves.
fn trailer() -> (String, String) {
    let bytes = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let at = bytes.windows(MARK.len()).rposition(|w| w == MARK).unwrap();
    let text = String::from_utf8_lossy(&bytes[at + MARK.len()..]).into_owned();
    let (version, word) = text.split_once(' ').unwrap();
    (version.to_owned(), word.to_owned())
}

fn say(dir: &Path, text: &str) {
    let mut log = std::fs::File::options()
        .append(true)
        .create(true)
        .open(dir.join("log"))
        .unwrap();
    writeln!(log, "{text}").unwrap();
}

fn client(dir: &Path) -> ExitCode {
    let (version, word) = trailer();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [v] if v == "--version" => {
            println!("pyreal {version}");
            return ExitCode::SUCCESS;
        }
        [finish, plan] if finish == FINISH_ARG => {
            let ok = swap::finish(Path::new(plan));
            say(dir, &format!("finished {ok}"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    if word == "broken" {
        return ExitCode::FAILURE;
    }
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    let source = Source::new(Some(&read("base")), None, Some(&read("key")));
    let exe = std::env::current_exe().unwrap();
    let hold = pyreal_updater::enter(&exe, &dir.join("settings"), &version);
    let mut updater = Updater::open(&exe, source, &version, hold);
    say(dir, &format!("{version} up with {args:?}"));
    if version == "0.2.0" {
        updater.started();
        // It lives until what the update left is gone.
        wait(|| !exe.with_file_name(".pyreal-update").exists());
        say(dir, "clean");
        return ExitCode::SUCCESS;
    }
    if let Step::Failed { why, .. } = updater.step("0.2.0") {
        say(dir, &format!("back: {why}"));
        return ExitCode::SUCCESS;
    }
    assert_eq!(updater.can_install(), Ok(()));
    updater.begin("0.2.0");
    wait(|| {
        updater.poll();
        match updater.step("0.2.0") {
            Step::Ready => true,
            Step::Failed { why, .. } => {
                say(dir, &format!("failed: {why}"));
                panic!("{why}");
            }
            _ => false,
        }
    });
    say(dir, "ready");
    wait(|| match updater.restart(&["--kept".to_owned()]) {
        Ok(()) => true,
        Err(e) => {
            say(dir, &e);
            std::thread::sleep(Duration::from_millis(300));
            false
        }
    });
    ExitCode::SUCCESS
}

fn wait(mut until: impl FnMut() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !until() {
        assert!(Instant::now() < end, "waited too long");
        std::thread::sleep(Duration::from_millis(20));
    }
}

// The trials.

struct Trial {
    dir: PathBuf,
    install: PathBuf,
}

impl Trial {
    /// An install of 0.1.0 with a file of the player's, and a release 0.2.0 that is `word`.
    fn new(word: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pyreal whole {word} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let install = dir.join("Pyreal");
        std::fs::create_dir_all(&install).unwrap();
        let this = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let program = |version: &str, word: &str| {
            [&this, MARK, format!("{version} {word}").as_bytes()].concat()
        };
        let exe = install.join(place::PROGRAM);
        std::fs::write(&exe, program("0.1.0", "well")).unwrap();
        executable(&exe);
        std::fs::write(install.join("base-pack.dat"), "old pack").unwrap();
        std::fs::write(install.join("my notes.txt"), "mine").unwrap();
        let (secret, public) = sums::new_key().unwrap();
        let name = place::release_file("0.2.0").unwrap();
        let file = archive(&[
            (place::PROGRAM, &program("0.2.0", word)),
            ("base-pack.dat", b"new pack"),
        ]);
        let listed = format!("{}  {name}\n", sha(&file));
        let signature = sums::sign(listed.as_bytes(), &secret).unwrap();
        let base = serve(BTreeMap::from([
            (format!("/v0.2.0/{name}"), file),
            ("/v0.2.0/SHA256SUMS".to_owned(), listed.into_bytes()),
            ("/v0.2.0/SHA256SUMS.sig".to_owned(), signature.into_bytes()),
        ]));
        std::fs::write(dir.join("base"), base).unwrap();
        std::fs::write(dir.join("key"), public).unwrap();
        Self { dir, install }
    }

    fn start(&self) {
        let mut child = Command::new(self.install.join(place::PROGRAM))
            .env(DIR, &self.dir)
            .spawn()
            .unwrap();
        std::thread::spawn(move || child.wait());
    }

    /// Waits for a line that holds `text`, and gives the log so far.
    fn says(&self, text: &str) -> String {
        let end = Instant::now() + PATIENCE;
        loop {
            let log = std::fs::read_to_string(self.dir.join("log")).unwrap_or_default();
            if log.contains(text) {
                return log;
            }
            assert!(Instant::now() < end, "no {text:?} in:\n{log}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn holds(&self, pack: &str) {
        let read = |name: &str| std::fs::read_to_string(self.install.join(name)).unwrap();
        assert_eq!(read("base-pack.dat"), pack);
        assert_eq!(read("my notes.txt"), "mine");
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        // The last programs are on their way out.
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.dir).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn updated() {
    let t = Trial::new("well");
    t.start();
    let log = t.says("clean");
    assert!(log.contains("0.2.0 up with [\"--kept\"]"), "{log}");
    t.says("finished true");
    t.holds("new pack");
}

fn put_back() {
    let t = Trial::new("broken");
    t.start();
    let log = t.says("back: ");
    assert!(log.contains("closed as it started"), "{log}");
    t.says("finished false");
    t.holds("old pack");
}

fn held_off() {
    let t = Trial::new("held");
    let exe = t.install.join(place::PROGRAM);
    let lock = pyreal_updater::lock_path(&t.dir.join("settings"), &exe);
    let other = pyreal_updater::in_use::InUse::hold(&lock, PATIENCE).unwrap();
    t.start();
    t.says("Close your other Pyreal windows");
    t.holds("old pack");
    drop(other);
    t.says("clean");
    t.holds("new pack");
}

#[cfg(windows)]
fn file_held() {
    use std::os::windows::fs::OpenOptionsExt;
    let t = Trial::new("file-held");
    // Shared for reading alone, as a scanner or a backup holds one.
    let held = std::fs::File::options()
        .read(true)
        .share_mode(1)
        .open(t.install.join("base-pack.dat"))
        .unwrap();
    t.start();
    let log = t.says("back: ");
    assert!(log.contains("replace Pyreal's files"), "{log}");
    drop(held);
    t.holds("old pack");
}

fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// This system's kind of release archive, with `files` in its top folder.
fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    if cfg!(windows) {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(
                format!("Pyreal/{name}"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(bytes).unwrap();
        }
        return zip.finish().unwrap().into_inner();
    }
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    for (name, bytes) in files {
        let mut head = [0u8; 512];
        let name = format!("Pyreal/{name}");
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[100..107].copy_from_slice(b"0000755");
        head[124..135].copy_from_slice(format!("{:011o}", bytes.len()).as_bytes());
        head[156] = b'0';
        gz.write_all(&head).unwrap();
        gz.write_all(bytes).unwrap();
        gz.write_all(&vec![0; bytes.len().next_multiple_of(512) - bytes.len()])
            .unwrap();
    }
    gz.write_all(&[0; 1024]).unwrap();
    gz.finish().unwrap()
}

/// Serves `files` by path, in the parts asked for.
fn serve(files: BTreeMap<String, Vec<u8>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let first = lines.next().unwrap().unwrap_or_default();
            let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
            let range = lines
                .map_while(Result::ok)
                .take_while(|l| !l.is_empty())
                .filter_map(|l| {
                    let l = l.to_ascii_lowercase();
                    let (a, b) = l.strip_prefix("range: bytes=")?.split_once('-')?;
                    Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?))
                })
                .last();
            let body = files.get(&path).map_or(&[][..], Vec::as_slice);
            let (status, extra, part) = match range {
                _ if body.is_empty() => ("404 No", String::new(), body),
                None => ("200 OK", String::new(), body),
                Some((a, b)) => {
                    let (b, all) = (b.min(body.len() - 1), body.len());
                    (
                        "206 Part",
                        format!("Content-Range: bytes {a}-{b}/{all}\r\n"),
                        &body[a..=b],
                    )
                }
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                part.len()
            );
            let _ = stream.write_all(part);
        }
    });
    base
}
