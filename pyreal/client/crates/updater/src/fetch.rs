//! Reading a release over HTTPS: small files whole, and the archive in parts, so a connection that
//! drops carries on where it stopped.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// How much is asked for at once.
const PART: u64 = 8 << 20;

/// How long one answer may take. What arrived by then is kept.
const TIMEOUT: Duration = Duration::from_secs(60);

/// How many answers in a row may bring nothing before the download fails.
const TRIES: u32 = 6;

/// No archive is larger than this.
const LARGEST: u64 = 4 << 30;

/// Reads addresses as `Pyreal/<version>`.
#[derive(Debug)]
pub struct Web {
    agent: ureq::Agent,
    /// The wait after an answer that brought nothing, longer each time.
    pub(crate) pause: Duration,
}

impl Web {
    /// For the client of version `version`; plain http only for the tests' own server.
    #[must_use]
    pub fn new(version: &str, https_only: bool) -> Self {
        let agent = ureq::Agent::config_builder()
            .user_agent(format!("Pyreal/{version}"))
            .timeout_global(Some(TIMEOUT))
            .https_only(https_only)
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            agent,
            pause: Duration::from_secs(1),
        }
    }

    /// The whole of a file of at most `most` bytes.
    pub(crate) fn small(&self, url: &str, most: u64) -> Result<Vec<u8>, String> {
        let mut resp = self.agent.get(url).call().map_err(|e| e.to_string())?;
        if resp.status() != 200 {
            return Err(format!("HTTP {}", resp.status()));
        }
        resp.body_mut()
            .with_config()
            .limit(most)
            .read_to_vec()
            .map_err(|e| e.to_string())
    }
}

/// What one answer brought.
enum Part {
    /// The file's length, when the server said it.
    Some(Option<u64>),
    /// The server has no such file.
    Missing,
}

/// Download the file the first of `urls` holds to `to`, after what is there already, and give its
/// SHA-256 in hex.
pub(crate) fn file(
    web: &Web,
    urls: &[String],
    to: &Path,
    done: &AtomicU64,
    total: &AtomicU64,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let mut out = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(to)
        .map_err(|e| crate::trouble("save the download", &e))?;
    let mut at = out
        .seek(SeekFrom::End(0))
        .map_err(|e| crate::trouble("save the download", &e))?;
    let mut urls = urls.iter();
    let mut url = urls.next().ok_or("The release has no address.")?;
    let mut idle = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled.".to_owned());
        }
        done.store(at, Ordering::Relaxed);
        let before = at;
        let why = match part(web, url, &mut out, &mut at, done, cancel) {
            Ok(Part::Some(Some(length))) => {
                total.store(length, Ordering::Relaxed);
                if at >= length {
                    break;
                }
                String::new()
            }
            Ok(Part::Some(None)) => break,
            Ok(Part::Missing) => match urls.next() {
                Some(next) => {
                    url = next;
                    continue;
                }
                None => return Err("The release's file is missing. Try again later.".to_owned()),
            },
            Err(Stop::Disk(e)) => return Err(crate::trouble("save the download", &e)),
            Err(Stop::Web(e)) => e,
        };
        if at > before {
            idle = 0;
            continue;
        }
        idle += 1;
        tracing::info!("the update's download stopped at {at} bytes: {why}");
        if idle < TRIES {
            std::thread::sleep(web.pause * idle);
        } else if let Some(next) = urls.next() {
            url = next;
            idle = 0;
        } else {
            return Err(
                "The download stopped. Check your internet connection and try again.".to_owned(),
            );
        }
    }
    out.sync_all()
        .map_err(|e| crate::trouble("save the download", &e))?;
    hash(&mut out)
}

/// Why an answer ended.
enum Stop {
    Web(String),
    Disk(std::io::Error),
}

/// Ask `url` for the part after `at` and write what arrives, moving `at` past it.
fn part(
    web: &Web,
    url: &str,
    out: &mut std::fs::File,
    at: &mut u64,
    done: &AtomicU64,
    cancel: &AtomicBool,
) -> Result<Part, Stop> {
    let web_stop = |e: String| Stop::Web(e);
    let resp = web
        .agent
        .get(url)
        .header("Range", format!("bytes={at}-{}", *at + PART - 1))
        .call()
        .map_err(|e| web_stop(e.to_string()))?;
    let header = |name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    // What the answer holds before the part asked for, and the file's length.
    let (mut skip, length) = match resp.status().as_u16() {
        206 => {
            let range = header("content-range").unwrap_or_default();
            let (from, length) = content_range(&range)
                .ok_or_else(|| web_stop(format!("an odd range: {range:?}")))?;
            if from != *at {
                return Err(web_stop(format!("another range: {range:?}")));
            }
            (0, Some(length))
        }
        // The server sends the whole file now and then, whatever it was asked.
        200 => (*at, header("content-length").and_then(|l| l.parse().ok())),
        404 | 410 => return Ok(Part::Missing),
        416 => {
            // Nothing after `at`: what is there is the whole file, or is not this file.
            let length = header("content-range")
                .and_then(|r| r.strip_prefix("bytes */").and_then(|l| l.parse().ok()));
            if length == Some(*at) {
                return Ok(Part::Some(length));
            }
            out.set_len(0).map_err(Stop::Disk)?;
            *at = 0;
            return Err(web_stop("HTTP 416".to_owned()));
        }
        other => return Err(web_stop(format!("HTTP {other}"))),
    };
    if length.is_some_and(|l| l > LARGEST) {
        return Err(web_stop("the file is too large".to_owned()));
    }
    let mut body = resp.into_body().into_with_config().limit(LARGEST).reader();
    let mut buf = vec![0u8; 64 * 1024];
    out.seek(SeekFrom::Start(*at)).map_err(Stop::Disk)?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(Part::Some(length.or(Some(u64::MAX))));
        }
        let n = body.read(&mut buf).map_err(|e| web_stop(e.to_string()))?;
        if n == 0 {
            break;
        }
        let over = usize::try_from(skip).unwrap_or(usize::MAX).min(n);
        skip -= over as u64;
        out.write_all(&buf[over..n]).map_err(Stop::Disk)?;
        *at += (n - over) as u64;
        done.store(*at, Ordering::Relaxed);
    }
    Ok(Part::Some(length))
}

/// `bytes 0-99/500` as where it starts and the file's length.
fn content_range(text: &str) -> Option<(u64, u64)> {
    let (range, length) = text.strip_prefix("bytes ")?.split_once('/')?;
    let (from, _) = range.split_once('-')?;
    Some((from.parse().ok()?, length.parse().ok()?))
}

/// The SHA-256 of the whole of `file`, in hex.
fn hash(file: &mut std::fs::File) -> Result<String, String> {
    let read = |e: std::io::Error| crate::trouble("read the download", &e);
    file.seek(SeekFrom::Start(0)).map_err(read)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).map_err(read)?;
        if n == 0 {
            return Ok(crate::sums::hex(&h.finalize()));
        }
        h.update(&buf[..n]);
    }
}
