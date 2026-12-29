//! The reports plugins publish (`files.publish_data`), written by a worker. A publisher holds the
//! lock only while it changes the queue, never through a disk operation.
//!
//! Ported from Dereth 3e3bfd80f.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use pyreal_plugin_host::slot::{LogShare, LOG_BYTES};
use pyreal_plugin_host::{FolderLimit, PluginFiles};

use super::DirFiles;

// A report is at most 64 KiB. Keep space for other plugins and replace an
// older report for the same file even when the queue is otherwise full.
const SLOTS: usize = 32;
const PER_PLUGIN: usize = 4;

/// The most failed reports of one plugin the log tells of in a minute.
const FAILURES_TOLD: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    plugin: String,
    path: String,
}

struct Report {
    bytes: Vec<u8>,
    limit: FolderLimit,
}

#[derive(Default)]
struct Pending {
    reports: BTreeMap<Key, Report>,
    failures: VecDeque<Key>,
}

/// The failed reports the log tells of, each plugin's within its share of the minute.
struct Failures {
    started: std::time::Instant,
    shares: BTreeMap<String, LogShare>,
}

impl Default for Failures {
    fn default() -> Self {
        Self {
            started: std::time::Instant::now(),
            shares: BTreeMap::new(),
        }
    }
}

impl Failures {
    fn tell(&mut self, key: &Key, error: &io::Error) {
        let now = self.started.elapsed().as_secs_f64();
        let share = self
            .shares
            .entry(key.plugin.clone())
            .or_insert_with(|| LogShare::new(FAILURES_TOLD, LOG_BYTES, now));
        let left_out = share.turn(now);
        Self::tell_left_out(&key.plugin, left_out);
        if share.take(key.path.len()) {
            tracing::warn!(plugin = %key.plugin, path = %key.path, %error, "could not publish plugin report");
        }
    }

    fn tell_left_out(plugin: &str, left_out: usize) {
        if left_out > 0 {
            tracing::warn!(%plugin, "{left_out} more plugin reports could not be published");
        }
    }
}

impl Drop for Failures {
    fn drop(&mut self) {
        for (plugin, share) in &mut self.shares {
            Self::tell_left_out(plugin, share.end(0.0));
        }
    }
}

struct Writer {
    pending: Arc<Mutex<Pending>>,
    tx: Option<mpsc::SyncSender<Key>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Writer {
    fn start(
        mut write: impl FnMut(&Key, Report) -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Key>(SLOTS);
        let pending = Arc::new(Mutex::new(Pending::default()));
        let shared = pending.clone();
        let worker = thread::Builder::new()
            .name("plugin-reports".into())
            .spawn(move || {
                let mut told = Failures::default();
                for key in rx {
                    let Some(report) = shared.lock().unwrap().reports.remove(&key) else {
                        continue;
                    };
                    if let Err(error) = write(&key, report) {
                        told.tell(&key, &error);
                        let mut queue = shared.lock().unwrap();
                        if queue.failures.len() == SLOTS {
                            queue.failures.pop_front();
                        }
                        queue.failures.push_back(key);
                    }
                }
            })?;
        Ok(Self {
            pending,
            tx: Some(tx),
            worker: Some(worker),
        })
    }

    fn send(&self, key: Key, report: Report) -> Result<bool, String> {
        let mut queue = self.pending.lock().map_err(|_| "report writer stopped")?;
        if !queue.reports.contains_key(&key) {
            if queue.reports.len() >= SLOTS
                || queue
                    .reports
                    .keys()
                    .filter(|k| k.plugin == key.plugin)
                    .count()
                    >= PER_PLUGIN
            {
                return Err("too many pending plugin reports".into());
            }
            // Publish the key under the same lock as the report. The
            // worker will see the latest value when it takes the key.
            self.tx
                .as_ref()
                .unwrap()
                .try_send(key.clone())
                .map_err(|e| e.to_string())?;
        }
        let before = queue.failures.len();
        queue.failures.retain(|failed| failed != &key);
        queue.reports.insert(key, report);
        Ok(before == queue.failures.len())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Drain in order, including an offline report made on context.end.
        self.tx.take();
        if self.worker.take().is_some_and(|w| w.join().is_err()) {
            tracing::warn!("plugin report writer stopped unexpectedly");
        }
    }
}

// A rename can overwrite a read-only file on Unix. Respect the existing
// file and never publish through links inside the data folder.
fn report_path(root: &Path, key: &Key) -> io::Result<std::path::PathBuf> {
    let path = root.join(&key.plugin).join(&key.path);
    let mut part = root.to_path_buf();
    for component in path.strip_prefix(root).map_err(io::Error::other)? {
        part.push(component);
        let meta = match std::fs::symlink_metadata(&part) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            // Refuse junctions and other reparse points too.
            if meta.file_attributes() & 0x400 != 0 {
                return Err(io::Error::other("linked report path"));
            }
        }
        if part == path {
            if !meta.is_file() || meta.permissions().readonly() {
                return Err(io::Error::other("report file is not writable"));
            }
        } else if !meta.is_dir() {
            return Err(io::Error::other("invalid report folder"));
        }
    }
    Ok(path)
}

