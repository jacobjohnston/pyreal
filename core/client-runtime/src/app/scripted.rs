//! Scripted settings, screenshots, and render feedback.

use super::*;

impl<S: Shell> App<S> {
    /// The trap zones Show Terrain Passability colours round the character: the ones the travel's
    /// routes go round.
    pub(crate) fn land_traps(
        &self,
    ) -> [Option<pyreal_client_contract::overlay::LandTrap>;
           pyreal_client_contract::overlay::LAND_TRAPS] {
        let at = self
            .world
            .as_ref()
            .and_then(|w| w.character.as_ref())
            .filter(|_| self.playable_at.is_some())
            .map(crate::character::Character::position);
        land_traps(
            pyreal_navigation::dungeon::known_hazards::HazardWorld::of(
                self.hud.era.era,
                self.interaction.wire_1999,
            ),
            at.as_ref(),
        )
    }

    /// The lava and acid floors Show Terrain Passability colours round the character, nearest
    /// first: the cells the server's list covers whole, which the walks treat as hazard floors.
    pub(crate) fn land_floors(
        &mut self,
    ) -> [Option<pyreal_client_contract::overlay::LandFloor>;
           pyreal_client_contract::overlay::LAND_FLOORS] {
        let mut out = [None; pyreal_client_contract::overlay::LAND_FLOORS];
        let world = pyreal_navigation::dungeon::known_hazards::HazardWorld::of(
            self.hud.era.era,
            self.interaction.wire_1999,
        );
        let Some(c) = self
            .world
            .as_ref()
            .and_then(|w| w.character.as_ref())
            .filter(|_| self.playable_at.is_some())
        else {
            return out;
        };
        let here = c.position();
        let block = u16::try_from(here.cell.0 >> 16).unwrap_or(0);
        if self
            .land_floors
            .as_ref()
            .is_none_or(|(b, w, _)| *b != block || *w != world)
        {
            let land = c.land();
            self.land_floors =
                pyreal_navigation::dungeon::known_hazards::floor_boxes(world, &[], block, |cell| {
                    pyreal_physics::source::LandSource::env_cell(&**land, cell)
                })
                .map(|boxes| {
                    let at = |cell, v| {
                        pyreal_primitives::Position::new(
                            pyreal_primitives::CellId(cell),
                            pyreal_primitives::Frame::new(v, pyreal_primitives::Quat::IDENTITY),
                        )
                    };
                    let floors = boxes
                        .into_iter()
                        .map(|b| pyreal_client_contract::overlay::LandFloor {
                            from: at(b.cell, b.low),
                            to: at(b.cell, b.high),
                        })
                        .collect();
                    (block, world, floors)
                });
        }
        let Some((_, _, floors)) = self.land_floors.as_ref() else {
            return out;
        };
        let far = |f: &pyreal_client_contract::overlay::LandFloor| {
            let (a, b, h) = (f.from.frame.origin, f.to.frame.origin, here.frame.origin);
            let (dx, dy) = ((a.x + b.x) * 0.5 - h.x, (a.y + b.y) * 0.5 - h.y);
            let dz = (a.z + b.z) * 0.5 - h.z;
            dx * dx + dy * dy + dz * dz
        };
        let mut near: Vec<_> = floors.iter().collect();
        near.sort_by(|a, b| far(a).total_cmp(&far(b)));
        for (slot, f) in out.iter_mut().zip(near) {
            *slot = Some(*f);
        }
        out
    }

    /// The world's identity for the travel's store: its name and the server's address, since two
    /// servers may share a name and hold different portals, and the account, as each account
    /// learns its own.
    fn travel_world(&self) -> Option<String> {
        self.host_state.world_name.as_ref().map(|n| {
            // `-h` may carry the port itself.
            let world = if self.cfg.host.contains(':') {
                format!("{n}@{}", self.cfg.host)
            } else {
                format!("{n}@{}:{}", self.cfg.host, self.cfg.port)
            };
            crate::travel::account_world(&world, &self.cfg.account)
        })
    }

