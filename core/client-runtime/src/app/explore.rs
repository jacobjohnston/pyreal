//! Explore mode carried out ([`crate::explore`]): the world built round a place with no server and
//! no body, the mode's keys, what its overlay asks, and its end.

use super::*;

use crate::explore::{Ask, Explore, ExploreStart, ExploreView, Key};

impl<S: Shell> App<S> {
    /// Whether explore mode is up.
    #[must_use]
    pub fn exploring(&self) -> bool {
        self.explore.is_some()
    }

    /// Fly through `start`'s data files with no server: a session up is ended first, the files
    /// opened as installed, and the world built round the place with the free camera standing
    /// there.
    ///
    /// # Errors
    /// [`StartupError::DataFiles`] for files that do not open, [`StartupError::Device`] when the
    /// world cannot be built there.
    pub fn begin_explore(
        &mut self,
        shell: &mut S,
        start: &ExploreStart,
    ) -> Result<(), StartupError> {
        if self.link.is_some() {
            self.end_session(shell);
        }
        self.end_explore(shell);
        let defaults = crate::config::Config::default();
        let mut cfg = self.cfg.clone();
        cfg.era = start.era;
        cfg.world_base = defaults.world_base;
        cfg.era_features = defaults.era_features;
        cfg.world_rules = defaults.world_rules;
        // No server, so no world's overlay and none of its published records: the files as
        // installed.
        cfg.connect = false;
        self.published = None;
        let files_change = cfg.dat_dir != start.dat_dir
            || cfg.classic_dat_dir != start.classic_dat_dir
            || crate::assets::world_set(&cfg) != crate::assets::world_set(&self.cfg)
            || crate::world_overlay::laid_world(&self.store).is_some()
            || self.store.has_published();
        cfg.dat_dir.clone_from(&start.dat_dir);
        cfg.classic_dat_dir.clone_from(&start.classic_dat_dir);
        if files_change {
            let (store, _) = crate::assets::open_store_noting(&cfg)?;
            self.cfg = cfg;
            self.base_store = None;
            self.adopt_store(std::sync::Arc::new(store));
            self.apply_world_facts();
            self.reload_store_tables();
        } else {
            self.cfg = cfg;
            self.apply_world_facts();
        }
        let before = self.scene_config;
        let mut scene = before.unwrap_or_else(|| self.cfg.scene_config());
        scene.character = false;
        scene.start_cell = None;
        scene.landblock = crate::explore::start_block(start.place.as_ref());
        self.pending_scene = None;
        self.load_static_scene(scene)?;
        self.scene_before_explore = before;
        if let (Some(place), Some(ws)) = (start.place, self.world.as_mut()) {
            if let Some(block) = ws.viewer_block() {
                ws.camera = place.to_render(block);
            }
        }
        self.input = CameraInput::default();
        let mut e = Explore::new(self.hud.era.era, start.place);
        // An instrument: `PYREAL_EXPLORE_FLY=<m/s>` flies straight on at that speed from the start.
        e.scripted = std::env::var("PYREAL_EXPLORE_FLY")
            .ok()
            .and_then(|v| v.trim().parse().ok());
        self.input.forward = e.scripted.is_some();
        self.explore = Some(e);
        tracing::info!(
            "exploring {} from {}",
            self.cfg.dat_dir.display(),
            start
                .place
                .map_or_else(|| "Holtburg".to_owned(), |p| format!("{:#06X}", p.block))
        );
        Ok(())
    }

    /// End explore mode, if it is up: the world goes, and the scene the next session builds is the
    /// one it was before.
    pub fn end_explore(&mut self, _shell: &mut S) {
        if self.explore.take().is_none() {
            return;
        }
        self.input = CameraInput::default();
        self.reset_world_view();
        self.scene_config = self.scene_before_explore.take();
        self.pending_scene = self.scene_config;
        tracing::info!("explore mode ended");
    }

    /// A key of explore mode's, held (`down`) or let go.
    pub fn explore_key(&mut self, key: Key, down: bool) {
        let Some(e) = self.explore.as_mut() else {
            return;
        };
        let i = &mut self.input;
        match key {
            Key::Forward => i.forward = down,
            Key::Back => i.back = down,
            Key::Left => i.left = down,
            Key::Right => i.right = down,
            Key::Up => i.up = down,
            Key::Down => i.down = down,
            Key::Faster if down => e.change_speed(1),
            Key::Slower if down => e.change_speed(-1),
            Key::CopyPlace | Key::CopyReport if down => e.want_copy(key),
            _ => {}
        }
    }

