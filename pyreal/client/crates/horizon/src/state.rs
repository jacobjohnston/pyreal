//! The game's state as the interface reads it, taken from the runtime once a frame.

use pyreal_client_contract::pregame::GamePhase;
use pyreal_client_contract::view::{GameView, Vital as ViewVital};
use pyreal_client_contract::{SkillAdvancement, SkillEntry};
use pyreal_client_runtime::known_servers::is_fighting_mule;
use pyreal_client_runtime::shell::Shell;

use crate::ui::game::{
    Blip, BlipKind, CharacterEntry, ChatLine, Effect, GameState, Item, Modifiers, Relation,
    Shortcut, Skill, Spell, StatRow, Target, Vital,
};

/// A skill as the character window shows it: its value with the spells in force and vitae, and
/// what that value is made of, as the player's qualities give them now (`adv`, when the game
/// has it) rather than as the skill rows were last joined, which a change of vitae alone leaves
/// as they were.
fn skill_of(s: &SkillEntry, adv: Option<SkillAdvancement>) -> Skill {
    let (level, effective, vitae) = adv.map_or((s.level, s.effective, s.vitae), |a| {
        (a.level, a.effective, a.vitae)
    });
    let adv = adv.unwrap_or_default();
    Skill {
        name: s.name.clone(),
        description: s.description.clone(),
        value: u32::try_from(effective).unwrap_or(0),
        modifiers: Modifiers::of(level, effective, vitae),
        training: s.sac,
        unusable: s.sac == 1 && s.min_level > 1,
        id: s.id,
        icon: s.icon.map(|d| d.0),
        cost: adv.cost_to_raise,
        cost_10: adv.cost_to_raise_10,
        count_10: adv.raise_10_count,
        formula: pyreal_presentation::stats::skill_formula(&s.formula),
        from_attributes: adv.from_attributes,
    }
}

/// The integer qualities read here.
mod int {
    pub const LEVEL: u32 = 25;
    pub const COIN_VALUE: u32 = 20;
    pub const NUM_DEATHS: u32 = 43;
}

fn vital(v: &impl GameView, id: pyreal_primitives::ObjectId, which: ViewVital) -> Vital {
    v.vital(id, which)
        .map(|(current, max)| Vital { current, max })
        .unwrap_or_default()
}

/// The description bits of a radar object that decide how it is drawn.
mod bits {
    pub const ATTACKABLE: u32 = 0x10;
    /// Fixed where it stands: not to be picked up.
    pub const STUCK: u32 = 0x4;
    pub const LIFESTONE: u32 = 0x4000;
    pub const PORTAL: u32 = 0x0004_0000;
    /// Hidden from the interface: not something to select.
    pub const UI_HIDDEN: u32 = 0x80;
}

/// What the pad can select in the world: every object about the player that is in the world and
/// not hidden from the interface (doors, corpses, chests, portals and things on the ground among
/// them, whether or not the radar shows them), but the player.
pub fn targets_of(
    objects: &[pyreal_client_contract::view::RadarEntry],
    kind: impl Fn(&pyreal_client_contract::view::RadarEntry) -> BlipKind,
    name: impl Fn(pyreal_primitives::ObjectId) -> String,
) -> Vec<Blip> {
    objects
        .iter()
        .filter(|r| !r.is_self && r.in_world && r.bitfield & bits::UI_HIDDEN == 0)
        .map(|r| Blip {
            id: r.id,
            dx: r.player_space.0,
            dy: r.player_space.1,
            kind: kind(r),
            colour: 0,
            shape: 0,
            name: name(r.id),
        })
        .filter(|b| !b.name.is_empty())
        .collect()
}

/// The creature bit of an object's item type, from its public description.
const ITEM_TYPE_CREATURE: u32 = 0x10;

/// What a radar object is, for its blip and its nameplate: a player, a creature that can be
/// fought, any other creature (the people of the world, and DreamWeave's fighting mules, which
/// it describes as players), a portal or lifestone, or a thing.
fn blip_kind(v: &impl GameView, r: &pyreal_client_contract::view::RadarEntry) -> BlipKind {
    let creature = v
        .slot_decoration(r.id)
        .is_some_and(|d| d.obj_type & ITEM_TYPE_CREATURE != 0);
    if r.is_player && is_fighting_mule(r.id, v.name(r.id).unwrap_or_default()) {
        BlipKind::Npc
    } else if r.is_player {
        BlipKind::Player
    } else if creature && r.bitfield & bits::ATTACKABLE != 0 {
        BlipKind::Creature
    } else if creature {
        BlipKind::Npc
    } else if r.bitfield & (bits::PORTAL | bits::LIFESTONE) != 0 {
        BlipKind::Portal
    } else {
        BlipKind::Item
    }
}

/// The Mules and summoned creatures among `targets`, and whether each is the player's own:
/// those with an `owner`, and on DreamWeave a Mule by its name, the player's by `own_mule`.
fn pets_near(
    targets: &[Blip],
    player: pyreal_primitives::ObjectId,
    own_mule: Option<&str>,
    owner: impl Fn(pyreal_primitives::ObjectId) -> Option<pyreal_primitives::ObjectId>,
) -> std::collections::HashMap<pyreal_primitives::ObjectId, bool> {
    use crate::ui::panels::dreamweave::mule::is_fighter;
    targets
        .iter()
        .filter(|t| matches!(t.kind, BlipKind::Creature | BlipKind::Npc))
        .filter_map(|t| {
            let of = owner(t.id);
            let mule = own_mule.filter(|_| is_fighter(&t.name));
            let own = of == Some(player) || mule == Some(t.name.as_str());
            (of.is_some() || mule.is_some()).then_some((t.id, own))
        })
        .collect()
}

/// The first object with one of `names` among those about the player, taking the names in
/// order: in the world and no real player, though the interface may hide it. The player's mule is
/// named one way as a fighter and another as the storage it opens in town.
fn mule_near(
    objects: &[pyreal_client_contract::view::RadarEntry],
    names: &[String],
    name: impl Fn(pyreal_primitives::ObjectId) -> String,
) -> Option<pyreal_primitives::ObjectId> {
    let near: Vec<(pyreal_primitives::ObjectId, String)> = objects
        .iter()
        .filter(|r| !r.is_self && r.in_world)
        .map(|r| (r, name(r.id)))
        .filter(|(r, name)| !r.is_player || is_fighting_mule(r.id, name))
        .map(|(r, name)| (r.id, name))
        .collect();
    names
        .iter()
        .find_map(|n| near.iter().find(|(_, named)| named == n))
        .map(|(id, _)| *id)
}

/// Those of `pets` that the game's radar leaves out (a server sends a summon as never shown), in
/// the kinds the dungeon map draws them in.
fn radar_pets(
    targets: &[Blip],
    blips: &[Blip],
    pets: &std::collections::HashMap<pyreal_primitives::ObjectId, bool>,
    bits: &std::collections::HashMap<pyreal_primitives::ObjectId, u32>,
    selection: Option<pyreal_primitives::ObjectId>,
) -> Vec<Blip> {
    use crate::ui::awareness::{classic_look, mark_of};
    targets
        .iter()
        .filter(|t| pets.contains_key(&t.id) && !blips.iter().any(|b| b.id == t.id))
        .map(|t| {
            let mark = mark_of(t.kind, bits.get(&t.id).copied().unwrap_or(0), false);
            let (shape, colour) = classic_look(mark);
            Blip {
                kind: if Some(t.id) == selection {
                    BlipKind::Selected
                } else {
                    t.kind
                },
                colour,
                shape: shape as u8,
                ..t.clone()
            }
        })
        .collect()
}

/// The player's corpses in the world and the last outside death the game keeps, for the corpse
/// marker.
fn corpse_state<S: Shell>(cx: &crate::runtime::Cx<'_, S>, v: &impl GameView, g: &mut GameState) {
    use crate::ui::corpse::{corpse_name, Lying, Place, LAST_OUTSIDE_DEATH};
    let name = corpse_name(&g.name);
    g.own_corpses = cx
        .objects()
        .presences()
        .filter(|(_, p)| p.parent.is_none())
        .filter_map(|(id, p)| {
            let at = p.position.as_ref()?;
            (v.name(id)? == name).then(|| Lying {
                id,
                place: Place::at(
                    at.cell.0,
                    at.frame.origin.x,
                    at.frame.origin.y,
                    at.frame.origin.z,
                ),
            })
        })
        .collect();
    g.last_outside_death = cx
        .hud()
        .player_desc(cx.model())
        .and_then(|q| q.positions.as_ref()?.get(&LAST_OUTSIDE_DEATH))
        .map(|p| {
            let o = &p.frame.origin;
            Place::at(p.objcell_id, o.x, o.y, o.z)
        });
}

/// The chat entry's state: the talk focus, the windows' filters, and the draft.
fn chat_entry_state<S: Shell>(cx: &crate::runtime::Cx<'_, S>, g: &mut GameState) {
    use pyreal_client_contract::chat::interface::{default_filter, window};
    g.chat_focus = cx.hud().chat_focus_view(cx.model());
    let view = cx.hud().view(cx.objects());
    g.chat_windows = [
        window::MAIN,
        window::FLOATY_1,
        window::FLOATY_2,
        window::FLOATY_3,
        window::FLOATY_4,
    ]
    .into_iter()
    .map(|id| crate::ui::game::ChatWindow {
        id,
        filter: view
            .chat_window_filter(id)
            .unwrap_or_else(|| default_filter(id)),
        title: None,
    })
    .collect();
    g.chat_draft = cx
        .model()
        .chat
        .entries
        .get(&window::MAIN)
        .map(|e| e.text.clone())
        .unwrap_or_default();
    g.reply_targets = cx.model().chat.reply_targets();
}

/// Where getting into the world stands, from the game's phase and whether the client is still
/// `loading` the world's art packs: connecting, updating the data files, loading, or ready once
/// character select is up (and from then on).
#[must_use]
pub fn connect_phase(phase: &GamePhase, loading: bool) -> crate::ui::game::ConnectPhase {
    use crate::ui::game::ConnectPhase as P;
    match phase {
        GamePhase::Connecting | GamePhase::Disconnected(_) => P::Connecting,
        GamePhase::Patching => P::Updating,
        GamePhase::CharacterSelect if loading => P::Loading,
        _ => P::Ready,
    }
}

/// The data update's progress, followed through the game's update notices: `(received,
/// expected)`, begun by the server saying how much is coming and over when it says it is done.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PatchProgress {
    received: u64,
    expected: u64,
}

impl PatchProgress {
    /// Follow this frame's notices.
    pub fn follow(&mut self, events: &[pyreal_client_contract::pregame::DddEvent]) {
        use pyreal_client_contract::pregame::DddEvent as E;
        for e in events {
            match *e {
                E::PatchtimeBegin { expected } => {
                    *self = Self {
                        received: 0,
                        expected,
                    };
                }
                E::DataDownloaded { bytes } => {
                    self.received = self.received.saturating_add(bytes).min(self.expected);
                }
                E::PatchtimeEnd => *self = Self::default(),
                E::PatchtimeInterrogation | E::PatchtimePending { .. } => {}
            }
        }
    }