    /// Watch a portal a plugin used for where it sends the character, the body at `at`.
    fn watch_outside_portal_use(&mut self, at: Option<&pyreal_primitives::Position>) {
        let idle = self.teleport.anim.state == crate::teleport::TeleportAnimState::Off;
        self.travel
            .watch_outside_use(at, idle, self.timer.local_time);
    }

    /// Teach the travel the recalls the player sets off by hand, the ties it casts, the lifestones
    /// and portals it uses and the positions the server keeps for it, the body at `at`.
    fn learn_player_recalls(&mut self, at: Option<&pyreal_primitives::Position>) {
        use pyreal_client_model::Request as R;
        let sent = std::mem::take(&mut self.interaction.sent_for_travel);
        let world = &self.objects.world;
        let name = world
            .player
            .and_then(|p| world.weenie(p))
            .map(|w| w.pwd.name.clone())
            .unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let wall = self.timer.local_time;
        let table = world
            .magic
            .spell_table
            .as_deref()
            .or(self.nav_spells.as_deref());
        let recall_spell = |spell: u32| {
            table
                .and_then(|t| t.spells.get(&spell))
                .is_some_and(|b| super::NAV_RECALL_KINDS.contains(&b.meta_spell_type))
        };
        let objects = &self.objects;
        let place = |id: pyreal_primitives::ObjectId| objects.presence(id).and_then(|p| p.position);
        // An item used from the pack, not one standing in the world, that casts a spell.
        let item_spell = |id: pyreal_primitives::ObjectId| {
            world
                .weenie(id)
                .and_then(|w| w.pwd.spell_id.map(u32::from))
                .filter(|_| place(id).is_none())
        };
        let gem = |id: pyreal_primitives::ObjectId| {
            world
                .weenie(id)
                .filter(|_| world.server_feed.dreamweave && place(id).is_none())
                .and_then(|w| pyreal_navigation::hubs::gem(&w.pwd.name))
        };
        let lifestone = |id: pyreal_primitives::ObjectId| {
            world
                .weenie(id)
                .is_some_and(|w| w.pwd.obj_type & pyreal_rules::weenie::item_type::LIFESTONE != 0)
        };
        let character = self.world.as_ref().and_then(|w| w.character.as_ref());
        if character.is_some_and(crate::character::Character::is_dead) {
            // The next teleport is to where the dead wake.
            self.travel.sent_elsewhere(wall);
        }
        let portal = |id| character.and_then(|c| super::nav_portal(world, c, id, None, &[]));
        // A person the player talks to who sends them on, too.
        let senders = character.map_or_else(Vec::new, |c| self.travel.senders_near(&c.position()));
        let used = |id| character.and_then(|c| super::nav_portal(world, c, id, None, &senders));
        for r in &sent {
            if let R::CastTargetedSpell(m) = r {
                let target = if lifestone(m.target) {
                    place(m.target).map(crate::travel::TieTarget::Lifestone)
                } else {
                    portal(m.target).map(|s| crate::travel::TieTarget::Portal(s.sighting))
                };
                if let Some(target) = target {
                    self.travel.spell_cast_at(m.spell_id, &target, wall);
                }
                continue;
            }
            if let Some(recall) = crate::travel::recall_set_off(r, &recall_spell, &item_spell, &gem)
            {
                self.travel.recall_used(recall, wall);
                continue;
            }
            if matches!(
                r,
                R::TeleToHouse(_)
                    | R::TeleToMansion(_)
                    | R::TeleToPkArena(_)
                    | R::TeleToPklArena(_)
                    | R::AllegianceRecallHometown(_)
            ) {
                self.travel.sent_elsewhere(wall);
                continue;
            }
            let R::UseEvent(u) = r else { continue };
            if lifestone(u.object) {
                if let Some(stone) = place(u.object) {
                    self.travel.lifestone_used(stone, wall);
                }
            } else if let Some(seen) = used(u.object) {
                // A portal the player uses: Portal Recall goes where it sends.
                self.travel.portal_used(seen, &name, wall);
            }
        }
        if let Some(q) = world.player_qualities() {
            let kept: Vec<(u32, pyreal_primitives::Position)> = q
                .positions
                .iter()
                .flatten()
                .map(|(k, p)| (*k, pyreal_primitives::Position::from(*p)))
                .collect();
            if !kept.is_empty() {
                self.travel.recall_positions(&name, &kept);
            }
        }
        if let Some(at) = at {
            let portal_space = self.teleport.anim.state != crate::teleport::TeleportAnimState::Off;
            if let Some(stood) = self.travel.left_unexplained(at, portal_space, wall) {
                let away = |p: &crate::travel::PortalSeen| {
                    pyreal_navigation::global_distance(&p.sighting.position, &stood)
                };
                let nearest = super::nav_portals(world, character, None, &[])
                    .into_iter()
                    .filter(|p| away(p) <= crate::travel::WALKED_INTO)
                    .min_by(|a, b| away(a).total_cmp(&away(b)));
                if let Some(seen) = nearest {
                    self.travel.walked_into(seen);
                }
            }
            self.travel.walked_landing(at, portal_space, &name);
            self.travel.recall_landing(at, portal_space, wall, &name);
        }
        self.travel.note_spell_places(&name);
    }

