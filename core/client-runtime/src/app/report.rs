//! `@report`, `@minreport` and `@perfcapture` carried out (CD-report-commands): the report
//! assembled from the world, the camera, the presentation and the objects nearby, and the capture
//! recorded frame by frame and saved.

use super::*;

use crate::frame_cost::{FrameCost, Next};
use crate::perf_capture::{PerfCapture, Timing};
use crate::report::{ReportCamera, ReportTime, VisualReport};

impl<S: Shell> App<S> {
    /// A bug report's scene: the `@report` line, the player and every object the world holds
    /// around them. See [`crate::bug_report::scene`].
    #[must_use]
    pub fn scene_report(&self, shell: &S) -> String {
        let (player, objects) = self.scene_objects();
        let line = self.visual_report(shell).line();
        crate::bug_report::scene::write(
            &line,
            player.as_ref().map(|(id, n, p)| (*id, n.as_str(), *p)),
            &objects,
        )
    }

    /// What `@report` copies: its line, then the objects nearest the player.
    #[must_use]
    pub fn nearby_report(&self, shell: &S) -> crate::bug_report::scene::Nearby {
        let (player, objects) = self.scene_objects();
        let line = self.visual_report(shell).line();
        crate::bug_report::scene::nearby(&line, player.map(|(id, _, p)| (id, p)), &objects)
    }

    /// Copy what `@report` copies, its line logged. The line, and the sentence saying it is on
    /// the clipboard; `None` when the clipboard took nothing. What the frame costs there is
    /// measured from now and added to it, answered in chat window `window`.
    pub(super) fn copy_report(
        &mut self,
        shell: &mut S,
        window: Option<u32>,
    ) -> (String, Option<String>) {
        let report = self.nearby_report(shell);
        let line = report.text.lines().next().unwrap_or_default().to_owned();
        tracing::info!("{line}");
        self.drop_frame_cost();
        let said = shell
            .copy_text(&report.text)
            .then(|| pyreal_client_model::cmd::report::copied(report.named, report.within));
        // A capture's frames are its own, and Low-Power Mode draws no world to time.
        if said.is_some() && self.perf_capture.is_none() && !self.low_power.showing() {
            self.frame_cost = Some((FrameCost::default(), report.text, window));
        }
        (line, said)
    }

    /// Stop measuring a report's frame cost; the report stays as it was copied.
    fn drop_frame_cost(&mut self) {
        if self.frame_cost.take().is_some() {
            self.present.time_frames(Timing::Played);
        }
    }

    /// At the start of a frame, while a report's frame cost is measured: the frame before is
    /// counted, and once there are enough the report is copied again with the cost after its
    /// first line.
    pub(super) fn frame_cost_use_time(&mut self, shell: &mut S) {
        let Some((cost, ..)) = self.frame_cost.as_mut() else {
            return;
        };
        let costs = self.present.frame_costs();
        let (Some(costs), true, false) = (costs, self.world.is_some(), self.low_power.showing())
        else {
            self.drop_frame_cost();
            return;
        };
        match cost.frame(&self.perf_steps, &costs) {
            Next::Frame => return,
            Next::Draw(how) => {
                self.present.time_frames(how);
                return;
            }
            Next::Done => self.present.time_frames(Timing::Played),
        }
        let Some((cost, report, window)) = self.frame_cost.take() else {
            return;
        };
        let Some(cost) = cost.found() else {
            tracing::info!("the report's frame cost: this device times no frames");
            return;
        };
        let line = cost.line();
        tracing::info!("{line}");
        let (first, rest) = report.split_once('\n').unwrap_or((&report, ""));
        let text = [first, &line, rest].join("\n");
        if !shell.copy_text(text.trim_end()) {
            return;
        }
        let parts: Vec<(&str, u32)> = cost
            .parts
            .iter()
            .map(|(name, ms)| (*name, cost.share(*ms)))
            .collect();
        let said = pyreal_client_model::cmd::report::frame_cost(
            cost.graphics,
            cost.processor,
            cost.scale,
            &parts,
        );
        if let Some(window) = window {
            self.objects.world.scroll.add_feedback_to_scroll(
                &said,
                pyreal_client_model::chat::text_type::DEFAULT,
                true,
                window,
                pyreal_client_contract::feedback::Feedback::LOCAL,
            );
        }
    }

    /// Copy what `@minreport` copies, its line alone, logged. The line, and the sentence saying it
    /// is on the clipboard; `None` when the clipboard took nothing.
    pub(super) fn copy_min_report(&mut self, shell: &mut S) -> (String, Option<String>) {
        self.drop_frame_cost();
        let line = self.visual_report(shell).min_line();
        tracing::info!("{line}");
        let said = shell
            .copy_text(&line)
            .then(|| pyreal_client_model::cmd::report::copied(0, 0));
        (line, said)
    }

