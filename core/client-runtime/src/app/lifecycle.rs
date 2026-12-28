//! Sessions in process: starting one on a world and ending it, back to the screens before any
//! world, with the window, the device and the sound device kept.

use super::*;

/// What a session is started with in process: the server, the account, the data files and what
/// the world says of itself.
#[derive(Clone, Default)]
pub struct SessionStart {
    pub host: String,
    pub port: u16,
    pub account: String,
    pub password: String,
    /// The Modern set, and the Classic one when it is elsewhere.
    pub dat_dir: std::path::PathBuf,
    pub classic_dat_dir: Option<std::path::PathBuf>,
    /// The world's switches as the command line spells them, without the dashes: `world-base`,
    /// `era`, `era-features`, `logon-version`, `world-profile`, `world-status` and `wire`
    /// ([`crate::config::Config::apply_world_switch`]).
    pub world: Vec<(String, String)>,
    /// The world's plugin policy, a URL or a file.
    pub plugin_policy: Option<String>,
    /// Who named it: `server` (its status ping) or `list` (its world entry).
    pub plugin_policy_source: Option<String>,
}

impl SessionStart {
    /// The account without the password `account:password` carries when there is none apart.
    #[must_use]
    pub fn account_name(&self) -> &str {
        if self.password.is_empty() {
            self.account.split(':').next().unwrap_or(&self.account)
        } else {
            &self.account
        }
    }
}

impl std::fmt::Debug for SessionStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionStart")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("account", &self.account_name())
            .field("password", &"***")
            .field("dat_dir", &self.dat_dir)
            .field("classic_dat_dir", &self.classic_dat_dir)
            .field("world", &self.world)
            .field("plugin_policy", &self.plugin_policy)
            .field("plugin_policy_source", &self.plugin_policy_source)
            .finish()
    }
}

impl<S: Shell> App<S> {
    /// Whether a session is up: a link to a server, connected or connecting.
    #[must_use]
    pub fn in_session(&self) -> bool {
        self.link.is_some()
    }

    /// Whether the device is still preparing its shaders, long enough for the screens before the
    /// world to say so ([`crate::present::Presentation::preparing_shaders`]).
    #[must_use]
    pub fn preparing_shaders(&self) -> bool {
        self.present.preparing_shaders()
    }

    /// Start a session on `start`'s server: the world's facts into the configuration, its data
    /// files opened when they are not the ones open, and the link made. A session already up is
    /// ended first.
    ///
    /// # Errors
    /// [`StartupError::CommandLine`] for a world switch that does not read, [`StartupError::DataFiles`]
    /// for data files that do not open, [`StartupError::Net`] for a host that does not resolve or
    /// a socket that will not bind.
    pub fn begin_session(
        &mut self,
        shell: &mut S,
        start: &SessionStart,
    ) -> Result<(), StartupError> {
        self.prepare_session(shell, start)?;
        self.sessions_begun += 1;
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: the deliberate 32-bit wrap of a millisecond counter, not a float conversion.
        let seq = (crate::platform::clock::system_unix_time().map_or(0, |d| d.as_millis())
            & u128::from(u32::MAX)) as u32;
        let (port, client_port) = self
            .cfg
            .connect_ports()
            .map_err(|e| StartupError::CommandLine(e.detail))?;
        let link = if self.cfg.wire_1999 {
            NetLink::connect_1999(
                &self.cfg.host,
                port,
                client_port,
                &self.cfg.account,
                &self.cfg.vg_password,
                crate::net::login_iterations(&self.store),
                &crate::net::world_name_1999(&self.cfg),
            )?
        } else {
            let mut link = NetLink::connect(
                &self.cfg.host,
                port,
                client_port,
                &self.cfg.account,
                &self.cfg.vg_password,
                seq,
            )?;
            link.net.set_logon_version(&self.cfg.logon_version);
            link
        };
        self.interaction.set_extensions(Vec::new());
        self.objects.world.journal.set_quests_sent(false);
        self.objects.world.healths.set_sent(false);
        self.objects.world.damage_feed.set_sent(false);
        self.objects.world.proc_scripts.take();
        self.objects.world.loot_all_batch = false;
        self.link = Some(link);
        tracing::info!(
            "session begun: {} on {}:{}",
            self.cfg.account_name(),
            self.cfg.host,
            self.cfg.port
        );
        Ok(())
    }

