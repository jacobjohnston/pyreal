//! Plugins on the desktop: packages found in the plugins folder in the settings folder, in each
//! `--offer-plugins` folder (the launcher's installs) and among the plugins that come with the
//! client, packages named with `--plugins`, stores kept beside them, and the host installed as the
//! runtime's frame hook.
//!
//! A package is a folder holding `plugin.toml`. A found plugin loads once it is enabled in the
//! plugin panel (`/plugin`); once loaded it may do what every permission covers. The plugins the
//! launcher offers (`--offer-plugins`: its installs and the player's own folders) are enabled the
//! first time the client sees them, and the others wait for the player's Enable; a Disable is kept
//! as an Enable is. A `--plugins` folder's plugins load at once: the command line names them. With
//! `--plugin-dev` a plugin is reloaded whenever one of its files changes. Plugins beside the
//! program are found too ([`bundled_dir_for`]): releases carry none. Plugins and their authoring
//! tools come from the Dereth project; a developer names a plugin's folder with `--plugins`.
//!
//! The desktop offers every drawn capability (windows, HUDs, markers, the arrow, radar and map
//! marks), movement, the character list, a bus between the player's clients on this machine
//! ([`LoopbackPeers`]: loopback datagrams, each client's port listed in the settings folder), and
//! HTTPS off the frame's thread ([`ThreadNet`]). The world's policy comes from `--plugin-policy`,
//! a file or an `https://` URL, which the launcher passes from the world's status ping or entry;
//! without one, from Pyreal's list of known servers' rules
//! ([`pyreal_plugin_host::policy_source`]). Each plugin's
//! data folder ([`DirFiles`]) is `plugin-data/<id>` in the settings
//! folder: the player puts files there for it (a profile, a route) and it saves files there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use pyreal_plugin_api::{HostCapability, PluginId};
use pyreal_plugin_host::package::{is_package_root, MANIFEST_FILE};
use pyreal_plugin_host::{
    HostConfig, Package, PluginHook, PluginHost, PluginSource, PluginStorage,
};
use pyreal_plugin_host::{HttpRequest, HttpResponse, PeerMessage, PluginNet, PluginPeers};

mod publications;
pub mod scripts;

/// The plugins folder's name in the settings folder, and of the folder of plugins that come with
/// the client, beside its program.
pub const PLUGINS_DIR_NAME: &str = "plugins";

/// The folder of the plugins that come with the client, for the client's program at `exe`: beside
/// the program (the Windows release's folder) or among a macOS bundle's resources. None when there
/// is none: a build of one's own, run from a source checkout's `target` folder, finds none of the
/// checkout's plugins by itself.
#[must_use]
pub fn bundled_dir_for(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    [
        dir.join(PLUGINS_DIR_NAME),
        dir.join("..").join("Resources").join(PLUGINS_DIR_NAME),
    ]
    .into_iter()
    .find(|d| d.is_dir())
}

/// The plugin stores' folder's name in the settings folder.
pub const STORE_DIR_NAME: &str = "plugin-store";
/// The most files one package may hold before it is refused unread.
const MAX_FILES: usize = 2_000;

/// Every file of a package folder by `/`-separated relative path, with the newest modification
/// time among them. Hidden files and folders (a leading `.`) are skipped.
fn read_dir_package(dir: &Path) -> Result<(Package, Option<SystemTime>), String> {
    if !is_package_root(|f| dir.join(f).is_file()) {
        return Err(format!("{} has no {MANIFEST_FILE}", dir.display()));
    }
    let mut files = BTreeMap::new();
    let mut newest = None;
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let entries = std::fs::read_dir(dir.join(&rel)).map_err(|e| e.to_string())?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = rel.join(&name);
            let meta = entry.metadata().map_err(|e| e.to_string())?;
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                if files.len() >= MAX_FILES {
                    return Err(format!(
                        "{} holds more than {MAX_FILES} files",
                        dir.display()
                    ));
                }
                newest = newest.max(meta.modified().ok());
                let bytes = std::fs::read(dir.join(&path)).map_err(|e| e.to_string())?;
                let key = path
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                files.insert(key, bytes);
            }
        }
    }
    Ok((
        Package {
            origin: dir.display().to_string(),
            files,
        },
        newest,
    ))
}

fn is_zip(p: &Path) -> bool {
    p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// A zip package file, with its modification time.
fn read_zip_package(file: &Path) -> Result<(Package, Option<SystemTime>), String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let when = std::fs::metadata(file).and_then(|m| m.modified()).ok();
    let p = Package::from_zip(&file.display().to_string(), &bytes).map_err(|e| e.to_string())?;
    Ok((p, when))
}

/// Packages under folders: each root is a package itself (a folder or a zip), or holds packages
/// (folders and zips) one level down.
#[derive(Debug, Default)]
pub struct DirSource {
    pub roots: Vec<PathBuf>,
    /// Each package's newest file time when last read, by id.
    seen: BTreeMap<String, SystemTime>,
}

impl DirSource {
    #[must_use]
    pub fn new(mut roots: Vec<PathBuf>) -> Self {
        // A folder named twice is read once: its packages would otherwise be offered twice, and
        // the second of each refused as already loaded.
        let mut seen = std::collections::BTreeSet::new();
        roots.retain(|r| seen.insert(r.clone()));
        Self {
            roots,
            seen: BTreeMap::new(),
        }
    }

    /// The package folders and zip files: each root, or what it holds one level down.
    fn package_dirs(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for root in &self.roots {
            if is_package_root(|f| root.join(f).is_file()) || is_zip(root) {
                out.push(root.clone());
                continue;
            }
            let Ok(entries) = std::fs::read_dir(root) else {
                continue;
            };
            let mut found: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| is_package_root(|f| p.join(f).is_file()) || is_zip(p))
                .collect();
            found.sort();
            out.extend(found);
        }
        out
    }

    fn read_all(&mut self) -> Vec<(Package, Option<SystemTime>)> {
        let mut out = Vec::new();
        for d in self.package_dirs() {
            let read = if is_zip(&d) {
                read_zip_package(&d)
            } else {
                read_dir_package(&d)
            };
            match read {
                Ok(p) => out.push(p),
                Err(e) => tracing::warn!("plugin package {e}"),
            }
        }
        out
    }
}

impl PluginSource for DirSource {
    fn list(&mut self) -> Vec<Package> {
        let all = self.read_all();
        for (p, t) in &all {
            if let (Ok(m), Some(t)) = (p.manifest(), t) {
                self.seen.insert(m.id.to_string(), *t);
            }
        }
        all.into_iter().map(|(p, _)| p).collect()
    }

    fn changed(&mut self) -> Vec<PluginId> {
        let mut out = Vec::new();
        for (p, t) in self.read_all() {
            let (Ok(m), Some(t)) = (p.manifest(), t) else {
                continue;
            };
            let before = self.seen.insert(m.id.to_string(), t);
            if before.is_some_and(|b| b != t) {
                out.push(m.id);
            }
        }
        out
    }
}

