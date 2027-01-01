//! Report a Bug on the desktop: the report made from what the player wrote, the recent log
//! lines, the newest crash log, the automation logs and the scene in text, all scrubbed; sent to
//! the report service the build names ([`REPORT_URL`]) on a thread of its own. Nothing is sent
//! until the player presses Send, and nothing goes anywhere else. pyreal-site's
//! `report/README.md` describes the requests.
//!
//! A build that names no service can't send reports.

use std::path::{Path, PathBuf};
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

use pyreal_client_runtime::bug_report::automation::{self, Section};
use pyreal_client_runtime::bug_report::details::{
    Attachment, DatSet, Details, PartKind, World, WorldKind,
};
use pyreal_client_runtime::bug_report::ring::RECENT;
use pyreal_client_runtime::bug_report::scrub::Scrubber;
use pyreal_client_runtime::bug_report::sent::{self, Sent, SentList};
use pyreal_horizon::ui::panels::bug_report::{
    BugReportRequest, BugReportView, Draft, SentRow, Shown, Status,
};
use sha2::{Digest as _, Sha256};

/// The service a release build or build.ini's `report_url` names; none: reports can't be sent.
pub const REPORT_URL: Option<&str> = match option_env!("PYREAL_BUILD_REPORT_URL") {
    Some(url) if !url.is_empty() => Some(url),
    _ => None,
};

/// How many days the service keeps a report.
pub const KEPT_DAYS: u32 = 90;

/// The folder inside the settings folder that holds the sent list.
pub const DIR_NAME: &str = "bug-reports";

/// How long a request may take.
const TIMEOUT_SECS: u64 = 60;

/// The proof of work's zero bits when the service doesn't say.
const WORK_BITS: u32 = 20;

/// What a report takes out of its text, and the world it was made on: its name, host and kind.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub accounts: Vec<String>,
    /// The player's own worlds not on the world list: name and host.
    pub private_worlds: Vec<(String, String)>,
    pub world: Option<(String, String, WorldKind)>,
}

/// Whether `host` is this machine or on a private network.
#[must_use]
pub fn is_local_host(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']);
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".local") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(a)) => a.is_loopback() || a.is_private() || a.is_link_local(),
        Ok(std::net::IpAddr::V6(a)) => a.is_loopback() || (a.segments()[0] & 0xFE00) == 0xFC00,
        Err(_) => false,
    }
}

/// A report ready to send: the details and the parts they announce.
#[derive(Debug, Clone)]
pub struct Report {
    pub details: Details,
    pub log: String,
    pub crash: Option<String>,
    /// The place and the objects around the player, in the world.
    pub scene: Option<String>,
    /// The automation log, its last stop and the plugin consoles, when asked for.
    pub automation: Option<String>,
}

impl Report {
    /// Each part's kind and bytes, in the order sent.
    fn parts(&self) -> Vec<(PartKind, &[u8])> {
        let mut parts = Vec::new();
        if !self.log.is_empty() {
            parts.push((PartKind::Log, self.log.as_bytes()));
        }
        if let Some(c) = &self.crash {
            parts.push((PartKind::Crash, c.as_bytes()));
        }
        if let Some(s) = &self.scene {
            parts.push((PartKind::Scene, s.as_bytes()));
        }
        if let Some(a) = &self.automation {
            parts.push((PartKind::Automation, a.as_bytes()));
        }
        parts
    }

    /// The details' attachments filled in from the parts.
    fn announce(&mut self) {
        self.details.attachments = self
            .parts()
            .into_iter()
            .map(|(kind, bytes)| Attachment {
                kind,
                bytes: bytes.len(),
                sha256: hex(&Sha256::digest(bytes)),
            })
            .collect();
    }
}

/// What the sending thread says.
#[derive(Debug)]
enum Progress {
    Part(&'static str),
    Done(Result<Sent, Failure>),
    Deleted(String, Result<(), String>),
}

/// A send that didn't finish: the sentence to show, whether trying again could help, and the
/// uploads still owed when the details were taken.
#[derive(Debug, Clone)]
pub struct Failure {
    pub message: String,
    pub retry: bool,
    pub resume: Option<Box<Resume>>,
}

impl Failure {
    fn new(message: &str, retry: bool) -> Self {
        Self {
            message: message.to_owned(),
            retry,
            resume: None,
        }
    }
}

/// A report the service has taken the details of: where each part goes.
#[derive(Debug, Clone)]
pub struct Resume {
    pub id: String,
    pub delete_token: String,
    pub uploads: Vec<(PartKind, String, String)>,
    pub done: Vec<PartKind>,
}

/// What Pyreal says when the report service didn't answer.
const NO_ANSWER: &str = "The Pyreal website did not respond. Check your connection and try again.";
const NOT_SENT: &str = "The report failed to send.";

/// The sentence for a refusal `code`, and whether trying again could help; the service's own
/// `message` for a code Pyreal doesn't know.
fn refusal(code: &str, message: Option<&str>) -> Failure {
    match code {
        "details" | "json" | "type" | "length" | "rejected" => Failure::new(NOT_SENT, false),
        "duplicate" => Failure::new("This report has already been sent.", false),
        "too_large" => Failure::new("The report exceeds the size limit.", true),
        "old_version" => Failure::new(
            "An update to Pyreal is required before a report can be sent.",
            false,
        ),
        "slow_down" => Failure::new(
            "Too many reports have been submitted in a short period. Try again in one minute.",
            true,
        ),
        "daily_limit" => Failure::new(
            "Your daily report limit has been reached. Try again tomorrow.",
            false,
        ),
        "closed" => Failure::new("The report service is temporarily closed.", false),
        "busy" => Failure::new(
            "The report service has reached its daily limit. Try again tomorrow.",
            false,
        ),
        "token" => Failure::new(
            "The upload timed out. Select Try Again to resend the report.",
            true,
        ),
        _ => Failure::new(message.unwrap_or(NOT_SENT), true),
    }
}

/// The report service at a base address.
#[derive(Debug, Clone)]
pub struct Service {
    base: String,
    agent: ureq::Agent,
}

/// An answer: its status and body.
struct Answer {
    status: u16,
    body: serde_json::Value,
}

impl Service {
    #[must_use]
    pub fn new(base: &str) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent(format!("Pyreal/{}", env!("CARGO_PKG_VERSION")))
            .timeout_global(Some(Duration::from_secs(TIMEOUT_SECS)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base: base.trim_end_matches('/').to_owned(),
            agent,
        }
    }

