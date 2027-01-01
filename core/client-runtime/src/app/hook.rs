//! The frame's extension step: installing a frame hook, running it, and the plugin audit answer.

use super::*;

/// Where a mark in the world stands: a place, or an object by the place it has there.
#[derive(Debug, Clone, Copy)]
pub struct PlaceMark<'a> {
    pub place: &'a pyreal_primitives::Position,
    /// The object it marks, whose drawn height it follows; none for the place alone.
    pub of: Option<pyreal_primitives::ObjectId>,
    /// Metres over the place.
    pub over: f32,
}

impl<'a> PlaceMark<'a> {
    /// A mark at `place` itself.
    #[must_use]
    pub fn at(place: &'a pyreal_primitives::Position) -> Self {
        Self::on(place, None)
    }

    /// A mark at `place` on object `of`, where it marks one.
    #[must_use]
    pub fn on(
        place: &'a pyreal_primitives::Position,
        of: Option<pyreal_primitives::ObjectId>,
    ) -> Self {
        Self {
            place,
            of,
            over: 0.0,
        }
    }
}

/// Seconds in whole milliseconds.
fn ms(secs: f64) -> u64 {
    u64::try_from(pyreal_primitives::num::to_i64_f64(secs.max(0.0) * 1000.0)).unwrap_or(0)
}

impl<S: Shell> App<S> {
    /// Call `told` with how many players a world says it has, each time it says so at login
    /// (`0xF7E1 Login_WorldInfo`). The runtime names nothing that listens.
    pub fn on_world_players(&mut self, told: Box<dyn FnMut(u32)>) {
        self.world_players = Some(told);
    }

    /// Install the frame's extension step (see [`crate::frame_hook`]), replacing any installed
    /// before; answers the one it replaced.
    pub fn install_frame_hook(
        &mut self,
        hook: Box<dyn crate::frame_hook::FrameHook>,
    ) -> Option<Box<dyn crate::frame_hook::FrameHook>> {
        self.hook_chat.clear();
        self.hook_outcomes.clear();
        self.frame_hook.replace(hook)
    }

    /// The installed frame hook.
    #[must_use]
    pub fn frame_hook(&self) -> Option<&dyn crate::frame_hook::FrameHook> {
        self.frame_hook.as_deref()
    }

    /// The installed frame hook, mutably.
    pub fn frame_hook_mut(&mut self) -> Option<&mut (dyn crate::frame_hook::FrameHook + 'static)> {
        self.frame_hook.as_deref_mut()
    }

    /// Keep lines for the frame hook, while there is one.
    pub(super) fn gather_hook_chat(
        &mut self,
        lines: Vec<pyreal_client_contract::chat::interface::ChatMessage>,
    ) {
        if self.frame_hook.is_some() {
            self.hook_chat.extend(lines);
        }
    }

    /// The places the game's map names, for the frame hook: the interface's, as it reads them
    /// for the world's era.
    pub fn set_hook_map_places(
        &mut self,
        places: Option<std::sync::Arc<[pyreal_client_contract::panels::map::MapPlace]>>,
    ) {
        self.hook_map_places = places;
    }

    /// What the window and its drawing show this frame, for the frame hook: the object under the
    /// pointer, the window, whether the player is typing or pointing at the interface, the radar's
    /// place, and the camera the world is drawn with (the same viewer, field of view and viewport a click picks
    /// with, so a place the camera projects lands where [`Self::screen_point`] says, but for how far the
    /// presentation draws that place and its own camera off theirs).
    pub(super) fn hook_screen_facts(&self, shell: &mut S) -> crate::frame_hook::ScreenFacts {
        let (width, height) = self.present.size();
        let over_interface = self.last_cursor.is_some_and(|(x, y)| {
            #[allow(clippy::cast_possible_truncation)] // window pixels
            let at = (x as i32, y as i32);
            !shell.pointer_over_game_view(at)
        });
        let pick = Some(self.interaction.pick.click_object().0).filter(|id| id.0 != 0);
        crate::frame_hook::ScreenFacts {
            pick,
            foreground: self.pump.state.is_active_app,
            minimized: self.pump.state.is_minimized,
            width,
            height,
            typing: shell.typing(),
            over_interface,
            camera: self.hook_camera(),
            radar: shell.radar_rect(),
        }
    }