/// Stores as JSON files: `<root>/<plugin id>/<scope>.json`, a scope's `:` written as `_`.
#[derive(Debug, Clone)]
pub struct DirStorage {
    pub root: PathBuf,
}

impl DirStorage {
    fn path(&self, plugin: &str, scope: &str) -> PathBuf {
        let safe: String = scope
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.root.join(plugin).join(format!("{safe}.json"))
    }
}

impl PluginStorage for DirStorage {
    fn load(&mut self, plugin: &str, scope: &str) -> Option<String> {
        std::fs::read_to_string(self.path(plugin, scope)).ok()
    }

    fn save(&mut self, plugin: &str, scope: &str, text: &str) {
        let p = self.path(plugin, scope);
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&p, text) {
            tracing::warn!("plugin store {}: {e}", p.display());
        }
    }
}

/// The plugins' data folders' folder's name in the settings folder.
pub const DATA_DIR_NAME: &str = "plugin-data";

/// Each plugin's data folder, `<root>/<plugin id>/`: the files the player puts there for it and
/// the files it saves. Paths stay inside the folder (the host checks them before they get here).
#[derive(Debug, Clone)]
pub struct DirFiles {
    pub root: PathBuf,
}

impl pyreal_plugin_host::PluginFiles for DirFiles {
    fn file_size(&mut self, plugin: &str, path: &str) -> Option<u64> {
        let meta = self.root.join(plugin).join(path).metadata().ok()?;
        meta.is_file().then_some(meta.len())
    }

    fn list(&mut self, plugin: &str) -> Vec<String> {
        let base = self.root.join(plugin);
        let mut out = Vec::new();
        let mut stack = vec![PathBuf::new()];
        while let Some(rel) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(base.join(&rel)) else {
                continue;
            };
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let path = rel.join(&name);
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    stack.push(path);
                } else {
                    out.push(
                        path.components()
                            .map(|c| c.as_os_str().to_string_lossy().into_owned())
                            .collect::<Vec<_>>()
                            .join("/"),
                    );
                }
            }
        }
        out
    }

    fn read(&mut self, plugin: &str, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.root.join(plugin).join(path)).ok()
    }

    fn write(&mut self, plugin: &str, path: &str, bytes: &[u8]) -> Result<(), String> {
        let p = self.root.join(plugin).join(path);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))
    }

    fn folder(&self, plugin: &str) -> Option<PathBuf> {
        Some(self.root.join(plugin))
    }
}

/// The folder, in the settings folder, where each client lists its bus port.
pub const PEERS_DIR_NAME: &str = "plugin-peers";

/// How long a client's port listing lives without being refreshed, in seconds.
const PEER_STALE_SECS: u64 = 60;

/// The bus between the player's clients on this machine: each client binds a loopback datagram
/// socket and lists its port as a file in the settings folder's `plugin-peers` folder; a message
/// is sent to every other listed port. Nothing leaves the machine.
#[derive(Debug)]
pub struct LoopbackPeers {
    socket: std::net::UdpSocket,
    dir: PathBuf,
    port: u16,
    refreshed: std::time::Instant,
}

impl LoopbackPeers {
    /// Bind and list this client.
    ///
    /// # Errors
    /// The socket or the listing could not be made.
    pub fn open(settings_dir: &Path) -> std::io::Result<Self> {
        let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        socket.set_nonblocking(true)?;
        let port = socket.local_addr()?.port();
        let dir = settings_dir.join(PEERS_DIR_NAME);
        let peers = Self {
            socket,
            dir,
            port,
            refreshed: std::time::Instant::now(),
        };
        peers.list()?;
        Ok(peers)
    }

    /// Write this client's listing, making it again if another client removed it. It holds the
    /// time it was written and its modified time is set to now: on some file systems rewriting a
    /// file with the same bytes leaves its modified time where it was.
    fn list(&self) -> std::io::Result<()> {
        use std::io::Write as _;
        let now = SystemTime::now();
        let stamp = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::fs::create_dir_all(&self.dir)?;
        let mut f = std::fs::File::create(self.listing())?;
        f.write_all(stamp.to_string().as_bytes())?;
        f.set_modified(now)
    }

    /// This client's listing.
    fn listing(&self) -> PathBuf {
        self.dir.join(format!("{}.peer", self.port))
    }

    /// The other clients' ports, dropping listings nobody has refreshed for a minute.
    fn others(&self) -> Vec<u16> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let now = SystemTime::now();
        let mut out = Vec::new();
        for e in entries.filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(port) = name
                .strip_suffix(".peer")
                .and_then(|p| p.parse::<u16>().ok())
            else {
                continue;
            };
            if port == self.port {
                continue;
            }
            let fresh = e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| listed_recently(t, now));
            if fresh {
                out.push(port);
            } else {
                let _ = std::fs::remove_file(e.path());
            }
        }
        out
    }
}

/// Whether a listing last written at `modified` is still a live client's at `now`. A time ahead
/// of now, as after the clock was set back, counts as fresh.
fn listed_recently(modified: SystemTime, now: SystemTime) -> bool {
    now.duration_since(modified)
        .map_or(true, |age| age.as_secs() <= PEER_STALE_SECS)
}

impl Drop for LoopbackPeers {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.listing());
    }
}

impl PluginPeers for LoopbackPeers {
    fn send(&mut self, m: &PeerMessage) {
        let text = pyreal_plugin_api::Value::map()
            .with("from", m.from.as_str())
            .with("plugin", m.plugin.as_str())
            .with("channel", m.channel.as_str())
            .with("data", m.data.as_str())
            .to_json();
        for port in self.others() {
            let _ = self
                .socket
                .send_to(text.as_bytes(), (std::net::Ipv4Addr::LOCALHOST, port));
        }
    }

    fn receive(&mut self) -> Vec<PeerMessage> {
        if self.refreshed.elapsed().as_secs() >= 10 {
            self.refreshed = std::time::Instant::now();
            let _ = self.list();
        }
        let mut out = Vec::new();
        let mut buf = vec![0_u8; 65_536];
        for _ in 0..256 {
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) if from.ip().is_loopback() => {
                    let Ok(v) = std::str::from_utf8(&buf[..n])
                        .map_err(|_| ())
                        .and_then(|t| pyreal_plugin_api::Value::from_json(t).map_err(|_| ()))
                    else {
                        continue;
                    };
                    let s = |k: &str| v.get(k).as_str().unwrap_or_default().to_owned();
                    // The client is the socket it sent from, whatever it calls itself.
                    out.push(PeerMessage {
                        from: s("from"),
                        plugin: s("plugin"),
                        channel: s("channel"),
                        data: s("data"),
                        client: from.to_string(),
                    });
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                // A datagram to a client that has gone comes back as a reset on some systems.
                Err(_) => {}
            }
        }
        out
    }
}

/// HTTPS off the frame's thread: each request on a thread of its own, its answer collected at a
/// later frame.
#[derive(Debug)]
pub struct ThreadNet {
    tx: std::sync::mpsc::Sender<(i64, Result<HttpResponse, String>)>,
    rx: std::sync::mpsc::Receiver<(i64, Result<HttpResponse, String>)>,
}