    fn answer(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Answer, Failure> {
        let mut r = r.map_err(|e| {
            tracing::info!("bug report: {e}");
            Failure::new(NO_ANSWER, true)
        })?;
        let status = r.status().as_u16();
        let bytes = r
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_to_vec()
            .unwrap_or_default();
        let body = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        Ok(Answer { status, body })
    }

    fn refused(a: &Answer) -> Failure {
        let code = a
            .body
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        tracing::info!("bug report: the service answered {} {code}", a.status);
        refusal(
            code,
            a.body.get("message").and_then(serde_json::Value::as_str),
        )
    }

    /// Send `report` (or finish one the service took the details of), saying which part is on
    /// its way.
    ///
    /// # Errors
    /// The [`Failure`] to show.
    pub fn send(
        &self,
        report: &Report,
        resume: Option<Box<Resume>>,
        progress: &dyn Fn(&'static str),
    ) -> Result<Sent, Failure> {
        let mut r = match resume {
            Some(r) => *r,
            None => {
                progress("the details");
                self.post(report)?
            }
        };
        for (kind, bytes) in report.parts() {
            if r.done.contains(&kind) {
                continue;
            }
            let Some((_, url, token)) = r.uploads.iter().find(|(k, _, _)| *k == kind) else {
                continue;
            };
            progress(match kind {
                PartKind::Log => "the log",
                PartKind::Crash => "the crash log",
                PartKind::Scene => "the scene",
                PartKind::Automation => "the automation logs",
            });
            let at = format!("{}{url}", self.base);
            let a = Self::answer(
                self.agent
                    .put(&at)
                    .header("Authorization", &format!("Bearer {token}"))
                    .header("Content-Type", kind.content_type())
                    .send(bytes),
            )
            .map_err(|mut f| {
                f.resume = Some(Box::new(r.clone()));
                f
            })?;
            match a.status {
                204 | 200 => r.done.push(kind),
                // Already in from an attempt whose answer was lost.
                409 => r.done.push(kind),
                401 => {
                    // Too late to finish: take the half-sent report away so it can be sent anew.
                    let _ = self.delete(&r.id, &r.delete_token);
                    return Err(refusal("token", None));
                }
                _ => {
                    let mut f = Self::refused(&a);
                    f.retry = true;
                    f.resume = Some(Box::new(r.clone()));
                    return Err(f);
                }
            }
        }
        Ok(Sent {
            id: r.id,
            sent_at: now(),
            title: report.details.title.trim().to_owned(),
            delete_token: r.delete_token,
        })
    }

    /// The details, with their proof of work, and once more with more work when asked.
    fn post(&self, report: &Report) -> Result<Resume, Failure> {
        let body = report.details.to_json();
        let body_sha = hex(&Sha256::digest(body.as_bytes()));
        let mut bits = WORK_BITS;
        for _ in 0..2 {
            let day = utc_day(now());
            let nonce = work(&day, &body_sha, bits);
            let a = Self::answer(
                self.agent
                    .post(&format!("{}/v1/reports", self.base))
                    .header("Content-Type", "application/json")
                    .header("Pyreal-Work", &format!("{day}:{nonce}"))
                    .send(body.as_bytes()),
            )?;
            match a.status {
                201 => return resume_of(&a.body).ok_or_else(|| Failure::new(NOT_SENT, true)),
                428 => {
                    let asked = a.body.get("work_bits").and_then(serde_json::Value::as_u64);
                    bits = asked
                        .and_then(|b| u32::try_from(b).ok())
                        .unwrap_or(bits + 2)
                        .min(28);
                }
                _ => return Err(Self::refused(&a)),
            }
        }
        Err(Failure::new(NOT_SENT, true))
    }

    /// Take a sent report off the service.
    ///
    /// # Errors
    /// Why it couldn't be.
    pub fn delete(&self, id: &str, token: &str) -> Result<(), String> {
        let a = Self::answer(
            self.agent
                .delete(&format!("{}/v1/reports/{id}", self.base))
                .header("Authorization", &format!("Bearer {token}"))
                .call(),
        )
        .map_err(|f| f.message)?;
        match a.status {
            // Gone already is gone.
            204 | 200 | 404 => Ok(()),
            s => Err(format!("the service answered {s}")),
        }
    }
}

/// The uploads a 201 answer names.
fn resume_of(body: &serde_json::Value) -> Option<Resume> {
    let id = body.get("id")?.as_str()?.to_owned();
    let delete_token = body.get("delete_token")?.as_str()?.to_owned();
    let uploads = body
        .get("uploads")?
        .as_object()?
        .iter()
        .filter_map(|(k, v)| {
            let kind = [
                PartKind::Log,
                PartKind::Crash,
                PartKind::Scene,
                PartKind::Automation,
            ]
            .into_iter()
            .find(|p| p.name() == k)?;
            Some((
                kind,
                v.get("url")?.as_str()?.to_owned(),
                v.get("token")?.as_str()?.to_owned(),
            ))
        })
        .collect();
    Some(Resume {
        id,
        delete_token,
        uploads,
        done: Vec::new(),
    })
}

/// A nonce whose `SHA-256("pyreal-report-1\n<day>\n<body_sha>\n<nonce>")` starts with `bits`
/// zero bits.
#[must_use]
pub fn work(day: &str, body_sha: &str, bits: u32) -> String {
    let prefix = format!("pyreal-report-1\n{day}\n{body_sha}\n");
    let mut n: u64 = 0;
    loop {
        let mut h = Sha256::new();
        h.update(prefix.as_bytes());
        h.update(n.to_string().as_bytes());
        if leading_zero_bits(&h.finalize()) >= bits {
            return n.to_string();
        }
        n += 1;
    }
}

fn leading_zero_bits(d: &[u8]) -> u32 {
    let mut n = 0;
    for b in d {
        if *b == 0 {
            n += 8;
        } else {
            return n + b.leading_zeros();
        }
    }
    n
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The year, month, day, hour and minute of `unix` seconds.
fn civil(unix: i64) -> (i64, u32, u32, u32, u32) {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let as_u32 = |v: i64| u32::try_from(v).unwrap_or(0);
    (
        y,
        as_u32(m),
        as_u32(d),
        as_u32(secs / 3600),
        as_u32(secs % 3600 / 60),
    )
}

/// `2026-11-24`, in UTC.
fn utc_day(unix: u64) -> String {
    let (y, m, d, _, _) = civil(i64::try_from(unix).unwrap_or(0));
    format!("{y:04}-{m:02}-{d:02}")
}

/// `unix` on this computer's clock.
fn local(unix: u64) -> (i64, u32, u32, u32, u32) {
    let t = i64::try_from(unix).unwrap_or(0);
    civil(t + i64::from(pyreal_desktop::platform::clock::local_utc_offset_secs(t)))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn month(m: u32) -> &'static str {
    MONTHS[(m.clamp(1, 12) - 1) as usize]
}

/// `24 November at 14:02`.
fn when_text(unix: u64) -> String {
    let (_, m, d, hh, mm) = local(unix);
    format!("{d} {} at {hh:02}:{mm:02}", month(m))
}

/// `24 November 2026`.
fn date_text(unix: u64) -> String {
    let (y, m, d, _, _) = local(unix);
    format!("{d} {} {y}", month(m))
}

/// The operating system and its version, as people name it.
pub(crate) fn os_name() -> String {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let run = |program: &str, args: &[&str]| -> Option<String> {
            let mut c = std::process::Command::new(program);
            c.args(args);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt as _;
                // No console window flashes up.
                c.creation_flags(0x0800_0000);
            }
            let out = c.output().ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        };
        if cfg!(target_os = "macos") {
            run("sw_vers", &["-productVersion"])
                .map_or_else(|| "macOS".into(), |v| format!("macOS {v}"))
        } else if cfg!(windows) {
            // "Microsoft Windows [Version 10.0.26100.4652]"
            let v = run("cmd", &["/c", "ver"]).and_then(|t| {
                let at = t.find("Version ")? + 8;
                Some(t[at..].trim_end_matches(']').to_owned())
            });
            match v {
                Some(v) => {
                    let build: u32 = v
                        .split('.')
                        .nth(2)
                        .and_then(|b| b.parse().ok())
                        .unwrap_or(0);
                    let name = if build >= 22_000 {
                        "Windows 11"
                    } else {
                        "Windows 10"
                    };
                    format!("{name} ({v})")
                }
                None => "Windows".into(),
            }
        } else {
            std::fs::read_to_string("/etc/os-release")
                .ok()
                .and_then(|t| {
                    t.lines()
                        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                        .map(|v| v.trim_matches('"').to_owned())
                })
                .unwrap_or_else(|| std::env::consts::OS.to_owned())
        }
    })
    .clone()
}

/// The graphics settings a report names, never the whole preferences file; the Interface tab's
/// follow them ([`interface_settings`]).
const SETTINGS: &[&str] = &[
    "Display.FullScreen",
    "Display.Resolution",
    "Display.RefreshRate",
    "Display.RenderScale",
    "Display.SyncToRefresh",
    "Display.UIBlur",
    "Display.PortalStyle",
    "Display.EffectsMethod",
    "Display.GroundColoring",
    "Display.DetailedFaces",
    "Render.FieldOfView",
    "Render.WideScreenView",
    "Render.LandscapeDrawDistance",
    "Render.SceneryDrawDistance",
    "Render.DegradeDistance",
    "Render.ScreenBrightness",
    "Fidelity.Shadows",
    "Fidelity.GlobalIllumination",
    "Fidelity.NoRayTracedReflections",
    "Fidelity.AmbientOcclusion",
    "Fidelity.Weather",
    "Fidelity.NoAntiAliasing",
    "Fidelity.VSync",
    "Fidelity.Hdr",
    "Fidelity.DepthMapping",
    #[cfg(feature = "natural-edges")]
    "Fidelity.NaturalEdges",
    "Fidelity.GodRays",
    "Fidelity.Bloom",
    "Fidelity.CloudDetail",
    "Fidelity.GroundCoverDrawDistance",
    "Fidelity.LightDrawDistance",
    "Fidelity.ShadowDistance",
    "Fidelity.FogDensity",
    "Fidelity.ObjectDetail",
    "Fidelity.GrassHeight",
    "Fidelity.WaterDetail",
    "Fidelity.LandscapeSmoothing",
    "Fidelity.DistantLandmarks",
    "Fidelity.DynamicResolution",
    "Fidelity.RenderScale",
    "Fidelity.Upscaler",
    "Fidelity.NoHighResTextures",
    // The effect switches: a GPU reset or a slowdown often follows one turned back on, and the
    // log says so only if they are named here (a fume that hung the device came in with
    // `NoVolumetricSmoke`, which no line showed).
    "Fidelity.NoVolumetricSmoke",
    "Fidelity.NoEnhancedLighting",
    "Fidelity.NoEnhancedAssets",
    "Fidelity.NoEnhancedSpellEffects",
    "Fidelity.NoLivingFlames",
    "Fidelity.NoAnimatedMagma",
    "Fidelity.NoFlameFlicker",
    "Fidelity.NoLightBeams",
    "Fidelity.NoFlowingWaterfalls",
    "Fidelity.NoFlowingFountains",
    "Fidelity.NoSilkCobwebs",
    "Fidelity.NoWearPatterns",
    "Fidelity.NoWind",
    "Sound.SoundStyle",
];

/// The Interface tab's settings in `options`, each named `Interface.<key>` by its settings file key.
fn interface_settings(
    options: &pyreal_horizon::options::HorizonOptions,
) -> Vec<(String, serde_json::Value)> {
    options
        .interface_settings()
        .into_iter()
        .map(|(key, value)| (format!("Interface.{key}"), serde_json::Value::String(value)))
        .collect()
}

pub(crate) fn settings() -> Vec<(String, serde_json::Value)> {
    use pyreal_client_contract::options::store;
    SETTINGS
        .iter()
        .filter_map(|name| {
            let v = store::inq_value(name)?;
            Some((
                (*name).to_owned(),
                serde_json::Value::String(store::convert_to_string(name, &v)),
            ))
        })
        .collect()
}

/// The newest crash log of an earlier run.
#[derive(Debug, Clone)]
struct CrashLog {
    path: PathBuf,
    modified: u64,
}

/// The newest `pyreal-<pid>.log` in `dir` written after `after`, not this run's or another running
/// client's.
fn newest_crash_log(dir: &Path, after: u64) -> Option<CrashLog> {
    let mine = format!("pyreal-{}.log", std::process::id());
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with("pyreal-") && n.ends_with(".log") && n != mine
        })
        .filter_map(|e| {
            let modified = e
                .metadata()
                .ok()?
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs();
            (modified > after && !pyreal_desktop::crashlog::running(&e.path())).then(|| CrashLog {
                path: e.path(),
                modified,
            })
        })
        .max_by_key(|c| c.modified)
}