    /// [`Self::begin_session`] over an endpoint the caller built: a socket-free one whose
    /// datagrams the caller carries (a test's shard).
    ///
    /// # Errors
    /// As [`Self::begin_session`], but for the network's.
    pub fn begin_session_on(
        &mut self,
        shell: &mut S,
        start: &SessionStart,
        mut net: crate::net::ClientNetwork,
    ) -> Result<(), StartupError> {
        self.prepare_session(shell, start)?;
        self.sessions_begun += 1;
        net.set_logon_version(&self.cfg.logon_version);
        self.link = Some(NetLink::replay(net));
        Ok(())
    }

    /// Read the data files in `dat_dir` (and the Classic pair in `classic`) from now on, before
    /// any session: the screens before the world draw over them.
    ///
    /// # Errors
    /// [`StartupError::DataFiles`] when they will not open.
    pub fn use_data_files(
        &mut self,
        dat_dir: &std::path::Path,
        classic: Option<&std::path::Path>,
    ) -> Result<(), StartupError> {
        if self.link.is_some()
            || (self.cfg.dat_dir == dat_dir && self.cfg.classic_dat_dir.as_deref() == classic)
        {
            return Ok(());
        }
        let mut cfg = self.cfg.clone();
        cfg.dat_dir = dat_dir.to_path_buf();
        cfg.classic_dat_dir = classic.map(std::path::Path::to_path_buf);
        let (store, _) = crate::assets::open_store_noting(&cfg)?;
        self.cfg = cfg;
        self.base_store = None;
        self.adopt_store(std::sync::Arc::new(store));
        self.apply_world_facts();
        self.reload_store_tables();
        tracing::info!("the data files of {} opened", self.cfg.dat_dir.display());
        Ok(())
    }

    /// Everything [`Self::begin_session`] does before the link.
    fn prepare_session(&mut self, shell: &mut S, start: &SessionStart) -> Result<(), StartupError> {
        if self.link.is_some() {
            self.end_session(shell);
        }
        self.end_explore(shell);
        let defaults = crate::config::Config::default();
        let mut cfg = self.cfg.clone();
        cfg.era = defaults.era;
        cfg.world_base = defaults.world_base;
        cfg.era_features = defaults.era_features;
        cfg.logon_version = defaults.logon_version;
        cfg.wire_1999 = defaults.wire_1999;
        cfg.world_rules = defaults.world_rules;
        cfg.world_status = defaults.world_status;
        for (switch, value) in &start.world {
            cfg.apply_world_switch(switch, value)
                .map_err(|e| StartupError::CommandLine(e.to_string()))?;
        }
        cfg.host.clone_from(&start.host);
        cfg.port = u32::from(start.port);
        cfg.account = start.account.to_lowercase();
        cfg.account_as_typed.clone_from(&start.account);
        cfg.vg_password.clone_from(&start.password);
        cfg.connect = true;
        cfg.plugin_policy.clone_from(&start.plugin_policy);
        cfg.plugin_policy_source
            .clone_from(&start.plugin_policy_source);
        // The set the world is drawn from is held to the files open too: the world's folder may
        // have changed since they were opened (a world that named itself as another).
        let world_set = crate::assets::world_set(&cfg);
        let files_change = cfg.dat_dir != start.dat_dir
            || cfg.classic_dat_dir != start.classic_dat_dir
            || world_set != crate::assets::world_set(&self.cfg)
            || world_set.is_some_and(|set| set != self.store.era());
        cfg.dat_dir.clone_from(&start.dat_dir);
        cfg.classic_dat_dir.clone_from(&start.classic_dat_dir);
        // The world's served records, kept from its last session, are read before its characters
        // are: files opened at the front door carry none, or another server's.
        let files_change = files_change
            || crate::world_overlay::start_world(&cfg)
                != crate::world_overlay::laid_world(&self.store);
        if files_change {
            let (store, refused) = crate::assets::open_store_noting(&cfg)?;
            if let Some(refusal) = refused {
                return Err(StartupError::DataFiles(crate::assets::DataFilesError {
                    cause: format!("the world's overlay is refused: {refusal:?}"),
                }));
            }
            self.cfg = cfg;
            self.base_store = None;
            self.adopt_store(std::sync::Arc::new(store));
            self.apply_world_facts();
            // The tables read over the files before (the spells among them) are read again.
            self.reload_store_tables();
            tracing::info!("the data files of {} opened", self.cfg.dat_dir.display());
        } else {
            self.cfg = cfg;
            self.apply_world_facts();
        }
        self.begin_published_records();
        self.ddd = crate::world_overlay::patcher(&self.store, &self.cfg);
        // The screens before any world had no data check; this session waits for the server's.
        self.host_state.patch_finished = false;
        self.held_log_on = None;
        self.fetch_map_places();
        self.server_stub = None;
        self.connect_failure = None;
        self.last_net_error = None;
        self.script = EnterWorldScript::default();
        Ok(())
    }