    /// The camera the world is drawn with, in the frame of the player's landblock; none with no
    /// world drawn.
    fn hook_camera(&self) -> Option<crate::frame_hook::CameraFacts> {
        let world = self.world.as_ref()?;
        let character = world.character.as_ref()?;
        let scene = self.present.scene(Some(world))?;
        let pick = scene.as_pick_scene();
        let viewer = pick.viewer();
        let screen = self.present.size();
        let fov = pick.fov_y_rad(screen);
        let vp = self.interaction.device_viewport(screen);
        let view = scene.view_params(screen.0, screen.1);
        // The drawing's space is the viewer's block's; the player's block's is moved from it by
        // whole blocks.
        let player = character.position();
        let drawn = character.render_frame_of(player).origin;
        let o = pyreal_primitives::frame::V3::sub(viewer.origin, drawn);
        let origin = [
            o.x + player.frame.origin.x,
            o.y + player.frame.origin.y,
            o.z + player.frame.origin.z,
        ];
        let (xa, ya, za) = crate::pick_geometry::viewer_axes(&viewer);
        let a = |v: pyreal_primitives::Vec3| [v.x, v.y, v.z];
        Some(crate::frame_hook::CameraFacts::new(
            origin,
            (a(xa), a(ya), a(za)),
            fov,
            (view.znear, view.zfar),
            [vp.x, vp.y, vp.width, vp.height],
        ))
    }