    /// What the server said this frame (`events`, and the chat `lines` they made): a tie or a
    /// lifestone that took teaches the travel the recall it sets.
    pub(super) fn travel_recall_answers(
        &mut self,
        events: &[pyreal_client_net::client_session::SessionEvent],
        lines: &[pyreal_client_contract::chat::interface::ChatMessage],
    ) {
        let world = &self.objects.world;
        let name = world
            .player
            .and_then(|p| world.weenie(p))
            .map(|w| w.pwd.name.clone())
            .unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let wall = self.timer.local_time;
        let codes: Vec<u32> = crate::frame_hook::outcomes_of(events)
            .into_iter()
            .filter_map(|o| match o {
                crate::frame_hook::Outcome::WeenieError { code } => Some(code),
                _ => None,
            })
            .collect();
        self.travel.server_errors(&codes, wall, &name);
        let lines: Vec<(u8, &str)> = lines.iter().map(|l| (l.ty, l.body.as_str())).collect();
        let body = self
            .world
            .as_ref()
            .and_then(|w| w.character.as_ref())
            .map(crate::character::Character::position);
        self.travel.server_lines(&lines, body.as_ref(), wall, &name);
    }

    /// The travel's frame, with `--nav-proof`'s before it: read where the player is and what
    /// stands in the world, carry the journey on, and do what it asks as a player's keys and
    /// requests. Its keys are this frame's, offered after the frame hook has run, so a hook never
    /// takes them for the player's.
    pub(super) fn travel_use_time(&mut self) {
        if self.nav_proof.is_none() {
            if let Some(spec) = self.cfg.nav_proof {
                if self.cfg.enter_world {
                    self.nav_proof = Some(crate::nav_proof::NavProof::new(
                        spec,
                        self.cfg.nav_prep.clone(),
                    ));
                }
            }
        }
        let places = self.published_places.lock().ok().and_then(|mut p| p.take());
        if let Some(text) = places {
            if let Err(e) = self.travel.set_published_places(&text) {
                tracing::warn!("the server's places: {e}");
            }
            self.host_state.map_places = Some(text.into());
        }
        let published = self
            .published_portals
            .lock()
            .ok()
            .and_then(|mut p| p.take());
        if let Some(text) = published {
            if let Err(e) = self.travel.set_published(&text) {
                tracing::warn!("--nav-published: {e}");
            }
        }
        // The portal list of the world's kind of server.
        self.travel
            .note_server(Some(pyreal_navigation::PortalWorld::of(
                self.hud.era.era,
                self.interaction.wire_1999,
            )));
        // Nothing asks for a journey or a plan: the travel keeps its world's knowledge loaded
        // (plugins read it), and the frame gathers nothing for it and builds no planner.
        if self.nav_proof.is_none() && self.cfg.nav_prep.is_empty() && !self.travel.wanted() {
            if let Some(world) = self.travel_world() {
                self.travel.note_world(&world);
            }
            // Once the travel has planned at all, a dungeon the character enters has its region
            // built off the frame, ahead of any need for it.
            let at = self
                .world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .filter(|_| self.playable_at.is_some())
                .map(crate::character::Character::position);
            self.travel.idle(at.as_ref());
            self.learn_player_recalls(at.as_ref());
            self.watch_outside_portal_use(at.as_ref());
            self.travel_player_moves = self.player_moves;
            self.travel_status = crate::travel::TravelStatus {
                events: self.travel.take_events(),
                trip: None,
            };
            return;
        }
        let playable = self.playable_at.is_some();
        let character = self.world.as_ref().and_then(|w| w.character.as_ref());
        let at = character
            .filter(|_| playable)
            .map(crate::character::Character::position);
        let land = character.map(|c| std::sync::Arc::clone(c.land()));
        let obstacles = character.map(|c| {
            let mut list = nav_obstacles(&self.objects.world, c);
            // The traps the server places and never shows: routes go round them.
            list.extend(nav_traps(
                pyreal_navigation::dungeon::known_hazards::HazardWorld::of(
                    self.hud.era.era,
                    self.interaction.wire_1999,
                ),
                at.as_ref(),
            ));
            list
        });
        // The doors opened by talking to someone, and who.
        let openers = character.map(|c| nav_door_openers(&self.objects.world, c));
        // The cells a house's barrier would stop the character at: routes go round them.
        let fences = character.map(|c| c.world.fenced_cells(c.handle));
        // The listed lava and acid pools where the character is: walls for a trip off traps.
        let pools = at.as_ref().map(|p| {
            pyreal_navigation::dungeon::known_hazards::floor_cells(
                pyreal_navigation::dungeon::known_hazards::HazardWorld::of(
                    self.hud.era.era,
                    self.interaction.wire_1999,
                ),
                &[],
                u16::try_from(p.cell.0 >> 16).unwrap_or(0),
            )
            .into_iter()
            .collect::<Vec<u32>>()
        });
        let senders = at
            .as_ref()
            .map_or_else(Vec::new, |p| self.travel.senders_near(p));
        let portals = nav_portals(
            &self.objects.world,
            character,
            self.travel.portal_class_on_the_way(),
            &senders,
        );
        let idle = self.teleport.anim.state == crate::teleport::TeleportAnimState::Off;
        let world = self.travel_world();
        if self.nav_spells.is_none() && at.is_some() {
            self.nav_spells = self
                .store
                .read(crate::hud::SPELL_TABLE)
                .ok()
                .and_then(|b| {
                    <pyreal_assets::tables::SpellTable as pyreal_assets::Decode>::decode_payload(
                        crate::hud::SPELL_TABLE,
                        &b,
                    )
                    .ok()
                })
                .map(std::sync::Arc::new);
        }
        if self.nav_academies.is_none() && at.is_some() {
            self.nav_academies = Some(academy_blocks(&self.store));
        }
        let hand_backs = nav_hand_backs(
            &self.objects.world,
            character,
            self.nav_academies.as_deref().unwrap_or(&[]),
        );
        let mut chat = Vec::new();
        // Without `--nav-proof`, `--nav-prep`'s lines are typed once, five seconds into the world.
        if self.nav_proof.is_none()
            && !self.cfg.nav_prep.is_empty()
            && self
                .playable_at
                .is_some_and(|t| self.timer.local_time - t > 5.0)
        {
            chat.append(&mut self.cfg.nav_prep);
        }
        if let Some(proof) = self.nav_proof.as_mut().filter(|p| !p.done()) {
            let commands = proof.use_time(
                &crate::nav_proof::ProofInput {
                    wall: self.timer.local_time,
                    at,
                    idle,
                    land: land.as_ref(),
                    store: &self.store,
                    world: world.as_deref(),
                    events: &self.travel_status.events,
                },
                &mut self.travel,
            );
            for c in commands {
                match c {
                    crate::nav_proof::ProofCommand::Chat(text) => chat.push(text),
                    crate::nav_proof::ProofCommand::Finish => {
                        // End the `--linger` stay now: the deadline check logs off on this frame.
                        self.cfg.linger = f64::MIN_POSITIVE;
                    }
                }
            }
        }
        if let Some(list) = obstacles {
            self.travel.set_obstacles(list, at.as_ref());
        }
        if let Some(openers) = openers {
            self.travel.set_door_openers(openers);
        }
        if let Some(cells) = fences {
            self.travel.set_fences(cells);
        }
        if let Some(cells) = pools {
            self.travel.set_pools(cells);
        }
        // A door the server answered as locked is planned round; one only slow to open is not.
        for door in self.objects.take_lock_answers() {
            self.travel.door_answered_locked(door);
        }
        for door in self.objects.take_unlock_answers() {
            self.travel.door_unlocked(door);
        }
        let objects = &self.objects;
        let object =
            |id: pyreal_primitives::ObjectId| objects.presence(id).and_then(|p| p.position);
        let use_of = |id: pyreal_primitives::ObjectId| {
            let p = objects.presence(id)?;
            Some(crate::travel::ObjectUse {
                use_radius: objects.world.weenie(id).and_then(|w| w.pwd.use_radius),
                setup: p.setup_id.map(|d| d.0),
                scale: p.scale,
            })
        };
        let holds = |name: &str| nav_held(&objects.world, name);
        let answer = self.interaction.take_travel_answer();
        let commands = self.travel.use_time(&crate::travel::TravelInput {
            now: self.timer.cur_time,
            wall: self.timer.local_time,
            at,
            idle,
            land: land.as_ref(),
            store: &self.store,
            character: pyreal_navigation::CharacterState {
                jump_speed: super::nav_jump_speed(
                    self.hud.player_desc(&self.objects.world),
                    self.hud.skill_table.as_ref(),
                    self.hud.quality_filter.as_ref(),
                    &self.objects.world.world_rules,
                ),
                ..nav_character(
                    &self.objects.world,
                    self.nav_spells.as_deref(),
                    self.hud.era.features(),
                    self.timer.cur_time,
                )
            },
            stance: nav_stance(&self.objects.world),
            portals,
            world,
            // The player's own movement since the travel last ran, or about to be carried out this
            // frame: a key, or what an interface's stick or mouse buttons asked for.
            player_input: self.player_moves != self.travel_player_moves
                || self.actions.player_movement()
                || self.orbit_pending.iter().any(crate::actions::is_movement),
            approach: self.approach_for_travel(),
            fizzled: std::mem::take(&mut self.travel_fizzles) > 0,
            too_recent: std::mem::take(&mut self.travel_too_recent),
            object: &object,
            use_of: &use_of,
            hand_backs,
            holds: &holds,
            answer,
            dead: self
                .world
                .as_ref()
                .and_then(|w| w.character.as_ref())
                .is_some_and(crate::character::Character::is_dead),
        });
        self.learn_player_recalls(at.as_ref());
        self.watch_outside_portal_use(at.as_ref());
        self.travel_player_moves = self.player_moves;
        self.travel_status = crate::travel::TravelStatus {
            events: self.travel.take_events(),
            trip: self.travel.view(),
        };
        for text in chat {
            tracing::info!("--nav-prep: {text:?}");
            self.submit_requests(vec![pyreal_client_contract::UiRequest::ChatLine {
                text,
                window: 0,
            }]);
        }
        for c in commands {
            use crate::travel::TravelCommand;
            use pyreal_client_contract::actions::movement::{MOVE_FORWARD, TURN_LEFT, TURN_RIGHT};
            use pyreal_client_contract::UiRequest;
            match c {
                TravelCommand::Forward(on) => self.actions.steer(if on {
                    crate::actions::Action::begin(MOVE_FORWARD)
                } else {
                    crate::actions::Action::end(MOVE_FORWARD)
                }),
                TravelCommand::Walk(on) => self.actions.steer(if on {
                    crate::actions::Action::begin(
                        pyreal_client_contract::actions::movement::TOGGLE_RUN_WALK,
                    )
                } else {
                    crate::actions::Action::end(
                        pyreal_client_contract::actions::movement::TOGGLE_RUN_WALK,
                    )
                }),
                TravelCommand::Jump => {
                    use pyreal_client_contract::actions::movement::JUMP;
                    self.actions.steer(crate::actions::Action::begin(JUMP));
                    self.actions.steer(crate::actions::Action::end(JUMP));
                }
                TravelCommand::Turn(turn) => {
                    // Release both, then hold the one asked for.
                    self.actions.steer(crate::actions::Action::end(TURN_LEFT));
                    self.actions.steer(crate::actions::Action::end(TURN_RIGHT));
                    if let Some(right) = turn {
                        let id = if right { TURN_RIGHT } else { TURN_LEFT };
                        self.actions.steer(crate::actions::Action::begin(id));
                    }
                }
                TravelCommand::Face(heading) => self.steer_heading(heading),
                // The game refuses the use of a door only its lever opens: locked, to the walk.
                TravelCommand::Use(id) if self.objects.world.is_door_not_used(id) => {
                    self.travel.door_answered_locked(id);
                }
                TravelCommand::Use(id) => {
                    self.travel.used = Some(id);
                    self.submit_requests(vec![UiRequest::Use(id)]);
                }
                TravelCommand::Wield(item) => self.submit_requests(vec![UiRequest::Inventory(
                    pyreal_client_contract::view::InventoryIntent::Wield {
                        item,
                        wear_armor: false,
                    },
                )]),
                TravelCommand::ToggleCombat => {
                    self.submit_requests(vec![UiRequest::ToggleCombatMode]);
                }
                TravelCommand::Cast(spell_id) => {
                    // As a cast does on its first call: the spell table into the magic system
                    // when it has none, or the cast has no spell to find and does nothing.
                    if self.objects.world.magic.spell_table.is_none() {
                        self.objects
                            .world
                            .magic
                            .spell_table
                            .clone_from(&self.nav_spells);
                    }
                    self.submit_requests(vec![UiRequest::CastSpell { spell_id }]);
                }
                TravelCommand::Chat(text) => {
                    // A journey's own line, which the player did not type.
                    self.submit_requests(vec![UiRequest::ChatLineOnBehalf { text, window: 0 }]);
                }
                TravelCommand::Give { item, target } => {
                    self.travel.used = Some(target);
                    self.submit_requests(vec![UiRequest::Inventory(
                        pyreal_client_contract::view::InventoryIntent::Give {
                            item,
                            target,
                            amount: 1,
                        },
                    )]);
                }
                TravelCommand::Ask(question) => self.interaction.ask_travel(question),
            }
        }
    }