    /// `(received, expected)` while an update with a known size is under way.
    #[must_use]
    pub fn shown(&self) -> Option<(u64, u64)> {
        (self.expected > 0).then_some((self.received, self.expected))
    }
}

/// A game phase in the words the interface shows.
fn phase_words(phase: &GamePhase) -> String {
    match phase {
        GamePhase::Connecting => "Connecting".into(),
        GamePhase::Patching => "Updating data".into(),
        GamePhase::CharacterSelect => "Character select".into(),
        GamePhase::CharacterCreation => "Creating a character".into(),
        GamePhase::EnteringWorld => "Entering the world".into(),
        GamePhase::InWorld => "In the world".into(),
        GamePhase::LoggingOff => "Logging off".into(),
        GamePhase::Disconnected(_) => "Disconnected".into(),
    }
}

/// The world's address, `host:port`, from the host and port the client was given, read as the
/// connection reads them: a port written into the host itself (`host:port`) wins over the port
/// given apart.
#[must_use]
pub fn world_address(host: &str, port: u32) -> String {
    let spec = pyreal_client_net::socket::parse_host_spec(host, u16::try_from(port).unwrap_or(0));
    format!("{}:{}", spec.host, spec.port)
}

/// What character select's news panel shows: that the world needs a newer Pyreal when it does,
/// then the world's own message.
#[must_use]
pub fn world_message(pregame: &pyreal_client_contract::pregame::PregameView) -> Option<String> {
    let own = pregame.character_screen_message.clone();
    if !pregame.newer_pyreal_needed {
        return own;
    }
    let notice = pyreal_client_contract::pregame::NEWER_PYREAL_NEEDED;
    Some(match own.filter(|m| !m.trim().is_empty()) {
        Some(m) => format!("{notice}\n\n{m}"),
        None => notice.to_owned(),
    })
}