    /// Run the installed frame hook, and apply what it asked for.
    pub(super) fn run_frame_hook(&mut self, screen: Option<&crate::frame_hook::ScreenFacts>) {
        let held = self.interaction.take_held_typed();
        let Some(mut hook) = self.frame_hook.take() else {
            self.interaction.set_hold_typed(false);
            self.interaction.release_typed(held);
            return;
        };
        let chat = std::mem::take(&mut self.hook_chat);
        let outcomes = std::mem::take(&mut self.hook_outcomes);
        let mut messages = std::mem::take(&mut self.hook_messages);
        if let Some(link) = self.link.as_mut() {
            messages.extend(
                link.net
                    .session
                    .take_sent()
                    .into_iter()
                    .map(crate::frame_hook::WireMessage::sent),
            );
        }
        let typed = self.interaction.take_extension_commands();
        let sent = self.interaction.take_player_sent();
        let locked = self.objects.take_hook_lock_answers();
        let effects = self.objects.take_hook_effects(
            self.world
                .as_ref()
                .map_or(pyreal_primitives::ContainerEra::Modern, |w| w.files_era()),
        );
        let account = self
            .link
            .as_ref()
            .map(|link| link.net.characters().account.clone())
            .filter(|a| !a.is_empty());
        let session = self.hook_session_facts();
        let player_moving = self.player_moving();
        let player_control = self.player_control();
        let server_control = self.server_control();
        // The light the world is drawn with, as the last frame left it.
        let light = self
            .present
            .scene(self.world.as_ref())
            .and_then(|s| s.world_light());
        let mut output = {
            let view = self.hud.view(&self.objects);
            let player = self
                .world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .map(crate::character::Character::position);
            let body = self
                .world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .map(crate::frame_hook::BodyMotion::of);
            // Lines of sight are swept through the body's own world.
            let sight = self
                .world
                .as_mut()
                .and_then(|w| w.character.as_mut())
                .map(|c| crate::sight::Sight::new(&mut c.world, c.handle));
            let places = crate::frame_hook::StreamPlaces {
                player,
                objects: &self.objects,
                autorun: self.char_input.auto_run,
                sight: sight.as_ref(),
            };
            let mut frame = crate::frame_hook::HookFrame::new(
                &view,
                &self.objects.world,
                self.interaction.command_table(),
                self.timer.cur_time,
                self.timer.elapsed(),
                &chat,
                &typed,
            )
            .with_sent(&sent)
            .with_held(&held)
            .with_outcomes(&outcomes)
            .with_locked(&locked)
            .with_effects(&effects)
            .with_messages(&messages)
            .with_session(self.host_state.world_name.as_deref(), account.as_deref())
            .with_pregame(&session)
            .with_places(&places)
            .with_travel(
                &self.travel_status,
                (!self.travel.store().world.is_empty()).then(|| self.travel.store()),
            )
            .with_control(
                // The player's own movement since the hook last ran, carried out or still to be
                // offered, under any interface: the player's movement comes before a hook's.
                self.player_moves != self.hook_player_moves || self.actions.player_movement(),
                // The server took control of the character's movement since the hook last ran.
                // (Being under its control is a latch the player's next movement lifts, set
                // with the character standing still after a teleport; the taking is the event.)
                self.movement.lists.control_losses != self.hook_control_losses,
            )
            .with_player_moving(player_moving)
            .with_player_control(player_control)
            .with_server_control(server_control)
            .with_world_places(self.travel.published_places())
            .with_map_places(self.hook_map_places.as_deref())
            .with_screen(screen)
            .with_attack_ready(self.interaction.ready_for_attack(&self.objects.world))
            .with_body(body)
            .with_light(light);
            hook.step(&mut frame);
            frame.into_output()
        };
        let requests = output.take_marked_requests();
        self.hook_control_losses = self.movement.lists.control_losses;
        self.hook_player_moves = self.player_moves;
        // The client keeps the frame's messages only while the hook reads them.
        if let Some(link) = self.link.as_mut() {
            link.net.session.keep_sent(hook.wants_messages());
        }
        self.apply_hook_nav(&output.nav);
        // The floor under the world's light, drawn from this frame on.
        if let Some(mut scene) = self.present.scene_mut(self.world.as_mut()) {
            scene.set_ambient_floor(output.light_floor);
        }
        // A plugin's sounds, through the client's own mixer; with no sound, nothing.
        if let Some(audio) = self.audio.as_mut() {
            for sound in &output.sounds {
                audio.play_plugin_sound(&sound.sample, sound.volume);
            }
        }
        // A plugin's camera controls, offered next frame as the keys' own presses.
        for &(key, down) in &output.camera {
            let id = key.action();
            self.actions.inject(if down {
                crate::actions::Action::begin(id)
            } else {
                crate::actions::Action::end(id)
            });
        }
        for r in output.travel {
            self.travel.request(r);
        }
        self.apply_hook_session(&output.session, output.logout_notice, session.phase);
        // A hidden line is taken out of the chat windows' queue: the last queued copy of it, since
        // this frame's lines are the queue's newest.
        for &i in &output.hidden {
            let line = &chat[i];
            if let Some(pos) = self.hud.pending_chat.iter().rposition(|(_, m)| m == line) {
                self.hud.pending_chat.remove(pos);
            }
        }
        self.hud
            .pending_chat
            .extend(output.printed.into_iter().map(|m| (None, m)));
        // A portal a plugin uses (a route's portal point) is watched for where it sends the
        // character, and learned as a journey's use is.
        if let Some(c) = self.world.as_ref().and_then(|w| w.character.as_ref()) {
            let senders = self.travel.senders_near(&c.position());
            for (r, _) in &requests {
                if let pyreal_client_contract::UiRequest::Use(id) = r {
                    let seen = super::nav_portal(&self.objects.world, c, *id, None, &senders);
                    if let Some(seen) = seen {
                        let name = self
                            .objects
                            .world
                            .player
                            .and_then(|p| self.objects.world.weenie(p))
                            .map(|w| w.pwd.name.clone())
                            .unwrap_or_default();
                        self.travel.portal_used(seen, &name, self.timer.local_time);
                    }
                }
            }
        }
        if !requests.is_empty() {
            self.interaction.queue_marked_on_behalf(requests);
        }
        self.interaction.set_hold_typed(output.hold_typed);
        let on = held.into_iter().enumerate();
        let on = on.filter(|(i, _)| !output.eaten.contains(i));
        self.interaction.release_typed(on.map(|(_, l)| l).collect());
        if let Some(verbs) = output.verbs {
            self.interaction.set_extension_verbs(verbs);
        }
        self.frame_hook = Some(hook);
    }