    /// [`Self::fetch_map_places`] for a run that connects from its command line, once the host has
    /// given its fetchers: the front door's sessions read it as they begin.
    pub fn fetch_world_published(&mut self) {
        self.fetch_map_places();
    }

    /// What the world's server publishes, read from the documents its status names off the
    /// frame's thread ([`crate::published`]): its places for the map and the travel's recalls,
    /// handed over when they come, its portal table for the travel when `--nav-published` gives
    /// none, and its art pack for the host to draw ([`crate::served_pack`]). A fetch for an
    /// earlier world lands nowhere, and the places, table and pack an earlier world published are
    /// forgotten.
    fn fetch_map_places(&mut self) {
        use crate::served_pack::{PackState, WorldPack};
        self.art_pack_asked = None;
        self.art_pack_accepted = false;
        self.host_state.map_places = None;
        self.published_places = std::sync::Arc::default();
        self.travel.forget_published_places();
        if self.cfg.nav_published.is_none() {
            self.published_portals = std::sync::Arc::default();
            self.travel.forget_published();
        }
        let cfg = &self.cfg;
        let world = crate::world_overlay::address_key(cfg);
        let pack_folder = crate::platform::files::cache_dir()
            .map(|c| crate::served_pack::folder(&c, &cfg.host, cfg.port));
        let served_pack = std::sync::Arc::clone(&self.served_pack);
        let put = move |world: &str, state: PackState| {
            if let Ok(mut slot) = served_pack.lock() {
                // A later world's start has the slot.
                if slot.world == world {
                    slot.state = state;
                }
            }
        };
        if let Ok(mut slot) = self.served_pack.lock() {
            *slot = WorldPack {
                world: world.clone(),
                state: PackState::Asking,
            };
        }
        let status = crate::weenie_list::beside_status(
            cfg.world_status.as_deref(),
            &cfg.host,
            cfg.port,
            "status",
        );
        let (Ok(status), Some(fetch)) = (status, self.weenie_lists.fetch.clone()) else {
            put(&world, PackState::None);
            return;
        };
        let fetch_bytes = self.fetch_bytes.clone();
        let want_portals = cfg.nav_published.is_none();
        let places = std::sync::Arc::clone(&self.published_places);
        let portals = std::sync::Arc::clone(&self.published_portals);
        let spawned = std::thread::Builder::new()
            .name("World Published".to_owned())
            .spawn(move || {
                let mut pack = Some(put);
                let mut on_status = |text: &str| {
                    let Some(put) = pack.take() else {
                        return;
                    };
                    let offer = crate::served_pack::offer(&status, text);
                    let (Some(offer), Some(folder), Some(fetch)) =
                        (offer, pack_folder.clone(), fetch_bytes.clone())
                    else {
                        put(&world, PackState::None);
                        return;
                    };
                    let world = world.clone();
                    let spawned = std::thread::Builder::new()
                        .name("World Art Pack".to_owned())
                        .spawn(move || {
                            // One past the size fetched silently, and not kept yet, is the
                            // player's to accept.
                            let ask = offer.bytes > crate::served_pack::SILENT
                                && crate::served_pack::too_large(&offer).is_none()
                                && crate::served_pack::kept(&offer, &folder).is_none();
                            let state = if ask {
                                PackState::Offered(offer)
                            } else {
                                obtained(offer, &folder, &fetch)
                            };
                            put(&world, state);
                        });
                    if let Err(e) = spawned {
                        tracing::warn!("the art pack the world serves is not fetched: {e}");
                    }
                };
                let got = crate::published::read_with(
                    &status,
                    want_portals,
                    &fetch,
                    &mut |s| std::thread::sleep(std::time::Duration::from_secs_f64(s)),
                    &mut on_status,
                );
                if let Some(put) = pack.take() {
                    // No status was read.
                    put(&world, PackState::None);
                }
                for (text, slot) in [(got.places, places), (got.portals, portals)] {
                    if let (Some(text), Ok(mut slot)) = (text, slot.lock()) {
                        *slot = Some(text);
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("what the world publishes is not fetched: {e}");
        }
    }

    /// The question about the art pack the world offers ([`crate::served_pack::PackState::Offered`]):
    /// asked once a session, and its answer carried out. A no holds until Pyreal closes.
    pub(super) fn step_art_pack_question(&mut self) {
        use crate::served_pack::PackState;
        let answer = self.interaction.take_art_pack_answer();
        let Ok(mut slot) = self.served_pack.lock() else {
            return;
        };
        if self.art_pack_accepted {
            match &slot.state {
                PackState::Fetching => {}
                PackState::Refused(why) => {
                    self.art_pack_accepted = false;
                    self.objects.world.scroll.add_feedback_to_scroll(
                        &format!("The server's art pack could not be used ({why})."),
                        pyreal_client_model::scroll::LOCAL_ERROR_TYPE,
                        true,
                        0,
                        pyreal_client_contract::feedback::Feedback::LOCAL,
                    );
                }
                _ => self.art_pack_accepted = false,
            }
        }
        let PackState::Offered(offer) = &slot.state else {
            return;
        };
        let offer = offer.clone();
        if self.art_packs_declined.contains(&offer.sha256) {
            slot.state = PackState::None;
            return;
        }
        let answer = answer
            .filter(|(sha256, _)| *sha256 == offer.sha256)
            .map(|(_, yes)| yes);
        if answer == Some(Some(false)) {
            self.art_packs_declined.insert(offer.sha256);
            slot.state = PackState::None;
        } else if answer == Some(Some(true)) {
            let folder = crate::platform::files::cache_dir()
                .map(|c| crate::served_pack::folder(&c, &self.cfg.host, self.cfg.port));
            let (Some(folder), Some(fetch)) = (folder, self.fetch_bytes.clone()) else {
                slot.state = PackState::None;
                return;
            };
            slot.state = PackState::Fetching;
            self.art_pack_accepted = true;
            let world = slot.world.clone();
            let served = std::sync::Arc::clone(&self.served_pack);
            let spawned = std::thread::Builder::new()
                .name("World Art Pack".to_owned())
                .spawn(move || {
                    let state = obtained(offer, &folder, &fetch);
                    if let Ok(mut slot) = served.lock() {
                        if slot.world == world && slot.state == PackState::Fetching {
                            slot.state = state;
                        }
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!("the art pack the world serves is not fetched: {e}");
                slot.state = PackState::None;
            }
        } else if answer.is_some() || self.art_pack_asked.as_ref() != Some(&offer.sha256) {
            // Not asked yet, or the box went without an answer.
            self.art_pack_asked = Some(offer.sha256.clone());
            self.interaction
                .ask_art_pack(offer.sha256.clone(), crate::served_pack::question(&offer));
        }
    }

    /// End the session, if one is up, and everything of it: the character's world, its objects
    /// and sounds, the HUD's and the interface's state, the plugin host's frame and the link,
    /// after a goodbye to the server. The window, the device and the data files stay, and the
    /// front end is back before any world.
    pub fn end_session(&mut self, shell: &mut S) {
        use pyreal_client_net::client_session::SessionEvent;
        self.objects.backup.leave(
            &self.objects.world,
            crate::character_backup::Left::SessionEnded,
        );
        if let Some(link) = self.link.as_mut() {
            link.net.session.log_off();
            let (sent, queued) = link.log_off_server();
            tracing::info!("session ended: 0x8000 Disconnect to {sent} of {queued} connection(s)");
        }
        self.link = None;
        if let Some(p) = self.published.as_mut() {
            p.stop();
        }
        // The password is not kept past its session.
        self.cfg.vg_password.clear();
        crate::net::link_status_holder::disconnected();
        let now = pyreal_primitives::LocalTime(self.timer.cur_time);
        // What the server's log-off and the next entry's reset tear down.
        let _ = self.objects.apply_event(&SessionEvent::LoggedOff, now);
        self.objects.end_session();
        self.reset_world_view();
        if let Some(audio) = self.audio.as_mut() {
            audio.end_world();
        }
        self.interaction.on_end_character_session();
        self.objects.world.magic.busy_count = 0;
        self.command_interpreter_disable();
        self.movement = crate::character::MovementCommands::default();
        self.char_input = crate::character::CharacterInput::default();
        self.teleport = crate::teleport::Teleport::new();
        self.hud = S::Hud::default();
        self.dialogs = crate::dialogs::DialogService::default();
        self.host_state = HostState {
            chargen_seeds: self.host_state.chargen_seeds,
            world_rules: self.host_state.world_rules.clone(),
            ..HostState::default()
        };
        self.pending_ddd.clear();
        self.bulk = None;
        self.ddd_invalidation = None;
        self.connect_failure = None;
        self.last_net_error = None;
        self.last_link_status = None;
        self.last_rejected = 0;
        self.last_server_line = None;
        self.script = EnterWorldScript::default();
        self.playable_at = None;
        self.position =
            pyreal_client_net::client_session::PositionReporter::new(self.timer.cur_time);
        self.last_jump_request = None;
        self.nav_spells = None;
        self.land_floors = None;
        self.nav_academies = None;
        self.travel_fizzles = 0;
        self.travel_too_recent = false;
        self.travel.end_session();
        self.held_events.clear();
        self.teleport_hold = None;
        self.travel_status = crate::travel::TravelStatus::default();
        self.hook_chat.clear();
        self.hook_outcomes.clear();
        self.hook_messages.clear();
        self.hook_quit_pending = false;
        // `movement` starts its loss count over, so the hook's copy does too.
        self.hook_control_losses = 0;
        self.duties.leaving_world = false;
        self.duties.quit_owed = false;
        self.apply_world_facts();
        self.load_store_tables();
        shell.session_ended(&mut UiContext::new(self));
    }

    /// Why the last session ended without the player asking (its login refused), once.
    pub fn take_session_end_reason(&mut self) -> Option<String> {
        self.session_end_reason.take()
    }

    /// The error that refused the last login, once, when a refusal ended the session.
    pub fn take_session_end_refusal(&mut self) -> Option<pyreal_transport::conn::NetErrorCode> {
        self.session_end_refusal.take()
    }

    /// Seconds since the world's server was last heard, as of the last frame; `None` with no
    /// connection to it, and on the 1999 wire.
    #[must_use]
    pub fn server_quiet(&self) -> Option<f64> {
        let now = pyreal_primitives::LocalTime(self.timer.local_time);
        self.link.as_ref()?.net.server_quiet(now)
    }

    /// Call the link lost, as the transport does after its own longer silence: the server is told
    /// goodbye and the session ends with the server-died notice.
    pub fn link_lost(&mut self) {
        if let Some(link) = self.link.as_mut() {
            tracing::warn!("the server has gone quiet: the link is called lost");
            link.net.link_lost();
        }
    }

    /// Ask to enter the world again as the character last asked for, after the server refused
    /// the entry because the character is still in the world (character error 13 or 16). The
    /// refusal's notice is taken down. Returns whether it asked.
    pub fn enter_world_again(&mut self) -> bool {
        use pyreal_client_contract::pregame::DisconnectNotice;
        if !matches!(
            self.host_state.disconnect,
            Some(DisconnectNotice::CharacterError(13 | 16))
        ) {
            return false;
        }
        let Some(link) = self.link.as_mut() else {
            return false;
        };
        let Some(gid) = link.net.session.selected_character() else {
            return false;
        };
        let account = link.net.characters().account.clone();
        tracing::info!("asking to enter the world again as {:#010X}", gid.0);
        self.host_state.error = None;
        self.host_state.disconnect = None;
        self.host_state.disconnect_line = None;
        link.net.enter_world(gid, &account);
        self.script = EnterWorldScript::Entering;
        true
    }

    /// End the session a failed login left owed, at the end of the frame that found it.
    pub(super) fn end_owed_session(&mut self, shell: &mut S) {
        if std::mem::take(&mut self.session_end_owed) {
            self.end_session(shell);
        }
    }

    /// The world's facts, from the configuration into what reads them: its era and systems, and
    /// the rules its own client played by.
    pub(super) fn apply_world_facts(&mut self) {
        self.hud.era.era_announced = self.cfg.era.is_some();
        self.hud.era.era = self.cfg.era.unwrap_or_else(|| {
            pyreal_client_contract::EraView::era_of_dats(self.hud.era.world_dats)
        });
        self.hud.era.announced_features = self.cfg.era_features;
        self.hud.era.wire_1999 = self.cfg.wire_1999;
        self.hud.era.world_rules = self.cfg.world_rules.clone();
        self.objects.world.world_rules = self.cfg.world_rules.clone();
        self.host_state.world_rules = self.cfg.world_rules.clone();
    }
}

/// Where the pack `offer` stands once fetched, or refused with a line in the log.
fn obtained(
    offer: crate::served_pack::ServedPack,
    folder: &std::path::Path,
    fetch: &crate::served_pack::FetchBytes,
) -> crate::served_pack::PackState {
    use crate::served_pack::PackState;
    match crate::served_pack::obtain(&offer, folder, fetch) {
        Ok(path) => PackState::Ready {
            path,
            sha256: offer.sha256,
        },
        Err(e) => {
            tracing::warn!(
                "the art pack the world serves is refused: {e}; the world is drawn with the base \
                 pack alone"
            );
            PackState::Refused(e)
        }
    }
}