    /// Capture a screenshot using the original filename rule, verified against retail.
    ///
    /// So: **the directory of the preferences file** — the default preferences file is the same
    /// global the device input takes the `.keymap` directory from, which is why
    /// the screenshot lands beside `acclient.keymap` and not beside the DATs — then `ScreenShot` +
    /// a **five-digit zero-padded** index, the **lowest index whose file does not already exist**,
    /// capped at `99999`: the loop stops at `99999` when every name is taken, and saves over that
    /// one. An empty default preferences file gives an empty directory and therefore a path
    /// relative to the process working directory, which is retail's behaviour and is reproduced
    /// rather than special-cased.
    ///
    /// Screenshots are encoded as PNG. This workspace has
    /// **no JPEG encoder** — `zune-jpeg`
    /// in `pyreal-codecs` is a decoder, and adding one would change `Cargo.lock`, which `--locked`
    /// forbids — so the file is a PNG through the existing `Gpu::capture_png` read-back and is
    /// named `.png`. Naming a PNG `.jpg` would be worse than the honest extension; the numbering,
    /// the padding and the directory are retail's, and swapping the encoder later changes one
    /// literal here and one in `capture_png`'s caller.
    fn screenshot_path(&self) -> std::path::PathBuf {
        // Resolve the screenshots directory. `Path::parent` of an
        // empty path is `Some("")`, which is the empty-`%s` case above.
        let dir = self
            .cfg
            .preferences_file
            .parent()
            .map_or_else(std::path::PathBuf::new, std::path::Path::to_path_buf);
        let name = |n: u32| dir.join(format!("ScreenShot{n:05}.png"));
        // Retail checks `_access(name, 0)` — "does it exist". First miss wins.
        (0..100_000_u32)
            .map(name)
            .find(|p| !p.exists())
            .unwrap_or_else(|| name(99_999))
    }