    /// Where a place in the world falls on the screen this frame, in back-buffer pixels: the
    /// inverse of the selection ray (the same viewer, field of view and game viewport), so a mark
    /// drawn there sits on what a click there would pick. `None` behind the camera, outside the
    /// game view, or with no world drawn.
    #[must_use]
    pub fn screen_point(&self, at: &PlaceMark<'_>) -> Option<(f32, f32)> {
        self.screen_point_depth(at, 0.0).map(|(x, y, _)| (x, y))
    }

    /// Where a place in the world falls in the world's own drawing space this frame (Z up), for a
    /// mark drawn in the world: up with the ground or the object it is on, as those are drawn.
    /// `None` with no world drawn.
    #[must_use]
    pub fn render_point(&self, at: &PlaceMark<'_>) -> Option<[f32; 3]> {
        let world = self.world.as_ref()?;
        let p = world.character.as_ref()?.render_frame_of(*at.place).origin;
        let lift = self.present.drawn_lift(world, at.place, at.of);
        Some([p.x, p.y, p.z + lift + at.over])
    }

    /// [`Self::screen_point`] with the place's depth as the world's drawing stores it (0 at the
    /// near plane, 1 at the far one), so something drawn there can be tested against the world.
    /// The depth is taken `toward` metres nearer the camera, so that a label is not hidden by
    /// the very thing it names.
    #[must_use]
    pub fn screen_point_depth(&self, at: &PlaceMark<'_>, toward: f32) -> Option<(f32, f32, f32)> {
        let world = self.world.as_ref()?;
        let [x, y, z] = self.render_point(at)?;
        let at = pyreal_primitives::Vec3::new(x, y, z - self.present.eye_lift());
        let scene = self.present.scene(Some(world))?;
        let pick = scene.as_pick_scene();
        let viewer = pick.viewer();
        let screen = self.present.size();
        let fov = pick.fov_y_rad(screen);
        let vp = self.interaction.device_viewport(screen);
        let (xa, ya, za) = crate::pick_geometry::viewer_axes(&viewer);
        let d = pyreal_primitives::frame::V3::sub(at, viewer.origin);
        let (x, y, z) = (d.dot(xa), d.dot(ya), d.dot(za));
        if y < 0.5 {
            return None;
        }
        #[allow(clippy::cast_precision_loss)] // viewport extents are small integers
        let (half_w, half_h) = (
            (vp.width as f32 - 1.0) * 0.5,
            (vp.height as f32 - 1.0) * 0.5,
        );
        let vdst = half_h / pyreal_primitives::num::math::tanf(fov * 0.5);
        let (px, py) = (x * vdst / y + half_w, -z * vdst / y + half_h);
        // The perspective projection's depth: `q (1 - near / y)`, `q = far / (far - near)`.
        let view = scene.view_params(screen.0, screen.1);
        let q = view.zfar / (view.zfar - view.znear);
        let depth = (q * (1.0 - view.znear / (y - toward).max(view.znear))).clamp(0.0, 1.0);
        #[allow(clippy::cast_precision_loss)]
        let inside = (0.0..vp.width as f32).contains(&px) && (0.0..vp.height as f32).contains(&py);
        #[allow(clippy::cast_precision_loss)]
        inside.then_some((vp.x as f32 + px, vp.y as f32 + py, depth))
    }

