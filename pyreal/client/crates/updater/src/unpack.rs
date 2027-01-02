//! Unpacking a release, and checking what came out of it before anything installed is touched.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::place::Install;
#[cfg(target_os = "macos")]
use crate::place::Kind;

/// How long the new program may take to say its version; a virus scanner reads it first.
const SAYS_WITHIN: Duration = Duration::from_secs(120);

/// How long a program just written may be held by another before it starts. On Linux one begun by
/// another thread meanwhile holds it for a moment, and the system refuses to start it until then.
const FREE_WITHIN: Duration = Duration::from_secs(10);

/// Unpack the release `archive` into the empty folder `new`, without the archive's own top folder,
/// and give the files' names. A Mac release is checked to be signed as `install` is.
///
/// # Errors
/// What did not unpack, in words for the player.
pub fn release(archive: &Path, new: &Path, install: &Install) -> Result<Vec<PathBuf>, String> {
    crate::remove(new);
    std::fs::create_dir_all(new).map_err(|e| crate::trouble("unpack the update", &e))?;
    let name = archive.file_name().unwrap_or_default().to_string_lossy();
    let files = if name.ends_with(".zip") {
        zip(archive, new)?
    } else if name.ends_with(".tar.gz") {
        tar_gz(archive, new)?
    } else {
        disk_image(archive, new, install)?
    };
    if install.program_in(new).is_file() {
        Ok(files)
    } else {
        Err("The update has no Pyreal in it.".to_owned())
    }
}

fn damaged(e: impl std::fmt::Display) -> String {
    format!("The update did not unpack: {e}")
}

/// A name in an archive below its top folder: `None` for the folder itself.
fn below_top(name: &str) -> Result<Option<PathBuf>, String> {
    let mut parts = Path::new(name).components();
    let top = parts.next();
    let rest = parts.as_path();
    let plain = |c: Component<'_>| matches!(c, Component::Normal(_));
    if !top.is_some_and(plain) || !rest.components().all(plain) {
        return Err(damaged(format!("a file is named {name}")));
    }
    Ok((!rest.as_os_str().is_empty()).then(|| rest.to_path_buf()))
}

/// Writes `from` to `name` in `new`, kept on the disk before it is done.
fn write(new: &Path, name: &Path, from: &mut impl Read, program: bool) -> Result<(), String> {
    let to = new.join(name);
    let io = |e: std::io::Error| crate::trouble("unpack the update", &e);
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut out = File::create(&to).map_err(io)?;
    std::io::copy(from, &mut out).map_err(io)?;
    #[cfg(unix)]
    if program {
        use std::os::unix::fs::PermissionsExt;
        out.set_permissions(std::fs::Permissions::from_mode(0o755))
            .map_err(io)?;
    }
    #[cfg(not(unix))]
    let _ = program;
    out.sync_all().map_err(io)
}

fn zip(archive: &Path, new: &Path) -> Result<Vec<PathBuf>, String> {
    let file = File::open(archive).map_err(damaged)?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(damaged)?;
    let mut names = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(damaged)?;
        let Some(name) = below_top(f.name())? else {
            continue;
        };
        if f.is_dir() {
            continue;
        }
        if f.is_symlink() {
            return Err(damaged(format!("{} is a link", name.display())));
        }
        let program = f.unix_mode().is_some_and(|m| m & 0o111 != 0);
        write(new, &name, &mut f, program)?;
        names.push(name);
    }
    Ok(names)
}

/// The tarball as `cargo xtask package` writes it: ustar, files and folders only.
fn tar_gz(archive: &Path, new: &Path) -> Result<Vec<PathBuf>, String> {
    let file = File::open(archive).map_err(damaged)?;
    let mut tar = flate2::read::GzDecoder::new(std::io::BufReader::new(file));
    let mut names = Vec::new();
    let mut head = [0u8; 512];
    loop {
        tar.read_exact(&mut head).map_err(damaged)?;
        if head.iter().all(|&b| b == 0) {
            return Ok(names);
        }
        let text = |r: std::ops::Range<usize>| {
            let s = &head[r];
            let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
            String::from_utf8_lossy(&s[..end]).trim().to_owned()
        };
        let number = |r: std::ops::Range<usize>| {
            u64::from_str_radix(&text(r), 8).map_err(|_| damaged("a header does not read"))
        };
        let (size, mode) = (number(124..136)?, number(100..108)?);
        let prefix = text(345..500);
        let full = if prefix.is_empty() {
            text(0..100)
        } else {
            format!("{prefix}/{}", text(0..100))
        };
        let name = below_top(&full)?;
        match (head[156], name) {
            (b'5', _) => {}
            (b'0' | 0, Some(name)) => {
                let mut body = (&mut tar).take(size);
                write(new, &name, &mut body, mode & 0o111 != 0)?;
                if body.limit() > 0 {
                    return Err(damaged("it ends early"));
                }
                names.push(name);
                let pad = size.next_multiple_of(512) - size;
                std::io::copy(&mut (&mut tar).take(pad), &mut std::io::sink()).map_err(damaged)?;
            }
            _ => return Err(damaged(format!("{full} is not a file"))),
        }
    }
}

