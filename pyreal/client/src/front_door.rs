//! The screens before any world, on the desktop: the player's worlds, accounts and data files,
//! kept in `worlds.json` in the settings folder ([`pyreal_launch::state`]), passwords in the
//! system's secret store, and sessions started and ended in process.
//!
//! Each frame the host hands Horizon a [`FrontDoorView`] and carries out what the player asked
//! ([`FrontDoor::step`]). Logging in builds a [`pyreal_launch::LaunchPlan`] from the world, the
//! account and the data sets, and starts the session from it with the password from the vault.
//!
//! On the first run (no `worlds.json`) the old launcher's worlds, accounts and data folders are
//! imported from its folder, which is only read ([`pyreal_launch::state::import_launcher`]).
//!
//! A session that is lost is signed in to again after a wait, back to its character
//! ([`pyreal_launch::reconnect`], carried out in `front_door/reconnecting.rs`).
//!
//! A world whose wire is not known yet is probed on Play ([`pyreal_wire1999::probe`]), and the
//! answer is kept with it: a 1999 world signs in with `--wire 1999`, which picks the client's 1999
//! driver.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use pyreal_client_runtime::app::SessionStart;
use pyreal_horizon::clients::{ClientsRequest, ClientsView};
use pyreal_horizon::front_door::{
    CharacterRow, DatsFolder, DatsMark, DatsRow, DatsView, FrontDoorRequest, FrontDoorView,
    KeptAccount, SeveralView, WorldRow,
};
use pyreal_launch::choices::MissingSet;
use pyreal_launch::datset::{
    check_classicdereth, check_folder, check_folder_over, DatFileState, DatOrigin, DatSet, SetKind,
    CLASSICDERETH_SET,
};
use pyreal_launch::scan::{self, Match, Release, Scan};
use pyreal_launch::several::{SavedCharacter, WorldRule};
use pyreal_launch::state::{Account, LauncherState, Loaded};
use pyreal_launch::vault::Vault;
use pyreal_launch::LaunchPlan;
use pyreal_plugin_host::clients::{ClientRecord, Phase, Wish};
use pyreal_transport::status_ping::StatusReply;
use pyreal_wire1999::probe::Answer;

mod reconnecting;
pub use reconnecting::Connector;

/// Seconds since the epoch.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The ids of the default Modern, Classic and Original sets.
const MODERN_SET: &str = "eor";
const CLASSIC_SET: &str = "classic";
const ORIGINAL_SET: &str = "original";

/// The host's side of the screens before any world.
#[derive(Debug)]
pub struct FrontDoor {
    dir: PathBuf,
    state: LauncherState,
    vault: Box<dyn Vault>,
    message: Option<String>,
    /// The plan the session up was started from, and the password typed for it, kept once the
    /// server takes the login.
    session: Option<(LaunchPlan, Option<Typed>)>,
    /// Each address's check this run: its status ping and its wire. An unanswered ping is asked
    /// again at the next sign-in.
    pings: std::collections::BTreeMap<(String, u16), Checked>,
    /// The checks being asked, each on a thread of its own.
    asking: std::collections::BTreeMap<(String, u16), std::sync::mpsc::Receiver<Checked>>,
    /// A sign-in waiting for its world's check: slug, account, password, remember.
    waiting: Option<(String, String, String, bool)>,
    /// The later data files' folder as [`Self::view`] last read it, which it reads again only
    /// where a file changed in size or time: the view is made every frame.
    checked: std::cell::RefCell<Option<(PathBuf, Vec<DatFileState>)>>,
    /// The scan of the data files' folder under way, and the last one that ended this run.
    scanning: Option<Arc<Mutex<Scan>>>,
    scanned: Option<Scan>,
    /// worlds.json was there and could not be read: nothing is saved over it this session.
    keep_file: bool,
    /// The list of known worlds.
    directory: crate::world_directory::WorldDirectory,
    /// The device is still preparing its shaders: the screens say so while nothing else is said.
    preparing: bool,
    /// Whether a newer Pyreal is out, and whether the player lets the client check.
    updates: crate::update_check::UpdateCheck,
    /// Installs the newer release, in a build that can; the switches this client was started with,
    /// and how many steps it has taken.
    updater: Option<pyreal_updater::Updater>,
    start_args: Vec<String>,
    steps: u32,
    /// What the releases changed, for the Release Notes window.
    release_notes: crate::release_notes::ReleaseNotes,
    /// Play Several: the characters waiting for their worlds' rules or their turn to start.
    several: crate::several::Several,
    /// What starts a client for a character; none where no other window can be started.
    spawner: Option<Box<dyn crate::several::Spawner>>,
    /// The character this client was started to play by Play Several, and whether its sign-in
    /// has begun.
    play_as: Option<pyreal_client_runtime::config::PlayAs>,
    play_begun: bool,
    /// Why this client's last sign-in was refused or could not be made, for the Clients list.
    refused: Option<String>,
    /// The world and account last signed in to, for Retry, and that server's address.
    last_sign_in: Option<(String, String)>,
    last_address: String,
    /// The character-list notices already kept as the account's characters.
    characters_kept: u32,
    /// The Clients list as it was last built, and the clock Play Several's spacing is kept on.
    clients: ClientsView,
    clients_heard: Vec<ClientRecord>,
    started_at: std::time::Instant,
    /// Reconnecting after a lost connection.
    resume: reconnecting::Resume,
    /// How a test begins sessions, in place of the network.
    connector: Option<Connector>,
}

/// What one check of a world's address found.
#[derive(Debug, Clone, Default)]
struct Checked {
    /// Its status ping's answer: its era and systems.
    status: Option<StatusReply>,
    /// The wire it speaks, when that was asked: a world that answers the status ping speaks the
    /// later one.
    wire: Option<Answer>,
}

/// What the screens say while the device is still preparing its shaders (a driver whose cache is
/// cold, the first run on a card or after its driver is updated).
pub const PREPARING_SHADERS: &str = "Preparing shaders...";

/// A password typed to sign in, which the secret store keeps once the server takes it.
struct Typed {
    slug: String,
    account: String,
    password: String,
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Typed")
            .field("slug", &self.slug)
            .field("account", &self.account)
            .field("password", &"***")
            .finish()
    }
}

impl FrontDoor {
    /// The worlds kept in `dir`, or on a first run the old launcher's from `legacy` (only read).
    /// When no data files are known yet, `found` (the folder the run was pointed at, when it
    /// holds the later files) becomes the default set.
    #[must_use]
    pub fn open(
        dir: &Path,
        legacy: Option<&Path>,
        vault: Box<dyn Vault>,
        found: Option<&Path>,
    ) -> Self {
        let (mut state, loaded) = LauncherState::load(dir);
        let keep_file = matches!(loaded, Loaded::Unreadable(_));
        let mut save = false;
        match loaded {
            Loaded::Fresh => {
                if let Some((imported, what)) =
                    legacy.and_then(pyreal_launch::state::import_launcher)
                {
                    tracing::info!(
                        "first run -- imported {} world(s), {} account(s) and {} data set(s) from \
                         the old launcher{}",
                        what.worlds,
                        what.accounts,
                        what.dat_sets,
                        if what.unplaced.is_empty() {
                            String::new()
                        } else {
                            format!("; no address for {}", what.unplaced.join(", "))
                        }
                    );
                    state = imported;
                    save = true;
                }
            }
            Loaded::Read => {}
            Loaded::Partly { reset, .. } => {
                for r in reset {
                    tracing::warn!("worlds.json: {} reset: {}", r.part, r.error);
                }
            }
            Loaded::SetAside(bad) => {
                tracing::warn!("worlds.json did not read; kept as {}", bad.display());
            }
            Loaded::Unreadable(why) => {
                tracing::error!(
                    "worlds.json could not be read ({why}); it is left as it is and not saved \
                     over this session"
                );
            }
        }
        save |= give_the_1999_set_its_id(&mut state);
        if state.shared_set().is_none() {
            if let Some(set) = found.and_then(|d| check_folder(SetKind::Modern, d, MODERN_SET).ok())
            {
                state.adopt_default_set(set);
                save = true;
            }
        }
        // Folders chosen one by one, before there was a single one, share the closest they can.
        if state.dat_folder.is_none() {
            state.dat_folder = scan::common_folder(&sets_in_use(&state));
            save |= state.dat_folder.is_some();
        }
        let me = Self {
            dir: dir.to_path_buf(),
            state,
            vault,
            message: None,
            session: None,
            pings: std::collections::BTreeMap::new(),
            asking: std::collections::BTreeMap::new(),
            waiting: None,
            checked: std::cell::RefCell::new(None),
            scanning: None,
            scanned: None,
            keep_file,
            preparing: false,
            directory: crate::world_directory::WorldDirectory::open(dir),
            updates: crate::update_check::UpdateCheck::open(
                dir,
                crate::update_check::UPDATE_URL,
                crate::update_check::SOURCE_URL,
                crate::update_check::VERSION,
            ),
            updater: None,
            start_args: Vec::new(),
            steps: 0,
            release_notes: crate::release_notes::ReleaseNotes::new(crate::update_check::VERSION),
            several: crate::several::Several::default(),
            spawner: None,
            play_as: None,
            play_begun: false,
            refused: None,
            last_sign_in: None,
            last_address: String::new(),
            characters_kept: 0,
            clients: ClientsView::default(),
            clients_heard: Vec::new(),
            started_at: std::time::Instant::now(),
            resume: reconnecting::Resume::default(),
            connector: None,
        };
        if save {
            me.save();
        }
        me
    }

    /// Install newer releases with `updater`, starting the new client with this one's `args`.
    pub fn set_updater(&mut self, updater: pyreal_updater::Updater, args: Vec<String>) {
        self.updater = Some(updater);
        self.start_args = args;
    }

    fn save(&self) {
        if self.keep_file {
            return;
        }
        if let Err(e) = self.state.save(&self.dir) {
            tracing::warn!("could not keep the worlds in {}: {e}", self.dir.display());
        }
    }

    /// Play `play`'s character, as a client Play Several started: signed in once the data files
    /// are read, with the account's kept password, and nothing saved over the player's worlds.
    pub fn play_as(&mut self, play: pyreal_client_runtime::config::PlayAs) {
        self.keep_file = true;
        self.play_as = Some(play);
        self.play_begun = false;
    }

    /// Start Play Several's clients with `spawner`.
    pub fn set_spawner(&mut self, spawner: Box<dyn crate::several::Spawner>) {
        self.spawner = Some(spawner);
    }

    /// Play Several's switch for its clients, as kept.
    #[must_use]
    pub fn background_low_power(&self) -> bool {
        self.state.settings.background_low_power
    }

    /// What a bug report takes out of its text, and the world it was made on. A world is public
    /// when the world list has its address; a list not read yet makes every world private.
    #[must_use]
    pub fn report_facts(&self) -> crate::bug_report::Facts {
        let listed = |host: &str, port: u16| {
            self.directory.listed().any(|w| {
                w.endpoint
                    .as_ref()
                    .is_some_and(|e| e.address.eq_ignore_ascii_case(host) && e.port == port)
            })
        };
        let private_worlds = self
            .state
            .worlds
            .iter()
            .filter(|w| !listed(&w.host, w.port))
            .map(|w| (w.name.clone(), w.host.clone()))
            .collect();
        let world = self.session.as_ref().map(|(plan, _)| {
            let kind = if listed(&plan.host, plan.port) {
                pyreal_client_runtime::bug_report::details::WorldKind::Public
            } else if crate::bug_report::is_local_host(&plan.host) {
                pyreal_client_runtime::bug_report::details::WorldKind::Local
            } else {
                pyreal_client_runtime::bug_report::details::WorldKind::Private
            };
            (plan.world_name.clone(), plan.host.clone(), kind)
        });
        crate::bug_report::Facts {
            accounts: self
                .state
                .accounts
                .iter()
                .map(|a| a.username.clone())
                .collect(),
            private_worlds,
            world,
        }
    }

    /// The folders of the default Modern set and of a pair for the menu's world (the Classic
    /// set, else the Original one), when they are known.
    #[must_use]
    pub fn dat_dirs(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        (
            self.state.shared_set().map(|s| s.path.clone()),
            self.state
                .default_set(SetKind::Classic)
                .or_else(|| self.state.default_set(SetKind::Original))
                .map(|s| s.path.clone()),
        )
    }

    /// The folder of the default pair of `kind`, when it is known.
    fn pair_dir(&self, kind: SetKind) -> Option<PathBuf> {
        self.state.default_set(kind).map(|s| s.path.clone())
    }

    /// The folder of ClassicDereth's files, when it is known.
    #[cfg(test)]
    fn classicdereth_dir(&self) -> Option<PathBuf> {
        self.state
            .dat_sets
            .iter()
            .find(|s| s.id == CLASSICDERETH_SET)
            .map(|s| s.path.clone())
    }

    /// Add the world a join link (`pyreal://join?...`) names, and select it.
    pub fn add_join_link(&mut self, link: &str) {
        let added = pyreal_launch::join::parse(link)
            .map_err(|e| e.to_string())
            .and_then(|l| {
                self.state
                    .add_custom_world(
                        &l.name,
                        &l.host,
                        &l.port.to_string(),
                        None,
                        pyreal_launch::Emulator::Unknown,
                    )
                    .map_err(|e| e.to_string())
            });
        match added {
            Ok(slug) => {
                self.state.last_world = Some(slug);
                self.save();
            }
            Err(e) => self.message = Some(e),
        }
    }

    /// Show `text` on the screens until the next message replaces it.
    pub fn say(&mut self, text: String) {
        self.message = Some(text);
    }