/// Take this frame's snapshot, with the chat lines delivered to the interface this frame.
pub fn snapshot<S: Shell>(
    cx: &crate::runtime::Cx<'_, S>,
    chat: Vec<pyreal_client_contract::chat::interface::ChatMessage>,
) -> GameState {
    let pregame = cx.pregame();
    let mut g = GameState {
        client_version: cx.client_version().to_owned(),
        host: cx.config().host.clone(),
        address: world_address(&cx.config().host, cx.config().port),
        account: cx.config().account_name().to_owned(),
        world: pregame.world_name.clone(),
        server_id: pyreal_client_runtime::known_servers::identify(
            &cx.config().known_servers,
            &cx.config().host,
            pregame.world_name.as_deref(),
        )
        .map(|s| s.id.clone()),
        dreamweave_feed: cx.objects().world.server_feed.after(0).cloned().collect(),
        sigil_slots: cx.hud().view(cx.objects()).aetheria_slots(),
        local_time: local_clock(cx.hud().view(cx.objects()).utc_offset_secs()),
        world_message: world_message(pregame),
        plugin_notice: pregame.plugin_notice.clone(),
        targeting: cx.target_mode() != pyreal_client_runtime::interaction::TargetMode::None,
        armed: (cx.target_mode() != pyreal_client_runtime::interaction::TargetMode::None)
            .then(|| cx.objects().world.targeting_object)
            .filter(|id| id.0 != 0),
        combines: cx.objects().world.crafting.uses_sent,
        connected: pregame.connected || pregame.has_packet_controller,
        session: phase_words(&pregame.phase),
        entering: pregame.phase == GamePhase::EnteringWorld,
        connect_phase: connect_phase(&pregame.phase, pregame.loading),
        in_world: pregame.in_world,
        ..GameState::default()
    };
    if let Some(set) = &pregame.character_set {
        g.characters = set
            .set
            .iter()
            .map(|c| CharacterEntry {
                id: c.id,
                name: c.name.clone(),
                // A character held for deletion is listed with the seconds left to restore it.
                delete_seconds: c.seconds_grace_period,
            })
            .chain(set.del_set.iter().map(|c| CharacterEntry {
                id: c.id,
                name: c.name.clone(),
                delete_seconds: c.seconds_grace_period.max(1),
            }))
            .collect();
        g.character_slots = set.num_allowed_characters;
        g.account_has_tod = set.is_throne_of_destiny;
        g.free_slot = (0..set.num_allowed_characters as usize)
            .find(|&i| set.set.get(i).is_none_or(|c| c.id.0 == 0))
            .and_then(|i| i32::try_from(i).ok());
    }
    g.chargen_response = pregame.chargen_response;
    g.chargen_response_notices = pregame.chargen_response_notices;
    g.chargen_seeds = pregame.chargen_seeds;
    g.era = Some(pregame.era_features);
    g.era_id = pregame.era;
    g.creation_skills = pregame.world_rules.skills_offered(pregame.era);
    g.map_places.clone_from(&pregame.map_places);
    g.new_chat = chat.into_iter().map(ChatLine::from_message).collect();
    g.explore = cx.explore_view();
    g.here = cx
        .viewer_position()
        .map(|at| crate::ui::panels::map::spot(&at));
    g.in_dungeon = cx.viewer_in_dungeon();
    g.cell = cx.viewer_position().map(|at| at.cell.0);
    g.local = cx
        .viewer_position()
        .map(|at| (at.frame.origin.x, at.frame.origin.y, at.frame.origin.z));
    // The map shows the explored era's places and the camera where the player would be.
    if let Some(e) = &g.explore {
        g.era_id = e.era;
        g.coords = e.map_at;
        g.heading = cx
            .viewer_position()
            .map_or(0.0, |at| pyreal_animation::frame::get_heading(&at.frame));
    }
    chat_entry_state(cx, &mut g);
    if !g.in_world {
        return g;
    }
    let v = cx.hud().view(cx.objects());
    g.world_services = crate::ui::panels::world::read(&v);
    let Some(me) = v.player() else {
        return g;
    };
    g.name = v.character_name().unwrap_or_default().to_owned();
    g.level = v
        .int_stat(me, int::LEVEL)
        .and_then(|l| u32::try_from(l).ok())
        .unwrap_or(0);
    g.deaths = v.int_stat(me, int::NUM_DEATHS);
    g.pk_lite = v.pk_status() == pyreal_client_contract::PkStatus::PkLite;
    corpse_state(cx, &v, &mut g);
    g.health = vital(&v, me, ViewVital::Health);
    g.stamina = vital(&v, me, ViewVital::Stamina);
    g.mana = vital(&v, me, ViewVital::Mana);
    if let Some(xp) = v.experience_header() {
        g.total_xp = xp.total;
        g.xp_this = Some(xp.into_level);
        g.xp_next = Some(xp.level_span);
        g.xp_capped = xp.shows_infinity();
        g.level_totals = shared_level_totals(v.level_totals());
        // Some servers' levels go on past the table's last, by a chart of their own.
        if let Some((into, span)) = g
            .server_facts()
            .levels
            .and_then(|l| l.span(v.level_totals(), xp.total, g.level))
        {
            g.xp_this = Some(into);
            g.xp_next = Some(span);
            g.xp_capped = false;
        }
    }
    g.unassigned_xp = u64::try_from(v.available_experience()).unwrap_or(0);
    g.luminance = v.luminance();
    g.luminance_earned = v.luminance_earned();
    let ints = pyreal_rynth_oracle::augs::properties();
    g.oracle_ints = ints.filter_map(|n| Some((n, v.own_int(n)?))).collect();
    if let Some(about) = crate::ui::panels::servers::about(g.server_id.as_deref()) {
        let (own, watches) = (&mut g.own_properties, about.watches);
        let ints = watches.ints.iter();
        own.ints = ints.filter_map(|n| Some((*n, v.own_int(*n)?))).collect();
        let int64s = watches.int64s.iter();
        own.int64s = int64s
            .filter_map(|n| Some((*n, v.own_int64(*n)?)))
            .collect();
        let strings = watches.strings.iter();
        own.strings = strings
            .filter_map(|n| Some((*n, v.own_string(*n)?)))
            .collect();
    }
    // DreamWeave's total counts banked pyreals too: `GameState::pyreals_note` says so.
    g.pyreals = v
        .int_stat(me, int::COIN_VALUE)
        .and_then(|c| u64::try_from(c).ok())
        .unwrap_or(0);
    g.burden = v.load();
    g.vitae = v.vitae();
    g.vitae_display = v.vitae_display();
    g.combat_mode = v.combat_mode();
    g.dual_wielding = v.dual_wielding();
    g.coords = v.player_coords();
    g.is_admin = v.player_is_admin();
    g.heading = v.player_heading();
    g.title = v.display_title().unwrap_or_default();
    g.heritage = v.gender_heritage_display().unwrap_or_default();
    g.effects = v
        .active_effects()
        .into_iter()
        .map(|e| Effect {
            spell: e.spell,
            layered: e.id,
            name: e.name,
            ac_icon: e.icon.map_or(0, |d| d.0),
            harmful: !e.beneficial,
            remaining: (!e.permanent).then_some(e.remaining),
            superseded: e.superseded,
        })
        .collect();
    // The radar shows what the game's radar shows: only objects whose radar setting lets them
    // be seen, in the game's colours and shapes, within its reach.
    {
        use pyreal_ui_logic::radar as retail;
        let objects = v.radar_objects();
        let player = me;
        let me = objects.iter().find(|r| r.is_self);
        g.radar_range = retail::radar_range(v.player_outside());
        g.blips = objects
            .iter()
            .filter(|r| !r.is_self && retail::inq_showable_on_radar(r))
            .map(|r| Blip {
                id: r.id,
                dx: r.player_space.0,
                dy: r.player_space.1,
                kind: if Some(r.id) == v.selection() {
                    BlipKind::Selected
                } else {
                    blip_kind(&v, r)
                },
                colour: 0xFF00_0000 | retail::get_blip_color(Some(r)).hex,
                shape: retail::get_blip_shape(Some(r), me) as u8,
                name: v.name(r.id).unwrap_or_default().to_owned(),
            })
            .collect();
        g.blip_bits = objects
            .iter()
            .filter(|r| !r.is_self)
            .map(|r| (r.id, r.bitfield))
            .collect();
        g.pointed = cx.pointed_object();
        g.heights = objects
            .iter()
            .filter(|r| !r.is_self)
            .map(|r| (r.id, r.player_space.2))
            .collect();
        g.targets = targets_of(
            objects,
            |r| blip_kind(&v, r),
            |id| v.name(id).unwrap_or_default().to_owned(),
        );
        let world = cx.model();
        let owner = |id| {
            let of = world.weenie(id)?.pwd.pet_owner;
            of.filter(|o| o.0 != 0)
        };
        let own_mule = crate::ui::panels::dreamweave::on_dreamweave(&g)
            .then(|| crate::ui::panels::dreamweave::mule::fighter_name(&g.name));
        g.pets_near = pets_near(&g.targets, player, own_mule.as_deref(), owner);
        g.mule_near = own_mule.as_ref().and_then(|fighter| {
            let names = [
                fighter.clone(),
                crate::ui::panels::dreamweave::mule::vault_name(&g.name),
            ];
            mule_near(objects, &names, |id| {
                v.name(id).unwrap_or_default().to_owned()
            })
        });
        g.radar_pets = radar_pets(
            &g.targets,
            &g.blips,
            &g.pets_near,
            &g.blip_bits,
            v.selection(),
        );
    }
    g.player_module_strings = v.player_module_strings();
    // The shortcut bar's slots: the game's eighteen, and those past them.
    for slot in 0..crate::ui::panels::command_buttons::BAR_SLOTS {
        if let Some(id) = cx.shortcut_at(slot as usize) {
            g.shortcuts.push(Shortcut {
                index: slot,
                name: v.name(id).unwrap_or_default().to_owned(),
                object: Some(id),
                spell: None,
                ac_icon: v.icon(id).map(|d| d.0),
                cooldown: v.slot_decoration(id).and_then(|d| item_cooldown(&v, &d)),
                look: Some(item_of(&v, id)),
            });
        }
    }
    // The spellbook and the spell bar's tabs.
    let era = v.era().map(|e| e.era).unwrap_or_default();
    let charges = v.era_features().spell_charge;
    g.spells = v
        .spellbook()
        .iter()
        .map(|s| Spell {
            charge: charges
                .then(|| v.spell_charge(s.id))
                .flatten()
                .map(pyreal_rules::spell_charge::percent),
            id: s.id,
            name: s.name.clone(),
            school: s.school,
            level: s.level,
            ac_icon: s.icon.map_or(0, |d| d.0),
            icon_power: s.icon_power,
            bitfield: s.bitfield,
            topic: (s.category != 0)
                .then(|| pyreal_client_contract::spellbook::spell_topic(era, s.school, s.category))
                .flatten(),
        })
        .collect();
    // The banks the world has: the others keep their spells for a world that has them.
    g.spell_tabs = (0..v.era_ui().spell_favorite_tabs)
        .map(|t| v.spell_tab(t).to_vec())
        .collect();
    g.spell_unready = g
        .spell_tabs
        .iter()
        .flatten()
        .filter_map(|id| v.spell_unready(*id).map(|why| (*id, why)))
        .collect();
    // The packs and what is worn.
    let item = |id: pyreal_primitives::ObjectId, worn: u32, container: bool| Item {
        worn,
        container,
        ..item_of(&v, id)
    };
    g.player_id = Some(me);
    g.main_pack = Some({
        let mut pack = item_of(&v, me);
        // The game draws the player as the backpack whatever their own icon is.
        let mut d = pack.decoration.unwrap_or_default();
        d.is_player = true;
        pack.decoration = Some(d);
        pack
    });
    let own = v.slot_decoration(me);
    g.pack_capacity = own
        .and_then(|d| u32::try_from(d.items_capacity).ok())
        .filter(|c| *c > 0);
    g.side_pack_places = own
        .and_then(|d| usize::try_from(d.containers_capacity).ok())
        .filter(|c| *c > 0);
    g.pack = v
        .container_contents(me)
        .iter()
        .map(|id| item(*id, 0, false))
        .collect();
    g.side_packs = v
        .contained_containers(me)
        .iter()
        .map(|pack| {
            let contents = v
                .container_contents(*pack)
                .iter()
                .map(|id| item(*id, 0, false))
                .collect();
            (item(*pack, 0, true), contents)
        })
        .collect();
    g.equipped = v
        .equipment(me)
        .iter()
        .map(|(id, loc)| item(*id, *loc, false))
        .collect();
    // Attributes and skills.
    let attributes = [
        (1, "Strength"),
        (2, "Endurance"),
        (4, "Coordination"),
        (3, "Quickness"),
        (5, "Focus"),
        (6, "Self"),
    ];
    g.attributes = attributes
        .iter()
        .filter_map(|(id, name)| {
            v.attribute(*id)
                .and_then(|a| u32::try_from(a).ok())
                .map(|a| ((*name).to_owned(), a))
        })
        .collect();
    g.skills = v
        .skills()
        .iter()
        .filter(|s| s.sac >= 1)
        .map(|s| skill_of(s, v.skill_advancement(s.id)))
        .collect();
    g.skill_credits = v.skill_credits();
    g.next_skill_credit = next_skill_credit(v.level_credits(), &g);
    // The attributes in the game's own order, then the three vitals by their maxima.
    let stat = |wire: u32, vital: bool, name: &str, shown: String| {
        let adv = v.attribute_advancement(wire, vital).unwrap_or_default();
        StatRow {
            name: name.to_owned(),
            wire,
            vital,
            shown,
            modifiers: Modifiers::of(adv.value, adv.effective, adv.vitae),
            cost: adv.cost_to_raise,
            cost_10: adv.cost_to_raise_10,
            count_10: adv.raise_10_count,
        }
    };
    g.stats = [
        (1, "Strength"),
        (2, "Endurance"),
        (4, "Coordination"),
        (3, "Quickness"),
        (5, "Focus"),
        (6, "Self"),
    ]
    .iter()
    .map(|(id, name)| {
        let shown = v
            .attribute(*id)
            .map_or_else(|| "???".to_owned(), |a| a.to_string());
        stat(*id, false, name, shown)
    })
    .collect();
    for (wire, name, now) in [
        (1, "Health", g.health),
        (3, "Stamina", g.stamina),
        (5, "Mana", g.mana),
    ] {
        g.stats.push(stat(
            wire,
            true,
            name,
            format!("{} / {}", now.current, now.max),
        ));
    }
    // The fellowship, the allegiance, the friends and the contracts.
    if let Some(f) = v.fellowship() {
        g.fellowship = f
            .members
            .iter()
            .map(|m| {
                (
                    m.name.clone(),
                    Vital {
                        current: m.current_health,
                        max: m.max_health,
                    },
                    Vital {
                        current: m.current_stamina,
                        max: m.max_stamina,
                    },
                    Vital {
                        current: m.current_mana,
                        max: m.max_mana,
                    },
                    m.id == f.leader,
                )
            })
            .collect();
    }
    g.contracts = v.contracts();
    g.components = v.spell_components();
    g.components_in_world = v.spell_components_in_world();
    g.mana_stones = v.mana_stones();
    g.titles = v.character_titles();
    g.character_info = v.character_info();
    g.packet_loss = v.packet_loss_percent();
    // How lately the server was heard, read each frame for the link lamp.
    g.link_quiet = pyreal_client_runtime::net::link_status_holder::connection_status(cx.now());
    g.fellowship_view = v.fellowship();
    g.ai_fellows = v.ai_fellows();
    g.squelches = v.squelch_list();
    g.journal = v.journal();
    g.clock = v.now();
    g.wall = pyreal_client_runtime::platform::clock::system_unix_time().map_or(0, |d| d.as_secs());
    g.utc_offset = pyreal_client_runtime::platform::clock::local_utc_offset_secs(
        i64::try_from(g.wall).unwrap_or(0),
    );
    g.friend_list = v.friends();
    g.options = pyreal_client_contract::view::PlayerOption::ALL
        .iter()
        .map(|o| (*o, v.player_option(*o)))
        .collect();
    let roster = v.allegiance_roster();
    g.swear_target = pyreal_client_contract::social::swear_target(&v, &roster);
    g.short_of_oath_experience =
        v.available_experience().max(0) < i64::from(v.oath_xp_cost().unwrap_or(0));
    g.roster = roster.clone();
    if let Some(m) = &roster.monarch {
        g.allegiance.push(("Monarch".into(), m.full_name.clone()));
    }
    if let Some(p) = &roster.patron {
        g.allegiance.push(("Patron".into(), p.full_name.clone()));
    }
    for vassal in &roster.vassals {
        g.allegiance
            .push(("Vassal".into(), vassal.full_name.clone()));
    }
    g.friends = v
        .friends()
        .into_iter()
        .map(|f| (f.name, f.online))
        .collect();
    if let Some(sel) = v.selection() {
        g.target = Some(Target {
            health: v.selected_meters().0,
            ..target_of(&v, sel)
        });
    }
    // A selection to pick up off the ground: an item of no one's. (One in the chest or corpse
    // open is the loot window's.)
    if let Some(sel) = v.selection() {
        let owned = v
            .selection_query_facts(sel)
            .is_some_and(|f| f.owned_by_player);
        let item_type = v.slot_decoration(sel).map_or(0, |d| d.obj_type);
        // A thing used where it stands (a door, a lever) is used, not picked up.
        g.target_usable_here = v
            .useability(sel)
            .is_some_and(|u| u & (USEABLE_REMOTE | USEABLE_VIEWED) != 0);
        g.target_pickable = !owned && !g.target_usable_here && is_loose_item(item_type);
        const CONTAINER: u32 = 0x200;
        g.target_container = !owned && item_type & CONTAINER != 0;
        g.target_stuck = v
            .radar_objects()
            .iter()
            .find(|r| r.id == sel)
            .is_some_and(|r| r.bitfield & bits::STUCK != 0);
    }
    // The options pages' state: the world's era, the chat windows' filters and opacities.
    g.era = Some(v.era_features());
    g.wire_1999 = v.era().is_some_and(|e| e.wire_1999);
    {
        use pyreal_client_contract::options::sheet::window;
        g.chat_filters = [
            window::MAIN,
            window::FLOATY_1,
            window::FLOATY_2,
            window::FLOATY_3,
            window::FLOATY_4,
        ]
        .into_iter()
        .filter_map(|w| v.chat_window_filter(w).map(|f| (w, f)))
        .collect();
    }
    g.chat_opacity = [0x1000_0080, 0x1000_0081].map(|p| v.gameplay_option_float(p));
    g
}

/// The Preference string table's enum: the option labels and choices.
const PREFERENCE_TABLE: u32 = 0x1000_0003;

/// The game's own words for every option the Options window offers: the shared preference table,
/// each label and choice looked up in the Preference string table by its token.
#[must_use]
pub fn option_rows(
    store: &pyreal_dat::RetailDatStore,
    strings: &mut crate::strings::Strings,
) -> Vec<crate::ui::panels::OptionRow> {
    use pyreal_client_contract::options::{preferences::UI_PREFERENCES, store as prefs};
    UI_PREFERENCES
        .iter()
        .filter(|p| prefs::is_registered(p.name))
        .map(|p| {
            let values = prefs::inq_choice_values(p.name).unwrap_or(&[]);
            let mut choices: Vec<(i32, String)> = p
                .choices
                .iter()
                .enumerate()
                .map(|(i, token)| {
                    let value = values
                        .get(i)
                        .copied()
                        .unwrap_or_else(|| i32::try_from(i).unwrap_or(0));
                    // A choice of this client's own has no string in the table: its label.
                    let label = prefs::enum_choices(p.name)
                        .and_then(|c| c.labels.get(i))
                        .map(|l| prefs::choice_caption(l).to_owned());
                    let words = strings
                        .lookup(store, PREFERENCE_TABLE, token)
                        .or(label)
                        .unwrap_or_else(|| strings.text(store, PREFERENCE_TABLE, token));
                    (value, words)
                })
                .collect();
            // The resolution and the refresh rate: their choices are the display's own modes,
            // built at start-up, with the labels as the game writes them.
            if choices.is_empty() {
                choices = prefs::display_choices(p.name)
                    .into_iter()
                    .map(|c| (c.value, c.label))
                    .collect();
            }
            crate::ui::panels::OptionRow {
                name: p.name,
                label: strings.text(store, PREFERENCE_TABLE, p.label),
                kind: p.kind,
                range: p.range,
                choices,
            }
        })
        .collect()
}