    /// `--capture-at`, `--set-at` and `--perf-capture-at`, at the top of a frame. A picture is taken once its frame has
    /// been drawn, so it is the last presented frame; a setting is made as its frame starts, the
    /// way an options page's change is, and its owner applies it in this frame's drains.
    pub(super) fn scripted_use_time(&mut self) {
        self.frames_begun += 1;
        if self.cfg.capture_at.is_empty()
            && self.cfg.set_at.is_empty()
            && self.cfg.action_at.is_empty()
            && self.cfg.perf_capture_at.is_empty()
        {
            return;
        }
        // Frames are counted from one, as `--frames` counts them; the one before this is the one
        // just drawn.
        let drawn = self.frames_begun - 1;
        let pictures: Vec<std::path::PathBuf> = self
            .cfg
            .capture_at
            .iter()
            .filter(|(f, _)| *f == drawn)
            .map(|(_, p)| p.clone())
            .collect();
        for path in pictures {
            match self.present.capture_png(&path) {
                Ok(()) => tracing::info!("frame {drawn} captured to {}", path.display()),
                Err(e) => tracing::warn!("--capture-at {drawn}: {e}"),
            }
        }
        let actions: Vec<u32> = self
            .cfg
            .action_at
            .iter()
            .filter(|(f, _)| *f == drawn + 1)
            .map(|(_, a)| *a)
            .collect();
        for action in actions {
            tracing::info!("frame {}: action {action:#X}", drawn + 1);
            self.scripted_actions
                .push(pyreal_client_contract::actions::ActionId(action));
        }
        let starting = drawn + 1;
        let captures = self
            .cfg
            .perf_capture_at
            .iter()
            .filter(|(f, _)| *f == starting);
        self.scripted_perf_captures
            .extend(captures.map(|&(_, frames)| (starting, frames)));
        let settings: Vec<String> = self
            .cfg
            .set_at
            .iter()
            .filter(|(f, _)| *f == drawn + 1)
            .map(|(_, s)| s.clone())
            .collect();
        for setting in settings {
            match scripted_preference(&setting) {
                Some((name, value)) => {
                    tracing::info!("frame {}: {name} = {value:?}", drawn + 1);
                    let _ = pyreal_client_contract::options::store::set_value(name, value.clone());
                    self.scripted_preferences.push((name, value));
                }
                None => {
                    tracing::warn!("--set-at {setting:?} names no preference this client sets");
                }
            }
        }
    }