/// The start of `text`, at most `max` bytes, ending on a whole line: the scene's nearest objects.
fn head_lines(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut cut = max;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let head = &text[..cut];
    head.rfind('\n').map_or(head, |n| &head[..=n]).to_owned()
}

/// The end of `text`, at most `max` bytes, from a line's start where one is near.
fn tail(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut at = text.len() - max;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    let rest = &text[at..];
    rest.find('\n').map_or(rest, |n| &rest[n + 1..])
}

/// The most of an earlier run's last log lines sent with its crash log, bytes.
const LAST_LINES_MAX: usize = 128 * 1024;

/// The crash log at `path`, then the end of that run's log where the run left it.
fn crash_text(path: &Path) -> Option<String> {
    let read = |p: &Path| {
        let bytes = std::fs::read(p).ok()?;
        Some(String::from_utf8_lossy(&bytes).replace('\0', ""))
    };
    let mut text = read(path)?;
    let lines: String = pyreal_desktop::folders::last_lines_paths(path)
        .iter()
        .filter_map(|p| read(p))
        .collect();
    if !lines.is_empty() {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("\nthe end of that run's log:\n");
        text.push_str(tail(&lines, LAST_LINES_MAX));
    }
    Some(text)
}

/// The start-up header's lines under a line saying where they come from.
fn pinned_header(header: &[String]) -> String {
    let mut text = "the start of this run's log:\n".to_owned();
    for line in header {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("the log's last lines:\n");
    text
}

/// The log part, at most `max` bytes: `pinned` first when given, then the end of `log`.
fn with_header(pinned: Option<&str>, log: &str, max: usize) -> String {
    match pinned {
        Some(head) if head.len() < max => format!("{head}{}", tail(log, max - head.len())),
        _ => tail(log, max).to_owned(),
    }
}

/// What the plugin host knows of the automation: the character it runs for and the plugin
/// consoles' lines.
#[derive(Debug, Clone, Default)]
pub struct AutomationFacts {
    pub character: Option<String>,
    pub consoles: Vec<(String, Vec<String>)>,
}

impl AutomationFacts {
    fn of(app: &mut crate::app::App) -> Self {
        crate::plugins::host_mut(app).map_or_else(Self::default, |h| Self {
            character: h.automation().map(|n| n.character.clone()),
            consoles: h.consoles(),
        })
    }
}

/// The automation log and last-stop record: `character`'s, else the newest log's.
fn automation_files(settings: &Path, character: Option<&str>) -> Option<(PathBuf, PathBuf)> {
    use pyreal_automation::log::{crash_path, log_path, LOG_DIR_NAME};
    if let Some(c) = character.filter(|c| !c.trim().is_empty()) {
        let log = log_path(settings, c);
        if log.is_file() {
            return Some((log, crash_path(settings, c)));
        }
    }
    let newest = std::fs::read_dir(settings.join(LOG_DIR_NAME))
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // `<name>.1.log` is the file moved aside.
            let stem = name.strip_suffix(".log").filter(|s| !s.ends_with(".1"))?;
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((modified, stem.to_owned(), e.path()))
        })
        .max_by_key(|(m, _, _)| *m)?;
    let (_, stem, log) = newest;
    let stop = log.with_file_name(format!("{stem}.last-stop.txt"));
    Some((log, stop))
}