    /// What the screens show this frame.
    #[must_use]
    pub fn view(&self) -> FrontDoorView {
        let modern = self.dat_dirs().0;
        let ready = modern.as_deref().is_some_and(|d| {
            let mut checked = self.checked.borrow_mut();
            let previous = checked
                .as_ref()
                .filter(|(at, _)| at == d)
                .map_or(&[][..], |(_, files)| files.as_slice());
            match check_folder_over(SetKind::Modern, d, MODERN_SET, previous) {
                Ok(set) => {
                    *checked = Some((d.to_path_buf(), set.files));
                    true
                }
                Err(_) => {
                    *checked = None;
                    false
                }
            }
        });
        FrontDoorView {
            worlds: self
                .state
                .worlds
                .iter()
                .map(|w| {
                    let account = self
                        .state
                        .world_prefs
                        .get(&w.slug)
                        .and_then(|p| p.account.clone());
                    let password_saved = account
                        .as_deref()
                        .and_then(|a| self.state.account(&w.slug, a))
                        .is_some_and(|a| a.remember);
                    WorldRow {
                        slug: w.slug.clone(),
                        name: w.name.clone(),
                        host: w.host.clone(),
                        port: w.port,
                        account,
                        password_saved,
                        accounts: self
                            .state
                            .accounts_for(&w.slug)
                            .map(|a| KeptAccount {
                                name: a.username.clone(),
                                password_saved: a.remember,
                            })
                            .collect(),
                    }
                })
                .collect(),
            last_world: self.state.last_world.clone(),
            dats: self.dats_view(ready),
            message: self
                .message
                .clone()
                .or_else(|| self.preparing.then(|| PREPARING_SHADERS.to_owned())),
            can_browse: cfg!(any(target_os = "macos", windows)),
            directory: self.directory.view(&self.state.worlds, now()),
            update: self
                .updates
                .notice()
                .map(|r| crate::updates::notice(r, self.updater.as_ref())),
            release_notes: self.release_notes.view(),
            characters: self.character_rows(),
            several: SeveralView {
                checking: !self.several.pending.is_empty(),
                starting: self
                    .several
                    .stagger
                    .iter()
                    .map(|c| c.name.clone())
                    .collect(),
                held: self.several.held.clone(),
            },
            clients: self.clients.clone(),
            reconnect: self.reconnect_box(),
        }
    }

    /// The characters kept, each with what its world's rules mean for playing several.
    fn character_rows(&self) -> Vec<CharacterRow> {
        let mut in_use: Vec<String> = crate::several::running(&self.clients_heard)
            .into_iter()
            .map(|(slug, _)| slug)
            .collect();
        if let Some((plan, _)) = &self.session {
            in_use.push(plan.world_slug.clone());
        }
        self.state
            .characters
            .iter()
            .filter_map(|c| {
                let w = self.state.world(&c.world_slug)?;
                let rule = self
                    .several
                    .known
                    .get(&c.world_slug)
                    .copied()
                    .or_else(|| crate::several::rule_at_hand(&w.to_world()));
                Some(CharacterRow {
                    world_slug: c.world_slug.clone(),
                    world: w.name.clone(),
                    account: c.account.clone(),
                    name: c.name.clone(),
                    note: (rule == Some(WorldRule::NotAllowed))
                        .then(|| pyreal_launch::several::ONE_AT_A_TIME.to_owned()),
                    world_in_use: in_use.contains(&c.world_slug),
                })
            })
            .collect()
    }

    /// One frame's part: the join links the system opened the app with, why a session ended on
    /// its own, the view into the interface, and what the player asked of it carried out.
    pub fn step(&mut self, app: &mut crate::app::App) {
        for link in pyreal_console::take_open_urls() {
            self.add_join_link(&link);
        }
        let ended = app.take_session_end_reason();
        let refusal = app.take_session_end_refusal();
        let up = app.in_session();
        // The character list (0xF658) comes only once the server has taken the login.
        let taken = app.host_state().received_set;
        self.note_refusal(app, ended.as_deref(), refusal);
        let failed = ended.clone();
        self.follow_session(ended, up, taken);
        self.reconnect_step(app, failed.as_deref(), refusal);
        self.keep_characters(app);
        self.begin_play_as(app);
        let mut running = crate::plugins::host_mut(app)
            .map(|h| crate::several::running(&h.clients()))
            .unwrap_or_default();
        if let Some((plan, _)) = &self.session {
            running.push((plan.world_slug.clone(), plan.account.clone()));
        }
        let at = self.started_at.elapsed().as_secs_f64();
        self.follow_several(&running, at);
        self.follow_clients(app);
        self.directory.poll();
        if let Some(h) = app.shell().horizon() {
            self.updates.set_previews(h.ui.options.preview_updates);
        }
        self.updates.start();
        self.updates.poll();
        self.steps = self.steps.saturating_add(1);
        if let Some(u) = &mut self.updater {
            u.poll();
            // Frames have been drawn by now.
            if self.steps == 10 {
                u.started();
            }
        }
        self.release_notes.poll();
        self.collect_pings();
        // Read at once, so Holtburg stands behind the world list.
        if self.collect_scan() && !up {
            if let (Some(modern), classic) = self.dat_dirs() {
                if let Err(e) = app.use_data_files(&modern, classic.as_deref()) {
                    self.message = Some(e.to_string());
                }
            }
        }
        self.preparing = app.preparing_shaders();
        if let Some((slug, account, typed, remember)) = self.waiting.take() {
            if let Err(e) = self.sign_in(app, &slug, &account, &typed, remember) {
                tracing::warn!("{e}");
                self.message = Some(e);
            }
        }
        let view = self.view();
        let requests = match app.shell_mut().horizon_mut() {
            Some(h) => {
                h.ui.front_door = Some(view);
                std::mem::take(&mut h.ui.front_door_requests)
            }
            None => return,
        };
        for r in requests {
            self.message = None;
            if let Err(e) = self.apply(app, r) {
                tracing::warn!("{e}");
                self.message = Some(e);
            }
        }
    }

    /// The session as the frame found it: why it ended on its own, whether it is still `up`, and
    /// whether the server has `taken` the login, when a password typed for it is kept.
    fn follow_session(&mut self, ended: Option<String>, up: bool, taken: bool) {
        if let Some(reason) = ended {
            self.message = Some(reason);
            self.session = None;
        }
        if self.session.is_some() && !up {
            self.session = None;
        }
        if !taken {
            return;
        }
        let Some(typed) = self.session.as_mut().and_then(|(_, t)| t.take()) else {
            return;
        };
        let target = pyreal_launch::vault::target(&typed.slug, &typed.account);
        if let Err(e) = self.vault.set(&target, &typed.account, &typed.password) {
            tracing::warn!("the secret store: {e}");
            return;
        }
        if let Some(a) = self.state.account(&typed.slug, &typed.account).cloned() {
            self.state.upsert_account(Account {
                remember: true,
                ..a
            });
            self.save();
        }
    }

    /// The world form saved: the world under `slug` changed, else a world added; an address
    /// already on the list selects the world there and says so.
    fn save_world(
        &mut self,
        slug: Option<&str>,
        name: &str,
        host: &str,
        port: &str,
    ) -> Result<(), String> {
        if let Some(slug) = slug {
            self.state
                .edit_custom_world(slug, name, host, port)
                .map_err(|e| e.to_string())?;
            self.save();
            return Ok(());
        }
        // A second world at a listed address would split its accounts: the one there is
        // selected instead.
        let at = pyreal_launch::state::custom_host(host)
            .and_then(|h| Ok((h, pyreal_launch::state::custom_port(port)?)))
            .ok()
            .and_then(|(h, p)| self.state.world_at(h, p))
            .map(|w| (w.slug.clone(), w.name.clone()));
        if let Some((slug, listed)) = at {
            self.state.last_world = Some(slug);
            self.save();
            return Err(pyreal_launch::state::listed_text(&listed));
        }
        let slug = self
            .state
            .add_custom_world(name, host, port, None, pyreal_launch::Emulator::Unknown)
            .map_err(|e| e.to_string())?;
        self.state.last_world = Some(slug);
        self.save();
        Ok(())
    }

    fn apply(&mut self, app: &mut crate::app::App, r: FrontDoorRequest) -> Result<(), String> {
        // Under the reconnect box nothing starts a session of its own.
        let starts = matches!(
            r,
            FrontDoorRequest::SignIn { .. }
                | FrontDoorRequest::Explore { .. }
                | FrontDoorRequest::PlaySeveral { .. }
        );
        if starts && self.resume.active() {
            return Ok(());
        }
        match r {
            FrontDoorRequest::SaveWorld {
                slug,
                name,
                host,
                port,
            } => self.save_world(slug.as_deref(), &name, &host, &port)?,
            FrontDoorRequest::RemoveWorld { slug } => self.remove_world(&slug),
            FrontDoorRequest::RemoveAccount { slug, account } => {
                self.remove_account(&slug, &account)?;
            }
            FrontDoorRequest::MoveWorld { slug, up } => {
                if self.state.move_world(&slug, up) {
                    self.save();
                }
            }
            FrontDoorRequest::AddListedWorld { slug } => {
                let listed = self
                    .directory
                    .world(&slug)
                    .cloned()
                    .ok_or_else(|| "That world is no longer on the list.".to_owned())?;
                self.state
                    .add_listed_world(&listed)
                    .map_err(|e| e.to_string())?;
                self.save();
            }
            FrontDoorRequest::ReadDirectory { again } => self.directory.read(again, now()),
            FrontDoorRequest::ForgetPassword { slug, account } => {
                self.forget_password(&slug, &account)?;
            }
            FrontDoorRequest::ScanDats { folder } => self.scan_dats(&folder)?,
            FrontDoorRequest::BrowseDats => {
                if let Some(picked) = pick_folder() {
                    self.scan_dats(&picked.display().to_string())?;
                }
            }
            FrontDoorRequest::SignIn {
                slug,
                account,
                password,
                remember,
            } => self.sign_in(app, &slug, &account, &password, remember)?,
            FrontDoorRequest::LogOut => {
                self.reconnect_forget(app);
                app.end_session();
                self.session = None;
            }
            FrontDoorRequest::Reconnect(ask) => self.reconnect_ask(app, ask),
            FrontDoorRequest::Explore { folder } => {
                let start = self.explore_start(folder)?;
                app.begin_explore(&start).map_err(|e| e.to_string())?;
            }
            FrontDoorRequest::EndExplore => app.end_explore(),
            FrontDoorRequest::PlaySeveral { characters } => {
                self.several.held.clear();
                self.several.pending = characters
                    .into_iter()
                    .map(|c| SavedCharacter {
                        world_slug: c.world_slug,
                        account: c.account,
                        name: c.name,
                    })
                    .collect();
            }
            FrontDoorRequest::Clients(r) => self.clients_request(app, r),
            FrontDoorRequest::OpenUpdate => {
                if !pyreal_client_runtime::app::open_in_browser(crate::release_notes::DOWNLOAD_PAGE)
                {
                    return Err("The download page could not be opened.".to_owned());
                }
            }
            FrontDoorRequest::InstallUpdate => {
                if let (Some(u), Some(r)) = (&mut self.updater, self.updates.notice()) {
                    u.begin(&r.version);
                }
            }
            FrontDoorRequest::CancelUpdate => {
                if let Some(u) = &mut self.updater {
                    u.cancel();
                }
            }
            FrontDoorRequest::RestartToUpdate => {
                if let Some(u) = &mut self.updater {
                    u.restart(&self.start_args)?;
                    app.quit_game();
                }
            }
            FrontDoorRequest::ReadReleaseNotes => self.release_notes.read(),
            FrontDoorRequest::OpenWebsite => {
                if !pyreal_client_runtime::app::open_in_browser(crate::release_notes::WEBSITE) {
                    return Err("The website could not be opened.".to_owned());
                }
            }
        }
        Ok(())
    }

    /// Where explore mode starts over the files in `folder`: the End of Retail set alone, or with
    /// the February 2005 or the 1999 pair, drawn as its era.
    fn explore_start(
        &self,
        folder: DatsFolder,
    ) -> Result<pyreal_client_runtime::explore::ExploreStart, String> {
        let (era, pair) = match folder {
            DatsFolder::Modern => (None, None),
            DatsFolder::Classic => (
                Some(pyreal_primitives::EraId::Infiltration),
                self.pair_dir(SetKind::Classic),
            ),
            DatsFolder::ClassicDereth => {
                return Err("Explore can't open the ClassicDereth files.".to_owned());
            }
            DatsFolder::Original => (
                Some(pyreal_primitives::EraId::Launch),
                self.pair_dir(SetKind::Original),
            ),
        };
        let dirs = pyreal_launch::choices::dat_dirs(
            era.map(pyreal_primitives::EraId::name),
            self.dat_dirs().0.as_deref(),
            pair.as_deref(),
        )
        .map_err(missing_set_text)?;
        Ok(pyreal_client_runtime::explore::ExploreStart {
            dat_dir: dirs.dat_dir,
            classic_dat_dir: dirs.classic_dat_dir,
            era,
            place: None,
        })
    }

    /// Whether the world kept under `slug` came from the old launcher.
    fn imported(&self, slug: &str) -> bool {
        self.state.world(slug).is_some_and(|w| w.imported)
    }

    /// Remove a world, with its accounts' passwords.
    fn remove_world(&mut self, slug: &str) {
        let imported = self.imported(slug);
        let accounts: Vec<String> = self
            .state
            .accounts_for(slug)
            .map(|a| a.username.clone())
            .collect();
        for a in accounts {
            let _ = pyreal_launch::vault::forget(self.vault.as_mut(), slug, &a, imported);
        }
        self.state.remove_custom_world(slug);
        self.save();
    }

    /// Forget the password kept for `account` on `slug`.
    /// Take `account` off world `slug`'s list: its kept password forgotten first, then the
    /// account and its characters.
    fn remove_account(&mut self, slug: &str, account: &str) -> Result<(), String> {
        let imported = self.imported(slug);
        pyreal_launch::vault::forget(self.vault.as_mut(), slug, account, imported)
            .map_err(|e| e.to_string())?;
        if self.state.remove_account(slug, account) {
            self.save();
        }
        Ok(())
    }

    fn forget_password(&mut self, slug: &str, account: &str) -> Result<(), String> {
        let imported = self.imported(slug);
        pyreal_launch::vault::forget(self.vault.as_mut(), slug, account, imported)
            .map_err(|e| e.to_string())?;
        if let Some(a) = self.state.account(slug, account).cloned() {
            self.state.upsert_account(Account {
                remember: false,
                ..a
            });
        }
        self.save();
        Ok(())
    }