/// The app out of the disk image `archive`, once its signature is valid and its signer is the
/// installed app's.
#[cfg(target_os = "macos")]
fn disk_image(archive: &Path, new: &Path, install: &Install) -> Result<Vec<PathBuf>, String> {
    use std::ffi::OsStr;
    if install.kind != Kind::Bundle {
        return Err("This copy of Pyreal is not an app.".to_owned());
    }
    let run = |program: &str, args: &[&OsStr]| -> Result<String, String> {
        let out = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| damaged(format!("{program}: {e}")))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(damaged(format!("{program}: {said}")))
        }
    };
    let arg = |s: &'static str| OsStr::new(s);
    let mount = new.with_file_name("image");
    std::fs::create_dir_all(&mount).map_err(|e| crate::trouble("open the update", &e))?;
    run(
        "/usr/bin/hdiutil",
        &[
            arg("attach"),
            arg("-nobrowse"),
            arg("-readonly"),
            arg("-noautoopen"),
            arg("-quiet"),
            arg("-mountpoint"),
            mount.as_os_str(),
            archive.as_os_str(),
        ],
    )?;
    let app = new.join("Pyreal.app");
    let copied = run(
        "/usr/bin/ditto",
        &[mount.join("Pyreal.app").as_os_str(), app.as_os_str()],
    );
    let _ = run(
        "/usr/bin/hdiutil",
        &[
            arg("detach"),
            arg("-force"),
            arg("-quiet"),
            mount.as_os_str(),
        ],
    );
    let _ = std::fs::remove_dir(&mount);
    copied?;
    let said = run(
        "/usr/bin/codesign",
        &[arg("-d"), arg("-r-"), install.root.as_os_str()],
    )?;
    let signer = signer(&said).ok_or("This copy of Pyreal is not signed.")?;
    run(
        "/usr/bin/codesign",
        &[
            arg("--verify"),
            arg("--deep"),
            arg("--strict"),
            OsStr::new(&format!("-R={signer}")),
            app.as_os_str(),
        ],
    )?;
    Ok(Vec::new())
}

/// The requirement an app's later versions meet, out of what `codesign -d -r-` says of it: none
/// for an app without a signer, which only it meets.
#[cfg(target_os = "macos")]
pub(crate) fn signer(said: &str) -> Option<&str> {
    said.lines()
        .find_map(|l| l.strip_prefix("designated => "))
        .filter(|r| r.contains("anchor apple generic") && r.contains("subject.OU"))
}

#[cfg(not(target_os = "macos"))]
fn disk_image(_: &Path, _: &Path, _: &Install) -> Result<Vec<PathBuf>, String> {
    Err("This system has no disk images.".to_owned())
}

/// Start `program` for its version and check it is `version`, so a program this system can't run
/// is never installed.
///
/// # Errors
/// It did not start, or is another version.
pub fn says_version(program: &Path, version: &str) -> Result<(), String> {
    let bad = |why: String| {
        tracing::warn!("{}: {why}", program.display());
        "The new version does not start on this computer.".to_owned()
    };
    let free_by = Instant::now() + FREE_WITHIN;
    let mut child = loop {
        let started = Command::new(program)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match started {
            Ok(child) => break child,
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy && Instant::now() < free_by => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(bad(e.to_string())),
        }
    };
    let until = Instant::now() + SAYS_WITHIN;
    let status = loop {
        match child.try_wait().map_err(|e| bad(e.to_string()))? {
            Some(status) => break status,
            None if Instant::now() >= until => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(bad("no answer".to_owned()));
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let mut said = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut said);
    }
    if status.success() && said.lines().next() == Some(&format!("pyreal {version}")) {
        Ok(())
    } else {
        Err(bad(format!("{status}, {said:?}")))
    }
}