/// Whether there is anything for the automation part.
fn has_automation_logs(settings: &Path, facts: &AutomationFacts) -> bool {
    !facts.consoles.is_empty() || automation_files(settings, facts.character.as_deref()).is_some()
}

/// A file's text, without NUL bytes, at most `max` bytes from its end.
fn file_tail(path: &Path, max: usize) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes).replace('\0', "");
    Some(tail(&text, max).to_owned())
}

/// The automation part: the log, its last stop and the consoles, scrubbed by `s`; none when there
/// is nothing.
fn automation_text(settings: &Path, facts: &AutomationFacts, s: &Scrubber) -> Option<String> {
    let max = PartKind::Automation.max_bytes();
    let mut sections = Vec::new();
    if let Some((log, stop)) = automation_files(settings, facts.character.as_deref()) {
        for (what, path) in [
            (automation::what::LOG, log),
            (automation::what::LAST_STOP, stop),
        ] {
            if let Some(text) = file_tail(&path, max) {
                sections.push(Section {
                    what,
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    text,
                });
            }
        }
    }
    for (id, lines) in &facts.consoles {
        let mut text = lines.join("\n");
        text.push('\n');
        sections.push(Section {
            what: automation::what::CONSOLE,
            name: id.clone(),
            text,
        });
    }
    (!sections.is_empty()).then(|| automation::part(&sections, s, max))
}

/// The bug report system on the desktop.
#[derive(Debug)]
pub struct BugReports {
    dir: PathBuf,
    /// The settings folder the automation logs are kept under.
    settings: PathBuf,
    crash_dir: Option<PathBuf>,
    service: Option<Service>,
    sent: SentList,
    status: Status,
    sending: Option<mpsc::Receiver<Progress>>,
    deleting: Vec<mpsc::Receiver<Progress>>,
    resume: Option<Box<Resume>>,
    shown: Option<Shown>,
    crash: Option<CrashLog>,
    /// There are automation logs to offer.
    automation: bool,
}

impl BugReports {
    /// Reports kept in `settings/bug-reports`, crash logs read from `crash_dir`, sent to `url`
    /// when there is one.
    #[must_use]
    pub fn open(settings: &Path, crash_dir: Option<PathBuf>, url: Option<&str>) -> Self {
        let dir = settings.join(DIR_NAME);
        let mut sent =
            SentList::parse(&std::fs::read_to_string(dir.join(sent::FILE)).unwrap_or_default());
        sent.drop_expired(now(), u64::from(KEPT_DAYS));
        // Asked now, off the frame, so the window has it when it opens.
        let _ = std::thread::Builder::new()
            .name("bug-report-os".into())
            .spawn(|| {
                let _ = os_name();
            });
        Self {
            dir,
            settings: settings.to_owned(),
            crash_dir,
            service: url.map(Service::new),
            sent,
            status: Status::Writing,
            sending: None,
            deleting: Vec::new(),
            resume: None,
            shown: None,
            crash: None,
            automation: false,
        }
    }

    fn find_crash_log(&mut self) {
        let after = self.sent.last_sent_at().unwrap_or(0);
        self.crash = self
            .crash_dir
            .as_deref()
            .and_then(|d| newest_crash_log(d, after));
    }

    fn save_sent(&self) {
        let _ = std::fs::create_dir_all(&self.dir);
        if let Err(e) = std::fs::write(self.dir.join(sent::FILE), self.sent.to_text()) {
            tracing::warn!("the sent reports list was not kept: {e}");
        }
    }

    fn view(&self) -> BugReportView {
        BugReportView {
            can_send: self.service.is_some(),
            kept_days: KEPT_DAYS,
            crash_log: self.crash.as_ref().map(|c| when_text(c.modified)),
            automation_logs: self.automation,
            status: self.status.clone(),
            sent: self
                .sent
                .0
                .iter()
                .map(|s| SentRow {
                    id: s.id.clone(),
                    date: date_text(s.sent_at),
                    title: s.title.clone(),
                })
                .collect(),
            shown: self.shown.clone(),
        }
    }