    /// Look for the data files in `folder` and the folders inside it, on threads of their own; the
    /// sets in use are looked at first.
    fn scan_dats(&mut self, folder: &str) -> Result<(), String> {
        let folder = Path::new(folder.trim());
        if folder.as_os_str().is_empty() {
            return Err("Choose a folder.".to_owned());
        }
        if !folder.is_dir() {
            return Err(format!("{} is not a folder.", folder.display()));
        }
        std::fs::read_dir(folder)
            .map_err(|e| format!("{} could not be opened ({e}).", folder.display()))?;
        // Those outside it are left behind when the folder is a new one.
        let again = self.state.dat_folder.as_deref() == Some(folder);
        let mut first = sets_in_use(&self.state);
        first.retain(|d| again || d.starts_with(folder));
        self.scanning = Some(scan::start(folder, &first, scan::LIMIT));
        Ok(())
    }

    /// Take what a scan found, once it has ended. Whether the files drawn behind the screens are
    /// others now.
    fn collect_scan(&mut self) -> bool {
        let Some(ended) = self
            .scanning
            .as_ref()
            .map(|s| snapshot(s))
            .filter(|s| s.done)
        else {
            return false;
        };
        self.scanning = None;
        let before = self.dat_dirs();
        let again = self.state.dat_folder.as_ref() == Some(&ended.root);
        for release in Release::ALL {
            let found = ended.row(release).found.as_ref().map(|f| f.set.clone());
            // A slow disk is no reason to lose a set in use.
            let unread = ended.late
                && found.is_none()
                && self
                    .kept_set(release)
                    .is_some_and(|s| again || s.path.starts_with(&ended.root));
            if unread {
                continue;
            }
            match (release, found) {
                (Release::ClassicDereth, set) => self.keep_classicdereth(set),
                (_, Some(set)) => self.state.adopt_default_set(set),
                (_, None) => self
                    .state
                    .dat_sets
                    .retain(|s| !(s.kind == kind_of(release) && s.origin == DatOrigin::Shared)),
            }
        }
        for (id, _) in pyreal_primitives::era::UNLISTED_DATS {
            let found = ended.unlisted.iter().find(|s| s.id == id).cloned();
            let kept = self.state.dat_sets.iter().find(|s| s.id == id);
            let unread = ended.late
                && found.is_none()
                && kept.is_some_and(|s| again || s.path.starts_with(&ended.root));
            if !unread {
                self.state.keep_set(id, found);
            }
        }
        self.state.dat_folder = Some(ended.root.clone());
        self.scanned = Some(ended);
        self.save();
        self.dat_dirs() != before
    }

    /// Keep the ClassicDereth set found, given the End of Retail local file where it has none.
    fn keep_classicdereth(&mut self, found: Option<DatSet>) {
        let set = match (found, self.dat_dirs().0) {
            (Some(set), Some(later)) => match check_classicdereth(&set.path, &later) {
                Ok(set) => Some(set),
                Err(e) => {
                    self.message = Some(e);
                    Some(set)
                }
            },
            (set, _) => set,
        };
        self.state.keep_set(CLASSICDERETH_SET, set);
    }

    /// The Data Files screen: the folder, and each set as the scan has it, else as it is kept.
    fn dats_view(&self, ready: bool) -> DatsView {
        let running = self.scanning.as_ref().map(|s| snapshot(s));
        let shown = running.as_ref().or(self.scanned.as_ref());
        let folder = running
            .as_ref()
            .map(|s| s.root.clone())
            .or_else(|| self.state.dat_folder.clone());
        let at = folder.as_deref().unwrap_or(Path::new(""));
        let sets = Release::ALL.map(|release| match shown {
            Some(scan) if !(scan.late && scan.row(release).found.is_none()) => {
                scanned_row(scan, release)
            }
            _ => match self.kept_set(release) {
                Some(set) => DatsRow {
                    mark: DatsMark::Found,
                    place: Some(place_in(at, &set.path)),
                    note: None,
                },
                None => shown.map_or_else(DatsRow::default, |s| scanned_row(s, release)),
            },
        });
        DatsView {
            folder: folder.map(|d| d.display().to_string()),
            ready,
            scanning: running.as_ref().map(|s| (s.folders, s.files)),
            scanned: self.scanned.is_some(),
            late: running.is_none() && self.scanned.as_ref().is_some_and(|s| s.late),
            sets,
        }
    }

    fn kept_set(&self, release: Release) -> Option<&DatSet> {
        kept_set(&self.state, release)
    }