    /// Capture the screenshot through the presentation, the half that requires the device.
    ///
    /// On success the client formats the chosen path into its confirmation line, so the player
    /// sees the saved filename. Channel `0x1A` is
    /// `pyreal_client_model::scroll::LOCAL_ERROR_TYPE`, which is the channel every
    /// combat and client-UI scroll-text calls use.
    ///
    /// The path is the client's directory and numbering, not the process temp directory and a
    /// count of screenshots already taken; see [`Self::screenshot_path`] for the rule and the one
    /// deviation that is left.
    ///
    /// **The remaining deviation on this side:** retail captures from inside the action while this
    /// reads back the buffer the device holds when the drain runs, which is the previously
    /// presented frame.
    pub(super) fn take_action_screenshot(&mut self) {
        let path = self.screenshot_path();
        match self.present.capture_png(&path) {
            Ok(()) => {
                self.events.push(FrameEvent::ScreenshotSaved);
                let text = format!("Screenshot saved to file '{}'", path.display());
                self.objects.world.scroll.add_feedback_to_scroll(
                    &text,
                    pyreal_client_model::scroll::LOCAL_ERROR_TYPE,
                    true,
                    0,
                    pyreal_client_contract::feedback::Feedback::LOCAL,
                );
            }
            Err(e) => {
                // The arm still returns TRUE and still prints nothing, so the only place this can
                // be seen is here.
                self.events.push(FrameEvent::ScreenshotFailed);
                tracing::warn!("screenshot refused: {e}");
            }
        }
    }
}