    /// The player's id, name and place, and every object the world holds that stands in a cell
    /// or is held.
    fn scene_objects(
        &self,
    ) -> (
        Option<(
            pyreal_primitives::ObjectId,
            String,
            pyreal_primitives::Position,
        )>,
        Vec<crate::bug_report::scene::SceneObject>,
    ) {
        use crate::bug_report::scene::{SceneFlags, SceneObject};
        let world = &self.objects.world;
        let ws = self.world.as_ref();
        let name = |id: pyreal_primitives::ObjectId| {
            world
                .weenie(id)
                .map(|w| w.pwd.name.clone())
                .unwrap_or_default()
        };
        let player = ws.and_then(|w| {
            let id = w.player_object?;
            Some((id, name(id), w.character.as_ref()?.position()))
        });
        let objects = self
            .objects
            .presences()
            .filter_map(|(id, p)| {
                let held_by = ws
                    .and_then(|w| w.objects.get(&id))
                    .and_then(|o| o.sim.parent);
                if p.position.is_none() && held_by.is_none() {
                    return None;
                }
                let pwd = world.weenie(id).map(|w| &w.pwd);
                Some(SceneObject {
                    id,
                    name: name(id),
                    wcid: pwd.map_or(0, |d| d.wcid),
                    setup: p.setup_id,
                    position: p.position,
                    held_by,
                    in_view: world.tables.visible.contains(&id),
                    flags: SceneFlags {
                        bitfield: pwd.map_or(0, |d| d.bitfield),
                        physics_state: self.objects.physics_state(id).unwrap_or(0),
                        item_type: pwd.map_or(0, |d| d.obj_type),
                        radar_blip: pwd.and_then(|d| d.blip_color).unwrap_or(0),
                        radar: pwd.and_then(|d| d.radar_enum).unwrap_or(0),
                        header2: pwd.and_then(|d| d.header2).unwrap_or(0),
                    },
                    selectable: world.found_object_accepted(id),
                })
            })
            .collect();
        (player, objects)
    }

    /// What `@report` says about the frame last drawn: where the player stands, where the camera
    /// is and how the frame is drawn. See [`crate::report`].
    #[must_use]
    pub fn visual_report(&self, shell: &S) -> VisualReport {
        let ws = self.world.as_ref();
        let character = ws.and_then(|w| w.character.as_ref());
        let mut r = VisualReport {
            loc: character.map(crate::character::Character::position),
            ..VisualReport::default()
        };
        if let Some(ws) = ws {
            if let Some(block) = ws.viewer_block() {
                let p = ws.camera.position;
                // The cell the camera stands in: the chase camera's own where it has one, else
                // the outdoor cell under the camera.
                let cell = character
                    .and_then(|c| c.camera.viewer_cell)
                    .map(|c| c.0)
                    .unwrap_or_else(|| {
                        let (bx, by) = ((p.x / 192.0).floor(), (p.y / 192.0).floor());
                        // LINT-OK: a camera a block or two from the block the world is drawn
                        // around.
                        #[allow(clippy::cast_possible_truncation)]
                        let here =
                            crate::report::block_id((block.0 + bx as i32, block.1 + by as i32));
                        crate::report::outdoor_cell(here, p.x - bx * 192.0, p.y - by * 192.0)
                    });
                r.camera = Some(ReportCamera::from_render(&ws.camera, block, Some(cell)));
            }
            r.time = Some(ReportTime {
                fraction: ws.clock.present_time_of_day,
                name: ws.clock.time_of_day_name().unwrap_or_default().to_owned(),
                set_here: ws.clock.is_adjusted(),
                clock: self.timer.cur_time + ws.clock.time_zero_start_delta,
            });
            // The report names a day's own storm, so a picture of it replays.
            r.weather = if crate::weather::rain_storms(ws) {
                crate::weather::Weather::Storm.word().to_owned()
            } else {
                ws.weather.word().to_owned()
            };
        }
        r.weather_off = self
            .objects
            .world
            .player_system
            .options
            .get(pyreal_client_model::player::option::DISABLE_MOST_WEATHER_EFFECTS);
        r.mode = match character {
            None => "free",
            Some(c) if c.camera.orbit_active => "orbit",
            Some(c) if c.camera.set.in_map_mode => "map",
            Some(c) if crate::camera::CameraState::in_head(&c.camera.manager) => "first person",
            Some(_) => "chase",
        }
        .to_owned();
        let (width, height) = self.present.size();
        r.window = (width, height);
        let viewport = shell.game_viewport();
        r.viewport =
            Some(viewport.map_or((0, 0, width, height), |v| (v.x, v.y, v.width, v.height)));
        if let Some(scene) = self.present.scene(ws) {
            let prefs = scene.render_preferences();
            r.fov = prefs.field_of_view;
            r.aspect = prefs.aspect_ratio;
            r.draw_distance = prefs.landscape_draw_distance;
            r.vertical_fov = scene.view_params(width, height).fov_y_rad.to_degrees();
        }
        r.render = self.present.render_context(ws);
        // The eye, where it is drawn from somewhere other than the camera.
        if let (Some(eye), Some(ws)) = (r.render.drawn_eye, ws) {
            if eye != ws.camera.position {
                r.eye = Some(eye);
            }
        }
        r.build = format!("{} {}", self.interaction.client_build_id, self.build_commit);
        r
    }