// A Windows reader can briefly hold the previous report open without
// delete sharing. Give it a chance to finish, even on the last update.
#[cfg(any(windows, test))]
fn replace_when_closed(
    mut rename: impl FnMut() -> io::Result<()>,
    pause: impl Fn(),
) -> io::Result<()> {
    for _ in 0..4 {
        match rename() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => pause(),
            result => return result,
        }
    }
    rename()
}

// A reader can open the file at any time. Replace it only after the
// complete report has been written. Dot files never enter the plugin's list.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing report folder"))?;
    std::fs::create_dir_all(dir)?;
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".report-{}-{id}.tmp", std::process::id()));
    let mut f = options.open(&temp)?;
    let written = f.write_all(bytes);
    drop(f);
    let rename = || std::fs::rename(&temp, path);
    #[cfg(windows)]
    let rename = || {
        replace_when_closed(rename, || {
            thread::sleep(std::time::Duration::from_millis(5))
        })
    };
    if let Err(error) = written.and_then(|()| rename()) {
        let _ = std::fs::remove_file(temp);
        return Err(error);
    }
    Ok(())
}

fn disk_writer(mut files: DirFiles) -> io::Result<Writer> {
    Writer::start(move |key, report| {
        let path = report_path(&files.root, key)?;
        files
            .check_room(&key.plugin, &key.path, report.bytes.len(), report.limit)
            .map_err(io::Error::other)?;
        replace(&path, &report.bytes)
    })
}

struct PublishingFiles {
    disk: DirFiles,
    writer: Option<Writer>,
}

impl std::fmt::Debug for PublishingFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.disk.fmt(f)
    }
}

impl DirFiles {
    /// Publish replaceable snapshots on a worker, started on first use.
    /// All regular file operations keep their synchronous semantics.
    #[must_use]
    pub fn with_publications(self) -> impl PluginFiles {
        PublishingFiles {
            disk: self,
            writer: None,
        }
    }
}