    /// Carry out what explore mode's overlay asked. Leaving is the front end's: it ends the mode.
    pub fn explore_ask(&mut self, ask: Ask) {
        let Some(e) = self.explore.as_mut() else {
            return;
        };
        let now = self.timer.cur_time;
        match ask {
            Ask::Speed(steps) => e.change_speed(steps),
            Ask::CopyReport => e.want_copy(Key::CopyReport),
            Ask::Time(fraction) => {
                if let Some(ws) = self.world.as_mut() {
                    let set = pyreal_client_model::cmd::tod::TimeOfDayCommand::Set(fraction);
                    let _ = crate::time_of_day::apply(ws, set, now);
                }
            }
            Ask::Weather(w) => {
                if let Some(ws) = self.world.as_mut() {
                    let set = pyreal_client_model::cmd::weather::WeatherCommand::Set(w);
                    let _ = crate::weather::apply(ws, set);
                }
            }
            Ask::Clouds(cover) => {
                if let Some(ws) = self.world.as_mut() {
                    use crate::clouds::{CloudOption, CloudsCommand};
                    let set = cover.map_or(CloudsCommand::Unset(CloudOption::Cover), |c| {
                        CloudsCommand::Set(CloudOption::Cover, c)
                    });
                    let _ = crate::clouds::apply(ws, set);
                }
            }
            Ask::Go(north, east) => {
                if let Some(ws) = self.world.as_mut() {
                    e.go(ws, &self.store, north, east);
                }
            }
            Ask::Leave => {}
        }
    }

    /// Where the viewer stands in the world: explore mode's camera, else the player's body as it
    /// moves. `None` with neither.
    #[must_use]
    pub fn viewer_position(&self) -> Option<pyreal_primitives::Position> {
        let ws = self.world.as_ref()?;
        if self.explore.is_some() {
            return crate::explore::camera_place(ws);
        }
        Some(ws.character.as_ref()?.position())
    }

    /// Whether the player stands in a dungeon: a room that sees no outside, as a building's rooms
    /// do. Explore mode's camera never does.
    #[must_use]
    pub fn viewer_in_dungeon(&self) -> bool {
        if self.explore.is_some() {
            return false;
        }
        let Some(ws) = self.world.as_ref() else {
            return false;
        };
        ws.character.as_ref().is_some_and(|c| {
            let cell = c.position().cell;
            !pyreal_physics::landdefs::is_outdoors(cell) && !ws.cell_seen_outside(cell)
        })
    }

    /// What explore mode's overlay shows, while it is up.
    #[must_use]
    pub fn explore_view(&self) -> Option<ExploreView> {
        let e = self.explore.as_ref()?;
        let ws = self.world.as_ref();
        let place = ws.and_then(crate::explore::camera_place);
        Some(ExploreView {
            era: e.era,
            coordinates: place
                .as_ref()
                .and_then(|p| crate::explore::coordinates(p.cell)),
            place: place
                .as_ref()
                .map(crate::report::loc_text)
                .unwrap_or_default(),
            height: e.height(),
            speed: e.speed(),
            time: ws.map_or(0.0, |w| w.clock.present_time_of_day),
            time_name: ws
                .and_then(|w| w.clock.time_of_day_name())
                .unwrap_or_default()
                .to_owned(),
            weather: ws.map_or_else(Default::default, |w| w.weather),
            clouds: ws.and_then(|w| w.clouds.get(crate::clouds::CloudOption::Cover)),
            map_at: place.as_ref().map(crate::explore::map_at),
            copied: e.copied(self.timer.cur_time).map(str::to_owned),
        })
    }

    /// The frame's part before the world moves: how fast the camera flies.
    pub(super) fn explore_before_update(&mut self) {
        if let (Some(e), Some(ws)) = (self.explore.as_ref(), self.world.as_mut()) {
            ws.flight_speed = e.speed();
            // A scripted flight holds its key whatever the window does with the keys.
            if e.scripted.is_some() {
                self.input.forward = true;
            }
        }
    }

    /// The frame's part after the world moves: the camera kept inside the world and above its
    /// ground.
    pub(super) fn explore_after_update(&mut self) {
        if let (Some(e), Some(ws)) = (self.explore.as_mut(), self.world.as_mut()) {
            e.hold_over_ground(ws, &self.store);
        }
    }

    /// The place or the report asked for, copied: the report as `@report` copies it, saying so
    /// as it does.
    pub(super) fn explore_copy_use_time(&mut self, shell: &mut S) {
        let Some(key) = self.explore.as_mut().and_then(Explore::take_copy) else {
            return;
        };
        let note = if key == Key::CopyReport {
            let (_, said) = self.copy_report(shell, None);
            said.unwrap_or_else(|| "The report could not be copied.".to_owned())
        } else {
            let place = self.world.as_ref().and_then(crate::explore::camera_place);
            let line = place
                .as_ref()
                .map(crate::report::loc_text)
                .unwrap_or_default();
            tracing::info!("{line}");
            if !line.is_empty() && shell.copy_text(&line) {
                "The place is copied.".to_owned()
            } else {
                "The place could not be copied.".to_owned()
            }
        };
        if let Some(e) = self.explore.as_mut() {
            e.note_copied(&note, self.timer.cur_time);
        }
    }
}