    /// Carry out the `@report`, `@minreport` and `@perfcapture` commands typed this frame,
    /// answering each in the chat window it was typed in, and begin the captures
    /// `--perf-capture-at` asks for. Nothing is sent.
    pub(super) fn report_use_time(&mut self, shell: &mut S) {
        use pyreal_client_model::chat::text_type;
        use pyreal_client_model::cmd::report as words;
        let say = |app: &mut Self, text: &str, ty: u32, window: u32| {
            app.objects.world.scroll.add_feedback_to_scroll(
                text,
                ty,
                true,
                window,
                pyreal_client_contract::feedback::Feedback::LOCAL,
            );
        };
        for window in self.interaction.take_report_requests() {
            if self.world.is_none() {
                say(self, words::NO_WORLD, text_type::LOCAL_ERROR, window);
                continue;
            }
            let (line, said) = self.copy_report(shell, Some(window));
            say(self, &line, text_type::DEFAULT, window);
            if let Some(said) = said {
                say(self, &said, text_type::DEFAULT, window);
            }
        }
        for window in self.interaction.take_min_report_requests() {
            if self.world.is_none() {
                say(self, words::NO_WORLD, text_type::LOCAL_ERROR, window);
                continue;
            }
            let (line, said) = self.copy_min_report(shell);
            say(self, &line, text_type::DEFAULT, window);
            if let Some(said) = said {
                say(self, &said, text_type::DEFAULT, window);
            }
        }
        for (seconds, window) in self.interaction.take_perf_capture_requests() {
            if self.perf_capture.is_some() {
                say(
                    self,
                    words::ALREADY_RECORDING,
                    text_type::LOCAL_ERROR,
                    window,
                );
                continue;
            }
            self.drop_frame_cost();
            let report = self.visual_report(shell).line();
            self.perf_capture = Some(PerfCapture::new(seconds, window, report));
            say(
                self,
                &words::capture_started(seconds),
                text_type::DEFAULT,
                window,
            );
        }
        for (frame, frames, timing) in std::mem::take(&mut self.scripted_perf_captures) {
            if self.perf_capture.is_some() {
                tracing::warn!("--perf-capture-at {frame}: a capture is still recording");
                continue;
            }
            tracing::info!("frame {frame}: a performance capture of {frames} frames");
            self.drop_frame_cost();
            let report = self.visual_report(shell).line();
            let name = format!("perf-capture-frame{frame:06}.csv");
            let mut capture = PerfCapture::of_frames(frames, 0, report, name);
            capture.timing = timing;
            self.perf_capture = Some(capture);
            self.present.time_frames(timing);
        }
    }

    /// At the start of a frame, while a capture records: the frame before, `interval` seconds
    /// long, is recorded, and a capture that has recorded its seconds is saved beside the
    /// preferences file and says where.
    pub(super) fn perf_capture_use_time(&mut self, interval: Option<f32>) {
        let Some(capture) = self.perf_capture.as_mut() else {
            return;
        };
        let steps = self.perf_steps;
        let parts = self.perf_parts;
        let present = &self.present;
        let done = capture.frame(self.timer.elapsed_time(), |c| {
            if let Some(dt) = interval {
                c.record(dt, &steps, &parts, present.frame_costs().as_ref());
            }
        });
        if !done {
            return;
        }
        let Some(capture) = self.perf_capture.take() else {
            return;
        };
        self.present.time_frames(Timing::Played);
        let render = self.present.render_context(self.world.as_ref());
        let text = capture.file_text(&[
            ("gpu", render.adapter.clone()),
            ("driver", render.driver.clone()),
            ("present mode", render.present_mode.clone()),
        ]);
        let unix = self
            .clock
            .unix_time()
            .and_then(|d| i64::try_from(d.as_secs()).ok())
            .unwrap_or(0);
        let name = capture.name.clone().unwrap_or_else(|| {
            crate::perf_capture::file_name(unix, self.clock.utc_offset_secs(unix))
        });
        let folder = self
            .cfg
            .preferences_file
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        let path = folder.join(name);
        let written = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, text));
        let (answer, ty) = match written {
            Ok(()) => {
                let summary = capture.summary().sentence();
                tracing::info!("performance capture saved: {} ({summary})", path.display());
                let code = capture
                    .seconds_asked()
                    .filter(|_| !self.cfg.headless)
                    .and_then(|s| {
                        crate::perf_capture::sample_code(&path.with_extension("code.txt"), s)
                    });
                (
                    pyreal_client_model::cmd::report::capture_saved(
                        &path.display().to_string(),
                        &summary,
                        code,
                    ),
                    pyreal_client_model::chat::text_type::DEFAULT,
                )
            }
            Err(e) => (
                pyreal_client_model::cmd::report::capture_failed(&e.to_string()),
                pyreal_client_model::chat::text_type::LOCAL_ERROR,
            ),
        };
        self.objects.world.scroll.add_feedback_to_scroll(
            &answer,
            ty,
            true,
            capture.window,
            pyreal_client_contract::feedback::Feedback::LOCAL,
        );
    }
}