impl PluginFiles for PublishingFiles {
    fn list(&mut self, plugin: &str) -> Vec<String> {
        self.disk.list(plugin)
    }
    fn read(&mut self, plugin: &str, path: &str) -> Option<Vec<u8>> {
        self.disk.read(plugin, path)
    }
    fn file_size(&mut self, plugin: &str, path: &str) -> Option<u64> {
        self.disk.file_size(plugin, path)
    }
    fn write(&mut self, plugin: &str, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.disk.write(plugin, path, bytes)
    }
    fn folder(&self, plugin: &str) -> Option<std::path::PathBuf> {
        self.disk.folder(plugin)
    }
    fn publish(
        &mut self,
        plugin: &str,
        path: &str,
        bytes: &[u8],
        limit: FolderLimit,
    ) -> Result<bool, String> {
        if self.writer.is_none() {
            self.writer = Some(disk_writer(self.disk.clone()).map_err(|e| e.to_string())?);
        }
        let key = Key {
            plugin: plugin.into(),
            path: path.into(),
        };
        self.writer.as_ref().unwrap().send(
            key,
            Report {
                bytes: bytes.to_vec(),
                limit,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn key(plugin: &str, path: &str) -> Key {
        Key {
            plugin: plugin.into(),
            path: path.into(),
        }
    }
    fn limit(files: usize) -> FolderLimit {
        FolderLimit { files, bytes: None }
    }
    fn report(text: &str) -> Report {
        Report {
            bytes: text.as_bytes().to_vec(),
            limit: limit(10),
        }
    }

    /// Behaviour: none (a paused disk never stalls a plugin reporting another update)
    #[test]
    fn a_busy_writer_keeps_the_last_pending_sample_per_path_and_drains_at_shutdown() {
        let (began, started) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let (sent, written) = mpsc::channel();
        let writer = Writer::start(move |key, item| {
            if item.bytes == b"first" {
                began.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(30)).unwrap();
            }
            sent.send((key.clone(), item.bytes)).unwrap();
            Ok(())
        })
        .unwrap();
        let file = key("test.reporting", "one");
        assert!(writer.send(file.clone(), report("first")).unwrap());
        started.recv_timeout(Duration::from_secs(30)).unwrap();
        for i in 0..PER_PLUGIN {
            let k = if i == 0 {
                file.clone()
            } else {
                key("test.reporting", &i.to_string())
            };
            assert!(writer.send(k, report("middle")).unwrap());
        }
        assert!(writer
            .send(key("test.reporting", "too-many"), report("busy"))
            .is_err());
        assert!(writer
            .send(key("test.other", "one"), report("other"))
            .unwrap());
        assert!(writer.send(file.clone(), report("offline")).unwrap());
        resume.send(()).unwrap();
        drop(writer);
        let output: Vec<_> = written.into_iter().collect();
        assert_eq!(output.len(), PER_PLUGIN + 2);
        assert_eq!(output[0], (file.clone(), b"first".to_vec()));
        assert_eq!(output[1], (file, b"offline".to_vec()));
        assert_eq!(
            output.last().unwrap(),
            &(key("test.other", "one"), b"other".to_vec())
        );
    }

    /// Behaviour: none (an earlier failure is reported once to the next publisher of that file)
    #[test]
    fn a_failed_write_is_reported_on_the_same_path_and_the_new_report_is_still_written() {
        let (sent, seen) = mpsc::channel();
        let writer = Writer::start(move |_, item| {
            if item.bytes == b"blocked" {
                return Err(io::Error::other("folder full"));
            }
            sent.send(item.bytes).unwrap();
            Ok(())
        })
        .unwrap();
        let k = key("test.stats", "one");
        writer.send(k.clone(), report("blocked")).unwrap();
        writer
            .send(key("test.other", "one"), report("next"))
            .unwrap();
        assert_eq!(seen.recv_timeout(Duration::from_secs(30)).unwrap(), b"next");
        assert!(writer
            .send(key("test.stats", "two"), report("other"))
            .unwrap());
        assert!(!writer.send(k.clone(), report("ready")).unwrap());
        assert_eq!(
            seen.recv_timeout(Duration::from_secs(30)).unwrap(),
            b"other"
        );
        assert_eq!(
            seen.recv_timeout(Duration::from_secs(30)).unwrap(),
            b"ready"
        );
        assert!(writer.send(k, report("offline")).unwrap());
        drop(writer);
        assert_eq!(seen.recv().unwrap(), b"offline");
    }

    /// Behaviour: none (the last publication can outlast a Windows reader without waiting forever)
    #[test]
    fn a_windows_sharing_conflict_gets_a_bounded_retry() {
        let mut errors = [5, 32].into_iter();
        replace_when_closed(
            || {
                errors
                    .next()
                    .map_or(Ok(()), |code| Err(io::Error::from_raw_os_error(code)))
            },
            || {},
        )
        .unwrap();
        let mut attempts = 0;
        let result = replace_when_closed(
            || {
                attempts += 1;
                Err(io::Error::from_raw_os_error(32))
            },
            || {},
        );
        assert!(result.is_err());
        assert_eq!(attempts, 5);
        let mut attempts = 0;
        assert!(replace_when_closed(
            || {
                attempts += 1;
                Err(io::Error::from_raw_os_error(3))
            },
            || {}
        )
        .is_err());
        assert_eq!(attempts, 1);
    }

    #[cfg(unix)]
    /// Behaviour: none (publishing honors read-only files and refuses links in plugin folders)
    #[test]
    fn a_linked_directory_or_protected_report_is_left_alone() {
        use std::hash::{BuildHasher, RandomState};
        use std::os::unix::fs::{symlink, PermissionsExt as _};
        let root = std::env::temp_dir().join(format!(
            "plugin-report-{:x}",
            RandomState::new().hash_one("protected")
        ));
        let id = "test.status";
        let target = root.join(id).join("monitor");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("read-only"), b"original").unwrap();
        fs::set_permissions(target.join("read-only"), fs::Permissions::from_mode(0o400)).unwrap();
        symlink(&target, root.join(id).join("alias")).unwrap();
        symlink(target.join("read-only"), target.join("link")).unwrap();
        let mut files = DirFiles { root: root.clone() }.with_publications();
        for name in ["monitor/read-only", "alias/unwanted", "monitor/link"] {
            files.publish(id, name, b"report", limit(10)).unwrap();
        }
        drop(files);
        assert_eq!(fs::read(target.join("read-only")).unwrap(), b"original");
        assert!(target.join("link").is_symlink());
        assert!(!target.join("unwanted").exists());
        fs::remove_dir_all(root).unwrap();
    }

    /// Behaviour: none (a complete report occupies one data file even at the folder limit)
    #[test]
    fn the_disk_writer_replaces_an_existing_report_and_leaves_a_full_folder_intact() {
        use std::hash::{BuildHasher, RandomState};
        let root = std::env::temp_dir().join(format!(
            "plugin-report-{:x}",
            RandomState::new().hash_one("replace")
        ));
        fs::create_dir(&root).unwrap();
        let mut files = DirFiles { root: root.clone() }.with_publications();
        let id = "test.status";
        let name = "monitor/hero.json";
        files.write(id, name, b"old").unwrap();
        assert_eq!(files.read(id, name).unwrap(), b"old");
        files.publish(id, name, b"complete", limit(1)).unwrap();
        files
            .publish(id, "monitor/extra.json", b"over quota", limit(1))
            .unwrap();
        drop(files);
        let mut files = DirFiles { root: root.clone() };
        assert_eq!(files.read(id, name).unwrap(), b"complete");
        assert_eq!(files.list(id), [name]);
        assert_eq!(
            fs::read_dir(root.join(id).join("monitor")).unwrap().count(),
            1
        );
        fs::remove_dir_all(root).unwrap();
    }

    /// Behaviour: none (a folder's files together stay within its total on the disk, whether a
    /// file is saved or published)
    #[test]
    fn a_folder_on_the_disk_is_held_to_its_total() {
        use std::hash::{BuildHasher, RandomState};
        let root = std::env::temp_dir().join(format!(
            "plugin-report-{:x}",
            RandomState::new().hash_one("total")
        ));
        let limit = FolderLimit {
            files: 1000,
            bytes: Some(10_000),
        };
        let mut files = DirFiles { root: root.clone() }.with_publications();
        let id = "test.status";
        let mut saved = 0;
        while files
            .check_room(id, &format!("saved/{saved}"), 900, limit)
            .is_ok()
        {
            files
                .write(id, &format!("saved/{saved}"), &[0; 900])
                .unwrap();
            saved += 1;
        }
        assert_eq!((saved, files.size(id)), (11, 9_900));
        files.publish(id, "fits", &[0; 100], limit).unwrap();
        files.publish(id, "over", b"x", limit).unwrap();
        files.publish(id, "saved/0", &[1; 900], limit).unwrap();
        drop(files);
        let mut files = DirFiles { root: root.clone() };
        assert_eq!(files.size(id), 10_000);
        assert_eq!(files.read(id, "over"), None);
        assert_eq!(files.read(id, "saved/0").unwrap(), [1; 900]);
        fs::remove_dir_all(root).unwrap();
    }
}