    /// The session's phase and the account's characters, for the frame hook.
    pub(super) fn hook_session_facts(&self) -> crate::frame_hook::SessionFacts {
        let Some(link) = self.link.as_ref() else {
            return crate::frame_hook::SessionFacts::default();
        };
        // The character list waits for the data update to end, as the screens' does.
        let phase = match crate::frame_hook::SessionPhase::of(link.net.session_state()) {
            crate::frame_hook::SessionPhase::CharacterSelect if !self.host_state.patch_finished => {
                crate::frame_hook::SessionPhase::Connecting
            }
            phase => phase,
        };
        crate::frame_hook::SessionFacts {
            phase,
            characters: link
                .net
                .characters()
                .characters
                .iter()
                .map(|c| (c.gid, c.name.clone()))
                .collect(),
            portal_space: self.teleport.teleport_in_progress(),
            arriving: self.teleport.arrival_pending(),
            // The interface says when its character creation screens are up
            // (`UiRequest::CharacterCreation`).
            creating_character: self.duties.creating_character,
            link_quiet_ms: link
                .net
                .server_quiet(pyreal_primitives::LocalTime(self.timer.local_time))
                .map(ms),
        }
    }

    /// The frame hook's movements, applied to the player's character as a player's turning and
    /// run lock are: a turn goes through the turn-to-heading movement and is reported to the
    /// server as the camera's turn is; the run lock is turned over by its own action when, at the
    /// movement stage, it is not already in the state asked.
    fn apply_hook_nav(&mut self, requests: &[crate::frame_hook::NavRequest]) {
        use crate::frame_hook::NavRequest;
        for r in requests {
            match *r {
                NavRequest::Face(heading) => {
                    let turned = self
                        .present
                        .scene_mut(self.world.as_mut())
                        .filter(|_| self.pending_scene.is_none())
                        .and_then(|mut world| {
                            let c = world.world_mut().character.as_mut()?;
                            c.turn_to_heading(heading.rem_euclid(360.0));
                            Some(())
                        })
                        .is_some();
                    if turned {
                        if let Some(motion) = self.player_motion() {
                            if let Some(link) = self.link.as_mut() {
                                self.position.send_movement_event(
                                    self.timer.cur_time,
                                    &motion,
                                    &mut link.net.session,
                                );
                            }
                        }
                    }
                }
                NavRequest::Heading(heading) => self.steer_heading(heading.rem_euclid(360.0)),
                // The client's own steering: the game's run lock, whatever the interface makes
                // of the player's keys, as a wanted state the movement stage settles.
                NavRequest::Autorun(on) => self.actions.steer_run_lock(on),
                NavRequest::Sit(down) => {
                    use pyreal_client_contract::actions::movement as m;
                    let stance = if down { m::SIT } else { m::READY };
                    self.actions.steer(crate::actions::Action::begin(stance));
                }
                NavRequest::Hold(key, down) => {
                    // The client's own steering too: the control's press or release reaches the
                    // movement step as the game's own movement, the jump's charge and leap
                    // included.
                    let id = key.action();
                    self.actions.steer(if down {
                        crate::actions::Action::begin(id)
                    } else {
                        crate::actions::Action::end(id)
                    });
                }
                NavRequest::CancelJump => {
                    let now = pyreal_primitives::LocalTime(self.timer.cur_time);
                    if self.objects.world.combat.jump_power_level(now) > 0.0
                        || self.objects.world.combat.jump_pending
                    {
                        crate::jump::finish(
                            &mut self.objects.world.combat,
                            self.world.as_ref().and_then(|w| w.character.as_ref()),
                        );
                    }
                }
            }
        }
    }