    /// Take in what the threads finished.
    fn poll(&mut self) {
        while let Some(rx) = &self.sending {
            match rx.try_recv() {
                Ok(Progress::Part(part)) => self.status = Status::Sending(part.to_owned()),
                Ok(Progress::Done(Ok(sent))) => {
                    tracing::info!("bug report {} sent", sent.id);
                    self.status = Status::Sent(sent.id.clone());
                    self.resume = None;
                    self.sent.push(sent);
                    self.save_sent();
                    self.find_crash_log();
                    self.sending = None;
                }
                Ok(Progress::Done(Err(f))) => {
                    self.resume = f.resume;
                    self.status = Status::Failed {
                        message: f.message,
                        retry: f.retry,
                    };
                    self.sending = None;
                }
                Ok(Progress::Deleted(..)) => {}
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status = Status::Failed {
                        message: NO_ANSWER.into(),
                        retry: true,
                    };
                    self.sending = None;
                }
            }
        }
        let mut deleted = Vec::new();
        self.deleting.retain(|rx| match rx.try_recv() {
            Ok(Progress::Deleted(id, r)) => {
                deleted.push((id, r));
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            _ => false,
        });
        for (id, r) in deleted {
            match r {
                Ok(()) => {
                    tracing::info!("bug report {id} deleted");
                    self.sent.remove(&id);
                    self.save_sent();
                }
                Err(e) => tracing::info!("bug report {id} not deleted: {e}"),
            }
        }
    }

    /// One frame's part: the threads' news, the window's view, and what it asked.
    pub fn step(&mut self, app: &mut crate::app::App, door: Option<&crate::front_door::FrontDoor>) {
        self.poll();
        let view = self.view();
        let Some(h) = app.shell_mut().horizon_mut() else {
            return;
        };
        let w = &mut h.ui.windows.bug_report;
        w.view = view;
        let requests = std::mem::take(&mut w.requests);
        if requests.is_empty() {
            return;
        }
        let facts = door
            .map(crate::front_door::FrontDoor::report_facts)
            .unwrap_or_default();
        let auto = AutomationFacts::of(app);
        for r in requests {
            self.apply(app, &facts, &auto, r);
        }
    }

    fn apply(
        &mut self,
        app: &crate::app::App,
        facts: &Facts,
        auto: &AutomationFacts,
        r: BugReportRequest,
    ) {
        match r {
            BugReportRequest::Opened => {
                self.find_crash_log();
                self.automation = has_automation_logs(&self.settings, auto);
                self.sent.drop_expired(now(), u64::from(KEPT_DAYS));
                if !matches!(self.status, Status::Sending(_)) && self.resume.is_none() {
                    self.status = Status::Writing;
                }
            }
            BugReportRequest::ShowDetails(draft) => {
                let r = self.build(app, facts, auto, &draft);
                self.shown = Some(Shown {
                    details: r.details.to_json(),
                    log: r.log,
                    crash: r.crash,
                    scene: r.scene,
                    automation: r.automation,
                });
            }
            BugReportRequest::Send(draft) => {
                let Some(service) = self.service.clone() else {
                    return;
                };
                let report = self.build(app, facts, auto, &draft);
                if let Err(p) = report.details.check() {
                    self.status = Status::Failed {
                        message: match p {
                            pyreal_client_runtime::bug_report::details::Problem::NoTitle => {
                                "A title is required before the report can be sent.".into()
                            }
                            _ => "The report exceeds the length limit. Shorten the text and try again.".into(),
                        },
                        retry: false,
                    };
                    return;
                }
                let resume = self.resume.take();
                let (tx, rx) = mpsc::channel();
                let spawned =
                    std::thread::Builder::new()
                        .name("bug-report".into())
                        .spawn(move || {
                            let progress = |part| {
                                let _ = tx.send(Progress::Part(part));
                            };
                            let done = service.send(&report, resume, &progress);
                            let _ = tx.send(Progress::Done(done));
                        });
                match spawned {
                    Ok(_) => {
                        self.status = Status::Sending("the report".into());
                        self.sending = Some(rx);
                    }
                    Err(e) => {
                        tracing::warn!("the bug report thread did not start: {e}");
                        self.status = Status::Failed {
                            message: NOT_SENT.into(),
                            retry: true,
                        };
                    }
                }
            }
            BugReportRequest::Delete(id) => {
                let (Some(service), Some(s)) = (
                    self.service.clone(),
                    self.sent.0.iter().find(|s| s.id == id),
                ) else {
                    return;
                };
                let token = s.delete_token.clone();
                let (tx, rx) = mpsc::channel();
                let spawned = std::thread::Builder::new()
                    .name("bug-report-delete".into())
                    .spawn(move || {
                        let r = service.delete(&id, &token);
                        let _ = tx.send(Progress::Deleted(id, r));
                    });
                if spawned.is_ok() {
                    self.deleting.push(rx);
                }
            }
            BugReportRequest::NewReport => {
                self.status = Status::Writing;
                self.shown = None;
                self.resume = None;
            }
        }
    }

    /// The report for `draft`, scrubbed.
    fn build(
        &self,
        app: &crate::app::App,
        facts: &Facts,
        auto: &AutomationFacts,
        draft: &Draft,
    ) -> Report {
        let cfg = app.config();
        let mut s = Scrubber::new();
        s.account(&cfg.account).account(&cfg.account_as_typed);
        for a in &facts.accounts {
            s.account(a);
        }
        for (name, host) in &facts.private_worlds {
            s.private_world(name).server(host);
        }
        let world = facts.world.as_ref().map(|(name, host, kind)| {
            if *kind != WorldKind::Public {
                s.private_world(name).server(host);
            }
            World {
                name: name.clone(),
                kind: *kind,
            }
        });
        if world.is_none() && !cfg.host.is_empty() {
            s.server(&cfg.host);
        }
        for var in ["HOME", "USERPROFILE"] {
            if let Some(home) = std::env::var_os(var) {
                s.home(&home.to_string_lossy());
            }
        }
        let lines = RECENT.lines();
        let mut log = s.scrub(&lines.join("\n"));
        if !log.is_empty() {
            log.push('\n');
        }
        let header = crate::diagnostics::header();
        let pinned = (!header.is_empty() && !lines.iter().any(|l| l.contains(&header[0])))
            .then(|| s.scrub(&pinned_header(header)));
        let mut pinned = pinned.unwrap_or_default();
        #[cfg(gpu)]
        pinned.push_str(&crate::memory_report::text(app));
        let pinned = Some(pinned).filter(|p| !p.is_empty());
        let log = with_header(pinned.as_deref(), &log, PartKind::Log.max_bytes());
        let crash = if draft.crash_log {
            self.crash
                .as_ref()
                .and_then(|c| crash_text(&c.path))
                .map(|text| {
                    let text = s.scrub(tail(&text, PartKind::Crash.max_bytes()));
                    tail(&text, PartKind::Crash.max_bytes()).to_owned()
                })
        } else {
            None
        };
        let automation = draft
            .automation_logs
            .then(|| automation_text(&self.settings, auto, &s))
            .flatten();
        let in_world = app.world.is_some();
        let place = in_world.then(|| s.scrub(&app.visual_report(app.shell()).line()));
        let scene = in_world.then(|| {
            let text = s.scrub(&app.scene_report(app.shell()));
            head_lines(&text, PartKind::Scene.max_bytes())
        });
        let era = if in_world {
            Some(app.host_state().era)
        } else {
            cfg.era
        };
        let dat_set = match era {
            Some(pyreal_primitives::EraId::Launch) => DatSet::Launch1999,
            Some(pyreal_primitives::EraId::Infiltration) => DatSet::Feb2005,
            Some(pyreal_primitives::EraId::Eor) => DatSet::EndOfRetail,
            None => DatSet::Unknown,
        };
        #[cfg(gpu)]
        let (gpu, gpu_driver, backend) = {
            let r = app.renderer();
            (r.adapter_name(), r.driver(), r.backend())
        };
        #[cfg(not(gpu))]
        let (gpu, gpu_driver, backend) = (String::new(), String::new(), String::new());
        let build = option_env!("PYREAL_BUILD_COMMIT")
            .filter(|c| c.len() >= 7 && c.bytes().all(|b| b.is_ascii_hexdigit()))
            .unwrap_or("0000000")
            .to_ascii_lowercase();
        let mut report = Report {
            details: Details {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                build,
                channel: if REPORT_URL.is_some() {
                    "release"
                } else {
                    "local"
                }
                .to_owned(),
                os: os_name(),
                arch: std::env::consts::ARCH.to_owned(),
                gpu,
                gpu_driver: s.scrub(&gpu_driver),
                backend,
                dat_set,
                settings: settings()
                    .into_iter()
                    .chain(
                        app.shell()
                            .horizon()
                            .map(|h| interface_settings(&h.ui.options))
                            .unwrap_or_default(),
                    )
                    .collect(),
                place,
                world,
                title: s.scrub(draft.title.trim()),
                description: s.scrub(&draft.description),
                log_lines: lines.len(),
                attachments: Vec::new(),
            },
            log,
            crash,
            scene,
            automation,
        };
        report.announce();
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};