/// How names shrink and fade with distance, in meters from the player: whole out to `whole`,
/// then shrinking and fading to nothing at `gone`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NameFade {
    pub whole: f32,
    pub gone: f32,
}

/// Outdoors names are whole out to 36 meters and gone at 60, well within the radar's reach.
pub const NAME_FADE_OUTDOORS: NameFade = NameFade {
    whole: 36.0,
    gone: 60.0,
};

/// Indoors names are whole out to 20 meters, across most rooms, and gone at 25, the radar's
/// reach indoors, past which nothing is named.
pub const NAME_FADE_INDOORS: NameFade = NameFade {
    whole: 20.0,
    gone: 25.0,
};

/// How names fade for a player outdoors (`outside`) or in.
#[must_use]
pub const fn name_fade(outside: bool) -> NameFade {
    if outside {
        NAME_FADE_OUTDOORS
    } else {
        NAME_FADE_INDOORS
    }
}

/// How near, in meters, something must be for its name to show over it: where names are gone
/// outdoors, the further of the two.
pub const NAMEPLATE_RANGE: f32 = NAME_FADE_OUTDOORS.gone;

/// The objects whose names may show over them this frame: each blip within range that is not a
/// thing, and each quest giver, whose mark shows as far as the radar reaches.
#[must_use]
pub fn nameplate_candidates(state: &GameState) -> Vec<pyreal_primitives::ObjectId> {
    // The selection is marked wherever it is and whatever it is: a door, a corpse or a thing on
    // the ground too, which the radar does not show.
    let mut ids: Vec<pyreal_primitives::ObjectId> = state
        .blips
        .iter()
        .filter(|b| {
            b.kind == BlipKind::Selected
                || (b.dx * b.dx + b.dy * b.dy <= NAMEPLATE_RANGE * NAMEPLATE_RANGE
                    && b.kind != BlipKind::Item)
                || state.quest_givers.contains_key(&b.id)
        })
        .map(|b| b.id)
        .collect();
    if let Some(t) = &state.target {
        if !ids.contains(&t.id) {
            ids.push(t.id);
        }
    }
    ids.retain(|id| !in_a_container(state, *id));
    ids
}

/// Whether `id` is in a pack, worn or in an open chest or corpse rather than in the world: a
/// thing just picked up keeps its last place in the world for a while, and is not marked there.
#[must_use]
pub fn in_a_container(state: &GameState, id: pyreal_primitives::ObjectId) -> bool {
    state
        .pack
        .iter()
        .chain(state.equipped.iter())
        .chain(
            state
                .side_packs
                .iter()
                .flat_map(|(pack, items)| std::iter::once(pack).chain(items.iter())),
        )
        .chain(state.loot_items())
        .any(|i| i.id == id)
}

/// Useability bits: usable at a distance, and while viewed.
const USEABLE_REMOTE: u32 = 0x20;
const USEABLE_VIEWED: u32 = 0x10;

/// Whether an object of `item_type` is a thing to pick up off the ground: an item, not a
/// creature, a container, a portal, a door or a lifestone.
#[must_use]
pub fn is_loose_item(item_type: u32) -> bool {
    const CREATURE: u32 = 0x10;
    const CONTAINER: u32 = 0x200;
    const PORTAL: u32 = 0x1_0000;
    const LOCKABLE: u32 = 0x2_0000;
    const LIFESTONE: u32 = 0x1000_0000;
    item_type != 0 && item_type & (CREATURE | CONTAINER | PORTAL | LOCKABLE | LIFESTONE) == 0
}

/// Where an object is drawn on screen this frame, as the shell's projection of it says.
pub type Projections = std::collections::BTreeMap<
    pyreal_primitives::ObjectId,
    pyreal_client_contract::target::Projection,
>;

/// Where the point over each object's body that its name stands on is on screen, as the shell
/// projected it, and its depth (0 at the near plane, 1 at the far), where that is known.
pub type Tops = std::collections::BTreeMap<pyreal_primitives::ObjectId, (f32, f32, Option<f32>)>;

/// The names over the people and creatures near the player: each blip within range whose box is
/// on screen, standing on the point over its body that `tops` gives; on the top of its box where
/// that is not known. The furthest from the camera is first, so what stands over a nearer one is
/// drawn over it, and the selection last.
pub fn nameplates(
    v: &impl GameView,
    state: &GameState,
    projections: &Projections,
    origins: &std::collections::BTreeMap<pyreal_primitives::ObjectId, (i32, i32)>,
    tops: &Tops,
    places: &std::collections::BTreeMap<pyreal_primitives::ObjectId, (bool, f32)>,
) -> Vec<crate::ui::game::Nameplate> {
    let selected = state.target.as_ref().map(|t| t.id);
    let outside = v.player_outside();
    let mut ids = nameplate_candidates(state);
    let depth = |id: &pyreal_primitives::ObjectId| tops.get(id).and_then(|t| t.2).unwrap_or(0.0);
    let key = |id: &pyreal_primitives::ObjectId| (Some(*id) == selected, -depth(id));
    ids.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    ids.into_iter()
        .filter_map(|id| {
            let kind = if Some(id) == selected {
                BlipKind::Selected
            } else {
                state.blips.iter().find(|b| b.id == id)?.kind
            };
            // A name indoors is not shown to a player outdoors, nor the reverse; the selection's
            // is shown wherever it is.
            let place = places.get(&id).copied();
            if !name_shown(outside, place, kind == BlipKind::Selected) {
                return None;
            }
            let distance = place.map(|(_, d)| d);
            let pyreal_client_contract::target::Projection::OnScreen((x0, y0, x1, y1)) =
                *projections.get(&id)?
            else {
                return None;
            };
            // On the point over the body, over its own origin. Where that is not known, the
            // box's top, centred on the origin where that is known (the box swings with what it
            // holds and how it stands).
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = tops.get(&id).map(|t| (t.0, t.1)).unwrap_or_else(|| {
                (
                    origins
                        .get(&id)
                        .map_or((x0 + x1) as f32 / 2.0, |(ox, _)| *ox as f32),
                    y0 as f32,
                )
            });
            #[allow(clippy::cast_precision_loss)]
            let bounds = crate::draw::Rect::new(
                x0 as f32,
                y0 as f32,
                (x1 - x0).max(0) as f32,
                (y1 - y0).max(0) as f32,
            );
            Some(crate::ui::game::Nameplate {
                id,
                name: v.name(id).unwrap_or_default().to_owned(),
                x,
                y,
                kind,
                selected: kind == BlipKind::Selected,
                bounds,
                distance,
                nearness: distance.map_or(1.0, |d| nearness(d, outside)),
            })
        })
        .filter(|n| !n.name.is_empty())
        .collect()
}

/// Whether a name is shown to a player `outside` (or not) for an object at `place` (outdoors or
/// not, and how far): not across the line between indoors and outdoors, unless it is the
/// selection's.
#[must_use]
pub fn name_shown(outside: bool, place: Option<(bool, f32)>, selected: bool) -> bool {
    selected || place.is_none_or(|(out, _)| out == outside)
}

/// How near a name stands, for shrinking and fading it, to a player outdoors (`outside`) or in:
/// 1 out to where names are whole, falling to 0 where they are gone, `distance` in meters.
#[must_use]
pub fn nearness(distance: f32, outside: bool) -> f32 {
    let NameFade { whole, gone } = name_fade(outside);
    ((gone - distance) / (gone - whole)).clamp(0.0, 1.0)
}