    /// Whether the player is moving the character: they hold a movement key that moved it, or the
    /// run lock is on and was last turned by them.
    pub(super) fn player_moving(&mut self) -> bool {
        self.player_run_lock &= self.char_input.auto_run;
        self.player_run_lock || !self.player_held.is_empty()
    }

    /// What the player did to the character's movement or the camera since the hook last ran, or
    /// holds now: the character's movement before the camera, as only that holds automation. See
    /// [`Self::note_player_control`] for where it is noted.
    fn player_control(&mut self) -> Option<crate::frame_hook::PlayerControl> {
        use crate::frame_hook::{CameraMove, PlayerControl};
        let looking = self.looking();
        let took = self.player_took.take();
        took.filter(|c| !c.is_camera())
            .or_else(|| self.player_held.first().copied().map(PlayerControl::Held))
            .or_else(|| self.player_run_lock.then_some(PlayerControl::RunLock))
            .or(took)
            .or_else(|| looking.then_some(PlayerControl::Camera(CameraMove::Turned)))
    }

    /// Whether the server is walking the character to something the client asked to use, pick
    /// up, use an item on or give to (the player's request or automation's): the walk a hook's
    /// keys would cancel, so the use never happens.
    ///
    /// The server's other control is not this: its chase of a monster Auto-Combat swung at out of
    /// reach, its turn toward the target before an arrow or a spell, and a stance change's
    /// motions. A hook that waited through those took one step at a time and stood behind walls
    /// while the server chased in a straight line, so it takes the controls back from them as
    /// RynthAi does in retail.
    fn server_control(&self) -> bool {
        self.approached_by_server().is_some()
    }

    /// The things [`Self::server_control`]'s walk goes to: the one sought, and what holds it. None
    /// once the server has answered: a walk it gave up on would press against a wall for good.
    pub(super) fn approached_by_server(&self) -> Option<[pyreal_primitives::ObjectId; 2]> {
        use pyreal_animation::{motion::moveto, table::MovementType};
        let d = self.world.as_ref()?.character.as_ref()?.driver();
        let m = &d.movement;
        if !m.is_moving_to() || !self.objects.world.answer_awaited() {
            return None;
        }
        // To a portal used, the server walks the player to its place and names no object.
        if m.moveto.movement_type == MovementType::MoveToPosition {
            let to = &m.moveto.sought_position;
            return self.interaction.approached.iter().rev().find_map(|id| {
                let at = self.objects.presence(*id)?.position.as_ref()?;
                (moveto::distance(at, to) < 1.0).then_some([*id; 2])
            });
        }
        let ids = [m.moveto.sought_object_id, m.moveto.top_level_object_id];
        self.interaction.asked_to_approach(ids).then_some(ids)
    }

    /// The server's walk to something used, as a journey sees it: its own uses are left out.
    pub(super) fn approach_for_travel(&self) -> crate::travel::Approach {
        use crate::travel::Approach;
        let own = self.travel.used;
        if let Some(ids) = self.approached_by_server() {
            return if ids.iter().any(|id| own == Some(*id)) {
                Approach::None
            } else {
                Approach::Walking
            };
        }
        // An item used on the character itself is walked to by nobody.
        let last = self.interaction.approached.last().copied();
        if last.is_none() || last == own || last == self.objects.world.player {
            return Approach::None;
        }
        let sent = self.interaction.approach_requests_sent;
        if self.movement.approach_just_asked(sent, self.timer.cur_time) {
            Approach::Asked
        } else if self.objects.world.use_awaited() {
            Approach::Unanswered
        } else {
            Approach::None
        }
    }

    /// Whether a camera key that turns or tilts the view is held.
    pub(super) fn looking(&self) -> bool {
        let look = &self.input;
        look.look_left || look.look_right || look.look_up || look.look_down
    }

