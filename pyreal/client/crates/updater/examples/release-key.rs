//! The key releases are signed with.
//!
//! ```text
//! release-key new <file>     makes a key: the secret into <file>, its fingerprint printed
//! release-key sign <folder>  signs the folder's SHA256SUMS with the secret in PYREAL_RELEASE_KEY,
//!                            checked against the fingerprint in PYREAL_BUILD_UPDATE_KEY
//! ```

use std::io::Write;
use std::path::Path;

use pyreal_updater::sums;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match words.as_slice() {
        ["new", file] => new(Path::new(file)),
        ["sign", folder] => sign(Path::new(folder)),
        _ => Err("usage: release-key new <file> | release-key sign <folder>".to_owned()),
    };
    match done {
        Ok(said) => {
            println!("{said}");
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("release-key: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn new(file: &Path) -> Result<String, String> {
    let (secret, key) = sums::new_key()?;
    let mut options = std::fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(file)
        .and_then(|mut f| writeln!(f, "{secret}"))
        .map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(key)
}

fn sign(folder: &Path) -> Result<String, String> {
    let named = |name: &str| std::env::var(name).map_err(|_| format!("{name} is not set"));
    let (secret, key) = (
        named("PYREAL_RELEASE_KEY")?,
        named("PYREAL_BUILD_UPDATE_KEY")?,
    );
    let file = folder.join(sums::SUMS_FILE);
    let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let signature = sums::sign(&bytes, &secret)?;
    sums::verify(&bytes, signature.as_bytes(), &key)
        .map_err(|_| "PYREAL_RELEASE_KEY is not the key PYREAL_BUILD_UPDATE_KEY names")?;
    let to = folder.join(sums::SIGNATURE_FILE);
    std::fs::write(&to, format!("{signature}\n")).map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(format!("signed {}", file.display()))
}