/// The examine window's pane for `id`, from the game's appraisal of it, in the words the game's
/// own examine panel builds: the item's description blocks, or a creature's or a player's
/// attributes, vitals and extra rows.
pub fn examined(
    view: &dyn pyreal_client_contract::view::GameView,
    id: pyreal_primitives::ObjectId,
) -> Option<crate::ui::game::Examined> {
    use crate::ui::game::{ExaminePane, Examined};
    use pyreal_client_model::cmd::admin::{Examinee, ItemFacts};
    use pyreal_presentation::appraisal as ex;
    let p = view.appraisal(id)?;
    let name = view.name(id)?.to_owned();
    let mule = is_fighting_mule(id, &name);
    let stack = view.slot_decoration(id).map_or(1, |d| d.stack_size);
    let pane = if p.creature {
        if p.template || p.character_title {
            ExaminePane::Character
        } else {
            ExaminePane::Creature
        }
    } else {
        ExaminePane::Item
    };
    let display = p.gear_plating_name.clone().unwrap_or_else(|| name.clone());
    let mut e = Examined {
        id,
        pane,
        title: ex::title_text(&display, stack),
        icon: view.icon(id).map(|d| d.0),
        look: Some(item_of(view, id)),
        runs: Vec::new(),
        pieces: Vec::new(),
        inscription: None,
        inscription_editable: false,
        inscription_value: String::new(),
        scribe: String::new(),
        level: ex::level_value(p.level),
        rows: Vec::new(),
        misc: Vec::new(),
        misc_all: None,
        kind: None,
        heritage: None,
        profession: None,
        pk: None,
        allegiance: None,
        tell: view
            .selection_query_facts(id)
            .is_some_and(|f| f.is_player && !mule)
            .then(|| name.clone())
            .filter(|_| view.player() != Some(id)),
        leads_to: p.leads_to,
        examinee: pyreal_client_model::cmd::admin::Examinee::default(),
        // A known spell in red, so a scroll not worth buying stands out; likewise an item the
        // character cannot equip or activate.
        notes: {
            let mut notes: Vec<(String, u8)> = ex::scroll_spell_line(&p)
                .map(|t| {
                    (
                        t.to_owned(),
                        if p.spell_known == Some(true) { 2 } else { 0 },
                    )
                })
                .into_iter()
                .chain(
                    p.spell_untrained_school
                        .map(|s| (pyreal_presentation::spell::untrained_school_line(s), 2)),
                )
                .collect();
            if notes.is_empty() {
                notes.extend(
                    pyreal_presentation::equip::blocked_line(&p)
                        .map(|t| (t.to_owned(), ex::MOD_LOW_FONT)),
                );
            }
            notes
        },
    };
    match pane {
        ExaminePane::Item => {
            e.scribe = p.scribe_name.clone().unwrap_or_default();
            if !e.scribe.is_empty() {
                e.inscription_value = p.inscription.clone().unwrap_or_default();
            }
            e.inscription_editable = pyreal_client_contract::examination::inscription_editable(
                view.inscription_mouse_facts(id),
                p.owned_by_player,
                p.viewer_is_psr,
                &e.scribe,
                view.character_name().unwrap_or_default(),
            );
            e.examinee = Examinee::Item(ItemFacts {
                locked: p.locked == Some(true),
                door: p.locked.is_some() && p.items_capacity <= 0,
                carried: p.owned_by_player,
                mana: p.magic.max_mana.is_some_and(|m| m > 0),
                spells: p.magic.spells.as_ref().is_some_and(|s| !s.is_empty()),
                levels: p.item_level.is_some_and(|l| l.base_xp != 0),
            });
            let runs = ex::item_description_runs(&p);
            e.pieces = runs.iter().flat_map(|r| r.pieces.iter().cloned()).collect();
            e.runs = runs
                .into_iter()
                .map(|r| (r.text, r.same_line, r.color))
                .collect();
            e.inscription = ex::inscription_text(
                p.inscribable,
                p.scribe_name.as_deref(),
                p.inscription.as_deref(),
            )
            .map(|text| {
                (
                    text,
                    ex::inscription_signature(
                        p.inscribable,
                        p.scribe_name.as_deref(),
                        p.inscription.as_deref(),
                    ),
                )
            });
        }
        ExaminePane::Creature | ExaminePane::Character => {
            let facts = view.selection_query_facts(id);
            e.examinee = if facts.is_some_and(|f| f.is_player && !mule) {
                Examinee::Player {
                    name: e.tell.clone(),
                }
            } else {
                Examinee::Creature {
                    attackable: facts.is_some_and(|f| f.attackable),
                }
            };
            let colours = ex::creature_row_colors(&p);
            e.rows = ex::creature_rows(&p)
                .into_iter()
                .enumerate()
                .map(|(i, (l, v))| (l, v, colours.get(i).copied().unwrap_or(0)))
                .collect();
            let (misc, all) = if pane == ExaminePane::Character {
                (ex::char_misc_rows(&p), ex::char_misc_rows_all(&p))
            } else {
                (ex::creature_misc_rows(&p), ex::creature_misc_rows_all(&p))
            };
            let cells = |rows: Vec<ex::MiscRow>| -> Vec<(String, String, u8)> {
                let rows = rows.into_iter();
                rows.map(|m| (m.label, m.value, m.color)).collect()
            };
            e.misc_all = (all != misc).then(|| cells(all));
            e.misc = cells(misc);
            if pane == ExaminePane::Character {
                e.heritage = p.gender_heritage_display.clone();
                e.profession = p.profession.clone();
                e.pk = Some(ex::pk_status_text_in(&p).to_owned());
                if let Some(t) = p.allegiance_title.as_deref() {
                    e.title = format!("{t} {name}");
                } else {
                    e.title = name;
                }
                if p.allegiance_rank.unwrap_or(0) >= 1 {
                    e.allegiance = p.allegiance_name.clone();
                }
            } else {
                e.kind = p.creature_display_name.clone();
            }
        }
    }
    Some(e)
}

/// The chest or corpse open on the ground: its name and what is in it, as the pack's items are
/// read.
pub fn loot(
    view: &dyn pyreal_client_contract::view::GameView,
    id: pyreal_primitives::ObjectId,
) -> Option<(pyreal_primitives::ObjectId, String, Vec<Item>)> {
    let name = view.name(id)?.to_owned();
    let items = view
        .container_contents(id)
        .iter()
        .map(|i| item_of(view, *i))
        .collect();
    Some((id, name, items))
}

/// The packs in the open chest or corpse, each with what it holds: the server sends a pack's
/// contents with the chest's own when the chest is opened.
pub fn loot_packs(
    view: &dyn pyreal_client_contract::view::GameView,
    id: pyreal_primitives::ObjectId,
) -> Vec<(Item, Vec<Item>)> {
    view.contained_containers(id)
        .iter()
        .map(|pack| {
            let contents = view
                .container_contents(*pack)
                .iter()
                .map(|i| item_of(view, *i))
                .collect();
            (item_of(view, *pack), contents)
        })
        .collect()
}

/// The character's own options as the shared options sheet lists them for this interface: each
/// heading and its switches, labelled and explained from the game's string table where it has
/// the words, and in the sheet's own words where it does not.
pub fn character_options(
    store: &pyreal_dat::RetailDatStore,
    strings: &mut crate::strings::Strings,
) -> Vec<(String, Vec<crate::ui::panels::CharacterOption>)> {
    use pyreal_client_contract::options::sheet::{headings_for, PageId, Value};
    use pyreal_ui_logic::character_options as page;
    headings_for(PageId::Character)
        .map(|(heading, rows)| {
            let title = heading
                .text
                .token
                .and_then(|t| strings.lookup(store, heading.text.table_enum, t))
                .unwrap_or_else(|| heading.title.to_owned());
            let options = rows
                .iter()
                .filter(|row| !crate::ui::panels::options::hidden_row(row))
                .filter_map(|row| {
                    let Value::Option(o) = row.value else {
                        return None;
                    };
                    Some(crate::ui::panels::CharacterOption {
                        option: o,
                        label: strings
                            .lookup(store, page::STRING_TABLE_ENUM, &page::label_token(o))
                            .unwrap_or_else(|| row.caption.to_owned()),
                        help: strings
                            .lookup(store, page::STRING_TABLE_ENUM, &page::help_token(o))
                            .or_else(|| row.note.map(str::to_owned))
                            .unwrap_or_default(),
                        needs: row.needs,
                    })
                })
                .collect::<Vec<_>>();
            (title, options)
        })
        .filter(|(_, options)| !options.is_empty())
        .collect()
}

/// Object `id` as the target bar shows it, with its health unknown: the game is told the health
/// of the selection alone.
pub fn target_of(
    view: &dyn pyreal_client_contract::view::GameView,
    id: pyreal_primitives::ObjectId,
) -> Target {
    let mule = is_fighting_mule(id, view.name(id).unwrap_or_default());
    let relation = match view.selection_query_facts(id) {
        Some(f) if f.is_player && mule => Relation::Npc,
        Some(f) if f.is_player => Relation::Player,
        Some(f) if f.attackable => Relation::Hostile,
        // A person: a creature that cannot be fought (a vendor, a guard), whether or not the
        // game sends a level for it, as the radar tells them apart.
        Some(_)
            if view.int_stat(id, int::LEVEL).is_some()
                || view
                    .slot_decoration(id)
                    .is_some_and(|d| d.obj_type & ITEM_TYPE_CREATURE != 0) =>
        {
            Relation::Npc
        }
        _ => Relation::Object,
    };
    Target {
        look: Some(item_of(view, id)),
        id,
        name: view.name(id).unwrap_or_default().to_owned(),
        label: view.selected_name(id).unwrap_or_default(),
        relation,
        health: None,
        level: view
            .int_stat(id, int::LEVEL)
            .and_then(|l| u32::try_from(l).ok()),
        icon: view.icon(id).map(|d| d.0),
        loot: view.corpse_loot(id),
    }
}

/// The health the world sends of the bodies with a name over them. DreamWeave's has monsters and
/// pets alone, and also stands in for the selection's own until the server answers for it.
pub fn take_healths(g: &mut GameState, model: &pyreal_client_model::World) {
    g.told_healths = g
        .nameplates
        .iter()
        .filter(|n| matches!(n.kind, BlipKind::Creature | BlipKind::Selected))
        .filter_map(|n| Some((n.id, *model.told_healths.get(&n.id)?)))
        .collect();
    let every = &model.healths;
    g.health_feed = every.sent();
    if g.health_feed {
        g.healths = g
            .nameplates
            .iter()
            .map(|n| n.id)
            .chain(g.target.as_ref().map(|t| t.id))
            .filter_map(|id| Some((id, every.share(id)?)))
            .collect();
        return;
    }
    let sent = &model.server_feed.healths;
    let relation = g.target.as_ref().map(|t| t.relation);
    g.healths = g
        .nameplates
        .iter()
        .filter_map(|n| {
            let share = match (n.kind, relation) {
                (BlipKind::Creature, _)
                | (BlipKind::Selected, Some(Relation::Hostile | Relation::Engaged)) => {
                    sent.share(n.id)
                }
                // A pet that can't be fought looks like a person, whom the server never names.
                (BlipKind::Npc, _) | (BlipKind::Selected, Some(Relation::Npc))
                    if !g.pets_near.contains_key(&n.id) =>
                {
                    sent.named(n.id)
                }
                (BlipKind::Npc, _) | (BlipKind::Selected, Some(Relation::Npc)) => sent.share(n.id),
                _ => None,
            };
            Some((n.id, share?))
        })
        .collect();
    if let Some(t) = g.target.as_mut().filter(|t| t.relation != Relation::Player) {
        t.health = t.health.or_else(|| sent.named(t.id));
    }
}

/// What the game's assess told of each creature with a name over it and of the selection: its
/// level, and its maximum health when the assess succeeded (the game shows only the share left
/// after one that failed).
pub fn assessed(
    view: &dyn pyreal_client_contract::view::GameView,
    state: &GameState,
) -> std::collections::HashMap<pyreal_primitives::ObjectId, crate::ui::plates::Assessed> {
    state
        .nameplates
        .iter()
        .map(|n| n.id)
        .chain(state.target.as_ref().map(|t| t.id))
        .filter_map(|id| {
            let a = view.appraisal(id)?;
            a.creature.then(|| {
                (
                    id,
                    crate::ui::plates::Assessed {
                        max_health: a.vitals[0].filter(|m| a.success && *m > 0),
                        level: a
                            .level
                            .and_then(|l| u32::try_from(l).ok())
                            .filter(|l| *l > 0),
                    },
                )
            })
        })
        .collect()
}

/// One object as an item tile shows it.
pub fn item_of(
    view: &dyn pyreal_client_contract::view::GameView,
    id: pyreal_primitives::ObjectId,
) -> Item {
    let deco = view.slot_decoration(id);
    Item {
        id,
        name: view.name(id).unwrap_or_default().to_owned(),
        ac_icon: view.icon(id).map(|d| d.0),
        underlay: deco.as_ref().and_then(|d| d.icon_underlay_id).map(|d| d.0),
        overlay: deco.as_ref().and_then(|d| d.icon_overlay_id).map(|d| d.0),
        stack: deco.as_ref().map(|d| d.stack_size),
        worn: 0,
        equip_locations: view.equip_locations(id),
        useability: view.useability(id).unwrap_or(0),
        ammo_type: view.ammo_type(id),
        attuned: view.item_attuned(id),
        wcid: view.item_wcid(id),
        container: deco.as_ref().is_some_and(|d| d.is_container),
        cooldown: deco.as_ref().and_then(|d| item_cooldown(view, d)),
        decoration: deco,
        safety: view.sell_safety(id),
    }
}