    /// The player moved the character or the camera: the one place the player's own movement is
    /// noted for the frame hook, always where the movement or the camera change happened, never
    /// where a key was only pressed.
    pub(crate) fn note_player_control(&mut self, control: crate::frame_hook::PlayerControl) {
        use crate::frame_hook::{CameraMove, PlayerControl};
        // A journey or a plugin gives way to the movement keys and buttons, not to the mouse
        // turning the player.
        if matches!(
            control,
            PlayerControl::Moved(..) | PlayerControl::Held(_) | PlayerControl::RunLock
        ) {
            self.player_moves += 1;
        }
        if control == PlayerControl::Camera(CameraMove::Turned) {
            self.player_looked = true;
        }
        match self.player_took {
            Some(was) if !was.is_camera() || control.is_camera() => {}
            _ => self.player_took = Some(control),
        }
    }

    /// A heading the client's own steering sets at once, a journey's or a plugin's. The server
    /// is told of it as it is told of the mouse's turning: with a movement event, at most every
    /// half second.
    pub(crate) fn steer_heading(&mut self, heading: f32) {
        let Some(c) = self
            .world
            .as_mut()
            .and_then(|w| w.character.as_mut())
            .filter(|_| self.pending_scene.is_none())
        else {
            return;
        };
        c.face_heading(heading);
        let now = self.timer.cur_time;
        self.steered_heading_at = now;
        if (now - self.steered_heading_sent).abs() < crate::camera::ROTATE_SERVER_MESSAGE_INTERVAL {
            return;
        }
        if let Some(motion) = self.player_motion() {
            if let Some(link) = self.link.as_mut() {
                self.position
                    .send_movement_event(now, &motion, &mut link.net.session);
                self.steered_heading_sent = now;
            }
        }
    }

    /// The frame hook's pre-game operations: entering the world as a character, logging off, and
    /// quitting (after the log-off, when a character is in the world). `notice` is what the
    /// character screen shows after a log-off.
    pub(super) fn apply_hook_session(
        &mut self,
        requests: &[crate::frame_hook::SessionRequest],
        notice: Option<pyreal_client_contract::pregame::PluginNotice>,
        phase: crate::frame_hook::SessionPhase,
    ) {
        use crate::frame_hook::{SessionPhase, SessionRequest};
        if self.hook_quit_pending && phase != SessionPhase::InWorld {
            self.hook_quit_pending = false;
            self.done();
        }
        for r in requests {
            match *r {
                SessionRequest::LogOn(gid) => {
                    if phase == SessionPhase::CharacterSelect {
                        self.run_character_actions(vec![
                            pyreal_client_contract::pregame::CharacterAction::LogOn(gid),
                        ]);
                    }
                }
                SessionRequest::LogOff => {
                    if phase == SessionPhase::InWorld {
                        self.host_state.plugin_notice.clone_from(&notice);
                        self.log_off_character();
                    }
                }
                SessionRequest::Quit => {
                    if phase == SessionPhase::InWorld {
                        self.log_off_character();
                        self.hook_quit_pending = true;
                    } else {
                        self.done();
                    }
                }
            }
        }
    }

    /// Answer `Admin_QueryPluginList` (`0x02AE`) and `Admin_QueryPlugin` (`0x02B1`): the installed
    /// frame hook's answer, or, without one, retail's answer when no third-party interface runs.
    pub(super) fn answer_plugin_audit(
        &mut self,
        event: &pyreal_client_net::client_session::SessionEvent,
    ) {
        let Some(reply) = crate::frame_hook::audit_reply(event, self.frame_hook.as_deref()) else {
            return;
        };
        let sent = self.link.as_mut().map(|l| match &reply {
            crate::frame_hook::AuditReply::List(m) => l.net.session.send_action(m),
            crate::frame_hook::AuditReply::One(m) => l.net.session.send_action(m),
        });
        if let Some(Err(e)) = sent {
            tracing::warn!("the plugin audit answer could not be sent: {e}");
        }
    }
}