    /// Every graphics option, the effect switches among them, is in the log's and reports' list.
    /// Every setting of the Interface tab is in a report, by its settings file key.
    #[test]
    fn every_interface_option_is_named_in_the_report_s_settings() {
        use pyreal_horizon::options::{HorizonOptions, INTERFACE_KEYS};
        use pyreal_horizon::ui::{awareness, combat_numbers};
        let named: Vec<String> = interface_settings(&HorizonOptions::default())
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        for key in INTERFACE_KEYS
            .iter()
            .chain(&combat_numbers::KEYS)
            .chain(&awareness::KEYS)
        {
            let want = format!("Interface.{key}");
            assert!(named.contains(&want), "{want} is not in {named:?}");
        }
        // A switch the player turned off is sent as off.
        let off = HorizonOptions {
            rarity_colours: false,
            ..HorizonOptions::default()
        };
        assert!(interface_settings(&off).contains(&(
            "Interface.rarity-colours".to_owned(),
            serde_json::Value::String("false".to_owned())
        )));
    }

    #[test]
    fn every_graphics_option_is_named_in_the_settings_lines() {
        for name in pyreal_client_contract::options::names::fidelity::NAMES {
            assert!(SETTINGS.contains(name), "{name} is not in SETTINGS");
        }
    }

    fn report() -> Report {
        let mut r = Report {
            details: Details {
                version: "0.4.0".into(),
                build: "becdcd87a1b2".into(),
                channel: "local".into(),
                os: "macOS 26.1".into(),
                arch: "aarch64".into(),
                gpu: "Apple M5 Pro".into(),
                gpu_driver: String::new(),
                backend: "Metal".into(),
                dat_set: DatSet::EndOfRetail,
                settings: Vec::new(),
                place: None,
                world: None,
                title: "Trees flicker".into(),
                description: "At dusk.".into(),
                log_lines: 1,
                attachments: Vec::new(),
            },
            log: "12:00:01 INFO hello\n".into(),
            crash: Some("panic\n".into()),
            scene: Some(
                "pyreal scene 1\nreport dereth report 1\nobjects 0, nearest first\n".into(),
            ),
            automation: None,
        };
        r.announce();
        r
    }

    #[test]
    fn the_proof_of_work_meets_the_bits_asked() {
        let nonce = work("2026-11-24", &"ab".repeat(32), 12);
        let digest = Sha256::digest(format!(
            "pyreal-report-1\n2026-11-24\n{}\n{nonce}",
            "ab".repeat(32)
        ));
        assert!(leading_zero_bits(&digest) >= 12);
    }

    #[test]
    fn dates_are_read_from_unix_seconds() {
        assert_eq!(utc_day(0), "1970-01-01");
        assert_eq!(utc_day(1_795_558_000), "2026-11-24");
        assert_eq!(civil(951_782_400), (2000, 2, 29, 0, 0), "a leap day");
    }

    #[test]
    fn local_hosts_are_told_from_public_ones() {
        for host in [
            "127.0.0.1",
            "localhost",
            "192.168.1.20",
            "10.0.0.5",
            "[::1]",
            "box.local",
        ] {
            assert!(is_local_host(host), "{host}");
        }
        for host in ["play.coldeve.ac", "203.0.113.9"] {
            assert!(!is_local_host(host), "{host}");
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("pyreal-bug-report-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("a scratch folder");
        d
    }

    #[test]
    fn the_crash_log_offered_is_an_earlier_runs_newer_than_the_last_report() {
        let d = scratch("crash");
        std::fs::write(d.join("pyreal-111.log"), "old").expect("written");
        std::fs::write(d.join("notes.txt"), "not a log").expect("written");
        std::fs::write(
            d.join(format!("pyreal-{}.log", std::process::id())),
            "this run",
        )
        .expect("written");
        let found = newest_crash_log(&d, 0).expect("one");
        assert!(found.path.ends_with("pyreal-111.log"));
        assert!(
            newest_crash_log(&d, found.modified).is_none(),
            "none newer than the last report"
        );
        let lock = std::fs::File::create(d.join("pyreal-111.lock")).expect("made");
        lock.lock().expect("locked");
        assert!(newest_crash_log(&d, 0).is_none(), "its run is still going");
        drop(lock);
        assert!(newest_crash_log(&d, 0).is_some(), "its run was killed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_run_s_last_lines_follow_its_crash_log() {
        let d = scratch("last-lines");
        let log = d.join("pyreal-111.log");
        std::fs::write(&log, "[START] unix=1 pid=111\n").expect("written");
        assert_eq!(
            crash_text(&log).as_deref(),
            Some("[START] unix=1 pid=111\n")
        );
        let [aside, now] = pyreal_desktop::folders::last_lines_paths(&log);
        std::fs::write(aside, "one\n").expect("written");
        std::fs::write(now, "two\n").expect("written");
        assert_eq!(
            crash_text(&log).as_deref(),
            Some("[START] unix=1 pid=111\n\nthe end of that run's log:\none\ntwo\n")
        );
        let found = newest_crash_log(&d, 0).expect("one");
        assert_eq!(found.path, log, "the last lines are no crash log");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_tail_starts_on_a_line_and_keeps_within_its_bytes() {
        assert_eq!(tail("one\ntwo\nthree\n", 9), "three\n");
        assert_eq!(tail("short", 100), "short");
    }

    #[test]
    fn the_start_up_header_leads_the_log_when_its_lines_are_gone() {
        let head = pinned_header(&[
            "pyreal 0.4.1".to_owned(),
            "graphics settings: a=b".to_owned(),
        ]);
        assert!(head.starts_with("the start of this run's log:\npyreal 0.4.1\n"));
        let log = "one\ntwo\nthree\n";
        let all = with_header(Some(&head), log, 1000);
        assert_eq!(all, format!("{head}{log}"));
        // The header is kept whole and the log's oldest lines make room.
        let cut = with_header(Some(&head), log, head.len() + 9);
        assert_eq!(cut, format!("{head}three\n"));
        assert_eq!(with_header(None, log, 9), "three\n");
    }

    /// One scripted answer of the stand-in service: its status and body.
    type Script = Vec<(u16, &'static str)>;

    /// A stand-in service on a local port: answers each request in turn from `script` and
    /// records each request's method, path and headers.
    fn listener(script: Script) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let base = format!("http://{}", l.local_addr().expect("addr"));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for (status, body) in script {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut r = BufReader::new(s.try_clone().expect("clone"));
                let mut first = String::new();
                r.read_line(&mut first).expect("line");
                let mut len = 0usize;
                let mut heads = Vec::new();
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).expect("header");
                    if h.trim().is_empty() {
                        break;
                    }
                    let lower = h.to_ascii_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                    if lower.starts_with("pyreal-work")
                        || lower.starts_with("authorization")
                        || lower.starts_with("content-type")
                    {
                        heads.push(lower.trim().to_owned());
                    }
                }
                let mut b = vec![0; len];
                r.read_exact(&mut b).expect("body");
                log.lock()
                    .expect("log")
                    .push(format!("{} {}", first.trim(), heads.join(" | ")));
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                s.write_all(reply.as_bytes()).expect("reply");
            }
        });
        (base, seen)
    }