/// An item's cooldown, as its tile and its slots show it: the seconds left and its whole length,
/// for as long as the game holds it. The game ends a cooldown when the server says the item can
/// be used again, which can be a little after its time has run out by this clock; until then it
/// is shown with no time left rather than not at all.
fn item_cooldown(
    view: &(impl pyreal_client_contract::view::GameView + ?Sized),
    d: &pyreal_client_contract::view::SlotDecoration,
) -> Option<(f64, f64)> {
    if d.cooldown_id == 0 {
        return None;
    }
    let left = view.cooldown_held(d.cooldown_id, view.now())?;
    Some((left.max(0.0), d.cooldown_duration))
}

/// The time on the player's own clock, "8:43 PM": now, moved by the zone's offset from UTC.
fn local_clock(offset_secs: i32) -> Option<String> {
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let local = i64::try_from(unix).ok()? + i64::from(offset_secs);
    let of_day = local.rem_euclid(86_400);
    let (h, m) = (of_day / 3600, of_day % 3600 / 60);
    let (h12, half) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    Some(format!("{h12}:{m:02} {half}"))
}

/// The next level that grants skill credits, on a server whose levels go on past the table by its
/// own spacing.
fn next_skill_credit(level_credits: &[u32], g: &GameState) -> crate::ui::game::NextSkillCredit {
    use crate::ui::game::NextSkillCredit;
    use pyreal_rules::advancement;
    if level_credits.is_empty() || g.level == 0 {
        return NextSkillCredit::Unknown;
    }
    let next = match g.server_facts().levels {
        Some(past) => past.next_skill_credit(level_credits, g.level),
        None => advancement::next_skill_credit(level_credits, g.level),
    };
    next.map_or(NextSkillCredit::None, |(level, credits)| {
        NextSkillCredit::At { level, credits }
    })
}