    /// The checks answered since the last frame.
    fn collect_pings(&mut self) {
        let mut answered = Vec::new();
        for (at, reply) in &self.asking {
            match reply.try_recv() {
                Ok(r) => answered.push((at.clone(), r)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    answered.push((at.clone(), Checked::default()))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        for (at, r) in answered {
            self.asking.remove(&at);
            self.pings.insert(at, r);
        }
    }

    /// A world nobody named an era or a wire for: the era and systems its status ping names, and
    /// the wire it answers the tracker login in ([`check_world`]), asked once a run on a thread of
    /// its own and remembered for the world. A ping that goes unanswered (a server still starting)
    /// is asked again at the next sign-in, and the era remembered stands in for it: without one the
    /// world would be played with the later files. A world that answers neither form of the
    /// tracker login is played as a later world and asked again next time. A world known to answer
    /// the ping (Empyrean's, or one that named its era before) is asked at every sign-in as well,
    /// for the policy it names. `false` while the answer is still to come.
    fn learn_world(&mut self, world: &mut pyreal_launch::World) -> bool {
        let Some(at) = world.endpoint.as_ref().map(|e| (e.address.clone(), e.port)) else {
            return true;
        };
        let answers = world.emulator == pyreal_launch::Emulator::Empyrean
            || self.state.remembered_era(&world.slug).is_some();
        let ask_era = world.may_answer_status_ping() && (world.era.is_none() || answers);
        let ask_wire = world.wire.is_none();
        if !ask_era && !ask_wire {
            return true;
        }
        let Some(checked) = self.pings.get(&at).cloned() else {
            if let std::collections::btree_map::Entry::Vacant(asking) = self.asking.entry(at) {
                let (tx, rx) = std::sync::mpsc::channel();
                let (host, port) = asking.key().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(check_world(&host, port, ask_era, ask_wire));
                });
                asking.insert(rx);
            }
            return false;
        };
        if ask_wire {
            self.learn_wire(world, &at, checked.wire);
        }
        if !ask_era {
            return true;
        }
        let Some(r) = checked.status else {
            // Asked again at the next sign-in only for a world whose era is still unknown: one
            // that only names its policy is not kept waiting for a silent ping every time.
            if world.era.is_none() {
                self.pings.remove(&at);
            }
            let remembered = self.state.remembered_era(&world.slug).map(str::to_owned);
            tracing::warn!(
                "{}:{} did not answer its status ping; it plays {remembered:?}, the era it named last",
                at.0,
                at.1
            );
            if world.era.is_none() && remembered.is_some() {
                world.era = remembered;
                world.era_source = Some(pyreal_launch::world::Told::World);
            }
            return true;
        };
        let systems = pyreal_primitives::EraFeatureBits {
            table_version: r.era_table_version,
            bytes: r.era_features.clone(),
        };
        let era = r.era.trim().to_owned();
        world.take_status_ping(&era, &systems, &r.policy);
        tracing::info!("{}:{} plays {:?} (its status ping)", at.0, at.1, world.era);
        if !era.is_empty() && self.state.remember_era(&world.slug, &era) {
            self.save();
        }
        true
    }

    /// The wire a check found `world` speaks, kept with it; an unanswered probe is asked again at
    /// the next sign-in.
    fn learn_wire(
        &mut self,
        world: &mut pyreal_launch::World,
        at: &(String, u16),
        wire: Option<Answer>,
    ) {
        let word = match wire {
            Some(Answer::Wire1999) => pyreal_launch::world::WIRE_1999,
            Some(Answer::Later) => pyreal_launch::world::WIRE_LATER,
            Some(Answer::Silent) | None => {
                self.pings.remove(at);
                tracing::warn!(
                    "{}:{} answered neither form of the tracker login; it is played as a later world",
                    at.0,
                    at.1
                );
                return;
            }
        };
        world.wire = Some(word.to_owned());
        pyreal_launch::known::apply(world);
        tracing::info!(
            "{}:{} speaks the {word} wire (its tracker login)",
            at.0,
            at.1
        );
        if self.state.remember_wire(&world.slug, word) {
            self.save();
        }
    }

    /// The folders a session on `world` starts with: the set the world ships when it is kept, else
    /// the Modern set, and the pair its era takes (the Original set for Launch, the Classic one
    /// otherwise).
    fn dat_dirs_for(
        &self,
        world: &pyreal_launch::World,
    ) -> Result<pyreal_launch::choices::DatDirs, String> {
        let pair = self.pair_dir(pyreal_launch::choices::pair_kind_for(world));
        let modern = match pyreal_launch::choices::own_set(&self.state, world) {
            Some(own) => Some(own.path.clone()),
            None => self.dat_dirs().0,
        };
        pyreal_launch::choices::dat_dirs_for(world, modern.as_deref(), pair.as_deref())
            .map_err(missing_set_text)
    }

    /// The password to log in with: the one `typed`, else (the kept one's dots left standing) the
    /// one kept, read from the secret store only now.
    fn password_for(&mut self, slug: &str, account: &str, typed: &str) -> Result<String, String> {
        if !typed.is_empty() {
            return Ok(typed.to_owned());
        }
        let imported = self.imported(slug);
        pyreal_launch::vault::password(self.vault.as_mut(), slug, account, imported)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Enter the password.".to_owned())
    }

    /// The world kept under `slug`, as the list of known worlds knows it, or why it can't be
    /// played. A world whose server takes no files but its own is refused before anything is sent:
    /// the server would only end the session after the login.
    fn world_to_play(&mut self, slug: &str) -> Result<pyreal_launch::World, String> {
        if self.state.take_list_id(slug, self.directory.listed()) {
            self.save();
        }
        let world = self
            .state
            .world(slug)
            .ok_or_else(|| "That world is no longer on the list.".to_owned())?
            .to_world();
        if let Some(own) = pyreal_launch::choices::own_set(&self.state, &world) {
            if own.id != CLASSICDERETH_SET {
                return Ok(world);
            }
            // ClassicDereth's folder is read again: its files may have changed since it was chosen.
            if let Some(later) = self.dat_dirs().0 {
                check_classicdereth(&own.path, &later)?;
                return Ok(world);
            }
        }
        let refused = self
            .state
            .shared_set()
            .and_then(|set| pyreal_launch::choices::files_refused(&world, set));
        match refused {
            Some(why) => Err(why),
            None => Ok(world),
        }
    }

    /// Log in to `slug` as `account`: the password `typed`, else the one kept; kept for next time
    /// when `remember`, once the server takes it.
    fn sign_in(
        &mut self,
        app: &mut crate::app::App,
        slug: &str,
        account: &str,
        typed: &str,
        remember: bool,
    ) -> Result<(), String> {
        let account = account.trim();
        let mut world = self.world_to_play(slug)?;
        if !self.learn_world(&mut world) {
            self.waiting = Some((
                slug.to_owned(),
                account.to_owned(),
                typed.to_owned(),
                remember,
            ));
            self.message = Some("Checking the world...".to_owned());
            return Ok(());
        }
        self.message = None;
        let password = self.password_for(slug, account, typed)?;
        let dirs = self.dat_dirs_for(&world)?;
        let plan = pyreal_launch::plan(&pyreal_launch::LaunchRequest {
            world: &world,
            account,
            dat_dir: Some(dirs.dat_dir),
            classic_dat_dir: dirs.classic_dat_dir,
            plugin_policy_file: policy_file(&world),
            plugins: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        tracing::info!("logging in: {}", plan.redacted());
        self.last_sign_in = Some((slug.to_owned(), account.to_owned()));
        self.last_address = format!("{}:{}", plan.host, plan.port);
        self.refused = None;
        self.begin(app, &session_start(&plan, &password))?;
        self.reconnect_keep(app, &plan, &password);
        self.session_begun(plan, slug, account, typed, remember);
        Ok(())
    }

    /// The account, for a session just begun from `plan`; a password `typed` with `remember` waits
    /// for the server to take it ([`Self::follow_session`]).
    fn session_begun(
        &mut self,
        plan: LaunchPlan,
        slug: &str,
        account: &str,
        typed: &str,
        remember: bool,
    ) {
        let was_kept = self
            .state
            .account(slug, account)
            .is_some_and(|a| a.remember);
        let (kept, typed) = if !remember {
            let imported = self.imported(slug);
            if let Err(e) =
                pyreal_launch::vault::forget(self.vault.as_mut(), slug, account, imported)
            {
                tracing::warn!("the secret store: {e}");
            }
            (false, None)
        } else if typed.is_empty() {
            // The kept one, already in the store.
            (true, None)
        } else {
            let typed = Typed {
                slug: slug.to_owned(),
                account: account.to_owned(),
                password: typed.to_owned(),
            };
            (was_kept, Some(typed))
        };
        self.state.upsert_account(Account {
            world_slug: slug.to_owned(),
            username: account.to_owned(),
            label: None,
            remember: kept,
            created_by_launcher: false,
        });
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.state.remember_launch(slug, account, now);
        self.save();
        self.session = Some((plan, typed));
    }
}

impl FrontDoor {
    /// A refused sign-in, for the Clients list: the login refused as the session began
    /// (`ended`, with the error behind it), or the server's character error at sign-in.
    fn note_refusal(
        &mut self,
        app: &mut crate::app::App,
        ended: Option<&str>,
        refusal: Option<pyreal_transport::conn::NetErrorCode>,
    ) {
        use pyreal_client_contract::pregame::DisconnectNotice;
        let hs = app.host_state();
        // ACE answers a sign-in over its limit of sessions from one address as a full server.
        let full_notice =
            !hs.in_world && matches!(hs.disconnect, Some(DisconnectNotice::CharacterError(21)));
        let other_notice = (!hs.in_world && hs.disconnect.is_some() && !full_notice)
            .then(|| hs.error.clone())
            .flatten();
        let full = full_notice || refusal == Some(pyreal_transport::conn::NetErrorCode::ServerFull);
        if !full && ended.is_none() && other_notice.is_none() {
            return;
        }
        if self.refused.is_some() && ended.is_none() {
            return;
        }
        let address = self.last_address.clone();
        let beside = crate::plugins::host_mut(app).is_some_and(|h| {
            h.clients()
                .iter()
                .any(|r| crate::several::on_server(r, &address))
        });
        let said = ended.or(other_notice.as_deref());
        self.refused = Some(crate::several::refusal_text(full, beside, said));
    }

    /// The characters the account's character list names, kept for Play Several once per list.
    fn keep_characters(&mut self, app: &crate::app::App) {
        let hs = app.host_state();
        if hs.character_set_notices == self.characters_kept {
            return;
        }
        self.characters_kept = hs.character_set_notices;
        let (Some(set), Some((plan, _))) = (hs.character_set.as_ref(), self.session.as_ref())
        else {
            return;
        };
        let names: Vec<String> = set.set.iter().map(|c| c.name.clone()).collect();
        let (slug, account) = (plan.world_slug.clone(), plan.account.clone());
        if self.state.remember_characters(&slug, &account, &names) {
            self.save();
        }
    }

    /// A client Play Several started: its sign-in, once the data files are read, and the
    /// interface told to enter as its character alone.
    fn begin_play_as(&mut self, app: &mut crate::app::App) {
        let Some(play) = self.play_as.clone() else {
            return;
        };
        if self.play_begun || app.in_session() || self.dat_dirs().0.is_none() {
            return;
        }
        self.play_begun = true;
        if let Some(h) = app.shell_mut().horizon_mut() {
            h.ui.options.auto_login = true;
            h.ui.options.only_named = true;
            h.ui.options.start_character = Some(play.character.clone());
        }
        let kept = self
            .state
            .account(&play.world, &play.account)
            .is_some_and(|a| a.remember);
        if !kept {
            tracing::warn!("{} on {}: {NO_KEPT_PASSWORD}", play.character, play.world);
            self.refused = Some(NO_KEPT_PASSWORD.to_owned());
            self.message = Some(NO_KEPT_PASSWORD.to_owned());
            return;
        }
        if let Err(e) = self.sign_in(app, &play.world, &play.account, "", true) {
            tracing::warn!("{e}");
            self.refused = Some(e.clone());
            self.message = Some(e);
        }
    }

    /// Play Several's next steps: each ticked world's rule read, then which play, then each
    /// client started at its time.
    fn follow_several(&mut self, running: &[(String, String)], now: f64) {
        if !self.several.pending.is_empty() && self.several.rules.is_none() {
            let slugs: std::collections::BTreeSet<String> = self
                .several
                .pending
                .iter()
                .map(|c| c.world_slug.clone())
                .collect();
            let mut worlds = Vec::new();
            let mut ready = true;
            for slug in slugs {
                let Some(mut w) = self
                    .state
                    .world(&slug)
                    .map(pyreal_launch::state::CustomWorld::to_world)
                else {
                    continue;
                };
                if self.learn_world(&mut w) {
                    worlds.push(w);
                } else {
                    ready = false;
                }
            }
            if ready {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let rules = worlds
                        .iter()
                        .map(|w| {
                            (
                                w.slug.clone(),
                                crate::several::rule_of_world(w, &crate::plugins::fetch_world_text),
                            )
                        })
                        .collect();
                    let _ = tx.send(rules);
                });
                self.several.rules = Some(rx);
            }
        }
        let rules = match self
            .several
            .rules
            .as_ref()
            .map(std::sync::mpsc::Receiver::try_recv)
        {
            Some(Ok(rules)) => Some(rules),
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => Some(Vec::new()),
            _ => None,
        };
        if let Some(rules) = rules {
            self.several.rules = None;
            self.several.known.extend(rules.iter().cloned());
            let ticked = std::mem::take(&mut self.several.pending);
            let known = &self.several.known;
            for c in pyreal_launch::several::choose(
                &ticked,
                |slug| known.get(slug).copied().unwrap_or_default(),
                running,
            ) {
                match c.outcome {
                    pyreal_launch::several::Outcome::Play => {
                        self.several.stagger.extend([c.character]);
                    }
                    pyreal_launch::several::Outcome::Held(why) => {
                        self.several.held.push((c.character.name, why.to_owned()));
                    }
                }
            }
        }
        if let Some(c) = self.several.stagger.due(now) {
            let args =
                pyreal_launch::several::child_args(&c, self.state.settings.background_low_power);
            let started = match self.spawner.as_mut() {
                Some(s) => s.spawn(&args),
                None => Err("no way to start one here".to_owned()),
            };
            match started {
                Ok(pid) => {
                    tracing::info!("Play Several started {} as process {pid}", c.name);
                    self.several.started.push((c, pid));
                }
                Err(e) => {
                    tracing::warn!("Play Several could not start {}: {e}", c.name);
                    self.several.held.push((c.name, NOT_STARTED.to_owned()));
                }
            }
        }
    }

    /// This client's word on the Clients list, the list as the others say it, and the requests
    /// they sent this client.
    fn follow_clients(&mut self, app: &mut crate::app::App) {
        let own = self.own_record(app);
        let background = app.low_power.in_background();
        let (me, others, asks) = match crate::plugins::host_mut(app) {
            Some(h) => {
                h.tell_clients(&own);
                (h.client_id(), h.clients(), h.take_client_asks())
            }
            None => (std::process::id(), Vec::new(), Vec::new()),
        };
        let own = ClientRecord { pid: me, ..own };
        let heard = crate::several::summary(&others);
        if heard != crate::several::summary(&self.clients_heard) {
            tracing::info!("the Clients list: {heard}");
        }
        self.clients_heard.clone_from(&others);
        self.clients = crate::several::view(&own, &others, background);
        for wish in asks {
            self.carry_out(app, wish);
        }
    }

    /// This client as the Clients list shows it.
    fn own_record(&self, app: &mut crate::app::App) -> ClientRecord {
        let doing_auto = crate::plugins::host_mut(app).and_then(|h| {
            h.automation()
                .and_then(pyreal_plugin_host::automation::Native::doing_words)
        });
        let hs = app.host_state();
        let session = self.session.as_ref().map(|(plan, _)| plan);
        let up = app.in_session();
        let phase = if hs.in_world {
            Phase::InWorld
        } else if self.refused.is_some() && (!up || hs.disconnect.is_some()) {
            Phase::Refused
        } else if up && hs.received_set {
            Phase::CharacterSelect
        } else if up
            || self.waiting.is_some()
            || (self.play_as.is_some() && !self.play_begun)
            || self.resume.trying()
        {
            Phase::SigningIn
        } else {
            Phase::FrontDoor
        };
        let account = session
            .map(|p| p.account.clone())
            .or_else(|| self.play_as.as_ref().map(|p| p.account.clone()))
            .or_else(|| self.last_sign_in.as_ref().map(|(_, a)| a.clone()))
            .unwrap_or_default();
        let character = match phase {
            Phase::InWorld => hs.entered_character.clone().unwrap_or_default(),
            Phase::FrontDoor => String::new(),
            _ => self
                .play_as
                .as_ref()
                .map_or_else(|| account.clone(), |p| p.character.clone()),
        };
        let slug = session
            .map(|p| p.world_slug.clone())
            .or_else(|| self.play_as.as_ref().map(|p| p.world.clone()))
            .or_else(|| self.last_sign_in.as_ref().map(|(s, _)| s.clone()))
            .unwrap_or_default();
        let world_name = session.map(|p| p.world_name.clone()).unwrap_or_else(|| {
            self.state
                .world(&slug)
                .map(|w| w.name.clone())
                .unwrap_or_default()
        });
        let doing = match phase {
            Phase::InWorld => doing_auto.unwrap_or_else(|| "Playing".to_owned()),
            Phase::CharacterSelect => "At character select".to_owned(),
            Phase::SigningIn if self.resume.trying() => "Reconnecting".to_owned(),
            Phase::SigningIn => "Signing in".to_owned(),
            Phase::FrontDoor | Phase::Refused => String::new(),
        };
        let address = if phase == Phase::FrontDoor {
            String::new()
        } else {
            self.last_address.clone()
        };
        crate::several::own_record(
            phase,
            &character,
            (&world_name, &slug, &address),
            &account,
            doing,
            self.refused.clone().filter(|_| phase == Phase::Refused),
            app.monitor.figures().as_ref(),
            (app.low_power.showing(), app.low_power.in_background()),
            self.play_as.is_some(),
        )
    }

    /// What the player asked of the Clients list: this client's own request carried out here,
    /// another client's sent to it alone, every client's sent to all.
    fn clients_request(&mut self, app: &mut crate::app::App, r: ClientsRequest) {
        let me = crate::plugins::host_mut(app).map_or_else(std::process::id, |h| h.client_id());
        let (send, here) = crate::several::route(me, r);
        if let Some(ask) = send {
            if let Some(h) = crate::plugins::host_mut(app) {
                h.ask_client(ask);
            }
        }
        if let Some(wish) = here {
            self.carry_out(app, wish);
        }
    }

    /// A request from the Clients list, carried out in this client.
    fn carry_out(&mut self, app: &mut crate::app::App, wish: Wish) {
        match wish {
            Wish::Show => app.bring_to_front(),
            Wish::LowPower => app.low_power_now(),
            Wish::LogOut => {
                // A reconnect under way is called off with it.
                let reconnecting = self.resume.trying();
                self.reconnect_forget(app);
                if !app.in_session() && !(reconnecting && self.play_as.is_some()) {
                    return;
                }
                if self.play_as.is_some() {
                    // Its window was for this character: the character logs off and it closes.
                    app.quit_game();
                } else {
                    app.end_session();
                    self.session = None;
                }
            }
            Wish::Retry => {
                if self.resume.trying() {
                    self.reconnect_ask(app, pyreal_horizon::front_door::ReconnectAsk::TryNow);
                    return;
                }
                if app.in_session() {
                    return;
                }
                self.reconnect_forget(app);
                if self.play_as.is_some() {
                    self.refused = None;
                    self.play_begun = false;
                } else if let Some((slug, account)) = self.last_sign_in.clone() {
                    self.refused = None;
                    if let Err(e) = self.sign_in(app, &slug, &account, "", true) {
                        self.refused = Some(e.clone());
                        self.message = Some(e);
                    }
                }
            }
            Wish::BackgroundLowPower(on) => {
                app.set_background_low_power(on);
                if self.state.settings.background_low_power != on {
                    self.state.settings.background_low_power = on;
                    self.save();
                }
            }
        }
    }
}

/// What a Play Several client says when its account has no kept password.
pub const NO_KEPT_PASSWORD: &str = "No saved password for this account. Log in from the server \
     list with Remember password checked.";

/// What Play Several says of a client it could not start.
pub const NOT_STARTED: &str = "A new window could not be opened for this character.";

/// The kind a release's set is kept as.
fn kind_of(release: Release) -> SetKind {
    match release {
        Release::EndOfRetail | Release::ClassicDereth => SetKind::Modern,
        Release::February2005 => SetKind::Classic,
        Release::RetailCd => SetKind::Original,
    }
}

/// The set kept of a release.
fn kept_set(state: &LauncherState, release: Release) -> Option<&DatSet> {
    match release {
        Release::ClassicDereth => state.dat_sets.iter().find(|s| s.id == CLASSICDERETH_SET),
        _ => state.default_set(kind_of(release)),
    }
}

/// The folders of the sets kept, the End of Retail one first and those no row tells of last.
fn sets_in_use(state: &LauncherState) -> Vec<PathBuf> {
    let unlisted = pyreal_primitives::era::UNLISTED_DATS
        .into_iter()
        .filter_map(|(id, _)| state.dat_sets.iter().find(|s| s.id == id));
    Release::ALL
        .into_iter()
        .filter_map(|r| kept_set(state, r))
        .chain(unlisted)
        .map(|s| s.path.clone())
        .collect()
}

/// A scan as it stands now.
fn snapshot(scan: &Mutex<Scan>) -> Scan {
    scan.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Where `path` is from `root`, in the player's words.
fn place_in(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(p) if p.as_os_str().is_empty() => "In this folder".to_owned(),
        Ok(p) => p.display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

/// A release's line of the checklist, as `scan` has it.
fn scanned_row(scan: &Scan, release: Release) -> DatsRow {
    let row = scan.row(release);
    let Some(found) = &row.found else {
        return DatsRow {
            mark: if scan.done {
                DatsMark::Missing
            } else {
                DatsMark::Looking
            },
            place: None,
            note: row.trouble.clone().filter(|_| scan.done),
        };
    };
    let mut place = place_in(&scan.root, &found.set.path);
    if found.copies > 1 && scan.done {
        place = format!("{place} ({} copies found, using this one)", found.copies);
    }
    let (mark, note) = match found.matched {
        Match::Exact => (DatsMark::Found, None),
        Match::Unchecked if !scan.done => (DatsMark::Checking, None),
        Match::Unchecked => (
            DatsMark::Found,
            Some("There was no time to check these files fully.".to_owned()),
        ),
        Match::Version(v) => (
            DatsMark::WrongVersion,
            Some(format!(
                "This is version {v}. Seedsow and Snowreap use version 1.0."
            )),
        ),
        Match::Changed => (
            DatsMark::Modified,
            Some("These files have been changed. Some servers may refuse them.".to_owned()),
        ),
    };
    DatsRow {
        mark,
        place: Some(place),
        note,
    }
}

/// What a sign-in needs, naming the data files to add.
fn missing_set_text(missing: MissingSet) -> String {
    match missing {
        MissingSet::Modern => {
            "Pyreal needs the End of Retail files to play. Choose their folder in Data Files."
        }
        MissingSet::Classic => {
            "This server needs the February 2005 files. Add them to your data files folder, then \
             click Rescan in Data Files."
        }
        MissingSet::Original => {
            "This server needs the 1999 Retail CD files. Add them to your data files folder, then \
             click Rescan in Data Files."
        }
    }
    .to_owned()
}

/// A 1999 set kept as the default pair before it had a row of its own (under the Classic id)
/// takes its own id. Whether it changed.
fn give_the_1999_set_its_id(state: &mut LauncherState) -> bool {
    if state.dat_sets.iter().any(|s| s.id == ORIGINAL_SET) {
        return false;
    }
    match state
        .dat_sets
        .iter_mut()
        .find(|s| s.kind == SetKind::Original && s.id == CLASSIC_SET)
    {
        Some(s) => {
            s.id = ORIGINAL_SET.to_owned();
            true
        }
        None => false,
    }
}

/// One check of a world's address: its status ping when `ask_era`, and when `ask_wire` the wire it
/// speaks, probed only when the ping went unanswered (an answer is the later wire's).
fn check_world(host: &str, port: u16, ask_era: bool, ask_wire: bool) -> Checked {
    let status = if ask_era {
        ping_status(host, port)
    } else {
        None
    };
    let wire = match (&status, ask_wire) {
        (Some(_), _) => Some(Answer::Later),
        (None, true) => Some(probe_wire(host, port)),
        (None, false) => None,
    };
    Checked { status, wire }
}

/// The tracker-login probe ([`pyreal_wire1999::probe::Probe`]) against `host`, from a socket of its
/// own: the later form, then the 1999 one, about 2.4 seconds at most.
fn probe_wire(host: &str, port: u16) -> Answer {
    use std::net::{ToSocketAddrs, UdpSocket};
    use std::time::{Duration, Instant};
    let Some(addr) = (host, port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.find(std::net::SocketAddr::is_ipv4))
    else {
        return Answer::Silent;
    };
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", 0)) else {
        return Answer::Silent;
    };
    if sock
        .set_read_timeout(Some(Duration::from_millis(50)))
        .is_err()
    {
        return Answer::Silent;
    }
    let start = Instant::now();
    let mut probe = pyreal_wire1999::probe::Probe::new();
    let mut buf = [0u8; 1500];
    loop {
        if let Some(a) = probe.answer() {
            return a;
        }
        if let Some(d) = probe.poll(start.elapsed().as_secs_f64()) {
            if sock.send_to(&d, addr).is_err() {
                return Answer::Silent;
            }
        }
        match sock.recv_from(&mut buf) {
            Ok((n, from)) if from.ip() == addr.ip() => probe.receive(&buf[..n]),
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            // The system reporting that nothing listens there: wait out the probe's own timing.
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// The status ping (`pyreal_transport::status_ping`): the hello, then the ask with the token it
/// brings back, two tries a step, 600 ms apiece. `None` from a server that does not answer it.
fn ping_status(host: &str, port: u16) -> Option<StatusReply> {
    use pyreal_transport::status_ping;
    use std::net::{ToSocketAddrs, UdpSocket};
    use std::time::{Duration, Instant};
    let addr = (host, port)
        .to_socket_addrs()
        .ok()?
        .find(std::net::SocketAddr::is_ipv4)?;
    let sock = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    let wait = Duration::from_millis(600);
    sock.set_read_timeout(Some(wait)).ok()?;
    let exchange = |request: &[u8], wanted: &dyn Fn(&[u8]) -> bool| {
        let mut buf = [0u8; 1500];
        for _ in 0..2 {
            sock.send_to(request, addr).ok()?;
            let until = Instant::now() + wait;
            while Instant::now() < until {
                match sock.recv_from(&mut buf) {
                    Ok((n, from)) if from == addr && wanted(&buf[..n]) => {
                        return Some(buf[..n].to_vec());
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        }
        None
    };
    let token = exchange(&status_ping::hello(), &|d| {
        status_ping::parse_token_reply(d).is_some()
    })?;
    let ask = status_ping::ask(status_ping::parse_token_reply(&token)?);
    let reply = exchange(&ask, &|d| StatusReply::parse(d).is_some())?;
    StatusReply::parse(&reply)
}

/// A launch plan, with its password, as the runtime starts a session from it: on a GDLE world the
/// password inside the account ([`LaunchPlan::login`]).
#[must_use]
pub fn session_start(plan: &LaunchPlan, password: &str) -> SessionStart {
    let (account, password) = plan.login(password);
    SessionStart {
        host: plan.host.clone(),
        port: plan.port,
        account,
        password,
        dat_dir: plan.dat_dir.clone(),
        classic_dat_dir: plan.classic_dat_dir.clone(),
        world: plan
            .world
            .switches()
            .into_iter()
            .map(|(s, v)| (s.to_owned(), v))
            .chain(
                plan.world_status
                    .iter()
                    .map(|u| ("world-status".to_owned(), u.clone())),
            )
            .collect(),
        plugin_policy: plan.plugin_policy.clone(),
        plugin_policy_source: plan.plugin_policy_source.clone(),
    }
}

/// The world's policy written out (by its server's status ping or its entry), saved where the
/// client can read it; a policy at a URL is passed as the URL instead, and a world with none has
/// no file.
fn policy_file(world: &pyreal_launch::World) -> Option<PathBuf> {
    let doc = world
        .policy()
        .filter(|_| world.plugin_policy_url().is_none())?;
    let file = std::env::temp_dir().join(format!("pyreal-world-policy-{}.toml", world.slug));
    match std::fs::write(&file, doc) {
        Ok(()) => Some(file),
        Err(e) => {
            tracing::warn!("the world's policy could not be saved for the client: {e}");
            None
        }
    }
}

/// The system's folder picker; `None` when it was cancelled or there is none.
#[cfg(any(target_os = "macos", windows))]
fn pick_folder() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("The folder that holds your Asheron's Call data files")
        .pick_folder()
}

/// No picker on this system: the folder is typed.
#[cfg(not(any(target_os = "macos", windows)))]
fn pick_folder() -> Option<PathBuf> {
    None
}

/// Passwords in the system's secret store: the login Keychain on macOS, Credential Manager on
/// Windows, the Secret Service on Linux.
#[derive(Debug, Default)]
pub struct SystemVault;

impl SystemVault {
    fn entry(target: &str) -> Result<keyring::Entry, pyreal_launch::vault::VaultError> {
        let user = target.rsplit('/').next().unwrap_or(target);
        keyring::Entry::new(target, user)
            .map_err(|e| pyreal_launch::vault::VaultError(format!("the secret store: {e}")))
    }
}

impl Vault for SystemVault {
    fn get(&self, target: &str) -> Result<Option<String>, pyreal_launch::vault::VaultError> {
        match Self::entry(target)?.get_password() {
            Ok(p) => Ok(Some(p)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(pyreal_launch::vault::VaultError(format!(
                "The saved password could not be read. {e}"
            ))),
        }
    }

    fn set(
        &mut self,
        target: &str,
        _username: &str,
        secret: &str,
    ) -> Result<(), pyreal_launch::vault::VaultError> {
        Self::entry(target)?.set_password(secret).map_err(|e| {
            pyreal_launch::vault::VaultError(format!("The password could not be saved. {e}"))
        })
    }

    fn delete(&mut self, target: &str) -> Result<(), pyreal_launch::vault::VaultError> {
        match Self::entry(target)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(pyreal_launch::vault::VaultError(format!(
                "The saved password could not be deleted. {e}"
            ))),
        }
    }

    /// The store cannot be searched by prefix through this interface.
    fn list(&self, _prefix: &str) -> Result<Vec<String>, pyreal_launch::vault::VaultError> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_launch::vault::{legacy_target, MemoryVault};

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("pyreal-front-door-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// A first run imports the old launcher's file from its folder, keeps it as its own, and
    /// leaves the old one as it was; the next run reads its own.
    #[test]
    fn the_first_run_imports_the_old_launchers_worlds_once() {
        let root = tmp("import");
        let (dir, old) = (root.join("Pyreal"), root.join("Dereth/launcher"));
        std::fs::create_dir_all(&old).unwrap();
        let fixture = include_str!("../crates/launch/fixtures/launcher-state-0.4.9.json");
        std::fs::write(old.join("launcher-state.json"), fixture).unwrap();
        let door = FrontDoor::open(&dir, Some(&old), Box::new(MemoryVault::default()), None);
        let view = door.view();
        assert!(view.worlds.iter().any(|w| w.name == "Home"), "{view:?}");
        assert!(dir.join("worlds.json").is_file());
        assert_eq!(
            std::fs::read_to_string(old.join("launcher-state.json")).unwrap(),
            fixture
        );
        std::fs::remove_file(old.join("launcher-state.json")).unwrap();
        let again = FrontDoor::open(&dir, Some(&old), Box::new(MemoryVault::default()), None);
        assert_eq!(again.view().worlds, view.worlds, "its own file, read again");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A worlds.json that is there but cannot be read is no first run: nothing is saved over it.
    #[cfg(unix)]
    #[test]
    fn a_worlds_file_that_cannot_be_read_is_never_saved_over() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp("unreadable");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("worlds.json");
        let theirs =
            r#"{"schema":1,"worlds":[{"slug":"custom-1","name":"Home","host":"h","port":9000}]}"#;
        std::fs::write(&file, theirs).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        door.add_join_link("pyreal://join?host=play.example.org&port=9050&name=Far");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A vault that counts its reads.
    #[derive(Debug, Default)]
    struct Counting {
        inner: MemoryVault,
        reads: std::rc::Rc<std::cell::Cell<usize>>,
    }

    impl Vault for Counting {
        fn get(&self, t: &str) -> Result<Option<String>, pyreal_launch::vault::VaultError> {
            self.reads.set(self.reads.get() + 1);
            self.inner.get(t)
        }
        fn set(
            &mut self,
            t: &str,
            u: &str,
            s: &str,
        ) -> Result<(), pyreal_launch::vault::VaultError> {
            self.inner.set(t, u, s)
        }
        fn delete(&mut self, t: &str) -> Result<(), pyreal_launch::vault::VaultError> {
            self.inner.delete(t)
        }
        fn list(&self, p: &str) -> Result<Vec<String>, pyreal_launch::vault::VaultError> {
            self.inner.list(p)
        }
    }

    /// The list says which accounts have a password kept from `worlds.json` alone, never asking
    /// the secret store (which may ask the player); a sign-in with the dots left standing reads
    /// the kept password then, and one typed is taken as typed.
    #[test]
    fn a_kept_password_is_known_without_the_secret_store_and_read_only_to_sign_in() {
        let dir = tmp("kept");
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut vault = Counting {
            reads: std::rc::Rc::clone(&reads),
            ..Counting::default()
        };
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        door.add_join_link("pyreal://join?host=play.example.org&port=9050&name=Home");
        let slug = door.view().worlds[0].slug.clone();
        vault
            .set(
                &pyreal_launch::vault::target(&slug, "lark"),
                "lark",
                "sesame",
            )
            .unwrap();
        door.vault = Box::new(vault);
        door.state.upsert_account(Account {
            world_slug: slug.clone(),
            username: "lark".into(),
            label: None,
            remember: true,
            created_by_launcher: false,
        });
        door.state.remember_launch(&slug, "lark", 1);
        let view = door.view();
        assert_eq!(view.worlds[0].account.as_deref(), Some("lark"));
        assert!(view.worlds[0].password_saved);
        assert_eq!(reads.get(), 0, "the list never reads the secret store");
        assert!(!format!("{view:?}").contains("sesame"));
        assert_eq!(door.password_for(&slug, "lark", "").unwrap(), "sesame");
        assert_eq!(reads.get(), 1);
        assert_eq!(door.password_for(&slug, "lark", "typed").unwrap(), "typed");
        assert_eq!(reads.get(), 1);
        assert!(door.password_for(&slug, "wren", "").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A world added at an address already on the list selects the world there, which keeps its
    /// name and accounts, and the view offers each of them.
    #[test]
    fn a_world_added_at_a_listed_address_selects_that_world_and_keeps_its_accounts() {
        let dir = tmp("listed-address");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        door.save_world(None, "Local", "127.0.0.1", "9000").unwrap();
        door.save_world(None, "Away", "away.example", "9000")
            .unwrap();
        let local = door.state.worlds[0].slug.clone();
        for name in ["admin", "alt"] {
            door.state.upsert_account(pyreal_launch::state::Account {
                world_slug: local.clone(),
                username: name.into(),
                label: None,
                remember: name == "alt",
                created_by_launcher: false,
            });
        }
        let said = door
            .save_world(None, "Local, second account", " 127.0.0.1", "9000")
            .unwrap_err();
        assert_eq!(said, pyreal_launch::state::listed_text("Local"));
        assert_eq!(door.state.worlds.len(), 2);
        assert_eq!(
            door.state.worlds[0].name, "Local",
            "the world there keeps its name"
        );
        assert_eq!(door.state.last_world.as_deref(), Some(local.as_str()));
        let row = door
            .view()
            .worlds
            .into_iter()
            .find(|w| w.slug == local)
            .unwrap();
        assert_eq!(
            row.accounts,
            [("admin", false), ("alt", true)].map(|(n, kept)| KeptAccount {
                name: n.into(),
                password_saved: kept,
            })
        );
        // Moving the other world onto the address is refused the same way.
        let away = door.state.worlds[1].slug.clone();
        let moved = door.save_world(Some(&away), "Away", "127.0.0.1", "9000");
        assert_eq!(moved, Err(pyreal_launch::state::listed_text("Local")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An account removed from a world forgets its kept password, its characters and that it
    /// was the world's last account; the world's other accounts stay.
    #[test]
    fn an_account_removed_forgets_its_password_and_characters() {
        let dir = tmp("remove-account");
        let mut vault = MemoryVault::default();
        for name in ["admin", "alt"] {
            pyreal_launch::vault::Vault::set(
                &mut vault,
                &pyreal_launch::vault::target("local", name),
                name,
                "secret",
            )
            .unwrap();
        }
        let mut door = FrontDoor::open(&dir, None, Box::new(vault), None);
        door.save_world(None, "Local", "127.0.0.1", "9000").unwrap();
        let local = door.state.worlds[0].slug.clone();
        assert_eq!(local, "custom-1");
        door.state.worlds[0].slug = "local".into();
        door.state.last_world = Some("local".into());
        for name in ["admin", "alt"] {
            door.state.upsert_account(pyreal_launch::state::Account {
                world_slug: "local".into(),
                username: name.into(),
                label: None,
                remember: true,
                created_by_launcher: false,
            });
            door.state
                .remember_characters("local", name, &[format!("{name}'s character")]);
        }
        door.state.remember_launch("local", "alt", 1);
        door.remove_account("local", "ALT").unwrap();
        let row = door.view().worlds.remove(0);
        assert_eq!(row.account, None, "alt was the account last played");
        assert_eq!(row.accounts.len(), 1);
        assert_eq!(row.accounts[0].name, "admin");
        assert_eq!(
            door.view()
                .characters
                .iter()
                .map(|c| c.account.as_str())
                .collect::<Vec<_>>(),
            ["admin"]
        );
        let kept = |door: &FrontDoor, name: &str| {
            door.vault
                .get(&pyreal_launch::vault::target("local", name))
                .unwrap()
        };
        assert_eq!(kept(&door, "alt"), None);
        assert_eq!(kept(&door, "admin").as_deref(), Some("secret"));
        // Kept on disk: the next run reads the same.
        let again = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        assert_eq!(again.state.accounts.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A world added by hand takes the era and systems its status ping names, asked once a run.
    #[test]
    fn a_world_added_by_hand_takes_the_era_its_status_ping_names() {
        use pyreal_transport::status_ping::{self, Request, Token, WorldState};
        let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let answering = std::thread::spawn(move || {
            let token = Token {
                window: 7,
                mac: [3; 16],
            };
            let mut buf = [0u8; 512];
            for _ in 0..2 {
                let (n, from) = server.recv_from(&mut buf).unwrap();
                let reply = match status_ping::parse_request(&buf[..n]) {
                    Some(Request::Hello) => status_ping::token_reply(token),
                    Some(Request::Ask(t)) if t == token => StatusReply {
                        format_version: 1,
                        state: WorldState::Open,
                        players: 0,
                        era: "infiltration".into(),
                        era_table_version: pyreal_primitives::EraFeatureBits::of(
                            pyreal_primitives::EraFeatures::INFILTRATION,
                        )
                        .table_version,
                        era_features: pyreal_primitives::EraFeatureBits::of(
                            pyreal_primitives::EraFeatures::INFILTRATION,
                        )
                        .bytes,
                        software: "Empyrean".into(),
                        software_version: "0.3.11".into(),
                        world_name: "Local 2005".into(),
                        month: None,
                        policy: String::new(),
                    }
                    .encode(),
                    _ => continue,
                };
                server.send_to(&reply, from).unwrap();
            }
        });
        let dir = tmp("ping");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        let slug = door
            .state
            .add_custom_world(
                "Home",
                "127.0.0.1",
                &port.to_string(),
                None,
                pyreal_launch::Emulator::Unknown,
            )
            .unwrap();
        let mut world = door.state.world(&slug).unwrap().to_world();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !door.learn_world(&mut world) {
            assert!(std::time::Instant::now() < deadline, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(10));
            door.collect_pings();
        }
        answering.join().unwrap();
        assert_eq!(world.era.as_deref(), Some("infiltration"));
        let features = world.era_features.clone().expect("the systems");
        assert!(features.contains("ratings=false"), "{features}");
        // Asked once a run: the second sign-in takes the answer kept.
        let mut again = door.state.world(&slug).unwrap().to_world();
        assert!(door.learn_world(&mut again));
        assert_eq!(again.era, world.era);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A status ping answered with `era` once, on a port of its own, which then goes quiet.
    fn answer_one_ping(era: &'static str) -> (u16, std::thread::JoinHandle<()>) {
        answer_one_ping_with(0, era, "")
    }

    /// [`answer_one_ping`] on `port` (`0`: any), naming `policy` as the world's.
    fn answer_one_ping_with(
        port: u16,
        era: &'static str,
        policy: &'static str,
    ) -> (u16, std::thread::JoinHandle<()>) {
        use pyreal_transport::status_ping::{self, Request, Token, WorldState};
        let server = std::net::UdpSocket::bind(("127.0.0.1", port)).unwrap();
        let port = server.local_addr().unwrap().port();
        let answering = std::thread::spawn(move || {
            let token = Token {
                window: 7,
                mac: [3; 16],
            };
            let bits =
                pyreal_primitives::EraFeatureBits::of(pyreal_primitives::EraFeatures::LAUNCH);
            let mut buf = [0u8; 512];
            for _ in 0..2 {
                let (n, from) = server.recv_from(&mut buf).unwrap();
                let reply = match status_ping::parse_request(&buf[..n]) {
                    Some(Request::Hello) => status_ping::token_reply(token),
                    Some(Request::Ask(t)) if t == token => StatusReply {
                        format_version: status_ping::REPLY_FORMAT_VERSION,
                        state: WorldState::Open,
                        players: 0,
                        era: era.into(),
                        era_table_version: bits.table_version,
                        era_features: bits.bytes.clone(),
                        software: "Empyrean".into(),
                        software_version: "0.3.15".into(),
                        world_name: "Local Launch".into(),
                        month: None,
                        policy: policy.into(),
                    }
                    .encode(),
                    _ => continue,
                };
                server.send_to(&reply, from).unwrap();
            }
        });
        (port, answering)
    }

    /// The era a world's ping last named holds when its ping later goes unanswered, as it does
    /// while the server starts: a Launch world still signs in with the 1999 pair and is told its
    /// era, rather than being played with the later files. The unanswered ping is asked again.
    #[test]
    fn an_unanswered_status_ping_keeps_the_era_the_world_named_last() {
        let root = tmp("ping-lost");
        let [m, _, o] = three_sets(&root);
        let dir = root.join("Pyreal");
        let (port, answering) = answer_one_ping("launch");
        let learn = |door: &mut FrontDoor, world: &mut pyreal_launch::World| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !door.learn_world(world) {
                assert!(std::time::Instant::now() < deadline, "no answer");
                std::thread::sleep(std::time::Duration::from_millis(10));
                door.collect_pings();
            }
        };
        let slug = {
            let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
            choose(&mut door, &root);
            let slug = door
                .state
                .add_custom_world(
                    "Launch",
                    "127.0.0.1",
                    &port.to_string(),
                    None,
                    pyreal_launch::Emulator::Unknown,
                )
                .unwrap();
            let mut world = door.state.world(&slug).unwrap().to_world();
            learn(&mut door, &mut world);
            assert_eq!(world.era.as_deref(), Some("launch"));
            assert_eq!(door.state.remembered_era(&slug), Some("launch"));
            slug
        };
        answering.join().unwrap();

        // The next run: the world's server is not up yet.
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        let mut world = door.state.world(&slug).unwrap().to_world();
        learn(&mut door, &mut world);
        assert_eq!(world.era.as_deref(), Some("launch"), "the era named last");
        assert!(door.pings.is_empty(), "asked again at the next sign-in");
        let dirs = door.dat_dirs_for(&world).unwrap();
        assert_eq!(
            (dirs.dat_dir.clone(), dirs.classic_dat_dir.clone()),
            (m.into(), Some(o.into()))
        );
        let plan = pyreal_launch::plan(&pyreal_launch::LaunchRequest {
            world: &world,
            account: "ethangar",
            dat_dir: Some(dirs.dat_dir),
            classic_dat_dir: dirs.classic_dat_dir,
            plugin_policy_file: None,
            plugins: Vec::new(),
        })
        .unwrap();
        assert!(session_start(&plan, "pw")
            .world
            .contains(&("era".to_owned(), "launch".to_owned())));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A world that answered its status ping before is asked again at the next sign-in, and the
    /// policy it names then is the one the client is given.
    #[test]
    fn a_world_that_answers_its_status_ping_names_its_policy_at_each_sign_in() {
        let root = tmp("ping-policy");
        three_sets(&root);
        let dir = root.join("Pyreal");
        let (port, answering) = answer_one_ping_with(0, "launch", "policy_version = 1\n");
        let slug = {
            let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
            choose(&mut door, &root);
            let slug = door
                .state
                .add_custom_world(
                    "Launch",
                    "127.0.0.1",
                    &port.to_string(),
                    None,
                    pyreal_launch::Emulator::Unknown,
                )
                .unwrap();
            let world = learned(&mut door, &slug);
            assert_eq!(world.status_policy.as_deref(), Some("policy_version = 1"));
            slug
        };
        answering.join().unwrap();

        // The next run: the world now turns Sense off.
        let (_, answering) = answer_one_ping_with(
            port,
            "launch",
            "policy_version = 1\n[features]\nsense = \"deny\"\n",
        );
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        let world = learned(&mut door, &slug);
        answering.join().unwrap();
        assert!(world
            .policy()
            .is_some_and(|p| p.contains("sense = \"deny\"")));
        let file = policy_file(&world).expect("written out for the client");
        assert!(std::fs::read_to_string(&file).unwrap().contains("sense"));
        let _ = std::fs::remove_file(file);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A world that does not answer its status ping does not hold the frame while it is asked.
    #[test]
    fn a_status_ping_is_not_waited_for_on_the_frame() {
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = silent.local_addr().unwrap().port();
        let dir = tmp("silent-ping");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        let slug = door
            .state
            .add_custom_world(
                "Quiet",
                "127.0.0.1",
                &port.to_string(),
                None,
                pyreal_launch::Emulator::Unknown,
            )
            .unwrap();
        let mut world = door.state.world(&slug).unwrap().to_world();
        let started = std::time::Instant::now();
        let _ = door.learn_world(&mut world);
        assert!(
            started.elapsed() < std::time::Duration::from_millis(300),
            "{:?}",
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stand-in server on loopback that answers each datagram `answer` returns something for,
    /// until `count` datagrams have come.
    fn stand_in(
        count: usize,
        answer: impl Fn(&[u8]) -> Option<Vec<u8>> + Send + 'static,
    ) -> (u16, std::thread::JoinHandle<Vec<Vec<u8>>>) {
        let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        server
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let port = server.local_addr().unwrap().port();
        let serving = std::thread::spawn(move || {
            let mut seen = Vec::new();
            let mut buf = [0u8; 1500];
            while seen.len() < count {
                let Ok((n, from)) = server.recv_from(&mut buf) else {
                    break;
                };
                if let Some(reply) = answer(&buf[..n]) {
                    server.send_to(&reply, from).unwrap();
                }
                seen.push(buf[..n].to_vec());
            }
            seen
        });
        (port, serving)
    }

    /// Learns `slug`'s world as a sign-in does, waiting for the check.
    fn learned(door: &mut FrontDoor, slug: &str) -> pyreal_launch::World {
        let mut world = door.state.world(slug).unwrap().to_world();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !door.learn_world(&mut world) {
            assert!(std::time::Instant::now() < deadline, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(10));
            door.collect_pings();
        }
        world
    }

    fn hand_added(door: &mut FrontDoor, port: u16) -> String {
        door.state
            .add_custom_world(
                "Hand",
                "127.0.0.1",
                &port.to_string(),
                None,
                pyreal_launch::Emulator::Unknown,
            )
            .unwrap()
    }

    /// A world added by hand that ignores the status ping and the later tracker login and refuses
    /// the 1999 one, as the AC1999 server does, is a 1999 world: it is remembered, plays Launch,
    /// and signs in with `--wire 1999`. The next run asks nothing.
    #[test]
    fn a_world_that_answers_only_the_1999_tracker_login_signs_in_over_the_1999_wire() {
        use pyreal_wire1999::packet::{flags, unkeyed, Datagram};
        let (port, serving) = stand_in(5, |d| {
            // The 1999 login: sequence 1, a 96-byte body.
            Datagram::parse(d)
                .filter(|d| d.header.seq == 1 && d.body.len() == 96)
                .map(|_| {
                    unkeyed(
                        0,
                        flags::NET_ERROR,
                        0,
                        0,
                        0,
                        &[0x54, 0x9C, 0xDF, 0x04, 0, 0, 0, 0, 0, 0, 0, 0],
                    )
                })
        });
        let root = tmp("probe-1999");
        let [_, _, o] = three_sets(&root);
        let dir = root.join("Pyreal");
        let slug = {
            let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
            choose(&mut door, &root);
            let slug = hand_added(&mut door, port);
            door.save();
            let world = learned(&mut door, &slug);
            assert!(world.speaks_1999());
            assert_eq!(world.era.as_deref(), Some("launch"));
            let dirs = door.dat_dirs_for(&world).unwrap();
            assert_eq!(
                dirs.classic_dat_dir,
                Some(o.clone().into()),
                "the 1999 pair"
            );
            let plan = pyreal_launch::plan(&pyreal_launch::LaunchRequest {
                world: &world,
                account: "ethangar",
                dat_dir: Some(dirs.dat_dir),
                classic_dat_dir: dirs.classic_dat_dir,
                plugin_policy_file: None,
                plugins: Vec::new(),
            })
            .unwrap();
            let start = session_start(&plan, "pw");
            assert!(start
                .world
                .contains(&("wire".to_owned(), "1999".to_owned())));
            slug
        };
        let seen = serving.join().unwrap();
        let tracker = seen
            .iter()
            .filter(|d| pyreal_wire1999::probe::is_later_reply(d))
            .count();
        assert_eq!(tracker, 2, "the later form twice, after two status hellos");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        let mut world = door.state.world(&slug).unwrap().to_world();
        assert!(world.speaks_1999(), "kept in worlds.json");
        assert!(door.learn_world(&mut world), "nothing to ask");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A world that answers the later tracker login is a later world, kept so, and signs in with no
    /// wire switch.
    #[test]
    fn a_world_that_answers_the_later_tracker_login_is_a_later_world() {
        use pyreal_transport::{OutPacket, PacketFlags, ProtoHeader};
        let (port, serving) = stand_in(3, |d| {
            pyreal_wire1999::probe::is_later_reply(d)
                .then(|| {
                    // What ACE answers: the connect request, unencrypted.
                    let mut p = OutPacket::new(ProtoHeader::default());
                    p.add_optional_header(PacketFlags::CONNECT_REQUEST, vec![0; 32])
                        .ok()?;
                    p.serialize(None).ok()
                })
                .flatten()
        });
        let dir = tmp("probe-later");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        let slug = hand_added(&mut door, port);
        let world = learned(&mut door, &slug);
        assert_eq!(world.wire.as_deref(), Some("later"));
        assert!(!world.speaks_1999());
        assert_eq!(
            door.state.world(&slug).unwrap().wire.as_deref(),
            Some("later")
        );
        let seen = serving.join().unwrap();
        assert!(
            !seen.iter().any(|d| d.len() == 20 + 96),
            "no 1999 login is sent to a later world"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Folders holding the later files, the February 2005 pair and the 1999 pair, under `root`.
    fn three_sets(root: &Path) -> [String; 3] {
        use pyreal_launch::testing::{write_classic_set, write_dat_set};
        let (m, c, o) = (root.join("eor"), root.join("2005"), root.join("1999"));
        write_dat_set(&m, pyreal_launch::datset::Iterations::END_OF_RETAIL);
        write_classic_set(&c, 2112, 1593);
        write_classic_set(&o, 102, 67);
        [m, c, o].map(|d| d.display().to_string())
    }

    /// Scan `folder` for the data files and take what is found.
    fn choose(door: &mut FrontDoor, folder: impl AsRef<Path>) {
        door.scan_dats(&folder.as_ref().display().to_string())
            .unwrap();
        while door.scanning.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(2));
            door.collect_scan();
        }
    }

    fn door_in(root: &Path) -> FrontDoor {
        FrontDoor::open(
            &root.join("Pyreal"),
            None,
            Box::new(MemoryVault::default()),
            None,
        )
    }

    /// One folder gives every set in it; another gives its own alone, and one that is not there
    /// changes nothing. The next run keeps them.
    #[test]
    fn one_folder_gives_every_set_in_it() {
        let root = tmp("one-folder");
        let [m, c, o] = three_sets(&root).map(PathBuf::from);
        let mut door = door_in(&root);
        assert_eq!(door.view().dats, DatsView::default());
        choose(&mut door, &root);
        let dats = door.view().dats;
        assert!(dats.ready && dats.scanned && !dats.late);
        assert_eq!(dats.folder, Some(root.display().to_string()));
        let marks = dats.sets.clone().map(|s| s.mark);
        assert_eq!(marks[2], DatsMark::Missing);
        assert!(marks[0].found() && marks[1].found() && marks[3].found());
        assert_eq!(dats.sets[1].place.as_deref(), Some("2005"));
        assert_eq!(sets_in_use(&door.state), [m.clone(), c.clone(), o]);
        assert!(door.scan_dats("/nowhere/at/all").is_err());
        assert_eq!(door.view().dats, dats, "a refused folder changes nothing");
        let door = door_in(&root);
        assert_eq!(door.state.dat_folder.as_deref(), Some(root.as_path()));
        assert!(door.view().dats.has(DatsFolder::Original));
        let mut door = door;
        choose(&mut door, &c);
        assert_eq!(sets_in_use(&door.state), [c]);
        assert!(!door.view().dats.ready);
        choose(&mut door, &m);
        assert_eq!(sets_in_use(&door.state), [m]);
        assert_eq!(
            door.view().dats.sets[0].place.as_deref(),
            Some("In this folder")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A scan that ends at its time limit before it reads a set in use keeps it.
    #[test]
    fn a_scan_out_of_time_keeps_the_sets_in_use() {
        let root = tmp("late-scan");
        three_sets(&root);
        let mut door = door_in(&root);
        choose(&mut door, &root);
        let used = sets_in_use(&door.state);
        let late = |root: &Path| {
            Some(Arc::new(Mutex::new(Scan {
                root: root.to_path_buf(),
                done: true,
                late: true,
                ..Scan::default()
            })))
        };
        door.scanning = late(&root);
        assert!(!door.collect_scan());
        assert_eq!(sets_in_use(&door.state), used);
        let dats = door.view().dats;
        assert!(dats.ready && dats.late && dats.has(DatsFolder::Modern));
        assert_eq!(dats.sets[2].mark, DatsMark::Missing);
        door.scanning = late(&root.join("elsewhere"));
        assert!(door.collect_scan());
        assert!(sets_in_use(&door.state).is_empty(), "another folder's");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Folders chosen one by one by an earlier version become the closest one holding them all,
    /// and the sets themselves stay as they were.
    #[test]
    fn folders_kept_one_by_one_become_the_closest_one_holding_them() {
        let root = tmp("upgrade");
        three_sets(&root.join("Data"));
        {
            let mut door = door_in(&root);
            choose(&mut door, root.join("Data"));
            door.state.dat_folder = None;
            door.save();
        }
        let door = door_in(&root);
        assert_eq!(door.state.dat_folder, Some(root.join("Data")));
        assert_eq!(sets_in_use(&door.state).len(), 3);
        let dats = door.view().dats;
        assert!(dats.ready && !dats.scanned);
        assert_eq!(dats.sets[3].place.as_deref(), Some("1999"));
        assert_eq!(door_in(&root).state, door.state, "kept");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A Launch world signs in with the 1999 pair and a 2005 world with the February 2005 one;
    /// a missing pair names the folder to choose.
    #[test]
    fn a_world_signs_in_with_the_pair_of_its_era() {
        let root = tmp("era-pair");
        let [m, c, o] = three_sets(&root);
        let mut door = FrontDoor::open(
            &root.join("Pyreal"),
            None,
            Box::new(MemoryVault::default()),
            None,
        );
        choose(&mut door, &root);
        let mut w = pyreal_launch::World::new("custom-1", "Home");
        let second = |door: &FrontDoor, w: &pyreal_launch::World| {
            door.dat_dirs_for(w).map(|d| (d.dat_dir, d.classic_dat_dir))
        };
        w.era = Some("launch".into());
        assert_eq!(
            second(&door, &w),
            Ok((m.clone().into(), Some(o.clone().into())))
        );
        w.era = Some("infiltration".into());
        assert_eq!(
            second(&door, &w),
            Ok((m.clone().into(), Some(c.clone().into())))
        );
        w.era = None;
        assert_eq!(
            second(&door, &w),
            Ok((m.clone().into(), Some(c.clone().into())))
        );
        choose(&mut door, &m);
        w.era = Some("launch".into());
        let e = second(&door, &w).unwrap_err();
        assert!(e.contains("needs the 1999 Retail CD files"), "{e}");
        w.era = Some("infiltration".into());
        let e = second(&door, &w).unwrap_err();
        assert!(e.contains("needs the February 2005 files"), "{e}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A 1999 set kept as the default pair under the Classic id takes its own, once.
    #[test]
    fn a_1999_set_kept_as_the_old_pair_takes_its_own_id() {
        let root = tmp("old-pair");
        let [_, _, o] = three_sets(&root);
        let mut state = LauncherState::default();
        state
            .adopt_default_set(check_folder(SetKind::Classic, Path::new(&o), CLASSIC_SET).unwrap());
        assert_eq!(state.dat_sets[0].kind, SetKind::Original);
        assert!(give_the_1999_set_its_id(&mut state));
        assert_eq!(state.dat_sets[0].id, ORIGINAL_SET);
        assert!(!give_the_1999_set_its_id(&mut state));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A join link adds its world and selects it; a bad one says why.
    #[test]
    fn a_join_link_adds_its_world() {
        let dir = tmp("join");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        door.add_join_link("pyreal://join?host=play.example.org&port=9050&name=Home");
        let view = door.view();
        assert_eq!(view.worlds.len(), 1);
        assert_eq!(view.worlds[0].port, 9050);
        assert_eq!(
            view.last_world.as_deref(),
            Some(view.worlds[0].slug.as_str())
        );
        door.add_join_link("pyreal://join?host=a%20b&port=1");
        assert!(door.view().message.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// While the device prepares its shaders the screens say so, unless they have something of
    /// their own to say; once it is done the note goes.
    #[test]
    fn the_screens_say_the_shaders_are_being_prepared() {
        let dir = tmp("preparing");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        assert_eq!(door.view().message, None);
        door.preparing = true;
        assert_eq!(door.view().message.as_deref(), Some(PREPARING_SHADERS));
        door.message = Some("The world did not answer.".into());
        assert_eq!(
            door.view().message.as_deref(),
            Some("The world did not answer.")
        );
        door.message = None;
        door.preparing = false;
        assert_eq!(door.view().message, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A launch plan becomes the session the runtime starts: the address, the account, the
    /// password, the data folders and the world's switches.
    #[test]
    fn a_plan_becomes_the_session_start() {
        let mut w = pyreal_launch::World::new("custom-1", "Home");
        w.endpoint = Some(pyreal_launch::world::Endpoint {
            address: "127.0.0.1".into(),
            port: 9000,
            transport: None,
        });
        w.era = Some("infiltration".into());
        let plan = pyreal_launch::plan(&pyreal_launch::LaunchRequest {
            world: &w,
            account: "Lark",
            dat_dir: Some(PathBuf::from("/dats")),
            classic_dat_dir: Some(PathBuf::from("/classic")),
            plugin_policy_file: None,
            plugins: Vec::new(),
        })
        .unwrap();
        let start = session_start(&plan, "pw");
        assert_eq!((start.host.as_str(), start.port), ("127.0.0.1", 9000));
        assert_eq!(
            (start.account.as_str(), start.password.as_str()),
            ("Lark", "pw")
        );
        assert_eq!(start.classic_dat_dir, Some(PathBuf::from("/classic")));
        assert_eq!(
            start.world,
            vec![("era".to_owned(), "infiltration".to_owned())]
        );
        let mut cfg = pyreal_client_runtime::config::Config::default();
        for (s, v) in &start.world {
            cfg.apply_world_switch(s, v).unwrap();
        }
        assert_eq!(cfg.era, Some(pyreal_primitives::EraId::Infiltration));
        assert!(
            !format!("{start:?}").contains("pw\""),
            "the password is never shown"
        );
    }

    /// A GDLE world logs in as auth type 1, `account:password` with no password apart; the debug
    /// form, the window title and the saved account name the account alone.
    #[test]
    fn a_gdle_world_logs_in_with_the_password_inside_the_account() {
        let dir = tmp("gdle-login");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        door.add_join_link("pyreal://join?host=127.0.0.1&port=9050&name=Gdle");
        let slug = door.view().worlds[0].slug.clone();
        let mut w = door.state.world(&slug).unwrap().to_world();
        w.emulator = pyreal_launch::Emulator::Gdle;
        let plan = pyreal_launch::plan(&pyreal_launch::LaunchRequest {
            world: &w,
            account: "Lark",
            dat_dir: Some(PathBuf::from("/dats")),
            classic_dat_dir: None,
            plugin_policy_file: None,
            plugins: Vec::new(),
        })
        .unwrap();
        let start = session_start(&plan, "Sesame");
        assert_eq!(
            (start.account.as_str(), start.password.as_str()),
            ("Lark:Sesame", ""),
            "auth type 1 carries the password inside the account"
        );
        let shown = format!("{start:?}");
        assert!(!shown.contains("Sesame"), "{shown}");
        assert!(shown.contains("account: \"Lark\""), "{shown}");
        assert!(!plan.redacted().contains("Sesame"), "{}", plan.redacted());

        // As the runtime takes the session up.
        let cfg = pyreal_client_runtime::config::Config {
            account: start.account.to_lowercase(),
            account_as_typed: start.account.clone(),
            vg_password: start.password.clone(),
            ..Default::default()
        };
        assert_eq!(cfg.account_name(), "lark");
        assert_eq!(cfg.window_title_for("Pyreal"), "Pyreal | Lark");

        door.session_begun(plan, &slug, "Lark", "Sesame", true);
        door.follow_session(None, true, true);
        assert!(door.state.account(&slug, "Lark").is_some());
        assert!(door
            .state
            .accounts_for(&slug)
            .all(|a| !a.username.contains(':')));
        let target = pyreal_launch::vault::target(&slug, "Lark");
        assert_eq!(door.vault.get(&target).unwrap().as_deref(), Some("Sesame"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Seedsow, kept by a version that left its list id out, is known again from the list's copy.
    /// It is refused before a sign-in until ClassicDereth's folder is chosen, and plays over that
    /// one alone; any other world plays over the End of Retail files.
    #[test]
    fn a_gdle_world_signs_in_with_its_own_files_alone() {
        let root = tmp("gdle-files");
        let [m, _, _] = three_sets(&root);
        let own = root.join("classicdereth").display().to_string();
        let dir = root.join("Pyreal");
        let list = "<ArrayOfServerItem><ServerItem>\
            <id>394C58D0-885D-466B-B17F-D7E0B96FE3E2</id><name>Seedsow</name><emu>GDL</emu>\
            <server_host>seedsow.example</server_host><server_port>9060</server_port>\
            </ServerItem></ArrayOfServerItem>";
        let copy = pyreal_launch::serverlist::ListCache {
            fetched_at: 1,
            list: list.into(),
            ..Default::default()
        };
        std::fs::create_dir_all(&dir).unwrap();
        copy.save(&dir).unwrap();
        let slugs = {
            let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
            choose(&mut door, &root);
            door.add_join_link("pyreal://join?host=Seedsow.example&port=9060&name=Seedsow");
            door.add_join_link("pyreal://join?host=127.0.0.1&port=9000&name=Home");
            let slugs: Vec<String> = door.view().worlds.into_iter().map(|w| w.slug).collect();
            let why = door.world_to_play(&slugs[0]).unwrap_err();
            assert!(why.contains("February 2005 (ClassicDereth)"), "{why}");
            assert!(door.state.world(&slugs[0]).unwrap().list_id.is_some());
            pyreal_launch::testing::write_dat_set(
                Path::new(&own),
                pyreal_launch::Iterations {
                    portal: Some(2072),
                    cell: Some(4),
                    ..Default::default()
                },
            );
            choose(&mut door, &root);
            let set = door.kept_set(Release::ClassicDereth).unwrap();
            assert!(set.file(pyreal_launch::DatRole::Local).is_some(), "copied");
            slugs
        };
        // The next run still knows the folder.
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        assert_eq!(door.classicdereth_dir(), Some(PathBuf::from(&own)));
        assert_eq!(door.dat_dirs().0, Some(PathBuf::from(&m)));
        let seedsow = door.world_to_play(&slugs[0]).unwrap();
        assert_eq!(seedsow.era.as_deref(), Some("infiltration"));
        let dirs = door.dat_dirs_for(&seedsow).unwrap();
        assert_eq!(dirs.dat_dir, PathBuf::from(&own));
        let home = door.world_to_play(&slugs[1]).unwrap();
        assert_eq!(door.dat_dirs_for(&home).unwrap().dat_dir, PathBuf::from(&m));
        std::fs::remove_dir_all(&own).unwrap();
        let why = door.world_to_play(&slugs[0]).unwrap_err();
        assert!(why.contains("is not a folder"), "{why}");
        choose(&mut door, &root);
        assert_eq!(door.classicdereth_dir(), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A world with files of its own is refused before a sign-in until they are in the data files
    /// folder. Then it alone plays over them, and the Data Files screen says nothing of them.
    #[test]
    fn worlds_sign_in_with_their_own_files_which_data_files_does_not_show() {
        let customdm = (20_044, 20_011, 20_011);
        for (name, id, (portal, cell, local), profile) in [
            (
                "Dark Destiny",
                "0c4eec44-a1cc-44b9-84b3-9df3e283e54b",
                (10_084, 10_009, 10_002),
                "dark-destiny",
            ),
            (
                "Dekarutide",
                "4db379b0-587a-4775-9b7f-879e0f15ba4b",
                customdm,
                "classicace-customdm",
            ),
            (
                "Unfamiliar Shores",
                "3f1f41ec-c7fd-4ed9-b47d-25b0d94219c1",
                customdm,
                "classicace-customdm",
            ),
        ] {
            let root = tmp(&format!("own-files-{portal}-{}", name.len()));
            let [m, _, _] = three_sets(&root);
            let own = root.join("own");
            let dir = root.join("Pyreal");
            let list = format!(
                "<ArrayOfServerItem><ServerItem><id>{id}</id><name>{name}</name><emu>ACE</emu>\
                 <server_host>own.example</server_host><server_port>9000</server_port>\
                 </ServerItem></ArrayOfServerItem>"
            );
            let copy = pyreal_launch::serverlist::ListCache {
                fetched_at: 1,
                list,
                ..Default::default()
            };
            std::fs::create_dir_all(&dir).unwrap();
            copy.save(&dir).unwrap();
            let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
            choose(&mut door, &root);
            let link = name.replace(' ', "%20");
            door.add_join_link(&format!(
                "pyreal://join?host=own.example&port=9000&name={link}"
            ));
            door.add_join_link("pyreal://join?host=127.0.0.1&port=9000&name=Home");
            let slugs: Vec<String> = door.view().worlds.into_iter().map(|w| w.slug).collect();
            let why = door.world_to_play(&slugs[0]).unwrap_err();
            assert!(why.starts_with(&format!("{name} needs ")), "{why}");
            let shown = door.dats_view(true).sets;
            pyreal_launch::testing::write_dat_set(
                &own,
                pyreal_launch::Iterations {
                    portal: Some(portal),
                    cell: Some(cell),
                    local: Some(local),
                    highres: None,
                },
            );
            choose(&mut door, &root);
            assert_eq!(door.dats_view(true).sets, shown, "no row tells of them");
            let world = door.world_to_play(&slugs[0]).unwrap();
            assert_eq!(world.world_profile.as_deref(), Some(profile));
            assert_eq!(door.dat_dirs_for(&world).unwrap().dat_dir, own);
            let home = door.world_to_play(&slugs[1]).unwrap();
            assert_eq!(door.dat_dirs_for(&home).unwrap().dat_dir, PathBuf::from(&m));
            std::fs::remove_dir_all(&own).unwrap();
            choose(&mut door, &root);
            assert!(door.world_to_play(&slugs[0]).is_err(), "gone again");
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    /// A door whose world `custom-1` and its account `lark` came from the old launcher, whose
    /// password for it is in the vault.
    fn imported_door(name: &str) -> (PathBuf, FrontDoor) {
        let root = tmp(name);
        let old = root.join("Dereth/launcher");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(
            old.join("launcher-state.json"),
            r#"{"schema":1,
                "custom_worlds":[{"slug":"custom-1","name":"Home","host":"127.0.0.1","port":9000}],
                "accounts":[{"world_slug":"custom-1","username":"lark","remember":true}]}"#,
        )
        .unwrap();
        let mut vault = MemoryVault::default();
        vault
            .set(&legacy_target("custom-1", "lark"), "lark", "old")
            .unwrap();
        let door = FrontDoor::open(&root.join("Pyreal"), Some(&old), Box::new(vault), None);
        (root, door)
    }

    /// The old launcher's password is found for a world imported from it, never for one added
    /// here under the same slug.
    #[test]
    fn only_an_imported_world_takes_the_old_launchers_password() {
        let (root, mut door) = imported_door("legacy-imported");
        assert_eq!(door.password_for("custom-1", "lark", "").unwrap(), "old");
        let _ = std::fs::remove_dir_all(&root);

        let dir = tmp("legacy-added");
        let mut vault = MemoryVault::default();
        vault
            .set(&legacy_target("custom-1", "lark"), "lark", "old")
            .unwrap();
        let mut door = FrontDoor::open(&dir, None, Box::new(vault), None);
        door.add_join_link("pyreal://join?host=play.example.org&port=9050&name=New");
        let slug = door.view().worlds[0].slug.clone();
        assert_eq!(slug, "custom-1");
        assert_eq!(
            door.password_for(&slug, "lark", ""),
            Err("Enter the password.".to_owned()),
            "a new world never takes an old world's password"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Forgetting a password or removing its world forgets the old launcher's entry too, so the
    /// password never comes back.
    #[test]
    fn forgetting_or_removing_forgets_the_old_launchers_password_too() {
        let (root, mut door) = imported_door("legacy-forget");
        door.forget_password("custom-1", "lark").unwrap();
        assert_eq!(
            door.vault.get(&legacy_target("custom-1", "lark")).unwrap(),
            None
        );
        assert!(door.password_for("custom-1", "lark", "").is_err());
        let _ = std::fs::remove_dir_all(&root);

        let (root, mut door) = imported_door("legacy-remove");
        door.remove_world("custom-1");
        assert_eq!(
            door.vault.get(&legacy_target("custom-1", "lark")).unwrap(),
            None
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A password typed to sign in is kept only once the server has taken it.
    #[test]
    fn a_typed_password_is_kept_only_once_the_server_takes_it() {
        let dir = tmp("kept-on-accept");
        let mut door = FrontDoor::open(&dir, None, Box::new(MemoryVault::default()), None);
        door.add_join_link("pyreal://join?host=127.0.0.1&port=9000&name=Home");
        let slug = door.view().worlds[0].slug.clone();
        let plan_for = |door: &FrontDoor| {
            let world = door.state.world(&slug).unwrap().to_world();
            pyreal_launch::plan(&pyreal_launch::LaunchRequest {
                world: &world,
                account: "lark",
                dat_dir: Some(PathBuf::from("/dats")),
                classic_dat_dir: None,
                plugin_policy_file: None,
                plugins: Vec::new(),
            })
            .unwrap()
        };
        let target = pyreal_launch::vault::target(&slug, "lark");
        door.session_begun(plan_for(&door), &slug, "lark", "sesame", true);
        assert_eq!(
            door.vault.get(&target).unwrap(),
            None,
            "not kept before the server takes it"
        );
        assert!(!door.view().worlds[0].password_saved);
        door.follow_session(None, true, false);
        assert_eq!(door.vault.get(&target).unwrap(), None, "still connecting");
        door.follow_session(None, true, true);
        assert_eq!(door.vault.get(&target).unwrap().as_deref(), Some("sesame"));
        assert!(door.view().worlds[0].password_saved);
        // A login refused keeps nothing, and the password kept before stays.
        door.session_begun(plan_for(&door), &slug, "lark", "wrong", true);
        door.follow_session(Some("refused".into()), false, false);
        door.follow_session(None, false, true);
        assert_eq!(door.vault.get(&target).unwrap().as_deref(), Some("sesame"));
        assert!(door.view().worlds[0].password_saved);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The clients a Play Several door started, by their switches.
    #[derive(Debug, Clone, Default)]
    struct Recorded(std::sync::Arc<std::sync::Mutex<Vec<Vec<String>>>>);

    impl crate::several::Spawner for Recorded {
        fn spawn(&mut self, args: &[String]) -> Result<u32, String> {
            let mut all = self.0.lock().unwrap();
            all.push(args.to_vec());
            Ok(9000 + u32::try_from(all.len()).unwrap())
        }
    }

    /// What a Play Several door did: each client started with when (fake clock) and its
    /// switches, the characters held with why, the list's rows, and the vault's reads.
    type Played = (
        Vec<(f64, Vec<String>)>,
        Vec<(String, String)>,
        Vec<CharacterRow>,
        usize,
    );

    /// A door with a world whose status ping names `policy`, three accounts' characters on it
    /// ticked (and another client of the machine on it already when `already`), run on a fake
    /// clock a tenth of a second a step for `secs`.
    fn play_several(name: &str, policy: &'static str, secs: f64, already: bool) -> Played {
        let root = tmp(name);
        three_sets(&root);
        let (port, answering) = answer_one_ping_with(0, "launch", policy);
        let vault = Counting::default();
        let reads = std::rc::Rc::clone(&vault.reads);
        let mut door = FrontDoor::open(&root.join("Pyreal"), None, Box::new(vault), None);
        choose(&mut door, &root);
        let slug = hand_added(&mut door, port);
        for (i, n) in ["Aldric", "Mira", "Borin"].iter().enumerate() {
            door.state
                .remember_characters(&slug, &format!("acct{i}"), &[(*n).to_owned()]);
        }
        let running: Vec<(String, String)> = if already {
            vec![(slug.clone(), "someone".to_owned())]
        } else {
            Vec::new()
        };
        let recorded = Recorded::default();
        door.set_spawner(Box::new(recorded.clone()));
        door.several.pending = door.state.characters.clone();
        // The world's check is a real ping on a thread, on the machine's time; the clients'
        // spacing is on the fake clock.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !door.several.pending.is_empty() || door.several.rules.is_some() {
            assert!(
                std::time::Instant::now() < deadline,
                "the world's rule never came"
            );
            door.collect_pings();
            door.follow_several(&running, 0.0);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        answering.join().unwrap();
        // What the screen says is starting is the ticked characters still to start, in order.
        let ticked: Vec<String> = door
            .state
            .characters
            .iter()
            .map(|c| c.name.clone())
            .collect();
        let waiting = door.view().several.starting;
        let started_now = recorded.0.lock().unwrap().len();
        let to_come: Vec<String> = door
            .several
            .stagger
            .iter()
            .map(|c| c.name.clone())
            .collect();
        assert_eq!(waiting, to_come);
        assert!(
            waiting.iter().all(|w| ticked.contains(w)),
            "{waiting:?} not all ticked in {ticked:?}"
        );
        if !already && started_now == 1 && waiting.len() == 2 {
            assert_eq!(waiting, ["Mira", "Borin"]);
        }
        let mut started: Vec<(f64, Vec<String>)> = recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|a| (0.0, a.clone()))
            .collect();
        let mut t = 0.1;
        while t < secs {
            let before = recorded.0.lock().unwrap().len();
            door.follow_several(&running, t);
            let all = recorded.0.lock().unwrap().clone();
            started.extend(all[before..].iter().map(|a| (t, a.clone())));
            t += 0.1;
        }
        let rows = door.character_rows();
        let held = door.several.held.clone();
        let _ = std::fs::remove_dir_all(&root);
        (started, held, rows, reads.get())
    }

    /// Behaviour: none (Pyreal's own: Play Several and the world's `multi_client` key)
    #[test]
    fn play_several_starts_each_character_a_few_seconds_apart_where_the_world_allows_it() {
        for (name, policy) in [
            (
                "several-allow",
                "policy_version = 1\n[bots]\nmulti_client = \"allow\"\n",
            ),
            ("several-unknown", "policy_version = 1\n"),
        ] {
            let (started, held, rows, reads) = play_several(name, policy, 12.0, false);
            assert!(held.is_empty(), "{name}: {held:?}");
            assert_eq!(reads, 0, "{name}: no password is read to start a client");
            let who: Vec<&str> = started.iter().map(|(_, a)| a[5].as_str()).collect();
            assert_eq!(who, ["Aldric", "Mira", "Borin"], "{name}");
            let at: Vec<f64> = started.iter().map(|(t, _)| *t).collect();
            assert!(at[0] < 0.05, "{name}: the first at once, {at:?}");
            for pair in at.windows(2) {
                let gap = pair[1] - pair[0];
                assert!(
                    (gap - pyreal_launch::several::SPACING_SECS).abs() < 0.11,
                    "{name}: {at:?}"
                );
            }
            // Each is its character's own command line, with no password in it.
            for (_, args) in &started {
                assert_eq!(args[0], "--play-world");
                assert!(
                    !args.iter().any(|a| a == "-v" || a.contains(':')),
                    "{args:?}"
                );
            }
            assert!(rows.iter().all(|r| r.note.is_none()), "{name}: {rows:?}");
        }
    }

    /// Behaviour: none (Pyreal's own: Play Several and the world's `multi_client` key)
    #[test]
    fn play_several_on_a_world_that_denies_it_plays_only_the_first_and_says_why() {
        let (started, held, rows, _) = play_several(
            "several-deny",
            "policy_version = 1\n[bots]\nmulti_client = \"deny\"\n",
            12.0,
            false,
        );
        let who: Vec<&str> = started.iter().map(|(_, a)| a[5].as_str()).collect();
        assert_eq!(who, ["Aldric"]);
        assert_eq!(
            held,
            [
                (
                    "Mira".to_owned(),
                    pyreal_launch::several::ONE_AT_A_TIME.to_owned()
                ),
                (
                    "Borin".to_owned(),
                    pyreal_launch::several::ONE_AT_A_TIME.to_owned()
                )
            ]
        );
        assert_eq!(
            pyreal_launch::several::ONE_AT_A_TIME,
            "This server allows you to log in with only one character at a time."
        );
        // The list still shows every character; with all three ticked, only the two that don't
        // play carry the world's line.
        assert_eq!(rows.len(), 3);
        assert!(rows
            .iter()
            .all(|r| r.note.as_deref() == Some(pyreal_launch::several::ONE_AT_A_TIME)));
        let held: Vec<bool> = rows.iter().map(|r| r.held_by_world(&rows)).collect();
        assert_eq!(held, [false, true, true]);
    }

    /// Behaviour: none (Pyreal's own: Play Several and the world's `multi_client` key)
    #[test]
    fn a_client_already_on_a_denying_world_holds_every_ticked_one_there() {
        let deny = "policy_version = 1\n[bots]\nmulti_client = \"deny\"\n";
        let (started, held, _, _) = play_several("several-running", deny, 12.0, true);
        assert!(started.is_empty(), "{started:?}");
        assert_eq!(held.len(), 3);
        // The same world allowing it starts all three beside the one running.
        let allow = "policy_version = 1\n[bots]\nmulti_client = \"allow\"\n";
        let (started, held, _, _) = play_several("several-running-ok", allow, 12.0, true);
        assert_eq!((started.len(), held.len()), (3, 0));
    }
}