impl Default for ThreadNet {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self { tx, rx }
    }
}

/// The system's resolver, keeping only the addresses on the public internet: a plugin's request
/// never reaches this machine or a private network, whatever its host name resolves to, and the
/// connection is made to the address checked.
#[derive(Debug, Default)]
struct PublicOnly(ureq::unversioned::resolver::DefaultResolver);

impl ureq::unversioned::resolver::Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let all = self.0.resolve(uri, config, timeout)?;
        let mut out = self.empty();
        for a in all
            .iter()
            .filter(|a| pyreal_plugin_host::net::is_public_address(a.ip()))
        {
            out.push(*a);
        }
        if out.is_empty() {
            return Err(ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the host resolves only to addresses of this machine or a private network",
            )));
        }
        Ok(out)
    }
}

/// An agent with `config`; with `public_only`, one that reaches only addresses on the public
/// internet.
fn agent(
    config: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    public_only: bool,
) -> ureq::Agent {
    if public_only {
        // Straight to the address checked: a proxy would resolve the host itself.
        ureq::Agent::with_parts(
            config.proxy(None).build(),
            ureq::unversioned::transport::DefaultConnector::default(),
            PublicOnly::default(),
        )
    } else {
        config.build().into()
    }
}

/// One request, made now; a plugin's, or one to an address a world names (`public_only`), reaches
/// only addresses on the public internet.
fn fetch(r: &HttpRequest, public_only: bool) -> Result<HttpResponse, String> {
    let config = ureq::Agent::config_builder()
        .user_agent(concat!("pyreal-plugins/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .http_status_as_error(false)
        .max_redirects(0);
    let agent = agent(config, public_only);
    let result = match (r.method.as_str(), &r.body) {
        ("GET", _) => {
            let mut q = agent.get(&r.url);
            for (k, v) in &r.headers {
                q = q.header(k, v);
            }
            q.call()
        }
        ("DELETE", _) => {
            let mut q = agent.delete(&r.url);
            for (k, v) in &r.headers {
                q = q.header(k, v);
            }
            q.call()
        }
        (m, body) => {
            let mut q = if m == "PUT" {
                agent.put(&r.url)
            } else {
                agent.post(&r.url)
            };
            for (k, v) in &r.headers {
                q = q.header(k, v);
            }
            q.send(body.clone().unwrap_or_default())
        }
    };
    let mut resp = result.map_err(|e| e.to_string())?;
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let body = resp
        .body_mut()
        .with_config()
        .limit(pyreal_plugin_host::net::MAX_BODY as u64)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    Ok(HttpResponse {
        status: resp.status().as_u16(),
        content_type,
        body,
    })
}

impl PluginNet for ThreadNet {
    fn start(&mut self, id: i64, request: HttpRequest) {
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new()
            .name("plugin-https".into())
            .spawn(move || {
                let _ = tx.send((id, fetch(&request, true)));
            });
        if let Err(e) = spawned {
            let _ = self.tx.send((id, Err(e.to_string())));
        }
    }

    fn poll(&mut self) -> Vec<(i64, Result<HttpResponse, String>)> {
        self.rx.try_iter().collect()
    }
}

/// The world's policy document from `--plugin-policy`: a file's text, or an `https://` URL's.
fn policy_text(source: &str) -> Result<String, String> {
    if source.starts_with("https://") {
        fetch_world_text(source)
    } else {
        std::fs::read_to_string(source).map_err(|e| format!("{source}: {e}"))
    }
}

/// A text a client switch names: an `http://` or `https://` URL's, or a file's.
///
/// # Errors
/// The fetch or the read failed, the server answered other than 200, or the text is not UTF-8.
pub fn fetch_text(source: &str) -> Result<String, String> {
    if source.starts_with("https://") || source.starts_with("http://") {
        text_at(source, false)
    } else {
        std::fs::read_to_string(source).map_err(|e| format!("{source}: {e}"))
    }
}

/// A text at a URL a world names (its status, places, rules): `https://` to the public internet,
/// or anything on this machine ([`public_only`]).
///
/// # Errors
/// The URL is neither, or as [`fetch_text`].
pub fn fetch_world_text(url: &str) -> Result<String, String> {
    text_at(url, public_only(url)?)
}

fn text_at(url: &str, public_only: bool) -> Result<String, String> {
    let r = fetch(
        &HttpRequest {
            method: "GET".into(),
            url: url.to_owned(),
            headers: Vec::new(),
            body: None,
        },
        public_only,
    )?;
    if r.status != 200 {
        return Err(format!("{url} answered HTTP {}", r.status));
    }
    String::from_utf8(r.body).map_err(|_| format!("{url} is not text"))
}

/// Whether a request to `url`, which a world names, keeps to the public internet: `false` for one
/// that names this machine, over `http://` or `https://`.
///
/// # Errors
/// It is plain `http://` to anywhere else, or no web address.
fn public_only(url: &str) -> Result<bool, String> {
    let uri: ureq::http::Uri = url
        .parse()
        .map_err(|_| format!("{url} is not a web address"))?;
    let host = uri
        .host()
        .unwrap_or("")
        .trim_matches(|c| c == '[' || c == ']');
    let here = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    match uri.scheme_str() {
        Some("https" | "http") if here => Ok(false),
        Some("https") => Ok(true),
        Some("http") => Err(format!("{url} must be an HTTPS URL")),
        _ => Err(format!("{url} is not a web address")),
    }
}

/// The bytes at a URL a world names, at most `most` of them, written to `out`: its art pack. It
/// reaches what [`fetch_world_text`] does.
///
/// # Errors
/// As [`fetch_world_text`], or the server sent more than `most` bytes, or `out` would not take
/// them.
pub fn fetch_bytes(url: &str, most: u64, out: &mut dyn std::io::Write) -> Result<(), String> {
    // Ten minutes, and a second more for each megabyte.
    let limit = std::time::Duration::from_secs(600 + (most >> 20));
    let config = ureq::Agent::config_builder()
        .user_agent(concat!("pyreal/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(limit))
        .http_status_as_error(false)
        .max_redirects(0);
    let mut resp = agent(config, public_only(url)?)
        .get(url)
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    if resp.status() != 200 {
        return Err(format!("{url} answered HTTP {}", resp.status()));
    }
    // ureq's limit refuses a body of exactly the limit.
    let mut body = resp
        .body_mut()
        .with_config()
        .limit(most.saturating_add(1))
        .reader();
    std::io::copy(&mut body, out)
        .map(|_| ())
        .map_err(|e| format!("{url}: {e}"))
}

/// One of a world's published records, or their manifest, at `url`: at most `most` bytes, from an
/// answer of `200` alone, with no redirect followed and no proxy asked. The client has already
/// held the address to its rules (`pyreal_client_runtime::ac_overlay::address`): `https://`
/// reaches the public internet or this machine, and plain `http://` is the game's own host.
/// The connections are kept between calls, since a world's records are thousands of small files.
///
/// # Errors
/// The address is no web address, the fetch failed, the server answered other than 200 or sent
/// more than `most` bytes.
pub fn fetch_published(url: &str, most: u64) -> Result<Vec<u8>, String> {
    static PUBLIC: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    static DIRECT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let public = match public_only(url) {
        Ok(public) => public,
        Err(_) if url.starts_with("http://") => false,
        Err(e) => return Err(e),
    };
    let config = || {
        ureq::Agent::config_builder()
            .user_agent(concat!("Pyreal/", env!("CARGO_PKG_VERSION")))
            .timeout_global(Some(std::time::Duration::from_secs(60)))
            .http_status_as_error(false)
            .max_redirects(0)
            // One connection kept for each record fetched at once.
            .max_idle_connections_per_host(8)
    };
    let agent = if public {
        PUBLIC.get_or_init(|| agent(config(), true))
    } else {
        DIRECT.get_or_init(|| config().proxy(None).build().into())
    };
    let mut resp = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    if resp.status() != 200 {
        return Err(format!("{url} answered HTTP {}", resp.status()));
    }
    // ureq's limit refuses a body of exactly the limit.
    resp.body_mut()
        .with_config()
        .limit(most.saturating_add(1))
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
        .and_then(|body| {
            if body.len() as u64 > most {
                Err(format!("{url} sent more than {most} bytes"))
            } else {
                Ok(body)
            }
        })
}

/// What the desktop's plugin host is, and where it looks.
#[derive(Debug, Clone, Default)]
pub struct DesktopPlugins {
    /// The settings folder; its `plugins` folder is always where plugins are found, and
    /// `plugin-store` holds the stores.
    pub settings_dir: Option<PathBuf>,
    /// `--plugins` folders: their plugins load at once.
    pub extra_dirs: Vec<PathBuf>,
    /// `--offer-plugins` folders (the launcher's installs and the player's own folders): their
    /// plugins are found, each ticked the first time the client sees it.
    pub offered_dirs: Vec<PathBuf>,
    /// The plugins that come with the client ([`bundled_dir_for`]): found, after the others.
    pub bundled_dir: Option<PathBuf>,
    /// `--plugin-dev`.
    pub watch: bool,
    /// `--plugin-policy`: the world's policy document, a file or an `https://` URL.
    pub policy: Option<String>,
    /// `--plugin-policy-source`: `server` when the world's own server named it, else its entry.
    pub policy_source: Option<String>,
    /// The server's address, to find it in Pyreal's list of known servers' rules.
    pub server_host: Option<String>,
    /// `--weakness-table`: the address of the world's own weakness table.
    pub weakness_table: Option<String>,
}

impl DesktopPlugins {
    /// The host: the `--plugins` packages queued for the first frame, and the found ones listed in
    /// this order: the plugins folder's, each off until the player ticks it; the launcher's, each
    /// ticked the first time the client sees it; and the ones that come with the client, each off
    /// until the player ticks it.
    #[must_use]
    pub fn host(&self) -> PluginHost {
        self.host_with_sound(true)
    }

    /// [`Self::host`], offering plugins sound only where the client plays it (`sound`).
    #[must_use]
    pub fn host_with_sound(&self, sound: bool) -> PluginHost {
        let mut own = Vec::new();
        if let Some(dir) = &self.settings_dir {
            let plugins = dir.join(PLUGINS_DIR_NAME);
            let _ = std::fs::create_dir_all(&plugins);
            own.push(plugins);
        }
        let storage: Box<dyn PluginStorage> = match &self.settings_dir {
            Some(dir) => Box::new(DirStorage {
                root: dir.join(STORE_DIR_NAME),
            }),
            None => Box::new(pyreal_plugin_host::MemoryStorage::default()),
        };
        let mut config = HostConfig::new(
            "dereth-desktop",
            vec![
                HostCapability::Core,
                HostCapability::UiWindow,
                HostCapability::UiHud,
                HostCapability::OverlayWorld,
                HostCapability::OverlayArrow,
                HostCapability::OverlayRadar,
                HostCapability::OverlayMap,
                HostCapability::MapClicks,
                HostCapability::NavMoveto,
                HostCapability::NavJourney,
                HostCapability::NavPath,
                HostCapability::NavSit,
                HostCapability::SessionPregame,
                HostCapability::SessionNotice,
                HostCapability::SessionAccount,
                HostCapability::PeersLocal,
                HostCapability::NetHttp,
                HostCapability::Messages,
                HostCapability::UiIcons,
                HostCapability::RetailUi,
                HostCapability::GameData,
                HostCapability::CraftRecipes,
                HostCapability::WorldPicks,
                HostCapability::UiCamera,
                HostCapability::WorldLight,
                HostCapability::AudioPlay,
                HostCapability::Quests,
                HostCapability::QuestsFlags,
                HostCapability::Toolbar,
                HostCapability::Bindings,
                HostCapability::Status,
                HostCapability::UiImmediate,
                HostCapability::UiImmediateText,
                HostCapability::UiDrag,
            ],
        );
        if !sound {
            config
                .capabilities
                .retain(|c| *c != HostCapability::AudioPlay);
        }
        config.watch = self.watch;
        // `PYREAL_PLUGIN_PROFILE=1`: each Lua plugin writes where its time goes to its console
        // (and so to the log, `dereth::plugin` at debug) every half minute.
        config.limits.profile =
            std::env::var_os("PYREAL_PLUGIN_PROFILE").is_some_and(|v| !v.is_empty() && v != "0");
        let mut host = PluginHost::new(
            config,
            Box::new(pyreal_plugin_lua::LuauEngine),
            Box::new(DirSource::new(self.extra_dirs.clone())),
            storage,
        )
        .with_engine(Box::new(pyreal_plugin_wasm::WasmEngine::interpreted()))
        .with_net(Box::new(ThreadNet::default()))
        .with_found(Box::new(DirSource::new(own)))
        .with_offered(Box::new(DirSource::new(self.offered_dirs.clone())))
        .with_found(Box::new(DirSource::new(
            self.bundled_dir.iter().cloned().collect(),
        )));
        if let Some(dir) = &self.settings_dir {
            // RynthSuite beside the settings folder, or where `PYREAL_RYNTHSUITE_DIR` says.
            let suite = pyreal_plugin_host::automation::files::suite::suite_dir(dir);
            host = host
                .with_files(Box::new(
                    DirFiles {
                        root: dir.join(DATA_DIR_NAME),
                    }
                    .with_publications(),
                ))
                .with_automation_dir(dir.clone())
                .with_scripts(
                    Box::new(pyreal_plugin_lua::RynthLuaEngine),
                    Box::new(scripts::ScriptDir::open(&suite, &scripts::EXAMPLES)),
                    Box::new(scripts::ScriptData::open(&suite)),
                )
                .with_suite_dir(suite);
        }
        if let Some(dir) = &self.settings_dir {
            match LoopbackPeers::open(dir) {
                Ok(p) => host = host.with_peers(Box::new(p)),
                Err(e) => tracing::warn!("the plugin bus between clients is off: {e}"),
            }
        }
        self.apply_policy(&mut host);
        host.set_weakness_table(self.weakness_table.clone());
        host.load_all();
        host
    }

    /// Set the world's policy on `host` from the strongest source that has one, or the defaults
    /// when none has.
    pub fn apply_policy(&self, host: &mut PluginHost) {
        host.forget_world_policy();
        if let Some((source, text)) = self.policy_sources().choose() {
            use pyreal_plugin_host::policy_source::{is_url, now_unix, read};
            let url = is_url(&text).then(|| text.clone());
            let fetched = url.is_some();
            let inline = matches!(source, pyreal_plugin_api::PolicySource::KnownServers { .. });
            let read = move || {
                let doc = if inline { Ok(text) } else { policy_text(&text) };
                read(source, doc, url, now_unix())
            };
            if fetched && !inline {
                // Fetched off the frame; the plugins wait for it.
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(read());
                });
                host.world_policy_coming(rx);
            } else {
                let (policy, origin) = read();
                host.set_world_policy_from(policy, origin);
            }
        }
    }

    /// A session began, perhaps on another world over the same data files: the host keeps its
    /// plugins and takes the new world's policy, its source and its server from `cfg`.
    pub fn session_began(
        &mut self,
        cfg: &pyreal_client_runtime::config::Config,
        host: &mut PluginHost,
    ) {
        self.policy.clone_from(&cfg.plugin_policy);
        self.policy_source.clone_from(&cfg.plugin_policy_source);
        self.server_host = Some(cfg.host.clone()).filter(|h| !h.is_empty());
        self.weakness_table.clone_from(&cfg.weakness_table);
        host.set_weakness_table(cfg.weakness_table.clone());
        self.apply_policy(host);
    }

    /// What each source has for the world's policy: `--plugin-policy` as its server's or its
    /// entry's, and the list of known servers' row for its address.
    fn policy_sources(&self) -> pyreal_plugin_host::policy_source::Sources {
        let mut s = pyreal_plugin_host::policy_source::Sources {
            known: self
                .server_host
                .as_deref()
                .and_then(pyreal_plugin_host::policy_source::known_server),
            ..Default::default()
        };
        if self.policy_source.as_deref() == Some("server") {
            s.server.clone_from(&self.policy);
        } else {
            s.world_list.clone_from(&self.policy);
        }
        s
    }

    /// Install the host into the application's frame, reading the game's data through the
    /// application's data files.
    pub fn install(&self, app: &mut crate::app::CoreApp) {
        let host = self
            .host_with_sound(app.audio.is_some())
            .with_game_data(Box::new(StoreData(app.store.clone())));
        app.install_frame_hook(Box::new(PluginHook { host }));
    }
}

/// The retail data files, as the plugin host reads the game's data for plugins.
#[derive(Debug, Clone)]
struct StoreData(std::sync::Arc<pyreal_dat::RetailDatStore>);

impl pyreal_plugin_host::gamedata::PluginGameData for StoreData {
    fn read_cell(&self, id: u32) -> Option<Vec<u8>> {
        self.0.read_cell(pyreal_primitives::DataId(id)).ok()
    }

    fn read_portal(&self, id: u32) -> Option<Vec<u8>> {
        self.0.read_portal(pyreal_primitives::DataId(id)).ok()
    }

    fn picture(&self, what: &pyreal_plugin_host::gamedata::Picture) -> Option<(u32, u32, Vec<u8>)> {
        use pyreal_plugin_host::gamedata::Picture;
        use pyreal_primitives::DataId;
        use pyreal_ui_logic::items;
        let textures = pyreal_scene::textures::TextureStore::new(&self.0);
        let lookup = |group: u32, value: u32| {
            pyreal_client_runtime::assets::enum_did(&*self.0, group, value)
        };
        let recipe = match *what {
            Picture::Icon(did) => {
                let icon = textures.bgra8(DataId(did)).ok()?;
                return Some((icon.width, icon.height, rgba(icon.pixels.concat())));
            }
            Picture::Object(ref d) => items::object_recipe_by(&lookup, d),
            Picture::Spell {
                icon,
                power,
                bitfield,
            } => items::spell_recipe_by(&lookup, power, Some(DataId(icon)), bitfield),
        };
        let layer = |id| textures.icon_data(id).ok();
        let made = pyreal_ui_logic::icon::composite(recipe, &layer)?;
        let (width, height) = (made.width, made.height);
        Some((width, height, rgba(made.levels.into_iter().next()?)))
    }
}

/// BGRA pixels as RGBA.
fn rgba(mut pixels: Vec<u8>) -> Vec<u8> {
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    pixels
}

/// The plugin host installed in the application's frame, if any.
pub fn host_mut(app: &mut crate::app::CoreApp) -> Option<&mut PluginHost> {
    app.frame_hook_mut()
        .and_then(|h| h.as_any_mut().downcast_mut::<PluginHook>())
        .map(|hook| &mut hook.host)
}

/// Have the installed host read the game's data through the application's files as they are now:
/// the same files, with more of the world's published records over them. The plugins go on as
/// they were.
pub fn reread_game_data(app: &mut crate::app::CoreApp) {
    let store = app.store.clone();
    if let Some(host) = host_mut(app) {
        host.set_game_data(Box::new(StoreData(store)));
    }
}

/// Write every plugin store out, at shutdown.
pub fn flush(app: &mut crate::app::CoreApp) {
    if let Some(hook) = app
        .frame_hook_mut()
        .and_then(|h| h.as_any_mut().downcast_mut::<PluginHook>())
    {
        hook.host.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::{DirSource, DirStorage};
    use pyreal_plugin_host::{PluginSource, PluginStorage};

    /// An `https://` policy is fetched off the frame: building the host does not wait for a
    /// server that never answers.
    #[test]
    fn an_https_policy_is_not_waited_for_on_the_frame() {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = silent.local_addr().unwrap().port();
        let plugins = super::DesktopPlugins {
            policy: Some(format!("https://127.0.0.1:{port}/policy.json")),
            ..super::DesktopPlugins::default()
        };
        let started = std::time::Instant::now();
        let _host = plugins.host();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    /// Every capability the API names is the desktop client's.
    #[test]
    fn the_desktop_client_offers_every_capability() {
        use pyreal_plugin_api::HostCapability;
        let host = super::DesktopPlugins::default().host_with_sound(true);
        for c in HostCapability::ALL {
            assert!(host.config().capabilities.contains(&c), "{c:?}");
        }
    }

    /// `--plugin-policy` is its server's or its entry's as `--plugin-policy-source` says, and a
    /// server with neither gets its row in the list of known servers' rules.
    #[test]
    fn the_policy_comes_from_the_strongest_source_with_one() {
        use pyreal_plugin_api::{BotFeature, GateContext, PolicySource};
        let dir = std::env::temp_dir().join(format!("pyreal-policy-source-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy.toml");
        std::fs::write(
            &file,
            "policy_version = 1\n[automation]\ndefault = \"allow\"\n",
        )
        .unwrap();
        let host_of =
            |policy: Option<&std::path::Path>, source: Option<&str>, server: Option<&str>| {
                super::DesktopPlugins {
                    policy: policy.map(|p| p.display().to_string()),
                    policy_source: source.map(str::to_owned),
                    server_host: server.map(str::to_owned),
                    ..super::DesktopPlugins::default()
                }
                .host()
            };
        let levistras = Some("levistras.acportalstorm.com");
        let h = host_of(Some(&file), Some("server"), levistras);
        assert_eq!(h.policy_origin().source, PolicySource::Server);
        assert!(h.policy_origin().read_at.is_some());
        let h = host_of(Some(&file), None, levistras);
        assert_eq!(h.policy_origin().source, PolicySource::WorldList);
        let h = host_of(None, None, levistras);
        assert!(matches!(
            h.policy_origin().source,
            PolicySource::KnownServers { .. }
        ));
        assert!(h
            .gate(BotFeature::SelfBuff, None, &GateContext::default())
            .is_refused());
        let h = host_of(None, None, Some("127.0.0.1"));
        assert_eq!(h.policy_origin().source, PolicySource::Unpublished);
        assert!(h
            .gate(BotFeature::CombatUnattended, None, &GateContext::default())
            .is_allowed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The front door keeps the host across sessions on the same data files: each session start
    /// sets its own world's policy and origin, and forgets the last one's.
    #[test]
    fn a_second_session_on_the_same_files_takes_its_own_worlds_policy() {
        use pyreal_plugin_api::{BotFeature, GateContext, PolicySource};
        let dir =
            std::env::temp_dir().join(format!("pyreal-session-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy.toml");
        std::fs::write(
            &file,
            "policy_version = 1\n[automation]\ndefault = \"allow\"\n[bots]\ncombat = \"deny\"\n",
        )
        .unwrap();
        let cfg = |host: &str, policy: Option<&std::path::Path>, source: Option<&str>| {
            pyreal_client_runtime::config::Config {
                host: host.to_owned(),
                plugin_policy: policy.map(|p| p.display().to_string()),
                plugin_policy_source: source.map(str::to_owned),
                ..pyreal_client_runtime::config::Config::default()
            }
        };
        let ctx = GateContext::default();
        let mut plugins = super::DesktopPlugins::default();
        let first = cfg("127.0.0.1", Some(&file), Some("server"));
        let mut host = plugins.host();
        plugins.session_began(&first, &mut host);
        assert_eq!(host.policy_origin().source, PolicySource::Server);
        assert!(host.gate(BotFeature::Combat, None, &ctx).is_refused());

        // The second world is Levistras, which publishes nothing itself.
        plugins.session_began(&cfg("levistras.acportalstorm.com", None, None), &mut host);
        assert!(matches!(
            host.policy_origin().source,
            PolicySource::KnownServers { .. }
        ));
        assert!(host.gate(BotFeature::SelfBuff, None, &ctx).is_refused());

        // The third publishes nothing anywhere: everything is allowed again.
        plugins.session_began(&cfg("127.0.0.1", None, None), &mut host);
        assert_eq!(host.policy_origin().source, PolicySource::Unpublished);
        assert!(host.gate(BotFeature::Combat, None, &ctx).is_allowed());
        assert!(host.gate(BotFeature::SelfBuff, None, &ctx).is_allowed());

        // The fourth names its rules in its world list entry.
        plugins.session_began(&cfg("127.0.0.1", Some(&file), None), &mut host);
        assert_eq!(host.policy_origin().source, PolicySource::WorldList);
        assert!(host.gate(BotFeature::Combat, None, &ctx).is_refused());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One answer of `body` from a server on this machine, at the address given back.
    fn serve(head: &'static str, body: Vec<u8>) -> String {
        use std::io::{Read as _, Write as _};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0; 4096]);
            let _ = write!(
                s,
                "HTTP/1.1 {head}\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(&body);
        });
        format!("http://{at}/x")
    }

    #[test]
    fn an_address_a_world_names_is_https_on_the_public_internet_or_on_this_machine() {
        for (url, only) in [
            ("https://play.example.org/status", true),
            ("https://192.168.1.5/status", true),
            ("https://127.0.0.1.example.org/", true),
            ("http://127.0.0.1:9100/status", false),
            ("http://localhost:9100/status", false),
            ("http://[::1]:9100/status", false),
        ] {
            assert_eq!(super::public_only(url), Ok(only), "{url}");
        }
        for url in [
            "http://play.example.org/status",
            "http://127.0.0.1@play.example.org/",
            "file:///etc/hosts",
            "/etc/hosts",
        ] {
            assert!(super::public_only(url).is_err(), "{url}");
            assert!(super::fetch_world_text(url).is_err(), "{url}");
        }
        let private = super::fetch_world_text("https://192.168.1.5/status");
        assert!(
            private
                .as_ref()
                .is_err_and(|e| e.contains("private network")),
            "{private:?}"
        );
        let mut out = Vec::new();
        let private = super::fetch_bytes("https://10.0.0.1/pack", 9, &mut out);
        assert!(private.is_err_and(|e| e.contains("private network")));
        let text = super::fetch_world_text(&serve("200 OK", b"here".to_vec()));
        assert_eq!(text.as_deref(), Ok("here"));
    }

    #[test]
    fn a_worlds_pack_is_written_up_to_its_size_and_a_redirect_is_not_followed() {
        let mut out = Vec::new();
        let r = super::fetch_bytes(&serve("200 OK", b"pack".to_vec()), 4, &mut out);
        assert_eq!((r, out.as_slice()), (Ok(()), b"pack".as_slice()));
        let r = super::fetch_bytes(&serve("200 OK", vec![7; 50_000]), 4, &mut Vec::new());
        assert!(r.is_err(), "more than named");
        let to = "302 Found\r\nLocation: http://127.0.0.1:1/";
        let r = super::fetch_bytes(&serve(to, Vec::new()), 4, &mut Vec::new());
        assert!(r.as_ref().is_err_and(|e| e.contains("302")), "{r:?}");
    }

    #[test]
    fn a_published_record_is_read_whole_from_a_200_and_never_past_its_size() {
        let r = super::fetch_published(&serve("200 OK", b"record".to_vec()), 6);
        assert_eq!(r.as_deref(), Ok(b"record".as_slice()));
        let r = super::fetch_published(&serve("200 OK", vec![7; 50_000]), 6);
        assert!(r.is_err(), "more than named");
        let to = "302 Found\r\nLocation: http://127.0.0.1:1/";
        let r = super::fetch_published(&serve(to, Vec::new()), 6);
        assert!(r.as_ref().is_err_and(|e| e.contains("302")), "{r:?}");
        let r = super::fetch_published(&serve("404 Not Found", Vec::new()), 6);
        assert!(r.as_ref().is_err_and(|e| e.contains("404")), "{r:?}");
        let private = super::fetch_published("https://10.0.0.1/overlay/manifest", 9);
        assert!(private.is_err_and(|e| e.contains("private network")));
        assert!(super::fetch_published("file:///etc/hosts", 9).is_err());
    }

    #[test]
    fn a_plugins_request_to_a_name_of_this_machine_is_not_made() {
        use ureq::unversioned::resolver::Resolver as _;
        let uri: ureq::http::Uri = "https://localhost:443/".parse().unwrap();
        let config = ureq::config::Config::default();
        let timeout = ureq::unversioned::transport::NextTimeout {
            after: ureq::unversioned::transport::time::Duration::NotHappening,
            reason: ureq::Timeout::Resolve,
            per_read: None,
            per_write: None,
        };
        let refused = super::PublicOnly::default().resolve(&uri, &config, timeout);
        assert!(
            matches!(&refused, Err(ureq::Error::Io(e)) if e.kind() == std::io::ErrorKind::PermissionDenied),
            "{refused:?}"
        );
        let r = super::fetch(
            &pyreal_plugin_host::HttpRequest {
                method: "GET".into(),
                url: "https://localhost:1/".into(),
                headers: Vec::new(),
                body: None,
            },
            true,
        );
        assert!(
            r.as_ref().is_err_and(|e| e.contains("private network")),
            "{r:?}"
        );
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("pyreal-plugins-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("scratch");
        d
    }

    #[test]
    fn a_folder_of_packages_is_read_and_an_edited_one_is_reported_changed() {
        let root = scratch("source");
        let pkg = root.join("xp");
        std::fs::create_dir_all(pkg.join(".git")).expect("dirs");
        std::fs::write(
            pkg.join("plugin.toml"),
            "id = \"t.xp\"\nname = \"X\"\nversion = \"1.0.0\"\napi = \"0.1\"\n",
        )
        .expect("write");
        std::fs::write(pkg.join("main.lua"), "print(1)").expect("write");
        std::fs::write(pkg.join(".git/HEAD"), "x").expect("write");
        let mut s = DirSource::new(vec![root.clone()]);
        let list = s.list();
        assert_eq!(list.len(), 1);
        assert_eq!(
            list[0].files.keys().cloned().collect::<Vec<_>>(),
            ["main.lua", "plugin.toml"]
        );
        assert!(s.changed().is_empty());
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        let f = std::fs::File::options()
            .write(true)
            .open(pkg.join("main.lua"))
            .expect("open");
        f.set_modified(later).expect("touch");
        assert_eq!(
            s.changed()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["t.xp"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn two_clients_on_the_loopback_bus_hear_each_other_and_not_themselves() {
        use pyreal_plugin_host::{PeerMessage, PluginPeers};
        let root = scratch("peers");
        let mut a = super::LoopbackPeers::open(&root).expect("a");
        let mut b = super::LoopbackPeers::open(&root).expect("b");
        let m = PeerMessage {
            from: "Leader".into(),
            plugin: "network.dereth.follow".into(),
            channel: "where".into(),
            data: "{\"n\":1}".into(),
            client: String::new(),
        };
        a.send(&m);
        // Polled until it arrives; the bound only ends a hang.
        let give_up = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut heard = Vec::new();
        while heard.is_empty() && std::time::Instant::now() < give_up {
            heard.extend(b.receive());
            if heard.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        // Heard as the socket it came from, whatever the sender put there.
        let from_a = PeerMessage {
            client: format!("127.0.0.1:{}", a.port),
            ..m
        };
        assert_eq!(heard, vec![from_a]);
        assert!(a.receive().is_empty(), "the sender does not hear itself");
        drop(a);
        drop(b);
        assert_eq!(
            std::fs::read_dir(root.join(super::PEERS_DIR_NAME))
                .map(Iterator::count)
                .unwrap_or(0),
            0,
            "each client takes its listing down"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Set a listing's modified time, as the clock would have left it.
    fn date_listing(path: &std::path::Path, at: std::time::SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|f| f.set_modified(at))
            .expect("dated");
    }

    /// Let the next poll refresh the listing, as if its interval had passed.
    fn refresh_due(p: &mut super::LoopbackPeers) {
        p.refreshed = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(11))
            .expect("the clock has run eleven seconds");
    }

    /// A running client's listing keeps being found: a refresh moves its time and makes it again.
    #[test]
    fn a_refresh_moves_a_listing_back_past_the_stale_limit_and_makes_a_removed_one_again() {
        use pyreal_plugin_host::PluginPeers;
        let root = scratch("peers-refresh");
        let mut a = super::LoopbackPeers::open(&root).expect("a");
        let b = super::LoopbackPeers::open(&root).expect("b");
        let limit = std::time::Duration::from_secs(super::PEER_STALE_SECS);
        let long_ago = std::time::SystemTime::now() - 2 * limit;
        date_listing(&a.listing(), long_ago);
        refresh_due(&mut a);
        let _ = a.receive();
        let refreshed = std::fs::metadata(a.listing())
            .and_then(|m| m.modified())
            .expect("listed");
        assert!(
            refreshed > long_ago + limit,
            "the refresh moved the listing's time: {long_ago:?} -> {refreshed:?}"
        );
        assert_eq!(b.others(), vec![a.port], "the other client still finds it");
        std::fs::remove_file(a.listing()).expect("removed");
        refresh_due(&mut a);
        let _ = a.receive();
        assert_eq!(b.others(), vec![a.port], "a removed listing is made again");
        drop((a, b));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A clock set back does not drop running clients.
    #[test]
    fn a_listing_dated_ahead_of_the_clock_is_kept() {
        let root = scratch("peers-ahead");
        let a = super::LoopbackPeers::open(&root).expect("a");
        let b = super::LoopbackPeers::open(&root).expect("b");
        let ahead = std::time::SystemTime::now() + std::time::Duration::from_secs(3_600);
        date_listing(&a.listing(), ahead);
        assert_eq!(b.others(), vec![a.port]);
        assert!(a.listing().is_file(), "the listing is not removed");
        drop((a, b));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Earlier clients list themselves with an empty file and read only a listing's name and time.
    #[test]
    fn an_earlier_clients_empty_listing_is_sent_to_and_ours_reads_as_its_did() {
        use pyreal_plugin_host::{PeerMessage, PluginPeers};
        let root = scratch("peers-earlier");
        let mut a = super::LoopbackPeers::open(&root).expect("a");
        let earlier = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0)).expect("bound");
        // The bound only ends a hang.
        earlier
            .set_read_timeout(Some(std::time::Duration::from_secs(30)))
            .expect("timeout");
        let port = earlier.local_addr().expect("addr").port();
        let dir = root.join(super::PEERS_DIR_NAME);
        std::fs::write(dir.join(format!("{port}.peer")), b"").expect("listed");
        let m = PeerMessage {
            from: "Leader".into(),
            plugin: "test.follow".into(),
            channel: "where".into(),
            data: "{\"n\":1}".into(),
            client: String::new(),
        };
        a.send(&m);
        let mut buf = vec![0_u8; 65_536];
        let (n, _) = earlier.recv_from(&mut buf).expect("heard");
        let v = pyreal_plugin_api::Value::from_json(std::str::from_utf8(&buf[..n]).expect("text"))
            .expect("json");
        assert_eq!(v.get("channel").as_str(), Some("where"));
        let name = a
            .listing()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        assert_eq!(name, Some(format!("{}.peer", a.port)));
        let age = std::fs::metadata(a.listing())
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok());
        assert!(
            age.is_some_and(|age| age.as_secs() <= super::PEER_STALE_SECS),
            "{age:?}"
        );
        drop(a);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_store_round_trips_through_its_file() {
        let root = scratch("store");
        let mut s = DirStorage { root: root.clone() };
        s.save("t.xp", "character:Aldric", "{\"n\":1}");
        assert_eq!(
            s.load("t.xp", "character:Aldric").as_deref(),
            Some("{\"n\":1}")
        );
        assert!(root.join("t.xp").join("character_Aldric.json").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The plugins that come with the client are found where each release puts them for its
    /// program: beside it (the Windows folder) or among a macOS bundle's resources; a build with
    /// none finds none, and a build of one's own in a source checkout finds none of the checkout's
    /// plugins by itself.
    #[test]
    fn the_plugins_that_come_with_the_client_are_found_where_each_release_puts_them() {
        let root = scratch("bundled-dirs");
        let windows = root.join("pyreal-0.5.0");
        std::fs::create_dir_all(windows.join("plugins")).expect("dirs");
        assert_eq!(
            super::bundled_dir_for(&windows.join("pyreal.exe")),
            Some(windows.join("plugins"))
        );
        let mac = root.join("Pyreal.app").join("Contents");
        std::fs::create_dir_all(mac.join("MacOS")).expect("dirs");
        std::fs::create_dir_all(mac.join("Resources").join("plugins")).expect("dirs");
        let found = super::bundled_dir_for(&mac.join("MacOS").join("pyreal"));
        assert!(found.is_some_and(|d| d.ends_with("Resources/plugins") && d.is_dir()));
        let own_build = root.join("target").join("release");
        std::fs::create_dir_all(&own_build).expect("dirs");
        assert_eq!(super::bundled_dir_for(&own_build.join("pyreal.exe")), None);
        // A build of one's own in a source checkout's `target` folder finds none of the
        // checkout's plugins, for its profile's folder and for a target's: it finds what any
        // client finds.
        let checkout = root.join("checkout");
        std::fs::create_dir_all(checkout.join("pyreal").join("plugins")).expect("dirs");
        for build in [
            checkout.join("target").join("release"),
            checkout
                .join("target")
                .join("x86_64-pc-windows-msvc")
                .join("release"),
        ] {
            std::fs::create_dir_all(&build).expect("dirs");
            assert_eq!(super::bundled_dir_for(&build.join("pyreal.exe")), None);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// One frame of `host`, at `t` seconds, with no character in the world: answers the commands
    /// the host claims.
    fn step(host: &mut pyreal_plugin_host::PluginHost, t: f64) -> Vec<String> {
        let view = pyreal_client_contract::EmptyGameView;
        let world = pyreal_client_model::World::new();
        let table = pyreal_client_model::cmd::CommandInterp::new();
        let mut frame = pyreal_client_runtime::frame_hook::HookFrame::new(
            &view,
            &world,
            &table,
            t,
            t,
            &[],
            &[],
        );
        host.step(&mut frame);
        frame.into_output().verbs.unwrap_or_default()
    }

    /// A plugin package folder `dir`/`folder` of id `id`, active before the world too.
    fn plugin_at(dir: &std::path::Path, folder: &str, id: &str) {
        let at = dir.join(folder);
        std::fs::create_dir_all(&at).expect("dirs");
        std::fs::write(
            at.join("plugin.toml"),
            format!(
                "id = \"{id}\"\nname = \"{folder}\"\nversion = \"1.0.0\"\napi = \"0.1\"\ncontexts = [\"pregame\", \"world\"]\n"
            ),
        )
        .expect("write");
        std::fs::write(at.join("main.lua"), "print('up')").expect("write");
    }

    /// Every way the desktop finds a plugin (its settings folder's `plugins`, a folder the
    /// launcher offers with `--offer-plugins`, the plugins that come with the client) lists it,
    /// and `/plugin` is the client's from the first frame, with nothing to turn on first. The
    /// launcher's plugin loads at the first start with no tick; the others wait for theirs, and a
    /// `--plugins` folder's plugin loads at once. Each tick and untick is kept in the settings
    /// folder for the next start: the launcher's plugin, unticked, stays off though the launcher
    /// offers it still.
    #[test]
    fn the_launchers_plugins_load_at_first_and_the_others_wait_for_their_tick() {
        let root = scratch("found-sources");
        let settings = root.join("settings");
        plugin_at(&settings.join("plugins"), "mine", "t.mine");
        let offered = root.join("launcher");
        plugin_at(&offered, "installed", "t.installed");
        let bundled = root.join("bundled");
        plugin_at(&bundled, "sample", "t.sample");
        let named = root.join("named");
        plugin_at(&named, "asked", "t.asked");
        let desktop = super::DesktopPlugins {
            settings_dir: Some(settings),
            extra_dirs: vec![named],
            offered_dirs: vec![offered],
            bundled_dir: Some(bundled),
            ..super::DesktopPlugins::default()
        };
        let loaded = |h: &pyreal_plugin_host::PluginHost| -> Vec<String> {
            h.plugins().into_iter().map(|p| p.id).collect()
        };
        let listed = |h: &pyreal_plugin_host::PluginHost| -> Vec<(String, bool)> {
            h.found().into_iter().map(|f| (f.id, f.on)).collect()
        };
        let mut host = desktop.host();
        let verbs = step(&mut host, 1.0);
        assert!(
            verbs.iter().any(|v| v == pyreal_plugin_host::HOST_VERB),
            "{verbs:?}"
        );
        for t in 2..4 {
            step(&mut host, f64::from(t));
        }
        assert_eq!(loaded(&host), ["t.asked", "t.installed"]);
        assert_eq!(
            listed(&host),
            [
                ("t.mine".to_owned(), false),
                ("t.installed".to_owned(), true),
                ("t.sample".to_owned(), false)
            ]
        );
        // The plugins folder's, enabled: it loads.
        assert!(host.set_ticked("t.mine", true).is_ok());
        step(&mut host, 5.0);
        assert_eq!(loaded(&host), ["t.asked", "t.installed", "t.mine"]);
        // The launcher's, disabled: it unloads.
        assert!(host.set_ticked("t.installed", false).is_ok());
        step(&mut host, 6.0);
        step(&mut host, 7.0);
        assert_eq!(loaded(&host), ["t.asked", "t.mine"]);
        drop(host);
        // The next start keeps both as the player left them.
        let mut again = desktop.host();
        step(&mut again, 1.0);
        step(&mut again, 2.0);
        assert_eq!(loaded(&again), ["t.asked", "t.mine"]);
        assert_eq!(
            listed(&again),
            [
                ("t.mine".to_owned(), true),
                ("t.installed".to_owned(), false),
                ("t.sample".to_owned(), false)
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