/// The level table shared between frames, copied only when it changes.
fn shared_level_totals(table: &[u64]) -> std::sync::Arc<[u64]> {
    static LAST: std::sync::Mutex<Option<std::sync::Arc<[u64]>>> = std::sync::Mutex::new(None);
    let Ok(mut last) = LAST.lock() else {
        return table.into();
    };
    match last.as_ref() {
        Some(a) if **a == *table => a.clone(),
        _ => {
            let a: std::sync::Arc<[u64]> = table.into();
            *last = Some(a.clone());
            a
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No table says nothing, and on DreamWeave the table's end isn't the last credit.
    #[test]
    fn the_next_skill_credit_is_unknown_without_a_table_and_goes_on_past_dreamweave_s() {
        use crate::ui::game::NextSkillCredit;
        let table = [0, 0, 1, 1];
        let mut g = GameState {
            level: 2,
            ..GameState::default()
        };
        assert_eq!(
            next_skill_credit(&table, &g),
            NextSkillCredit::At {
                level: 3,
                credits: 1
            }
        );
        assert_eq!(next_skill_credit(&[], &g), NextSkillCredit::Unknown);
        g.level = 3;
        assert_eq!(next_skill_credit(&table, &g), NextSkillCredit::None);
        g.server_id = Some(crate::ui::panels::dreamweave::ID.to_owned());
        assert_eq!(
            next_skill_credit(&table, &g),
            NextSkillCredit::At {
                level: 28,
                credits: 1
            },
            "25 levels past the table's last"
        );
        // The game's table ends at 275: 300 is next from there, and 325 from 300.
        let table = vec![0; 276];
        for (level, at) in [(275, 300), (299, 300), (300, 325)] {
            g.level = level;
            assert_eq!(
                next_skill_credit(&table, &g),
                NextSkillCredit::At {
                    level: at,
                    credits: 1
                }
            );
        }
        assert_eq!(next_skill_credit(&[], &g), NextSkillCredit::Unknown);
        // Conquest gives one every 5 levels, to its highest.
        g.server_id = Some("conquest".to_owned());
        g.level = 281;
        let at = NextSkillCredit::At {
            level: 285,
            credits: 1,
        };
        assert_eq!(next_skill_credit(&table, &g), at);
        g.level = 300;
        assert_eq!(next_skill_credit(&table, &g), NextSkillCredit::None);
    }

    #[test]
    fn character_select_says_once_that_the_world_needs_a_newer_pyreal() {
        use pyreal_client_contract::pregame::{PregameView, NEWER_PYREAL_NEEDED};
        let mut v = PregameView::default();
        assert_eq!(world_message(&v), None);
        v.character_screen_message = Some("Welcome.".to_owned());
        assert_eq!(world_message(&v).as_deref(), Some("Welcome."));
        v.newer_pyreal_needed = true;
        let shown = world_message(&v).unwrap();
        assert_eq!(shown.matches(NEWER_PYREAL_NEEDED).count(), 1);
        assert!(shown.ends_with("Welcome."));
        v.character_screen_message = None;
        assert_eq!(world_message(&v).as_deref(), Some(NEWER_PYREAL_NEEDED));
        assert!(!NEWER_PYREAL_NEEDED.contains('\u{2014}'), "no em-dash");
    }

    #[test]
    fn a_characters_pk_lite_status_is_worded_as_the_world_words_it() {
        use pyreal_client_contract::view::AppraisalView;
        use pyreal_primitives::{ObjectId, TextKey};
        #[derive(Debug)]
        struct View;
        impl GameView for View {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Lark")
            }
            fn appraisal(&self, _: ObjectId) -> Option<AppraisalView> {
                let mut p = AppraisalView {
                    creature: true,
                    template: true,
                    weenie_is_pk_lite: true,
                    ..AppraisalView::default()
                };
                p.world_rules
                    .set_text(TextKey::AppraisalPkLiteStatus, "Free Player Killer");
                Some(p)
            }
        }
        let e = examined(&View, ObjectId(0x5000_0002)).unwrap();
        assert_eq!(e.pk.as_deref(), Some("Free Player Killer"));
    }

    #[test]
    fn the_ratings_the_game_s_panel_leaves_out_are_kept_beside_its_own_rows() {
        use pyreal_client_contract::view::AppraisalView;
        use pyreal_primitives::ObjectId;
        #[derive(Debug)]
        struct View(Option<i32>);
        impl GameView for View {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Drudge")
            }
            fn appraisal(&self, _: ObjectId) -> Option<AppraisalView> {
                let mut p = AppraisalView {
                    creature: true,
                    nether_resist_rating: self.0,
                    ..AppraisalView::default()
                };
                p.ratings[0] = Some(4);
                Some(p)
            }
        }
        let has = |rows: &[(String, String, u8)]| rows.iter().any(|r| r.0 == "Crit/Nether");
        let e = examined(&View(Some(3)), ObjectId(0x7000_0002)).unwrap();
        assert!(!has(&e.misc), "the game's rows are as they were");
        assert!(e.misc_all.as_deref().is_some_and(has));
        // With none of the four there is no second list to show.
        let e = examined(&View(None), ObjectId(0x7000_0002)).unwrap();
        assert_eq!(e.misc_all, None);
    }

    #[test]
    fn a_chest_s_packs_are_read_with_what_each_holds_apart_from_its_own_items() {
        use pyreal_primitives::ObjectId;
        const CHEST: ObjectId = ObjectId(0x7000_0001);
        const SACK: ObjectId = ObjectId(0x8000_0040);
        const POUCH: ObjectId = ObjectId(0x8000_0041);
        const COIN: ObjectId = ObjectId(0x8000_0050);
        const GEM: ObjectId = ObjectId(0x8000_0051);
        #[derive(Debug)]
        struct View;
        impl GameView for View {
            fn name(&self, id: ObjectId) -> Option<&str> {
                Some(match id {
                    CHEST => "Chest",
                    SACK => "Sack",
                    POUCH => "Pouch",
                    COIN => "Coin",
                    _ => "Gem",
                })
            }
            fn container_contents(&self, id: ObjectId) -> &[ObjectId] {
                match id {
                    CHEST => &[COIN],
                    SACK => &[GEM],
                    _ => &[],
                }
            }
            fn contained_containers(&self, id: ObjectId) -> &[ObjectId] {
                if id == CHEST {
                    &[SACK, POUCH]
                } else {
                    &[]
                }
            }
        }
        let (id, name, items) = loot(&View, CHEST).unwrap();
        assert_eq!((id, name.as_str()), (CHEST, "Chest"));
        assert_eq!(items.iter().map(|i| i.id).collect::<Vec<_>>(), [COIN]);
        let packs = loot_packs(&View, CHEST);
        let read: Vec<_> = packs
            .iter()
            .map(|(p, held)| {
                (
                    p.name.as_str(),
                    held.iter().map(|i| i.id).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(read, [("Sack", vec![GEM]), ("Pouch", vec![])]);
        assert!(loot_packs(&View, SACK).is_empty(), "a pack holds no packs");
    }

    #[test]
    fn the_world_s_address_is_its_host_and_port_however_the_port_was_given() {
        assert_eq!(
            world_address("retail.dereth.network", 19000),
            "retail.dereth.network:19000"
        );
        assert_ne!(
            world_address("retail.dereth.network", 19000),
            world_address("retail.dereth.network", 29000),
            "two worlds on one host"
        );
        assert_eq!(
            world_address("127.0.0.1:29000", 7304),
            "127.0.0.1:29000",
            "a port in the host wins"
        );
        assert_eq!(world_address("a.example,b.example", 9000), "a.example:9000");
    }

    #[test]
    fn a_fighting_mule_sent_as_a_player_is_read_as_a_creature() {
        use pyreal_client_contract::view::{RadarEntry, SelectionQueryFacts};
        use pyreal_primitives::ObjectId;
        #[derive(Debug)]
        struct View;
        impl GameView for View {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Tester's Mule")
            }
            fn int_stat(&self, _: ObjectId, prop: u32) -> Option<i32> {
                (prop == int::LEVEL).then_some(12)
            }
            fn selection_query_facts(&self, _: ObjectId) -> Option<SelectionQueryFacts> {
                Some(SelectionQueryFacts {
                    is_player: true,
                    ..SelectionQueryFacts::default()
                })
            }
        }
        for (id, kind, relation) in [
            (0x8000_0077, BlipKind::Npc, Relation::Npc),
            (0x5000_0077, BlipKind::Player, Relation::Player),
        ] {
            let entry = RadarEntry {
                id: ObjectId(id),
                is_player: true,
                ..RadarEntry::default()
            };
            assert_eq!(blip_kind(&View, &entry), kind);
            assert_eq!(target_of(&View, ObjectId(id)).relation, relation);
        }
    }

    #[test]
    fn any_object_is_read_for_the_target_bar_by_name_kind_and_level_with_its_health_unknown() {
        use pyreal_client_contract::view::SelectionQueryFacts;
        use pyreal_primitives::ObjectId;
        #[derive(Debug)]
        struct View;
        impl GameView for View {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Drudge Skulker")
            }
            fn int_stat(&self, _: ObjectId, prop: u32) -> Option<i32> {
                (prop == int::LEVEL).then_some(12)
            }
            fn selection_query_facts(&self, _: ObjectId) -> Option<SelectionQueryFacts> {
                Some(SelectionQueryFacts {
                    attackable: true,
                    ..SelectionQueryFacts::default()
                })
            }
            fn selected_meters(&self) -> (Option<f32>, Option<f32>) {
                (Some(0.5), None)
            }
        }
        let t = target_of(&View, ObjectId(0x8000_0077));
        assert_eq!(
            (t.id, t.name.as_str(), t.relation, t.level),
            (
                ObjectId(0x8000_0077),
                "Drudge Skulker",
                Relation::Hostile,
                Some(12)
            )
        );
        assert_eq!(t.health, None, "the selection's health is not its own");
        assert_eq!(
            t.label, "Drudge Skulker",
            "one thing is labelled by its name"
        );
    }

    #[test]
    fn a_selected_stack_keeps_its_name_and_is_labelled_with_its_count() {
        #[derive(Debug)]
        struct View;
        impl GameView for View {
            fn name(&self, _: pyreal_primitives::ObjectId) -> Option<&str> {
                Some("Arrow")
            }
            fn selected_name(&self, _: pyreal_primitives::ObjectId) -> Option<String> {
                Some("25 Arrows".into())
            }
        }
        let t = target_of(&View, pyreal_primitives::ObjectId(7));
        assert_eq!((t.name.as_str(), t.label.as_str()), ("Arrow", "25 Arrows"));
    }

    #[test]
    fn doors_and_corpses_are_targets_but_the_player_and_what_the_interface_hides_are_not() {
        use pyreal_client_contract::view::RadarEntry;
        use pyreal_primitives::ObjectId;
        const DOOR: u32 = 0x1000;
        const CORPSE: u32 = 0x2000;
        let entry = |id: u32, bitfield: u32| RadarEntry {
            id: ObjectId(id),
            bitfield,
            in_world: true,
            // Shown on no radar: a door or corpse is a target all the same.
            radar_enum: 0,
            ..RadarEntry::default()
        };
        let objects = [
            entry(0x7000_0001, DOOR),
            entry(0x7000_0002, CORPSE),
            entry(0x7000_0003, bits::UI_HIDDEN),
            RadarEntry {
                is_self: true,
                ..entry(0x5000_0001, 0x8)
            },
            RadarEntry {
                in_world: false,
                ..entry(0x7000_0004, 0)
            },
            entry(0x7000_0005, 0),
        ];
        let name = |id: ObjectId| {
            if id.0 == 0x7000_0005 {
                String::new()
            } else {
                format!("Thing {:x}", id.0)
            }
        };
        let ids: Vec<u32> = targets_of(&objects, |_| BlipKind::Item, name)
            .iter()
            .map(|b| b.id.0)
            .collect();
        assert_eq!(
            ids,
            [0x7000_0001, 0x7000_0002],
            "the door and the corpse only"
        );
    }

    #[test]
    fn the_player_s_mule_is_found_by_its_name_though_the_interface_hides_it() {
        use pyreal_client_contract::view::RadarEntry;
        use pyreal_primitives::ObjectId;
        let entry = |id: u32, bitfield: u32| RadarEntry {
            id: ObjectId(id),
            bitfield,
            in_world: true,
            ..RadarEntry::default()
        };
        let name = |id: ObjectId| match id.0 {
            1..=3 | 0x8000_0006 => "Tester's Mule".to_owned(),
            4 => "Borin's Mule".to_owned(),
            5 => "Tester's Vault".to_owned(),
            _ => String::new(),
        };
        let names = ["Tester's Mule".to_owned(), "Tester's Vault".to_owned()];
        // A player of that name is no mule, nor is one that has left the world.
        let objects = [
            RadarEntry {
                is_player: true,
                ..entry(1, 0)
            },
            RadarEntry {
                in_world: false,
                ..entry(2, 0)
            },
            entry(4, 0),
            entry(3, bits::UI_HIDDEN),
        ];
        assert_eq!(mule_near(&objects, &names, name), Some(ObjectId(3)));
        assert_eq!(mule_near(&objects[..3], &names, name), None);
        // In town it is the storage it opens; the fighter comes first where both stand.
        let town = [entry(4, 0), entry(5, 0)];
        assert_eq!(mule_near(&town, &names, name), Some(ObjectId(5)));
        let both = [entry(5, 0), entry(3, 0)];
        assert_eq!(mule_near(&both, &names, name), Some(ObjectId(3)));
        // DreamWeave describes the fighter as a player, with a creature's id.
        let fighter = RadarEntry {
            is_player: true,
            ..entry(0x8000_0006, 0)
        };
        let found = mule_near(&[entry(5, 0), fighter], &names, name);
        assert_eq!(found, Some(ObjectId(0x8000_0006)));
    }

    #[test]
    fn mules_and_summons_kept_off_the_radar_come_with_the_dungeon_map_s_marks() {
        use crate::ui::awareness::{classic_look, Mark};
        use pyreal_primitives::ObjectId;
        let thing = |id: u32, kind: BlipKind, name: &str| Blip {
            id: ObjectId(id),
            dx: 1.0,
            dy: 2.0,
            kind,
            colour: 0,
            shape: 0,
            name: name.into(),
        };
        let targets = [
            thing(1, BlipKind::Npc, "Tester's Mule"),
            thing(2, BlipKind::Creature, "Tester's Wisp"),
            thing(3, BlipKind::Npc, "Borin's Mule"),
            // The game's radar shows it already.
            thing(4, BlipKind::Creature, "Borin's Wisp"),
            // Nobody's, a player by the Mule's name, and a thing with an owner.
            thing(5, BlipKind::Creature, "Hidden Lurker"),
            thing(6, BlipKind::Player, "Tester's Mule"),
            thing(7, BlipKind::Item, "Borin's Chest"),
        ];
        let (me, borin) = (ObjectId(100), ObjectId(200));
        let near = |own_mule: Option<&str>| {
            pets_near(&targets, me, own_mule, |id| match id.0 {
                2 => Some(me),
                4 | 7 => Some(borin),
                _ => None,
            })
        };
        let pets = near(Some("Tester's Mule"));
        let mut sorted: Vec<(u32, bool)> = pets.iter().map(|(id, own)| (id.0, *own)).collect();
        sorted.sort_unstable();
        assert_eq!(sorted, [(1, true), (2, true), (3, false), (4, false)]);
        assert_eq!(
            near(None).len(),
            2,
            "a Mule by its name on DreamWeave alone"
        );

        let blips = [targets[3].clone()];
        let shown = radar_pets(
            &targets,
            &blips,
            &pets,
            &Default::default(),
            Some(ObjectId(2)),
        );
        let ids: Vec<u32> = shown.iter().map(|b| b.id.0).collect();
        assert_eq!(ids, [1, 2, 3]);
        for b in &shown {
            let (kind, mark) = match b.id.0 {
                2 => (BlipKind::Selected, Mark::Monster),
                _ => (BlipKind::Npc, Mark::Person),
            };
            let (shape, colour) = classic_look(mark);
            assert_eq!((b.kind, b.shape, b.colour), (kind, shape as u8, colour));
        }
    }

    #[test]
    fn a_selection_just_picked_up_is_not_marked_where_it_lay() {
        let coin = pyreal_primitives::ObjectId(0x8000_0042);
        let mut state = GameState {
            target: Some(Target {
                id: coin,
                ..Target::default()
            }),
            ..GameState::default()
        };
        assert_eq!(nameplate_candidates(&state), [coin], "on the ground");
        state.pack.push(crate::ui::game::Item {
            id: coin,
            ..crate::ui::game::Item::default()
        });
        assert!(nameplate_candidates(&state).is_empty(), "in the pack");
    }

    #[test]
    fn character_select_is_ready_only_after_the_data_update_and_its_progress_is_followed() {
        use crate::ui::game::ConnectPhase as P;
        use pyreal_client_contract::pregame::DddEvent as E;
        assert_eq!(connect_phase(&GamePhase::Connecting, false), P::Connecting);
        assert_eq!(connect_phase(&GamePhase::Patching, true), P::Updating);
        assert_eq!(connect_phase(&GamePhase::CharacterSelect, true), P::Loading);
        assert_eq!(connect_phase(&GamePhase::CharacterSelect, false), P::Ready);
        assert_eq!(
            connect_phase(&GamePhase::InWorld, true),
            P::Ready,
            "only before the world"
        );
        let mut p = PatchProgress::default();
        p.follow(&[E::PatchtimeInterrogation]);
        assert_eq!(p.shown(), None, "nothing said yet");
        p.follow(&[
            E::PatchtimeBegin { expected: 1000 },
            E::DataDownloaded { bytes: 300 },
        ]);
        p.follow(&[E::DataDownloaded { bytes: 200 }]);
        assert_eq!(p.shown(), Some((500, 1000)));
        p.follow(&[E::PatchtimeEnd]);
        assert_eq!(p.shown(), None, "done");
    }

    #[test]
    fn a_name_is_not_shown_across_the_line_between_indoors_and_outdoors_but_the_selection_s_is() {
        assert!(name_shown(true, Some((true, 5.0)), false));
        assert!(
            !name_shown(true, Some((false, 5.0)), false),
            "indoors, seen from outdoors"
        );
        assert!(
            !name_shown(false, Some((true, 5.0)), false),
            "outdoors, seen from indoors"
        );
        assert!(
            name_shown(false, Some((true, 5.0)), true),
            "the selection's"
        );
        assert!(name_shown(true, None, false), "no place known");
    }

    #[test]
    fn names_are_whole_out_to_36_meters_outdoors_and_20_indoors_and_gone_at_60_and_25() {
        let at = |d: f32, outside: bool| nearness(d, outside);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
        // Outdoors.
        assert!(near(at(1.0, true), 1.0));
        assert!(near(at(36.0, true), 1.0), "whole at 36 meters");
        assert!(near(at(48.0, true), 0.5), "half way at 48");
        assert!(near(at(60.0, true), 0.0), "gone at 60");
        assert!(near(at(70.0, true), 0.0));
        // Indoors.
        assert!(near(at(20.0, false), 1.0), "whole at 20 meters");
        assert!(near(at(22.5, false), 0.5), "half way at 22.5");
        assert!(near(at(25.0, false), 0.0), "gone at 25");
        assert!(near(at(36.0, false), 0.0));
        // Names are looked for as far as they can be seen anywhere, and no further than the
        // radar reaches.
        assert!(near(NAMEPLATE_RANGE, 60.0));
        assert!(NAME_FADE_OUTDOORS.gone <= pyreal_ui_logic::radar::radar_range(true));
        assert!(NAME_FADE_INDOORS.gone <= pyreal_ui_logic::radar::radar_range(false));
    }

    #[test]
    fn a_name_thirty_meters_away_is_whole_outdoors_and_gone_indoors() {
        use pyreal_primitives::ObjectId;
        #[derive(Debug)]
        struct Place(bool);
        impl GameView for Place {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Drudge Skulker")
            }
            fn player_outside(&self) -> bool {
                self.0
            }
        }
        let drudge = ObjectId(0x8000_0101);
        let state = GameState {
            blips: vec![crate::ui::game::Blip {
                id: drudge,
                dx: 0.0,
                dy: 30.0,
                kind: BlipKind::Creature,
                colour: 0,
                shape: 0,
                name: "Drudge Skulker".into(),
            }],
            ..GameState::default()
        };
        let projections = Projections::from([(
            drudge,
            pyreal_client_contract::target::Projection::OnScreen((900, 400, 940, 500)),
        )]);
        let nearness_at = |outside: bool| {
            let places = std::collections::BTreeMap::from([(drudge, (outside, 30.0))]);
            let plates = nameplates(
                &Place(outside),
                &state,
                &projections,
                &std::collections::BTreeMap::new(),
                &Tops::new(),
                &places,
            );
            plates.first().expect("the drudge is named").nearness
        };
        assert!((nearness_at(true) - 1.0).abs() < 1e-6, "outdoors: whole");
        assert!(nearness_at(false).abs() < 1e-6, "indoors: gone");
    }

    /// Names and marks overlap as the bodies they stand over do: the nearest to the camera is last,
    /// drawn over the rest, whatever order the radar has them in.
    #[test]
    fn the_nearest_name_is_drawn_over_the_ones_behind_it() {
        use pyreal_primitives::ObjectId;
        #[derive(Debug)]
        struct Town;
        impl GameView for Town {
            fn name(&self, _: ObjectId) -> Option<&str> {
                Some("Aun Laria")
            }
            fn player_outside(&self) -> bool {
                true
            }
        }
        let depths = [(1, 0.991), (2, 0.998), (3, 0.985), (4, 0.995)];
        let id = |n: u32| ObjectId(0x7000_0000 + n);
        let mut state = GameState {
            blips: depths
                .iter()
                .map(|&(n, _)| crate::ui::game::Blip {
                    id: id(n),
                    dx: 0.0,
                    dy: 10.0,
                    kind: BlipKind::Npc,
                    colour: 0,
                    shape: 0,
                    name: "Aun Laria".into(),
                })
                .collect(),
            ..GameState::default()
        };
        let on_screen = pyreal_client_contract::target::Projection::OnScreen((900, 400, 940, 500));
        let order = |state: &GameState| -> Vec<_> {
            nameplates(
                &Town,
                state,
                &depths.iter().map(|&(n, _)| (id(n), on_screen)).collect(),
                &std::collections::BTreeMap::new(),
                &depths
                    .iter()
                    .map(|&(n, z)| (id(n), (920.0, 400.0, Some(z))))
                    .collect(),
                &std::collections::BTreeMap::new(),
            )
            .iter()
            .map(|p| p.id)
            .collect()
        };
        assert_eq!(order(&state), [2, 4, 1, 3].map(id));
        // The selection's is over them all.
        state.target = Some(crate::ui::game::Target {
            id: id(4),
            ..Default::default()
        });
        assert_eq!(order(&state), [2, 1, 3, 4].map(id));
    }

    #[test]
    fn a_selected_door_corpse_or_ground_item_is_marked_though_the_radar_does_not_show_it() {
        let door = pyreal_primitives::ObjectId(0x7A9B_0001);
        let state = GameState {
            target: Some(Target {
                id: door,
                name: "Door".into(),
                label: String::new(),
                relation: crate::ui::game::Relation::Object,
                health: None,
                level: None,
                icon: None,
                look: None,
                loot: None,
            }),
            ..GameState::default()
        };
        assert_eq!(nameplate_candidates(&state), [door]);
    }

    #[test]
    fn a_skill_shows_its_enchanted_value_coloured_by_magic_but_not_by_vitae() {
        let entry = |level: i32, effective: i32, vitae: i32| SkillEntry {
            id: 6,
            name: "Melee Defense".into(),
            description: String::new(),
            icon: None,
            min_level: 1,
            sac: 3,
            level,
            effective,
            vitae,
            formula: Default::default(),
        };
        let adv = None;
        let buffed = skill_of(&entry(200, 235, 0), adv);
        assert_eq!(buffed.value, 235, "the value with the spells in force");
        assert_eq!(buffed.modifiers.colour(), 1, "green");
        assert_eq!(buffed.modifiers.lines(), ["200 (+35)"]);
        let lowered = skill_of(&entry(200, 180, 0), adv);
        assert_eq!(lowered.value, 180);
        assert_eq!(lowered.modifiers.colour(), 2, "red");
        assert_eq!(lowered.modifiers.lines(), ["200 (-20)"]);
        let plain = skill_of(&entry(200, 200, 0), adv);
        assert_eq!(plain.modifiers.colour(), 0);
        assert_eq!(plain.modifiers.lines(), ["200"]);
        // Vitae alone lowers the value but colours nothing; a buff under vitae is still a buff.
        let vitae = skill_of(&entry(200, 190, -10), adv);
        assert_eq!(vitae.value, 190);
        assert_eq!(vitae.modifiers.colour(), 0, "vitae alone is not a debuff");
        assert_eq!(vitae.modifiers.lines(), ["200", "Vitae: -10"]);
        let both = skill_of(&entry(200, 196, -10), adv);
        assert_eq!(both.modifiers.colour(), 1, "a +6 buff under a -10 vitae");
        assert_eq!(both.modifiers.lines(), ["200 (+6)", "Vitae: -10"]);
    }

    #[test]
    fn a_skill_shows_its_values_as_the_game_has_them_now_not_as_its_row_was_last_joined() {
        // The row still carries a vitae penalty the game has since cleared.
        let stale = SkillEntry {
            id: 6,
            name: "Melee Defense".into(),
            description: String::new(),
            icon: None,
            min_level: 1,
            sac: 3,
            level: 200,
            effective: 190,
            vitae: -10,
            formula: Default::default(),
        };
        let now = SkillAdvancement {
            level: 200,
            effective: 200,
            vitae: 0,
            cost_to_raise: 1234,
            ..SkillAdvancement::default()
        };
        let skill = skill_of(&stale, Some(now));
        assert_eq!(skill.value, 200);
        assert_eq!(
            skill.modifiers.lines(),
            ["200"],
            "no vitae line once it is cleared"
        );
        assert_eq!(skill.cost, 1234);
        // And a penalty the row has not caught up with yet is shown at once.
        let fresh = SkillEntry {
            vitae: 0,
            effective: 200,
            ..stale
        };
        let dead = SkillAdvancement {
            effective: 190,
            vitae: -10,
            ..now
        };
        assert_eq!(
            skill_of(&fresh, Some(dead)).modifiers.lines(),
            ["200", "Vitae: -10"]
        );
    }

    #[test]
    fn an_item_stays_on_cooldown_until_the_game_ends_the_cooldown_even_past_its_time() {
        use pyreal_client_contract::view::{GameView, SlotDecoration};
        /// A game holding one cooldown, `left` seconds from running out by its clock (none
        /// held when `None`).
        #[derive(Debug)]
        struct Held(Option<f64>);
        impl GameView for Held {
            fn cooldown_held(&self, cooldown_id: u32, _now: f64) -> Option<f64> {
                self.0.filter(|_| cooldown_id == 7)
            }
        }
        let d = SlotDecoration {
            cooldown_id: 7,
            cooldown_duration: 30.0,
            ..SlotDecoration::default()
        };
        assert_eq!(item_cooldown(&Held(Some(12.5)), &d), Some((12.5, 30.0)));
        assert_eq!(
            item_cooldown(&Held(Some(-0.8)), &d),
            Some((0.0, 30.0)),
            "its time run out by this clock, the game still holding it"
        );
        assert_eq!(item_cooldown(&Held(None), &d), None, "ended by the game");
        let none = SlotDecoration {
            cooldown_id: 0,
            ..d
        };
        assert_eq!(item_cooldown(&Held(Some(5.0)), &none), None, "no cooldown");
    }

    #[test]
    fn dreamweave_s_health_is_the_monsters_and_pets_and_the_selection_s_until_it_is_told() {
        use pyreal_client_model::World;
        use pyreal_primitives::ObjectId;
        let plate = |id: u32, kind| crate::ui::game::Nameplate {
            id: ObjectId(id),
            name: "Someone".into(),
            x: 0.0,
            y: 0.0,
            kind,
            selected: kind == BlipKind::Selected,
            bounds: crate::draw::Rect::default(),
            distance: None,
            nearness: 1.0,
        };
        let state = |relation, health| GameState {
            nameplates: vec![
                plate(1, BlipKind::Selected),
                plate(2, BlipKind::Creature),
                plate(3, BlipKind::Creature),
                plate(4, BlipKind::Npc),
                plate(5, BlipKind::Npc),
                plate(6, BlipKind::Player),
                plate(7, BlipKind::Fellow),
            ],
            pets_near: [(ObjectId(5), true)].into(),
            target: Some(Target {
                id: ObjectId(1),
                relation,
                health,
                ..Target::default()
            }),
            ..GameState::default()
        };
        let shares = |g: &GameState| {
            let mut all: Vec<_> = g.healths.iter().map(|(id, h)| (id.0, *h)).collect();
            all.sort_by_key(|(id, _)| *id);
            all
        };
        let mut model = World::new();
        // A server that has not answered: no share, and the selection's as the game has it.
        let mut g = state(Relation::Hostile, None);
        take_healths(&mut g, &model);
        assert!(!g.health_feed && g.healths.is_empty());
        assert_eq!(g.target.as_ref().and_then(|t| t.health), None);
        // The selection at 40 percent and the first monster at 25; nothing else is hurt.
        let snapshot = [
            1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 40, 2, 0, 0, 0, 25,
        ];
        assert!(model.server_feed.healths.receive_dreamweave(&snapshot));
        take_healths(&mut g, &model);
        assert!(!g.health_feed, "players have no bars");
        assert_eq!(shares(&g), [(1, 0.4), (2, 0.25), (3, 1.0), (5, 1.0)]);
        assert_eq!(g.target.as_ref().and_then(|t| t.health), Some(0.4));
        // The server's own answer for the selection comes first.
        let mut g = state(Relation::Engaged, Some(0.37));
        take_healths(&mut g, &model);
        assert_eq!(g.target.as_ref().and_then(|t| t.health), Some(0.37));
        // A player selected: neither a share nor a health from the feed.
        let mut g = state(Relation::Player, None);
        take_healths(&mut g, &model);
        assert_eq!(shares(&g), [(2, 0.25), (3, 1.0), (5, 1.0)]);
        assert_eq!(g.target.as_ref().and_then(|t| t.health), None);
        // A world with the health bars extension has everyone's, and leaves the selection's alone.
        model.healths.set_sent(true);
        model.healths.note(ObjectId(1), 0.5);
        let mut g = state(Relation::Hostile, None);
        take_healths(&mut g, &model);
        assert!(g.health_feed);
        assert_eq!((g.healths.len(), g.healths[&ObjectId(1)]), (7, 0.5));
        assert_eq!(g.target.as_ref().and_then(|t| t.health), None);
    }
}