    const TAKEN: &str = r#"{"id":"R-AAAAAAAAAA","delete_token":"del","expires_in":900,"uploads":{
        "log":{"url":"/v1/reports/R-AAAAAAAAAA/log","token":"1.a"},
        "crash":{"url":"/v1/reports/R-AAAAAAAAAA/crash","token":"1.b"},
        "scene":{"url":"/v1/reports/R-AAAAAAAAAA/scene","token":"1.c"}}}"#;

    #[test]
    fn a_report_sends_its_details_then_each_part_in_order() {
        let (base, seen) = listener(vec![(201, TAKEN), (204, ""), (204, ""), (204, "")]);
        let parts = std::sync::Mutex::new(Vec::new());
        let sent = Service::new(&base)
            .send(&report(), None, &|p| parts.lock().expect("parts").push(p))
            .expect("sent");
        assert_eq!(sent.id, "R-AAAAAAAAAA");
        assert_eq!(sent.delete_token, "del");
        let seen = seen.lock().expect("seen").clone();
        assert!(
            seen[0].starts_with("POST /v1/reports ") && seen[0].contains("pyreal-work: "),
            "{seen:?}"
        );
        assert!(
            seen[1].starts_with("PUT /v1/reports/R-AAAAAAAAAA/log ")
                && seen[1].contains("bearer 1.a"),
            "{seen:?}"
        );
        assert!(
            seen[2].starts_with("PUT /v1/reports/R-AAAAAAAAAA/crash "),
            "{seen:?}"
        );
        assert!(
            seen[3].starts_with("PUT /v1/reports/R-AAAAAAAAAA/scene ")
                && seen[3].contains("text/plain"),
            "{seen:?}"
        );
        assert_eq!(
            *parts.lock().expect("parts"),
            ["the details", "the log", "the crash log", "the scene"]
        );
    }

    #[test]
    fn the_automation_part_is_announced_and_uploaded_like_the_others() {
        let mut r = report();
        let text = "=== automation log: Tester.log ===\n12:00:01\tstop\tStopped by you.\n";
        r.automation = Some(text.into());
        r.announce();
        let a = r
            .details
            .attachments
            .iter()
            .find(|a| a.kind == PartKind::Automation)
            .expect("announced");
        assert_eq!(a.bytes, text.len());
        assert_eq!(a.sha256, hex(&Sha256::digest(text.as_bytes())));
        assert_eq!(a.sha256.len(), 64);
        let json: serde_json::Value =
            serde_json::from_str(&r.details.to_json()).expect("valid JSON");
        let listed = json["attachments"]
            .as_array()
            .and_then(|l| l.iter().find(|a| a["kind"] == "automation"))
            .expect("in the details");
        assert_eq!(listed["type"], "text/plain; charset=utf-8");
        assert_eq!(listed["bytes"], text.len());

        let taken = r#"{"id":"R-AAAAAAAAAA","delete_token":"del","expires_in":900,"uploads":{
            "log":{"url":"/v1/reports/R-AAAAAAAAAA/log","token":"1.a"},
            "crash":{"url":"/v1/reports/R-AAAAAAAAAA/crash","token":"1.b"},
            "scene":{"url":"/v1/reports/R-AAAAAAAAAA/scene","token":"1.c"},
            "automation":{"url":"/v1/reports/R-AAAAAAAAAA/automation","token":"1.d"}}}"#;
        let (base, seen) = listener(vec![
            (201, taken),
            (204, ""),
            (204, ""),
            (204, ""),
            (204, ""),
        ]);
        let parts = std::sync::Mutex::new(Vec::new());
        Service::new(&base)
            .send(&r, None, &|p| parts.lock().expect("parts").push(p))
            .expect("sent");
        let seen = seen.lock().expect("seen").clone();
        assert!(
            seen[4].starts_with("PUT /v1/reports/R-AAAAAAAAAA/automation ")
                && seen[4].contains("bearer 1.d")
                && seen[4].contains("content-type: text/plain; charset=utf-8"),
            "{seen:?}"
        );
        assert_eq!(
            parts.lock().expect("parts").last().copied(),
            Some("the automation logs")
        );
    }

    #[test]
    fn the_automation_part_holds_the_characters_log_its_last_stop_and_the_consoles() {
        let d = scratch("automation");
        let dir = d.join(pyreal_automation::log::LOG_DIR_NAME);
        std::fs::create_dir_all(&dir).expect("a folder");
        std::fs::write(
            pyreal_automation::log::log_path(&d, "Tester"),
            "12:00:01\tdecision\tlogged in as secretacct\0\n",
        )
        .expect("written");
        std::fs::write(
            pyreal_automation::log::crash_path(&d, "Tester"),
            "12:00:09\tstop\tStopped by you.\n",
        )
        .expect("written");
        std::fs::write(dir.join("Other.log"), "other\n").expect("written");
        let facts = AutomationFacts {
            character: Some("Tester".into()),
            consoles: vec![("pyreal.metas".into(), vec!["state Start".into()])],
        };
        let mut s = Scrubber::new();
        s.account("secretacct");
        assert!(has_automation_logs(&d, &facts));
        let text = automation_text(&d, &facts, &s).expect("a part");
        assert_eq!(
            text,
            "=== automation log: Tester.log ===\n\
             12:00:01\tdecision\tlogged in as <account>\n\
             === last stop: Tester.last-stop.txt ===\n\
             12:00:09\tstop\tStopped by you.\n\
             === plugin console: pyreal.metas ===\n\
             state Start\n"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn with_no_character_the_newest_automation_log_is_sent() {
        let d = scratch("automation-newest");
        let dir = d.join(pyreal_automation::log::LOG_DIR_NAME);
        std::fs::create_dir_all(&dir).expect("a folder");
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        for name in ["Older.log", "Newer.1.log"] {
            let f = std::fs::File::create(dir.join(name)).expect("written");
            f.set_modified(old).expect("dated");
        }
        std::fs::write(dir.join("Newer.log"), "newest\n").expect("written");
        std::fs::write(dir.join("Newer.1.log"), "moved aside\n").expect("written");
        let facts = AutomationFacts::default();
        let (log, stop) = automation_files(&d, None).expect("found");
        assert!(log.ends_with("Newer.log"), "{log:?}");
        assert!(stop.ends_with("Newer.last-stop.txt"), "{stop:?}");
        let text = automation_text(&d, &facts, &Scrubber::new()).expect("a part");
        assert_eq!(text, "=== automation log: Newer.log ===\nnewest\n");
        assert!(
            automation_files(&d, Some("Nobody")).is_some_and(|(l, _)| l.ends_with("Newer.log")),
            "a character with no log falls back to the newest"
        );
        let _ = std::fs::remove_dir_all(&d);
        let empty = scratch("automation-none");
        assert!(!has_automation_logs(&empty, &facts));
        assert!(automation_text(&empty, &facts, &Scrubber::new()).is_none());
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn each_refusal_has_pyreals_own_sentence() {
        let cases = [
            (
                r#"{"error":"daily_limit","message":"x"}"#,
                429,
                "Your daily report limit",
                false,
            ),
            (
                r#"{"error":"closed","message":"x"}"#,
                503,
                "temporarily closed",
                false,
            ),
            (
                r#"{"error":"busy","message":"x"}"#,
                503,
                "reached its daily limit",
                false,
            ),
            (
                r#"{"error":"old_version","message":"x"}"#,
                426,
                "An update to Pyreal is required",
                false,
            ),
            (
                r#"{"error":"duplicate","message":"x"}"#,
                409,
                "already been sent",
                false,
            ),
            (
                r#"{"error":"too_large","message":"x"}"#,
                413,
                "exceeds the size limit",
                true,
            ),
            (
                r#"{"error":"something_new","message":"The service's own words."}"#,
                400,
                "The service's own words.",
                true,
            ),
        ];
        for (body, status, says, retry) in cases {
            let (base, _) = listener(vec![(status, body)]);
            let f = Service::new(&base)
                .send(&report(), None, &|_| {})
                .expect_err("refused");
            assert!(f.message.contains(says), "{status} {body}: {}", f.message);
            assert_eq!(f.retry, retry, "{body}");
        }
    }

    #[test]
    fn a_request_for_more_work_is_answered_once() {
        let (base, seen) = listener(vec![
            (428, r#"{"error":"work","work_bits":22}"#),
            (201, TAKEN),
            (204, ""),
            (204, ""),
            (204, ""),
        ]);
        Service::new(&base)
            .send(&report(), None, &|_| {})
            .expect("sent");
        assert_eq!(seen.lock().expect("seen").len(), 5);
    }

    #[test]
    fn no_answer_offers_the_file() {
        let base = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
            format!("http://{}", l.local_addr().expect("addr"))
        };
        let f = Service::new(&base)
            .send(&report(), None, &|_| {})
            .expect_err("no answer");
        assert_eq!(f.message, NO_ANSWER);
        assert!(f.retry);
    }

    #[test]
    fn a_failed_upload_is_finished_by_trying_again() {
        let (base, _) = listener(vec![
            (201, TAKEN),
            (204, ""),
            (500, r#"{"error":"server","message":"x"}"#),
        ]);
        let f = Service::new(&base)
            .send(&report(), None, &|_| {})
            .expect_err("half sent");
        let resume = f.resume.expect("the uploads owed");
        assert_eq!(resume.done, [PartKind::Log]);
        let (base, seen) = listener(vec![(204, ""), (204, "")]);
        Service::new(&base)
            .send(&report(), Some(resume), &|_| {})
            .expect("finished");
        let seen = seen.lock().expect("seen").clone();
        assert!(
            seen[0].starts_with("PUT /v1/reports/R-AAAAAAAAAA/crash "),
            "{seen:?}"
        );
    }

    /// Not a claim: a report sent to a real service, such as pyreal-site's Worker under
    /// `wrangler dev`, named by `PYREAL_REPORT_TEST_URL`; then deleted.
    #[test]
    #[ignore = "needs a report service: set PYREAL_REPORT_TEST_URL"]
    fn a_report_reaches_a_real_service_and_is_deleted() {
        let Ok(base) = std::env::var("PYREAL_REPORT_TEST_URL") else {
            return;
        };
        let mut r = report();
        r.details.title = format!("End to end at {}", now());
        r.scene = Some(
            "pyreal scene 1\nreport dereth report 1; loc 0xA9B4002A [1 2 3] 1 0 0 0\nobjects 1, nearest first\n0x80001A2C \"Drudge Slinker\" wcid 940 setup 0x02000123 loc 0xA9B4002A [4 5 6] 1 0 0 0; 4.2 m; in view\n"
                .into(),
        );
        r.details.world = Some(World {
            name: "Coldeve".into(),
            kind: WorldKind::Public,
        });
        r.announce();
        let service = Service::new(&base);
        let sent = service
            .send(&r, None, &|p| eprintln!("sending {p}"))
            .unwrap_or_else(|f| panic!("{}", f.message));
        eprintln!("sent {}", sent.id);
        let again = service
            .send(&r, None, &|_| {})
            .expect_err("the same report twice");
        assert_eq!(again.message, "This report has already been sent.");
        service
            .delete(&sent.id, &sent.delete_token)
            .expect("deleted");
    }

    #[test]
    fn deleting_asks_with_the_reports_token() {
        let (base, seen) = listener(vec![(204, "")]);
        Service::new(&base)
            .delete("R-AAAAAAAAAA", "del")
            .expect("deleted");
        let seen = seen.lock().expect("seen").clone();
        assert!(
            seen[0].starts_with("DELETE /v1/reports/R-AAAAAAAAAA ")
                && seen[0].contains("bearer del"),
            "{seen:?}"
        );
    }
}
