use super::*;

#[test]
fn appraisal_display_facts_survive_the_live_projection_and_snapshot() {
    use pyreal_client_contract::snapshot::GameSnapshot;
    use pyreal_client_model::{Weenie, World};
    use pyreal_protocol::{archive::PackedHash, types::appraisal::AppraisalProfile};
    let id = ObjectId(7);
    let mut world = World::new();
    world.tables.weenies.insert(id, Weenie::new(id));
    world.selected = Some(id);
    let mut profile = AppraisalProfile::default();
    profile.tables.ints = Some(PackedHash {
        table_size: 8,
        entries: vec![(0x2f, 0x820), (0xcc, 17), (0x2f, 999), (0xcc, 999)],
    });
    profile.tables.strings = Some(PackedHash {
        table_size: 8,
        entries: vec![(0x13, "Aluvian".into()), (0x13, "Later duplicate".into())],
    });
    profile.spell_book = Some(vec![5, 999999, 0x8000_0005]);
    world.appraisal.set(id, profile);
    let mut hud = Hud::new();
    hud.spell_table = Some(pyreal_assets::tables::SpellTable {
        id: pyreal_primitives::DataId(0x0e00_000e),
        spell_buckets: 1,
        spells: [(
            5,
            pyreal_assets::tables::SpellBase {
                name: String::new(),
                description: String::new(),
                school: 0,
                icon: 0,
                category: 0,
                bitfield: 0,
                base_mana: 0,
                base_range_constant: 0.0,
                base_range_mod: 0.0,
                power: 0,
                spell_economy_mod: 0.0,
                formula_version: 0,
                component_loss: 0.0,
                meta_spell_type: 0,
                meta_spell_id: 0,
                duration: None,
                portal_lifetime: None,
                raw_comps: [0; 8],
                comp_key: 0,
                comps: vec![],
                caster_effect: 0,
                target_effect: 0,
                fizzle_effect: 0,
                recovery_interval: 0.0,
                recovery_amount: 0.0,
                display_order: 0,
                non_component_target_type: 0,
                mana_mod: 0,
            },
        )]
        .into(),
        spellset_bucket_index: 0,
        spellsets: Default::default(),
    });
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    let live = view.appraisal(id).unwrap();
    let captured = GameSnapshot::from_view(&view).appraisal(id).unwrap();
    for facts in [&live, &captured] {
        assert_eq!(facts.attack_type, Some(0x820));
        assert_eq!(facts.elemental_damage_bonus, Some(17));
        assert_eq!(facts.activation_heritage.as_deref(), Some("Aluvian"));
        let spells = facts.magic.spells.as_ref().unwrap();
        assert_eq!(
            spells
                .iter()
                .map(|spell| spell.resolved)
                .collect::<Vec<_>>(),
            [true, false, true]
        );
        assert!(spells.iter().all(|spell| spell.name.is_empty()));
    }
    assert_eq!(live, captured);
    // The projection owns its strings and survives replacement of the cached tables.
    world.appraisal.set(id, AppraisalProfile::default());
    assert_eq!(live.activation_heritage.as_deref(), Some("Aluvian"));
    let empty = HudView {
        hud: &hud,
        world: &world,
    }
    .appraisal(id)
    .unwrap();
    assert_eq!(empty.attack_type, None);
    assert_eq!(empty.activation_heritage, None);
}

#[test]
fn an_appraisal_says_where_a_treasure_map_leads_only_with_both_its_coordinates() {
    use pyreal_client_model::{Weenie, World};
    use pyreal_protocol::{archive::PackedHash, types::appraisal::AppraisalProfile};
    let id = ObjectId(7);
    let mut world = World::new();
    world.tables.weenies.insert(id, Weenie::new(id));
    let hud = Hud::new();
    let mut leads_to = |entries: Vec<(u32, f64)>| {
        let mut profile = AppraisalProfile::default();
        profile.tables.floats = Some(PackedHash {
            table_size: 8,
            entries,
        });
        world.appraisal.set(id, profile);
        let world = &world;
        let view = HudView { hud: &hud, world };
        view.appraisal(id).unwrap().leads_to
    };
    let both = leads_to(vec![(9014, 10.5), (9015, -34.5)]);
    assert_eq!(both, Some((10.5, -34.5)));
    assert_eq!(leads_to(vec![(9014, 10.5)]), None);
    assert_eq!(leads_to(vec![(9015, -34.5)]), None);
    assert_eq!(leads_to(Vec::new()), None);
}

#[test]
fn oath_cost_reads_live_breaks_and_survives_the_snapshot() {
    use pyreal_client_contract::snapshot::GameSnapshot;
    use pyreal_client_model::{StatKey, StatType, StatValue, Weenie, World};
    let player = ObjectId(1);
    let mut world = World::new();
    world.player = Some(player);
    let mut row = Weenie::new(player);
    row.qualities = Some(pyreal_client_model::Qualities::new());
    row.qualities
        .as_mut()
        .unwrap()
        .set(StatKey::new(StatType::Int, 0x19), StatValue::Int(1));
    world.tables.weenies.insert(player, row);
    let mut hud = Hud::new();
    hud.player_desc_received = true;
    hud.xp_table = Some(pyreal_assets::tables::XpTable {
        id: pyreal_primitives::DataId(0x0e000018),
        attribute_xp: vec![],
        vital_xp: vec![],
        trained_xp: vec![],
        specialized_xp: vec![],
        level_xp: vec![0, 1000, 21000],
        level_credits: vec![0; 3],
    });
    for era in [
        pyreal_primitives::EraId::Infiltration,
        pyreal_primitives::EraId::Eor,
    ] {
        hud.era.era = era;
        for (breaks, expected) in [(-1, 0), (0, 0), (1, 1250)] {
            world
                .weenie_mut(player)
                .unwrap()
                .qualities
                .as_mut()
                .unwrap()
                .set(StatKey::new(StatType::Int, 0x84), StatValue::Int(breaks));
            let view = HudView {
                hud: &hud,
                world: &world,
            };
            let expected = (era == pyreal_primitives::EraId::Infiltration).then_some(expected);
            assert_eq!(view.oath_xp_cost(), expected);
            assert_eq!(GameSnapshot::from_view(&view).oath_xp_cost(), expected);
        }
    }
    hud.era.era = pyreal_primitives::EraId::Infiltration;
    world
        .weenie_mut(player)
        .unwrap()
        .qualities
        .as_mut()
        .unwrap()
        .set(StatKey::new(StatType::Int, 0x19), StatValue::Int(2));
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    assert_eq!(view.experience_header().unwrap().level_span, 0);
    assert_eq!(view.oath_xp_cost(), Some(6250));
    assert_eq!(GameSnapshot::from_view(&view).oath_xp_cost(), Some(6250));
}

/// A custom server's own properties read by number, and one it has not sent is absent.
#[test]
fn the_character_s_own_properties_read_by_number_once_sent() {
    use pyreal_client_model::{Qualities, StatKey, StatType, StatValue, Weenie, World};
    let player = ObjectId(1);
    let mut world = World::new();
    world.player = Some(player);
    let mut own = Qualities::new();
    own.set(StatKey::new(StatType::Int, 9043), StatValue::Int(7));
    let banked = StatValue::Int64(5_000_000_000);
    own.set(StatKey::new(StatType::Int64, 9004), banked);
    let bounty = StatValue::Str("Olthoi".into());
    own.set(StatKey::new(StatType::String, 57702), bounty);
    let mut row = Weenie::new(player);
    row.qualities = Some(own);
    world.tables.weenies.insert(player, row);
    let mut hud = Hud::new();
    let view = |hud: &Hud| {
        let view = HudView { hud, world: &world };
        (
            view.own_int(9043),
            view.own_int64(9004),
            view.own_string(57702),
        )
    };
    assert_eq!(view(&hud), (None, None, None), "not described yet");
    hud.player_desc_received = true;
    let want = (Some(7), Some(5_000_000_000), Some("Olthoi".to_owned()));
    assert_eq!(view(&hud), want);
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    assert_eq!(view.own_int64(9043), None, "another kind of property");
    assert_eq!(view.own_int64(9005), None);
}

/// The era every front end reads comes from the world's own tables: February 2005's 126
/// levels and 36 skills (the old weapon skills), the end of retail's 275 levels and its
/// consolidated skills. The era itself is the server's when it announced one, else the dats'.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail and February 2005 dats: --features retail-dats"
)]
fn the_era_view_reads_the_worlds_level_cap_and_skills() {
    let world = pyreal_client_model::World::default();
    let old = pyreal_dat::testing::open_classic_store_or_fail();
    let mut h = Hud::new();
    h.load_tables(&old, &world);
    let v = HudView {
        hud: &h,
        world: &world,
    };
    let era = GameView::era(&v).expect("a world");
    assert!(era.before_throne_of_destiny());
    assert_eq!(era.level_cap, 126);
    assert_eq!(era.skills.len(), 36);
    assert!(
        era.has_skill(11) && !era.has_skill(44),
        "Sword, not Heavy Weapons"
    );
    assert_eq!(
        era.era,
        pyreal_primitives::EraId::Infiltration,
        "read from the dats"
    );
    assert!(!era.features().ratings && !era.features().luminance);

    // The server's announcement wins over the files.
    let mut h = Hud::new();
    h.era.era = pyreal_primitives::EraId::Eor;
    h.era.era_announced = true;
    h.load_tables(&old, &world);
    assert_eq!(h.era.era, pyreal_primitives::EraId::Eor);
    assert!(h.era.features().ratings);

    let later = pyreal_dat::testing::open_store_or_fail();
    let mut h = Hud::new();
    h.load_tables(&later, &world);
    assert!(!h.era.before_throne_of_destiny());
    assert_eq!(h.era.level_cap, 275);
    assert!(h.era.has_skill(44), "Heavy Weapons");
    assert_eq!(h.era.era, pyreal_primitives::EraId::Eor);
}

/// Oracle: the coordinate conversion checked against the live retail read-out —
/// **42.2N, 33.8E** while standing in Holtburg, which is
/// landblock `0xA9B4`.
#[test]
fn the_coordinate_read_out_matches_the_live_retail_value_over_holtburg() {
    // The cell the headless run stands in, `0xA9B40025`: block 0xA9/0xB4, cell index 0x25.
    let c = pyreal_primitives::CellId(0xA9B4_0025);
    let (n, e) = player_coords(c).expect("Holtburg's cell is a valid lcoord");
    // block y 0xB4 = 180 -> ly = 1440 + (0x25-1)%8 = 1444 -> (1444-1024)*0.1+0.5 = 42.5
    // block x 0xA9 = 169 -> lx = 1352 + (0x25-1)/8 = 1356 -> (1356-1024)*0.1+0.5 = 33.7
    assert!((n - 42.5).abs() < 0.001, "north was {n}");
    assert!((e - 33.7).abs() < 0.001, "east was {e}");
    // The retail read-out over the same town is 42.2N, 33.8E: the same tenth-scale, within the
    // few cells a player moves. What is asserted here is the formula and the axis order — a
    // swap would put 33.x first, and the retail line puts 42.x first.
    assert!(n > e, "N/S is the first coordinate");

    // A cell id `gid_to_lcoord` rejects is the player-coordinates query returning false.
    assert_eq!(player_coords(pyreal_primitives::CellId(0)), None);
}

/// Oracle: — the array is indexed by
/// `windowID − 1`, so row 0 is window 1 and the main chat window (id 8) is row 7.
#[test]
fn the_placement_array_is_indexed_by_window_id_minus_one() {
    use pyreal_protocol::property::{BaseProperty, PackObjPropertyCollection};

    let row = |visible: bool, x: i32| {
        let mut c = PropertyCollection::default();
        c.entries.push((
            placement::VISIBILITY,
            BaseProperty {
                name: placement::VISIBILITY,
                value: Some(BasePropertyValue::Bool(visible)),
            },
        ));
        c.entries.push((
            placement::X,
            BaseProperty {
                name: placement::X,
                value: Some(BasePropertyValue::Integer(x)),
            },
        ));
        BaseProperty {
            name: placement::ARRAY,
            value: Some(BasePropertyValue::Struct(c)),
        }
    };

    let mut props = PropertyCollection::default();
    props.entries.push((
        placement::ARRAY,
        BaseProperty {
            name: placement::ARRAY,
            value: Some(BasePropertyValue::Array(vec![
                row(false, 10),
                row(false, 20),
                row(false, 30),
                row(false, 40),
                row(false, 50),
                row(false, 60),
                row(false, 70),
                row(true, 80),
            ])),
        },
    ));
    let m = PlayerModule {
        option_flags: pyreal_protocol::login::player_module_flags::GAMEPLAY_OPTIONS,
        gameplay_options: Some(PackObjPropertyCollection {
            version: PackObjPropertyCollection::CORE_VERSION,
            properties: props,
        }),
        ..PlayerModule::default()
    };

    let p = decode_placements(&m);
    assert_eq!(p.rows.len(), 8);
    // Window 8 is the main chat window (`chat::interface::window::MAIN`), and it is row 7.
    let main = p
        .get(pyreal_client_contract::chat::interface::window::MAIN)
        .expect("window 8");
    assert_eq!(main.visible, Some(true));
    assert_eq!(main.x, Some(80));
    // Window 1 is row 0, and window 0 does not exist.
    assert_eq!(p.get(1).and_then(|r| r.x), Some(10));
    assert!(p.get(0).is_none());
    assert!(p.get(9).is_none());
}

/// Oracle: the module's own tolerance contract — a `PlayerModule` with no gameplay-options
/// section decodes to an empty placement table rather than failing, which is
/// the chat-window option query returning false for every window and the layout's own values standing.
#[test]
fn a_player_module_with_no_gameplay_options_places_nothing() {
    let p = decode_placements(&PlayerModule::default());
    assert!(p.rows.is_empty());
}

/// `SideBySideVitals` — `options_` bit 21.
const SIDE_BY_SIDE: u32 = 0x0020_0000;

/// The `PlayerOption` ordinal for Side-by-Side Vitals, taken through the same bridge
/// `interaction.rs`'s `SetPlayerOption` arm takes rather than restated as a literal.
fn side_by_side_ordinal() -> usize {
    option_ordinal(pyreal_client_contract::PlayerOption::SideBySideVitals)
}

fn hud_with(options: u32, options2: u32) -> (Hud, pyreal_client_model::World) {
    let m = PlayerModule {
        options,
        options2,
        ..PlayerModule::default()
    };
    let mut h = Hud::new();
    h.player_module = Some(m.clone());
    let mut w = pyreal_client_model::World::new();
    w.player_system.apply_player_module(&m);
    (h, w)
}

/// The applied latch moves when side by side vitals moves.
#[test]
fn the_applied_latch_moves_when_side_by_side_vitals_moves() {
    let (h, mut w) = hud_with(0, 0);
    let off = h.applied_key(&w, 7, Some(SIDE_BY_SIDE));
    assert!(
        !off.side_by_side_vitals,
        "bit 21 is clear in an all-zero options word"
    );

    // The player ticks Side-by-Side Vitals on the Character Options page. Nothing else about
    // the screen or the placements changes.
    let change = w.player_system.set_option(
        side_by_side_ordinal(),
        true,
        pyreal_primitives::ServerTime(0.0),
    );
    assert!(change.moved(), "the tick moved no bit at all");
    let on = h.applied_key(&w, 7, Some(SIDE_BY_SIDE));
    assert!(on.side_by_side_vitals);
    assert_ne!(
        off, on,
        "the latch cannot see the option it applies, so it will freeze"
    );
    assert_eq!(
        on.screen_serial, off.screen_serial,
        "the screen was not rebuilt"
    );
}

/// The tick moves the word option bit reads and the login blob copy does not.
#[test]
fn the_tick_moves_the_word_option_bit_reads_and_the_login_blob_copy_does_not() {
    // Arm 1 — the player's own tick, and only it. `Hud::player_module` is left at login's
    // all-zero word, so a reader on that copy answers `false` and this fails.
    let (h, mut w) = hud_with(0, 0);
    w.player_system.set_option(
        side_by_side_ordinal(),
        true,
        pyreal_primitives::ServerTime(0.0),
    );
    assert_eq!(
        h.player_module.as_ref().expect("a module").options & SIDE_BY_SIDE,
        0,
        "the tick did not reach the login blob's copy -- that is the premise, not the defect"
    );
    assert!(
        h.option_bit(&w, Some(SIDE_BY_SIDE)),
        "a player tick must reach option_bit, not merely character_option"
    );
    assert_eq!(
        character_option(&w, pyreal_client_contract::PlayerOption::SideBySideVitals),
        Some(true),
        "and the two accessors must answer from one word"
    );

    // Arm 2 — the login blob's copy moved on its own, which is what a stale reader would
    // follow. There is one option word now, and this is not it.
    let (mut h, w) = hud_with(0, 0);
    h.player_module.as_mut().expect("a module").options = u32::MAX;
    assert!(
        !h.option_bit(&w, Some(SIDE_BY_SIDE)),
        "option_bit is reading Hud::player_module again: see its own note"
    );
}

/// With no player description every option bit is false.
#[test]
fn with_no_player_description_every_option_bit_is_false() {
    let h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    // The model word can be non-zero before a description lands: `Options::default()` is
    // the default character-option word. The gate is the *module*, not the word.
    w.player_system.options.options = u32::MAX;
    assert!(w.player_system.module.is_none());
    assert!(!h.option_bit(&w, Some(SIDE_BY_SIDE)));
    assert_eq!(
        character_option(&w, pyreal_client_contract::PlayerOption::SideBySideVitals),
        None
    );
}

/// With the production constant the latch follows the option.
#[test]
fn with_the_production_constant_the_latch_follows_the_option() {
    let (h, mut w) = hud_with(0, 0);
    let off = h.applied_key(&w, 7, character_option::SIDE_BY_SIDE_VITALS);
    assert!(
        !off.side_by_side_vitals,
        "bit 21 is clear in an all-zero options word"
    );
    // The player's own tick, through the same bridge `interaction.rs`'s arm uses.
    w.player_system.set_option(
        side_by_side_ordinal(),
        true,
        pyreal_primitives::ServerTime(0.0),
    );
    let on = h.applied_key(&w, 7, character_option::SIDE_BY_SIDE_VITALS);
    assert!(
        on.side_by_side_vitals,
        "the production constant must read the option"
    );
    assert_ne!(
        off, on,
        "the pass is gated on this key: if it cannot move, ticking the row changes nothing on \
             screen until the next screen rebuild"
    );
    assert_eq!(
        on.screen_serial, off.screen_serial,
        "the screen was not rebuilt"
    );
    assert_eq!(
        character_option::SIDE_BY_SIDE_VITALS,
        Some(0x0020_0000),
        "side-by-side vitals is `options_ >> 0x15 & 1`"
    );
}

/// The bulk of what the pass applies. The original two writers were the `0x0013` arm and
/// session-end reset. Local numeric placement writes now also mirror this cache, explicitly
/// updating the applied key because their retail notice does not reseed the screen. An
/// arbitrary placement replacement still invalidates the key, as this test demonstrates.
#[test]
fn the_applied_latch_moves_when_the_placements_move() {
    let (mut h, w) = hud_with(0, 0);
    let before = h.applied_key(&w, 7, character_option::SIDE_BY_SIDE_VITALS);
    h.placements.set(
        pyreal_client_contract::chat::interface::window::MAIN,
        pyreal_client_contract::floaty::WindowPlacement {
            visible: Some(true),
            ..pyreal_client_contract::floaty::WindowPlacement::default()
        },
    );
    assert_ne!(
        before,
        h.applied_key(&w, 7, character_option::SIDE_BY_SIDE_VITALS)
    );
    // And the screen serial, which is the term the latch has always carried.
    assert_ne!(
        h.applied_key(&w, 7, character_option::SIDE_BY_SIDE_VITALS),
        h.applied_key(&w, 8, character_option::SIDE_BY_SIDE_VITALS)
    );
}

/// **The declared exclusion, asserted so it cannot be reversed by accident.** `lock_ui` is the
/// third thing the pass applies and is deliberately *not* in the key: its visible mirror flows
/// screen → HUD (`Hud::set_lock_ui` runs after the pass), so a toggle would otherwise make
/// the next frame a re-seed frame and re-assert every window's stored visibility over whatever
/// the player had since changed. If somebody adds it, this fails and they have to read the note
/// on [`AppliedKey`] before deciding.
#[test]
fn lock_ui_is_deliberately_not_in_the_applied_latch() {
    let (mut h, w) = hud_with(0, 0);
    let before = h.applied_key(&w, 7, character_option::SIDE_BY_SIDE_VITALS);
    h.set_lock_ui(true);
    assert!(
        h.lock_ui(),
        "the padlock did not go up, so this asserts nothing"
    );
    assert_eq!(h.stats.lock_ui_writes, 1);
    assert_eq!(
        before,
        h.applied_key(&w, 7, character_option::SIDE_BY_SIDE_VITALS),
        "lock_ui entered the latch: see AppliedKey's note before allowing this"
    );
}

/// The padlock hud mirror preserves neighboring options2 bits.
#[test]
fn the_padlock_hud_mirror_preserves_neighboring_options2_bits() {
    let (mut h, _w) = hud_with(0, 0);
    h.player_module.as_mut().expect("a module").options2 |= 0x0200_0000;
    h.set_lock_ui(true);
    assert!(h.lock_ui(), "the padlock went up in the HUD's copy");
    assert_eq!(
        h.player_module.as_ref().expect("a module").options2 & 0x0200_0000,
        0x0200_0000,
        "the neighboring options2 bit survives the lock mirror"
    );
}

/// One `SessionEvent::UiEvent` carrying `m`, shaped as `Session::dispatch` shapes it: the
/// opcode dword and then the body.
fn ui_event<M: pyreal_protocol::Message>(m: &M) -> SessionEvent {
    let mut blob = M::OPCODE.0.to_le_bytes().to_vec();
    blob.extend(pyreal_protocol::write_body(m).expect("a synthetic message encodes"));
    SessionEvent::UiEvent {
        opcode: M::OPCODE,
        blob,
    }
}

/// The title table message keeps its list and not only the display title.
#[test]
fn the_title_table_message_keeps_its_list_and_not_only_the_display_title() {
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    let m = pyreal_protocol::social::CharacterTitlesMessage {
        version: 1,
        display_title: 34,
        titles: vec![1, 34, 87],
    };
    let _ = h.apply_events(&[ui_event(&m)], &mut w);
    assert_eq!(h.display_title, 34, "the header's title id still arrives");
    assert_eq!(
        w.player_system.social.titles,
        vec![1, 34, 87],
        "the title list survives the handler -- this is what the Titles tab draws"
    );
    assert_eq!(w.player_system.social.display_title, 34);
    assert_eq!(h.stats.undecodable, 0);
}

/// Oracle: adding a character title always inserts it, then optionally makes it the display title.
///
/// The **add is unconditional**; only the display move is gated. The panel's own
/// add-title and set-display-title handlers
/// both walk the title list for the id first and insert only when it is absent,
/// which is the dedupe below.
#[test]
fn add_or_set_character_title_appends_to_the_list_whether_or_not_it_becomes_the_display() {
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    let table = pyreal_protocol::social::CharacterTitlesMessage {
        version: 1,
        display_title: 34,
        titles: vec![34],
    };
    let quiet = pyreal_protocol::social::SocialAddOrSetCharacterTitle {
        new_title: 12,
        set_as_display_title: 0,
    };
    let loud = pyreal_protocol::social::SocialAddOrSetCharacterTitle {
        new_title: 99,
        set_as_display_title: 1,
    };
    let again = pyreal_protocol::social::SocialAddOrSetCharacterTitle {
        new_title: 12,
        set_as_display_title: 0,
    };
    let _ = h.apply_events(
        &[
            ui_event(&table),
            ui_event(&quiet),
            ui_event(&loud),
            ui_event(&again),
        ],
        &mut w,
    );
    assert_eq!(
        w.player_system.social.titles,
        vec![34, 12, 99],
        "every earned title is on the list, once, in arrival order"
    );
    assert_eq!(
        h.display_title, 99,
        "and only the flagged one moved the header"
    );
    assert_eq!(w.player_system.social.display_title, 99);
}

/// The death tag decides a system line's fate by the hear-PK-deaths option alone.
#[test]
fn the_pk_death_filter_drops_or_strips_only_a_tagged_line() {
    assert_eq!(
        pk_death_filter("You have entered the Trade channel.", false),
        PkDeathLine::Untagged
    );
    assert_eq!(
        pk_death_filter("[PKDe]Lark was slain by Wren!", false),
        PkDeathLine::Dropped
    );
    assert_eq!(
        pk_death_filter("[PKDe]Lark was slain by Wren!", true),
        PkDeathLine::Stripped("Lark was slain by Wren!".into())
    );
    // Anywhere in the line, every copy, and nothing else touched.
    assert_eq!(
        pk_death_filter("Lark [PKDe]was slain [PKDe]", true),
        PkDeathLine::Stripped("Lark was slain ".into())
    );
    // The tag is matched exactly, case and all.
    assert_eq!(pk_death_filter("[pkde]Lark", false), PkDeathLine::Untagged);
}

/// End to end through the `0xF7E0` arm: heard by default with the tag gone, and not drawn at
/// all once the player turns the option off; an untagged line is drawn either way.
#[test]
fn a_pk_death_broadcast_is_heard_stripped_by_default_and_dropped_when_the_option_is_off() {
    use pyreal_client_model::player::options::option::HEAR_PK_DEATHS;
    let line = |text: &str| pyreal_protocol::comms::CommunicationTextboxString {
        text: text.into(),
        text_type: 0,
    };
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    assert!(w.player_system.options.hear_pk_deaths(), "on by default");
    let got = h.apply_events(&[ui_event(&line("[PKDe]Lark was slain by Wren!"))], &mut w);
    let bodies: Vec<&str> = got.iter().map(|m| m.body.as_str()).collect();
    assert_eq!(bodies, vec!["Lark was slain by Wren!"]);

    w.player_system
        .set_option(HEAR_PK_DEATHS, false, pyreal_primitives::ServerTime(0.0));
    let got = h.apply_events(
        &[
            ui_event(&line("[PKDe]Lark was slain by Wren!")),
            ui_event(&line("You feel refreshed.")),
        ],
        &mut w,
    );
    let bodies: Vec<&str> = got.iter().map(|m| m.body.as_str()).collect();
    assert_eq!(bodies, vec!["You feel refreshed."]);
    assert_eq!(h.stats.textbox_pk_deaths_dropped, 1);
    assert_eq!(h.stats.textbox_lines_squelched, 0);
}

/// Event `0x0317` draws its one string exactly as `0x02EB` does: chat type `0x1A`, no prefix,
/// window 0.
#[test]
fn event_0317_is_drawn_as_a_transient_line() {
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    let got = h.apply_events(
        &[
            ui_event(&pyreal_protocol::comms::CommunicationTransientString0317 {
                text: "The chest is locked.".into(),
            }),
            ui_event(&pyreal_protocol::comms::CommunicationTransientString {
                text: "The chest is locked.".into(),
            }),
        ],
        &mut w,
    );
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], got[1], "both events draw the same line");
    assert_eq!(got[0].body, "The chest is locked.");
    assert_eq!(got[0].ty, 0x1A);
    assert_eq!(h.stats.undecodable, 0);
}

#[test]
fn where_an_item_can_be_worn_reaches_the_interface_live_and_in_a_snapshot() {
    use pyreal_client_contract::snapshot::GameSnapshot;
    use pyreal_client_model::{Weenie, World};
    let (sword, gem) = (ObjectId(7), ObjectId(8));
    let mut world = World::new();
    let mut w = Weenie::new(sword);
    // Wielded in the main hand.
    w.pwd.valid_locations = Some(0x0010_0000);
    world.tables.weenies.insert(sword, w);
    world.tables.weenies.insert(gem, Weenie::new(gem));
    // The snapshot keeps the objects an interface is looking at: the selection among them.
    world.selected = Some(sword);
    let hud = Hud::new();
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    assert_eq!(view.equip_locations(sword), 0x0010_0000);
    assert_eq!(view.equip_locations(gem), 0, "a gem is not worn");
    assert_eq!(view.equip_locations(ObjectId(99)), 0, "nor what is unknown");
    let captured = GameSnapshot::from_view(&view);
    assert_eq!(captured.equip_locations(sword), 0x0010_0000);
}

#[test]
fn a_selected_stack_reads_counted_and_in_the_plural_live_and_in_a_snapshot() {
    use pyreal_client_contract::snapshot::GameSnapshot;
    use pyreal_client_model::{Weenie, World};
    let (arrows, bars, sword) = (ObjectId(7), ObjectId(8), ObjectId(9));
    let mut world = World::new();
    let mut add = |id, name: &str, stack, material| {
        let mut w = Weenie::new(id);
        w.pwd.name = name.into();
        w.pwd.stack_size = stack;
        w.pwd.material_type = material;
        world.tables.weenies.insert(id, w);
    };
    add(arrows, "Arrow", Some(25), None);
    add(bars, "Bar", Some(3), Some(57));
    add(sword, "Sword", None, None);
    world.selected = Some(arrows);
    let mut hud = Hud::new();
    hud.material_names = Some(pyreal_assets::DidMapper {
        id: MATERIAL_TYPE_NAMES,
        enum_to_id: Vec::new(),
        enum_to_name: vec![(57, "Bronze".into())],
        enum_to_id_internal: Vec::new(),
        enum_to_name_internal: Vec::new(),
    });
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    let line = |id| view.selected_name(id);
    assert_eq!(line(arrows).as_deref(), Some("25 Arrows"));
    assert_eq!(line(bars).as_deref(), Some("3 Bronze Bars"));
    assert_eq!(line(sword).as_deref(), Some("Sword"));
    assert_eq!(line(ObjectId(99)), None);
    let captured = GameSnapshot::from_view(&view);
    assert_eq!(captured.selected_name(arrows).as_deref(), Some("25 Arrows"));
}

#[test]
fn what_a_missile_weapon_shoots_reaches_the_interface_live_and_in_a_snapshot() {
    use pyreal_client_contract::snapshot::GameSnapshot;
    use pyreal_client_model::{Weenie, World};
    let (bow, axe) = (ObjectId(7), ObjectId(8));
    let mut world = World::new();
    let mut w = Weenie::new(bow);
    // A bow shoots arrows; a throwing axe is its own ammunition and has no ammo type.
    w.pwd.ammo_type = Some(1);
    world.tables.weenies.insert(bow, w);
    world.tables.weenies.insert(axe, Weenie::new(axe));
    world.selected = Some(bow);
    let hud = Hud::new();
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    assert_eq!(view.ammo_type(bow), 1);
    assert_eq!(view.ammo_type(axe), 0);
    assert_eq!(view.ammo_type(ObjectId(99)), 0, "nor what is unknown");
    let captured = GameSnapshot::from_view(&view);
    assert_eq!(captured.ammo_type(bow), 1);
}

#[test]
fn an_appraised_attuned_item_reads_as_attuned_live_and_in_a_snapshot() {
    use pyreal_client_contract::snapshot::GameSnapshot;
    use pyreal_client_model::{Weenie, World};
    use pyreal_protocol::{archive::PackedHash, types::appraisal::AppraisalProfile};
    let (bound, plain) = (ObjectId(7), ObjectId(8));
    let mut world = World::new();
    world.tables.weenies.insert(bound, Weenie::new(bound));
    world.tables.weenies.insert(plain, Weenie::new(plain));
    let mut profile = AppraisalProfile::default();
    profile.tables.ints = Some(PackedHash {
        table_size: 8,
        entries: vec![(0x72, 1)],
    });
    world.appraisal.set(bound, profile);
    world.selected = Some(bound);
    let hud = Hud::new();
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    assert!(view.item_attuned(bound));
    assert!(
        !view.item_attuned(plain),
        "not appraised: not known to be attuned"
    );
    assert!(GameSnapshot::from_view(&view).item_attuned(bound));
}

#[test]
fn an_item_s_cooldown_is_held_from_the_player_s_registry_until_the_server_removes_it() {
    use pyreal_client_model::{Weenie, World};
    use pyreal_protocol::types::qualities::StatMod;
    use pyreal_rules::enchant::{ench_type, Enchantment};
    let player = ObjectId(1);
    let mut world = World::new();
    world.player = Some(player);
    let mut qualities = pyreal_client_model::Qualities::new();
    // Cooldown 7, thirty seconds long, arrived at t = 100.
    assert!(qualities.enchantments.update_enchantment(Enchantment {
        id: 0x0001_8007,
        spell_category: 0x8000,
        power_level: 0,
        start_time: 100.0,
        duration: 30.0,
        caster: ObjectId(9),
        degrade_modifier: 0.0,
        degrade_limit: -666.0,
        last_time_degraded: 100.0,
        smod: StatMod {
            kind: ench_type::COOLDOWN,
            key: 0,
            value: 0.0,
        },
        spell_set_id: None,
    }));
    let mut row = Weenie::new(player);
    row.qualities = Some(qualities);
    world.tables.weenies.insert(player, row);
    let mut hud = Hud::new();
    hud.player_desc_received = true;
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    assert_eq!(view.cooldown_held(7, 110.0), Some(20.0));
    assert_eq!(
        view.cooldown_remaining(7, 131.0),
        None,
        "run out by this clock"
    );
    assert_eq!(view.cooldown_held(7, 131.0), Some(-1.0), "but still held");
    assert_eq!(view.cooldown_held(8, 110.0), None, "another cooldown");
    world
        .player_qualities_mut()
        .unwrap()
        .enchantments
        .remove_enchantment(0x0001_8007);
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    assert_eq!(view.cooldown_held(7, 131.0), None, "removed by the server");
}

///
/// Oracle: the retail creature-type names. The dat spells a fire elemental `Fire_Elemental`; the
/// creature pane, the slayer line and the heritage line all read it `Fire Elemental`.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_creature_type_is_named_with_a_space_where_the_dat_spells_an_underscore() {
    use pyreal_client_model::{Weenie, World};
    use pyreal_protocol::{archive::PackedHash, types::appraisal::AppraisalProfile};
    const FIRE_ELEMENTAL: i32 = 38;
    let store = pyreal_dat::testing::open_store_or_fail();
    let id = ObjectId(7);
    let mut world = World::new();
    world.tables.weenies.insert(id, Weenie::new(id));
    let mut hud = Hud::new();
    hud.load_tables(&store, &world);
    let spelled = hud
        .creature_type_names
        .as_ref()
        .and_then(|m| m.id_to_string.iter().find(|(k, _)| *k == 38))
        .map(|(_, v)| v.clone());
    assert_eq!(spelled.as_deref(), Some("Fire_Elemental"), "the premise");
    let mut profile = AppraisalProfile {
        creature_profile: Some(Default::default()),
        ..AppraisalProfile::default()
    };
    profile.tables.ints = Some(PackedHash {
        table_size: 8,
        entries: vec![(2, FIRE_ELEMENTAL), (0xA6, FIRE_ELEMENTAL)],
    });
    world.appraisal.set(id, profile);
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    let a = view.appraisal(id).expect("an appraisal");
    assert_eq!(a.creature_display_name.as_deref(), Some("Fire Elemental"));
    assert_eq!(
        a.special.slayer,
        Some((FIRE_ELEMENTAL, "Fire Elemental".into()))
    );
    assert_eq!(a.gender_heritage_display.as_deref(), Some("Fire Elemental"));
}

/// A tell from `sender` under `name`, addressed to the player `me`.
fn a_tell_to(me: ObjectId, sender: u32, name: &str, message: &str) -> SessionEvent {
    ui_event(&pyreal_protocol::comms::CommunicationHearDirectSpeech {
        message: message.into(),
        sender_name: name.into(),
        sender_id: ObjectId(sender),
        target_id: me,
        text_type: pyreal_client_model::chat::text_type::SPEECH_DIRECT,
        secret_flags: 0,
    })
}

/// A HUD with a player in the world, which every tell needs to be drawn at all.
fn a_hud_with_a_player(me: ObjectId) -> (Hud, pyreal_client_model::World) {
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    let _ = h.apply_events(&[SessionEvent::PlayerCreated(me)], &mut w);
    h.player_body = true;
    (h, w)
}

/// The stand-in id a world gives a network channel in these tests.
const CHANNEL_ID: u32 = 0x6000_0007;

/// A Dereth Network channel's tell is drawn as a channel line in the channel color, the speaker
/// named and clickable, and a reply still goes to the channel by its id.
#[test]
fn a_network_channels_tell_is_drawn_as_a_channel_line_and_a_reply_goes_to_the_channel() {
    let me = ObjectId(0x5000_0001);
    let (mut h, mut w) = a_hud_with_a_player(me);
    let got = h.apply_events(
        &[a_tell_to(
            me,
            CHANNEL_ID,
            "group@channel",
            "Person@world: bro",
        )],
        &mut w,
    );
    assert_eq!(got.len(), 1);
    assert_eq!(
        got[0].body,
        "[group] <Tell:IIDString:0:Person@world>Person@world<\\Tell> says, \"bro\""
    );
    assert_eq!(
        u32::from(got[0].ty),
        pyreal_client_model::chat::text_type::CHANNEL
    );
    assert_eq!(w.chat.last_teller, Some(ObjectId(CHANNEL_ID)));
    assert_eq!(
        w.chat.reply_targets().last_teller.as_deref(),
        Some("group@channel")
    );
    assert_eq!(
        w.chat.do_reply("hi all"),
        pyreal_client_model::chat::TellOutcome::ById {
            message: "hi all".into(),
            target: ObjectId(CHANNEL_ID),
        },
        "@reply tells the channel by its id"
    );
}

/// An ordinary tell, a stand-in sender whose name is not a channel's, and a channel's name from a
/// sender without a stand-in id all stay tells, word for word.
#[test]
fn only_a_stand_in_sender_named_as_a_channel_is_drawn_as_a_channel_line() {
    let me = ObjectId(0x5000_0001);
    for (sender, name, text) in [
        (0x5000_0002, "Alba", "hello"),
        (CHANNEL_ID, "Bob@coldeve", "Person@world: bro"),
        (0x5000_0002, "group@channel", "Person@world: bro"),
        (0x7000_0000, "group@channel", "Person@world: bro"),
    ] {
        let (mut h, mut w) = a_hud_with_a_player(me);
        let got = h.apply_events(&[a_tell_to(me, sender, name, text)], &mut w);
        assert_eq!(got.len(), 1, "{name}");
        assert!(
            got[0].body.contains(name) && got[0].body.ends_with(&format!(" tells you, \"{text}\"")),
            "{name} from {sender:#x}: {}",
            got[0].body
        );
        assert_eq!(
            u32::from(got[0].ty),
            pyreal_client_model::chat::text_type::SPEECH_DIRECT,
            "{name}"
        );
    }
}

/// The world's echo of a line told to a network channel is drawn as the player's own channel
/// line; an echo of a tell to a character is left as it came.
#[test]
fn the_echo_of_a_line_told_to_a_network_channel_reads_as_the_players_own_channel_line() {
    let echo = |text: &str| {
        ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
            text: text.into(),
            text_type: pyreal_client_model::chat::text_type::SPEECH_DIRECT_SEND,
        })
    };
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    let got = h.apply_events(
        &[
            echo("You tell group@channel, \"bro\""),
            echo("You tell Alba, \"hello\""),
        ],
        &mut w,
    );
    let drawn: Vec<(u32, &str)> = got
        .iter()
        .map(|m| (u32::from(m.ty), m.body.as_str()))
        .collect();
    assert_eq!(
        drawn,
        vec![
            (
                pyreal_client_model::chat::text_type::CHANNEL_SEND,
                "[group] You say, \"bro\""
            ),
            (
                pyreal_client_model::chat::text_type::SPEECH_DIRECT_SEND,
                "You tell Alba, \"hello\""
            ),
        ]
    );
}

/// The channel line's own composition: a text without the speaker's address is drawn whole, and
/// the channel's suffix is read in any case.
#[test]
fn a_channel_line_without_a_speaker_is_drawn_whole() {
    use pyreal_client_model::chat::composition::{
        network_channel, network_channel_echo, network_channel_line,
    };
    assert_eq!(
        network_channel_line("group", "no speaker here"),
        "[group] no speaker here"
    );
    assert_eq!(network_channel(CHANNEL_ID, "Group@Channel"), Some("Group"));
    assert_eq!(network_channel(CHANNEL_ID, "@channel"), None);
    assert_eq!(network_channel(0x6000_0000, "group@channel"), None);
    assert_eq!(network_channel(0x6FFF_FFFF, "group@channel"), Some("group"));
    assert_eq!(network_channel_echo("You tell a@b@channel, \"x\""), None);
}

/// A skill's footer numbers are asked of the player's qualities when they are read, so a vitae
/// won back shows at once, while the skill rows keep the join the skills page last rebuilt (the
/// page listens for enchantment changes, and a change of vitae alone is not one).
#[test]
fn a_skills_footer_numbers_follow_the_vitae_as_it_is_now_and_not_the_last_rebuilt_row() {
    use pyreal_client_model::{StatKey, StatType, StatValue, Weenie, World};
    use pyreal_protocol::types::qualities::{Enchantment, Skill, StatMod};
    use pyreal_rules::enchant::ench_type;
    const MELEE_DEFENSE: u32 = 6;
    const VITAE: u32 = 666;
    let player = ObjectId(0x5000_0001);
    let mut world = World::new();
    world.player = Some(player);
    let mut row = Weenie::new(player);
    let mut q = pyreal_client_model::Qualities::new();
    q.set(
        StatKey::new(StatType::Skill, MELEE_DEFENSE),
        StatValue::Skill(Skill {
            sac: 2,
            init_level: 100,
            ..Skill::default()
        }),
    );
    row.qualities = Some(q);
    world.tables.weenies.insert(player, row);
    let mut hud = Hud::new();
    hud.player_desc_received = true;
    hud.skill_table = Some(pyreal_assets::tables::SkillTable {
        id: DataId(0x0E00_0004),
        buckets: 1,
        skills: [(
            MELEE_DEFENSE,
            pyreal_assets::tables::SkillBase {
                description: String::new(),
                name: "Melee Defense".into(),
                icon: 0,
                trained_cost: 0,
                specialized_cost: 0,
                category: 0,
                chargen_use: 0,
                min_level: 1,
                formula: pyreal_assets::tables::SkillFormula {
                    w: 0,
                    x: 0,
                    y: 0,
                    z: 1,
                    attr1: 0,
                    attr2: 0,
                },
                upper_bound: 0.0,
                lower_bound: 0.0,
                learn_mod: 1.0,
            },
        )]
        .into_iter()
        .collect(),
    });
    hud.xp_table = Some(pyreal_assets::tables::XpTable {
        id: DataId(0x0E00_0018),
        attribute_xp: vec![],
        vital_xp: vec![],
        trained_xp: vec![0],
        specialized_xp: vec![0],
        level_xp: vec![0],
        level_credits: vec![0],
    });
    let footer = |hud: &Hud, world: &World| {
        let a = HudView { hud, world }
            .skill_advancement(MELEE_DEFENSE)
            .expect("the footer's numbers");
        (a.level, a.effective, a.vitae)
    };
    let shown_row = |hud: &Hud| {
        hud.skills
            .iter()
            .find(|s| s.id == MELEE_DEFENSE)
            .map(|s| (s.level, s.effective, s.vitae))
            .expect("the skill's row")
    };
    // A death: a tenth off, which the page's rebuild on the description takes in.
    let vitae = Enchantment {
        id: VITAE,
        duration: -1.0,
        smod: StatMod {
            kind: ench_type::VITAE | ench_type::MULTIPLICATIVE,
            key: 0,
            value: 0.9,
        },
        ..Enchantment::default()
    };
    assert!(world.update_player_enchantment(&vitae, pyreal_primitives::LocalTime(1.0)));
    hud.rebuild_panel_tables(&world);
    assert_eq!(shown_row(&hud), (100, 90, -10));
    assert_eq!(footer(&hud, &world), (100, 90, -10));
    // Won back: the row stays as the page last built it, and the footer has it as it is.
    world.remove_player_enchantment(VITAE);
    assert_eq!(shown_row(&hud), (100, 90, -10), "the page's own join");
    assert_eq!(footer(&hud, &world), (100, 100, 0), "no vitae left");
}

#[test]
fn a_short_component_table_takes_the_mapper_with_the_most_entries_of_those_it_overlaps_alike() {
    use super::tables::better_component_mapper as better;
    assert!(better((74, 78), None), "the first that overlaps at all");
    assert!(!better((0, 78), None), "one that overlaps nothing never is");
    assert!(better((74, 164), Some((74, 78))), "1999's 74, tied");
    assert!(
        !better((74, 78), Some((74, 164))),
        "1999's 74, the other way"
    );
    assert!(
        better((163, 164), Some((74, 78))),
        "the most overlap still comes first"
    );
    assert!(!better((41, 42), Some((74, 164))));
}

#[test]
fn spell_charges_go_with_the_character_at_logoff() {
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    h.spell_charges.on_update(7, false, 0.0);
    assert!(h.spell_charges.value(7, 0.0) < 1.0);
    let _ = h.apply_events(&[SessionEvent::LoggedOff], &mut w);
    assert!(
        (h.spell_charges.value(7, 0.0) - 1.0).abs() < 1e-6,
        "the next character starts full"
    );
}

#[test]
fn enchantment_and_vitae_notices_rebuild_the_skill_rows() {
    for notice in [
        pyreal_client_model::Notice::EnchantmentsChanged,
        pyreal_client_model::Notice::VitaeChanged,
    ] {
        let mut h = Hud::new();
        let w = pyreal_client_model::World::new();
        h.skills = vec![SkillEntry {
            id: 6,
            name: "Melee Defense".into(),
            description: String::new(),
            icon: None,
            min_level: 1,
            sac: 2,
            level: 10,
            effective: 10,
            vitae: 0,
            formula: Default::default(),
        }];
        h.on_object_notice(&w, &notice);
        assert!(h.skills.is_empty(), "{notice:?} rebuilt the stale rows");
    }
}

/// Equal stamps are accepted, so the world route after the HUD's is not stale and mirrors.
#[test]
fn a_public_quality_update_about_the_player_lands_once_and_mirrors() {
    let me = ObjectId(0x5000_0001);
    let mut w = pyreal_client_model::World::new();
    w.player = Some(me);
    let mut row = pyreal_client_model::Weenie::new(me);
    row.qualities = Some(pyreal_client_model::Qualities::new());
    w.tables.weenies.insert(me, row);
    let event = ui_event(&pyreal_protocol::qualities::QualitiesUpdateInt(
        pyreal_protocol::qualities::PublicUpdate {
            sequence: 3,
            object: me,
            property_id: 19,
            value: 250,
        },
    ));
    let mut h = Hud::new();
    let _ = h.apply_events(std::slice::from_ref(&event), &mut w);
    let mut inter = crate::interaction::Interaction::new();
    crate::interaction::apply_events_at_boundary(
        &mut inter,
        std::slice::from_ref(&event),
        &mut w,
        None,
        &mut |_, _, _| {},
    );
    assert_eq!(h.stats.quality_updates, 1);
    assert_eq!(inter.stats.object_quality_updates, 1);
    assert_eq!(inter.stats.object_quality_updates_stale, 0);
    assert_eq!(
        w.weenie(me).and_then(|x| x.pwd.value),
        Some(250),
        "the mirror ran"
    );
}

#[test]
fn an_allegiance_login_notice_sets_the_members_online_bit() {
    let mut w = pyreal_client_model::World::new();
    w.allegiance.add(
        None,
        pyreal_client_model::allegiance::AllegianceData {
            id: ObjectId(7),
            name: "Ann".into(),
            ..Default::default()
        },
    );
    let mut h = Hud::new();
    let on = pyreal_protocol::social::AllegianceLoginNotification {
        member: ObjectId(7),
        now_logged_in: 1,
    };
    let _ = h.apply_events(&[ui_event(&on)], &mut w);
    assert!(w
        .allegiance
        .look_up(ObjectId(7))
        .is_some_and(|d| d.is_logged_in()));
}

/// A login asks for the allegiance once with no window open, and the answer opens the patron,
/// monarch and vassal channels. The next character's login asks afresh.
#[test]
fn a_login_asks_for_the_allegiance_and_the_answer_opens_its_channels() {
    use crate::{interaction::Interaction, objects::ObjectStream};
    use pyreal_client_model::{chat::TalkFocus, Request};
    use pyreal_primitives::{LocalTime, ServerTime};
    use pyreal_protocol::social as s;
    const MONARCH: ObjectId = ObjectId(0x5000_0001);
    const PATRON: ObjectId = ObjectId(0x5000_0002);
    const VASSAL: ObjectId = ObjectId(0x5000_0004);
    let member = |id: ObjectId| s::AllegianceData {
        id,
        name: format!("M{}", id.0 & 0xF),
        bitfield: s::AllegianceData::LOGGED_IN,
        ..Default::default()
    };
    let open = |w: &pyreal_client_model::World| {
        [TalkFocus::Monarch, TalkFocus::Patron, TalkFocus::Vassals]
            .map(|f| w.chat.is_talk_focus_enabled(f))
    };
    let asked = |inter: &mut Interaction, objects: &mut ObjectStream| {
        inter.run_player_module_use_time(&mut objects.world, ServerTime(1.0));
        let sent = inter.take_pending_requests();
        sent.iter()
            .filter(|r| matches!(r, Request::AllegianceUpdateRequest(m) if m.on_off == 1))
            .count()
    };
    let mut objects = ObjectStream::new();
    let mut inter = Interaction::new();
    for me in [ObjectId(0x5000_0003), ObjectId(0x5000_0005)] {
        let mut h = Hud::new();
        assert_eq!(
            asked(&mut inter, &mut objects),
            0,
            "nothing before the login"
        );
        let created = SessionEvent::PlayerCreated(me);
        let _ = objects.apply_event(&created, LocalTime(1.0));
        let desc = SessionEvent::PlayerDescription(Box::default());
        let _ = h.apply_events(&[created, desc], &mut objects.world);
        assert_eq!(asked(&mut inter, &mut objects), 1, "once at login");
        assert_eq!(asked(&mut inter, &mut objects), 0, "and not again");
        assert_eq!(open(&objects.world), [false; 3]);

        let answer = s::AllegianceUpdate {
            rank: 1,
            profile: s::AllegianceProfile {
                total_members: 4,
                total_vassals: 1,
                hierarchy: s::AllegianceHierarchy {
                    version: 1,
                    old_officer: Some(0),
                    members: vec![
                        (None, member(MONARCH)),
                        (Some(MONARCH), member(PATRON)),
                        (Some(PATRON), member(me)),
                        (Some(me), member(VASSAL)),
                    ],
                    ..Default::default()
                },
            },
        };
        crate::interaction::apply_events_at_boundary(
            &mut inter,
            &[ui_event(&answer)],
            &mut objects.world,
            None,
            &mut |_, _, _| {},
        );
        assert_eq!(open(&objects.world), [true; 3]);

        let _ = objects.apply_event(&SessionEvent::LoggedOff, LocalTime(2.0));
        assert_eq!(open(&objects.world), [false; 3], "gone with the character");
    }
}

/// A `0x01C7` failure line is trimmed like the `0x028A`, `0x028B` and `0x00A0` arms'.
#[test]
fn a_use_done_failure_line_is_trimmed() {
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    let got = h.apply_events(
        &[ui_event(&pyreal_protocol::objects::ItemUseDone {
            failure_type: 0x474,
        })],
        &mut w,
    );
    assert_eq!(got.len(), 1);
    assert_eq!(
        got[0].body,
        "You must complete a quest to interact with that portal."
    );
}

/// A tell from a squelched character is drawn; the shard refuses those, not the client.
#[test]
fn a_tell_from_a_squelched_character_is_still_drawn() {
    use pyreal_client_model::chat::{text_type, SquelchEntry};
    let me = ObjectId(0x5000_0001);
    let (mut h, mut w) = a_hud_with_a_player(me);
    w.chat.squelch.characters.insert(
        ObjectId(0x5000_0002),
        SquelchEntry {
            types: [text_type::SPEECH_DIRECT].into_iter().collect(),
            is_zone_squelch: 0,
            name: "Alba".into(),
        },
    );
    let got = h.apply_events(&[a_tell_to(me, 0x5000_0002, "Alba", "hello")], &mut w);
    assert_eq!(got.len(), 1);
    assert_eq!(h.stats.speech_lines_squelched, 0);
}

/// A spell's examined range reads the buffed skill, not its ranks.
#[test]
fn a_spells_examined_range_reads_the_buffed_skill() {
    use pyreal_client_contract::view::GameView;
    use pyreal_client_model::{StatKey, StatType, StatValue, Weenie, World};
    use pyreal_protocol::types::qualities::{Enchantment, Skill, StatMod};
    use pyreal_rules::enchant::ench_type;
    const WAR_MAGIC: u32 = 0x22;
    let player = ObjectId(0x5000_0001);
    let mut world = World::new();
    world.player = Some(player);
    let mut row = Weenie::new(player);
    let mut q = pyreal_client_model::Qualities::new();
    q.set(
        StatKey::new(StatType::Skill, WAR_MAGIC),
        StatValue::Skill(Skill {
            sac: 2,
            init_level: 100,
            ..Skill::default()
        }),
    );
    row.qualities = Some(q);
    world.tables.weenies.insert(player, row);
    let buff = Enchantment {
        id: 1,
        duration: -1.0,
        smod: StatMod {
            kind: ench_type::SKILL | ench_type::SINGLE_STAT | ench_type::ADDITIVE,
            key: WAR_MAGIC,
            value: 50.0,
        },
        ..Enchantment::default()
    };
    assert!(world.update_player_enchantment(&buff, pyreal_primitives::LocalTime(1.0)));
    let mut hud = Hud::new();
    hud.player_desc_received = true;
    hud.skill_table = Some(pyreal_assets::tables::SkillTable {
        id: DataId(0x0E00_0004),
        buckets: 1,
        skills: [(
            WAR_MAGIC,
            pyreal_assets::tables::SkillBase {
                description: String::new(),
                name: "War Magic".into(),
                icon: 0,
                trained_cost: 0,
                specialized_cost: 0,
                category: 0,
                chargen_use: 0,
                min_level: 1,
                formula: pyreal_assets::tables::SkillFormula {
                    w: 0,
                    x: 0,
                    y: 0,
                    z: 1,
                    attr1: 0,
                    attr2: 0,
                },
                upper_bound: 0.0,
                lower_bound: 0.0,
                learn_mod: 1.0,
            },
        )]
        .into_iter()
        .collect(),
    });
    hud.spell_table = Some(pyreal_assets::tables::SpellTable {
        id: DataId(0x0E00_000E),
        spell_buckets: 1,
        spells: [(
            27,
            pyreal_assets::tables::SpellBase {
                name: "Flame Bolt I".into(),
                description: String::new(),
                school: 1,
                icon: 0,
                category: 0,
                bitfield: 0,
                base_mana: 10,
                base_range_constant: 5.0,
                base_range_mod: 0.25,
                power: 1,
                spell_economy_mod: 1.0,
                formula_version: 1,
                component_loss: 0.0,
                meta_spell_type: 2,
                meta_spell_id: 27,
                duration: None,
                portal_lifetime: None,
                raw_comps: [0; 8],
                comp_key: 0,
                comps: Vec::new(),
                caster_effect: 0,
                target_effect: 0,
                fizzle_effect: 0,
                recovery_interval: 0.0,
                recovery_amount: 0.0,
                display_order: 0,
                non_component_target_type: 0,
                mana_mod: 0,
            },
        )]
        .into_iter()
        .collect(),
        spellset_bucket_index: 0,
        spellsets: Default::default(),
    });
    let v = HudView {
        hud: &hud,
        world: &world,
    }
    .spell_examine(27)
    .expect("the spell's pane");
    // 5 + 0.25 * 150, not 5 + 0.25 * 100.
    assert_eq!(v.range, 42.5);
}

/// The once-a-frame sync composes the material prefix, so a salvage bag's name carries its
/// material and not the shard's bare name.
#[test]
fn the_frame_sync_gives_salvage_its_material_name() {
    use pyreal_client_contract::view::GameView;
    use pyreal_client_model::Weenie;
    let id = ObjectId(0x8000_0001);
    let mut objects = crate::objects::ObjectStream::new();
    let mut bag = Weenie::new(id);
    bag.pwd.name = "Salvage (100)".into();
    bag.pwd.material_type = Some(16);
    objects.world.tables.weenies.insert(id, bag);
    let mut hud = Hud::new();
    hud.material_names = Some(pyreal_assets::DidMapper {
        id: MATERIAL_TYPE_NAMES,
        enum_to_id: Vec::new(),
        enum_to_name: vec![(16, "Granite".into())],
        enum_to_id_internal: Vec::new(),
        enum_to_name_internal: Vec::new(),
    });
    hud.sync(&objects, None);
    let view = HudView {
        hud: &hud,
        world: &objects.world,
    };
    assert_eq!(view.name(id), Some("Granite Salvage (100)"));
    assert_eq!(hud.stats.display_names_composed, 1);
    // A second frame with nothing changed composes nothing.
    hud.sync(&objects, None);
    assert_eq!(hud.stats.display_names_composed, 1);
}

/// An enchantment of `spell` in `layer`, of `category` at `power`, cast at `start`.
fn layered_enchantment(
    spell: u32,
    layer: u32,
    category: u16,
    power: i32,
    start: f64,
) -> pyreal_rules::enchant::Enchantment {
    use pyreal_protocol::types::qualities::StatMod;
    use pyreal_rules::enchant::{ench_type, Enchantment};
    Enchantment {
        id: (layer << 16) | spell,
        spell_category: category,
        power_level: power,
        start_time: start,
        duration: 1800.0,
        caster: ObjectId(9),
        degrade_modifier: 0.0,
        degrade_limit: -666.0,
        last_time_degraded: start,
        smod: StatMod {
            kind: ench_type::SKILL | ench_type::ADDITIVE,
            key: u32::from(category),
            value: 10.0,
        },
        spell_set_id: None,
    }
}

/// The local player under `enchantments`, each spell in a spell table with `spellsets`.
fn enchanted_player(
    enchantments: &[pyreal_rules::enchant::Enchantment],
    spellsets: std::collections::BTreeMap<u32, pyreal_assets::tables::SpellSet>,
) -> (pyreal_client_model::World, Hud) {
    use pyreal_client_model::{Weenie, World};
    let player = ObjectId(1);
    let mut world = World::new();
    world.player = Some(player);
    let mut qualities = pyreal_client_model::Qualities::new();
    for e in enchantments {
        assert!(qualities.enchantments.update_enchantment(*e));
    }
    let mut row = Weenie::new(player);
    row.qualities = Some(qualities);
    world.tables.weenies.insert(player, row);
    let base = pyreal_assets::tables::SpellBase {
        name: String::new(),
        description: String::new(),
        school: 0,
        icon: 0,
        category: 0,
        bitfield: 4,
        base_mana: 0,
        base_range_constant: 0.0,
        base_range_mod: 0.0,
        power: 0,
        spell_economy_mod: 0.0,
        formula_version: 0,
        component_loss: 0.0,
        meta_spell_type: 0,
        meta_spell_id: 0,
        duration: None,
        portal_lifetime: None,
        raw_comps: [0; 8],
        comp_key: 0,
        comps: vec![],
        caster_effect: 0,
        target_effect: 0,
        fizzle_effect: 0,
        recovery_interval: 0.0,
        recovery_amount: 0.0,
        display_order: 0,
        non_component_target_type: 0,
        mana_mod: 0,
    };
    let mut hud = Hud::new();
    hud.player_desc_received = true;
    hud.spell_table = Some(pyreal_assets::tables::SpellTable {
        id: pyreal_primitives::DataId(0x0e00_000e),
        spell_buckets: 1,
        spells: enchantments
            .iter()
            .map(|e| (u32::from(e.spell_id()), base.clone()))
            .collect(),
        spellset_bucket_index: 0,
        spellsets,
    });
    (world, hud)
}

/// Whether the effect of `spell` is marked superseded.
fn superseded_of(hud: &Hud, world: &pyreal_client_model::World, spell: u32) -> Option<bool> {
    let view = HudView { hud, world };
    view.active_effects()
        .into_iter()
        .find(|e| e.spell == spell)
        .map(|e| e.superseded)
}

/// Oracle: retail's duel (`Enchantment::beats`). Of two enchantments of one category the higher
/// power is in force, and of two as strong the one cast later; the other is marked superseded.
#[test]
fn an_effect_beaten_in_its_category_is_marked_superseded() {
    // Armor V and VI share a category; two casts of equal power share another.
    let (armor_v, armor_vi, early, late) = (0x10u32, 0x11u32, 0x12u32, 0x13u32);
    let ench =
        |spell, category, power, start| layered_enchantment(spell, 1, category, power, start);
    let (world, hud) = enchanted_player(
        &[
            ench(armor_v, 7, 250, 300.0),
            ench(armor_vi, 7, 300, 100.0),
            ench(early, 8, 300, 100.0),
            ench(late, 8, 300, 200.0),
        ],
        Default::default(),
    );
    let superseded = |spell| superseded_of(&hud, &world, spell);
    assert_eq!(
        superseded(armor_v),
        Some(true),
        "the lower power, cast later"
    );
    assert_eq!(superseded(armor_vi), Some(false));
    assert_eq!(superseded(early), Some(true), "as strong, cast earlier");
    assert_eq!(superseded(late), Some(false));
}

/// Each caster's copy of a spell is an effect of its own, told apart by its layered id.
#[test]
fn two_casters_copies_of_one_spell_are_two_effects_with_their_own_ids() {
    let (world, hud) = enchanted_player(
        &[
            layered_enchantment(0x10, 1, 7, 300, 100.0),
            layered_enchantment(0x10, 2, 7, 300, 200.0),
        ],
        Default::default(),
    );
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    let mut copies: Vec<(u32, u32, bool)> = view
        .active_effects()
        .into_iter()
        .map(|e| (e.spell, e.id, e.superseded))
        .collect();
    copies.sort_unstable();
    assert_eq!(
        copies,
        [(0x10, 0x0001_0010, true), (0x10, 0x0002_0010, false)]
    );
}

/// Oracle: ACE's `GetEnchantmentsTopLayer`, used once the world greets the player as ACE does. At
/// equal power a level 8 Aura Self spell beats an item Other spell and set spells go by spell id;
/// before that, and on Empyrean, the later cast wins.
#[test]
fn on_an_ace_world_ties_of_power_go_as_ace_settles_them() {
    // Aura of Incantation of Blood Drinker Self against its Other spell cast later; two spells of
    // one set, the lower id cast later.
    let (aura, other, set_low, set_high) = (4395u32, 5997u32, 5000u32, 5001u32);
    let tiers = [(2, vec![set_low, set_high])].into_iter().collect();
    let (mut world, mut hud) = enchanted_player(
        &[
            layered_enchantment(aura, 1, 7, 8, 100.0),
            layered_enchantment(other, 1, 7, 8, 200.0),
            layered_enchantment(set_low, 1, 8, 3, 200.0),
            layered_enchantment(set_high, 1, 8, 3, 100.0),
        ],
        [(1, pyreal_assets::tables::SpellSet { tiers })]
            .into_iter()
            .collect(),
    );
    let line = |text: &str| {
        ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
            text: text.into(),
            text_type: 0,
        })
    };
    hud.apply_events(
        &[line(
            "Welcome to Dereth\n powered by Empyrean (a fork of ACEmulator)\n(https://example.org)\n",
        )],
        &mut world,
    );
    assert!(!hud.ace_world, "Empyrean keeps retail's tie-break");
    assert_eq!(superseded_of(&hud, &world, aura), Some(true));
    assert_eq!(superseded_of(&hud, &world, set_high), Some(true));
    hud.apply_events(
        &[line(
            "Welcome to Asheron's Call\n  powered by ACEmulator\n\nFor more information on commands supported by this server, type @acehelp\n",
        )],
        &mut world,
    );
    assert!(hud.ace_world);
    assert_eq!(superseded_of(&hud, &world, aura), Some(false));
    assert_eq!(superseded_of(&hud, &world, other), Some(true));
    assert_eq!(superseded_of(&hud, &world, set_high), Some(false));
    assert_eq!(superseded_of(&hud, &world, set_low), Some(true));
}

/// Add Junk's facts read the lowest values as set: attuned 1, one tinker and the Critical
/// Strike imbue (bit 1) all count, and the retained flag and rare underlay need no appraisal.
#[test]
fn sell_safety_counts_plain_attuned_one_tinker_and_critical_strike() {
    use pyreal_client_model::{Weenie, World};
    use pyreal_protocol::{archive::PackedHash, types::appraisal::AppraisalProfile};
    let (plain, marked, flagged) = (ObjectId(7), ObjectId(8), ObjectId(9));
    let mut world = World::new();
    for id in [plain, marked, flagged] {
        let mut w = Weenie::new(id);
        w.pwd.value = Some(50);
        w.pwd.obj_type = 1;
        world.tables.weenies.insert(id, w);
    }
    let f = world.tables.weenies.get_mut(flagged).expect("the weenie");
    f.pwd.bitfield |= 0x0100_0000;
    f.pwd.icon_underlay_id = Some(0x0600_5B0C);
    f.pwd.wielder_id = Some(ObjectId(0x5000_0001));
    let mut profile = AppraisalProfile::default();
    profile.tables.ints = Some(PackedHash {
        table_size: 8,
        entries: vec![(0x72, 1), (0xAB, 1), (0xB3, 1)],
    });
    profile.tables.strings = Some(PackedHash {
        table_size: 8,
        entries: vec![(7, "Mine".into())],
    });
    profile.tables.bools = Some(PackedHash {
        table_size: 8,
        entries: vec![(0x45, 0)],
    });
    world.appraisal.set(marked, profile);
    world.appraisal.set(plain, AppraisalProfile::default());
    world.shop.vendor_id = Some(ObjectId(0x8000_0100));
    world.shop.profile.item_types = 2;
    world.shop.profile.max_value = -1;
    world.shop.profile.min_value = -1;
    let hud = Hud::new();
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    let s = view.sell_safety(plain);
    assert!(s.appraised && !s.attuned && !s.tinkered && !s.imbued && !s.inscribed);
    assert_eq!((s.value, s.vendor_refusal), (Some(50), Some(1)));
    let s = view.sell_safety(marked);
    assert!(s.attuned && s.tinkered && s.imbued && s.inscribed && s.unsellable);
    let s = view.sell_safety(flagged);
    assert!(!s.appraised && s.retained && s.rare && s.worn);
}

#[test]
fn a_scroll_s_appraisal_says_whether_the_player_knows_its_spell() {
    use pyreal_client_model::{Qualities, Weenie, World};
    use pyreal_protocol::types::appraisal::AppraisalProfile;
    use pyreal_rules::weenie::item_type;
    const SPELL: u16 = 1183;
    let (player, scroll, book) = (ObjectId(1), ObjectId(7), ObjectId(8));
    let mut world = World::new();
    world.player = Some(player);
    let mut me = Weenie::new(player);
    me.qualities = Some(Qualities::new());
    world.tables.weenies.insert(player, me);
    let mut s = Weenie::new(scroll);
    s.pwd.obj_type = item_type::WRITABLE;
    s.pwd.spell_id = Some(SPELL);
    world.tables.weenies.insert(scroll, s);
    let mut b = Weenie::new(book);
    b.pwd.obj_type = item_type::WRITABLE;
    world.tables.weenies.insert(book, b);
    world.appraisal.set(scroll, AppraisalProfile::default());
    world.appraisal.set(book, AppraisalProfile::default());
    let mut hud = Hud::new();
    let known = |hud: &Hud, world: &World, id| {
        HudView { hud, world }
            .appraisal(id)
            .expect("assessed")
            .spell_known
    };
    assert_eq!(
        known(&hud, &world, scroll),
        None,
        "before the spellbook comes"
    );
    hud.player_desc_received = true;
    assert_eq!(known(&hud, &world, scroll), Some(false), "an empty book");
    world
        .player_qualities_mut()
        .expect("the player")
        .spell_book
        .get_or_insert_with(Default::default)
        .insert(u32::from(SPELL), Default::default());
    assert_eq!(known(&hud, &world, scroll), Some(true), "once learned");
    assert_eq!(known(&hud, &world, book), None, "a book has no spell");
    // A scroll whose description names no spell falls back to the appraisal's one spell.
    world.weenie_mut(scroll).expect("the scroll").pwd.spell_id = None;
    let profile = AppraisalProfile {
        spell_book: Some(vec![u32::from(SPELL)]),
        ..AppraisalProfile::default()
    };
    world.appraisal.set(scroll, profile);
    assert_eq!(known(&hud, &world, scroll), Some(true));
}

/// A thing the server puts where the client cannot put it into the world is on neither the radar
/// nor the minimap. Two portals, both shown on the radar by what the server says of them, are sent
/// to Holtburg: one onto open ground, one into a house's room while naming the land cell outside
/// it, which the house's walls refuse. The one refused keeps the position it was sent and stands
/// in no cell, and only the other is in the world.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_thing_the_client_could_not_put_in_the_world_is_not_on_the_radar() {
    use pyreal_primitives::{CellId, Frame, LocalTime, Position, Quat, Vec3};
    use pyreal_protocol::Message as _;
    use std::f32::consts::FRAC_1_SQRT_2;

    const OPEN: ObjectId = ObjectId(0x7000_0001);
    const WALLED: ObjectId = ObjectId(0x7000_0002);
    // Holtburg's land cell in front of the house, and two points carrying it: bare ground well
    // clear of the house, and two metres inside one of its rooms.
    let outdoors = |x: f32, y: f32, z: f32| {
        Position::new(
            CellId(0xA9B4_0029),
            Frame::new(
                Vec3::new(x, y, z),
                Quat::new(FRAC_1_SQRT_2, 0.0, 0.0, -FRAC_1_SQRT_2),
            ),
        )
    };
    let open = outdoors(133.00, 5.15, 94.20);
    let walled = outdoors(138.60, 7.00, 94.082);
    let create = |id: ObjectId, at: Position| {
        let payload = pyreal_protocol::objects::ObjectCreatePayload {
            id,
            objdesc: Default::default(),
            physicsdesc: pyreal_protocol::types::PhysicsDesc {
                bitfield: pyreal_protocol::types::physicsdesc::flags::POSITION
                    | pyreal_protocol::types::physicsdesc::flags::SETUP,
                setup_id: Some(0x0200_01B3),
                position: Some(pyreal_protocol::types::PositionWire {
                    objcell_id: at.cell.raw(),
                    frame: pyreal_protocol::types::Frame {
                        origin: at.frame.origin.into(),
                        orientation: at.frame.rotation.into(),
                    },
                }),
                state: 0x0C0C,
                ..Default::default()
            },
            wdesc: pyreal_protocol::types::PublicWeenieDesc {
                name: "Portal".into(),
                obj_type: 0x0001_0000,
                header: pyreal_protocol::types::weeniedesc::header::RADAR_ENUM,
                radar_enum: Some(pyreal_client_contract::radar::radar_enum::SHOW_ALWAYS),
                ..Default::default()
            },
        };
        pyreal_client_net::client_session::SessionEvent::WorldObject {
            opcode: pyreal_protocol::objects::ItemCreateObject::OPCODE,
            body: pyreal_protocol::write_body(&pyreal_protocol::objects::ItemCreateObject(payload))
                .expect("the create encodes"),
        }
    };

    let store = std::sync::Arc::new(pyreal_dat::testing::open_store_or_fail());
    let cfg = crate::scene::SceneConfig {
        landblock: 0xA9B4,
        character: true,
        ..crate::scene::SceneConfig::default()
    };
    let (mut ws, _residency) = crate::world_build::load(&store, &cfg).expect("the world loads");
    let mut objects = crate::objects::ObjectStream::new();
    objects.apply_event(&create(OPEN, open), LocalTime(2.0));
    objects.apply_event(&create(WALLED, walled), LocalTime(2.0));
    // Five frames: the refused portal is tried again on each and refused again.
    let mut counters = crate::world_objects::ObjectCounters::default();
    for frame in 0..5 {
        let now = LocalTime(2.0 + f64::from(frame) / 20.0);
        crate::world_objects::sync_objects(
            &mut ws,
            &store,
            &cfg,
            &mut objects,
            &mut counters,
            &mut crate::world_objects::NoAppearance,
        )
        .expect("the objects synchronise");
        let c = ws.character.as_mut().expect("a body");
        objects.sync_physics_at(&store, &mut c.world, now);
        c.update(now);
    }
    let c = ws.character.as_ref().expect("a body");
    let placed = |id| {
        c.world
            .by_object_id(id)
            .and_then(|h| c.world.get(h))
            .is_some_and(|o| o.cell.is_some())
    };
    assert!(placed(OPEN), "the portal on open ground is in the world");
    assert!(!placed(WALLED), "the house's walls refuse the other");
    assert!(
        objects.presence(WALLED).and_then(|p| p.position).is_some(),
        "the refused portal keeps the position it was sent"
    );

    let mut hud = Hud::new();
    hud.sync(
        &objects,
        Some(ViewerFrame {
            position: c.position(),
            heading_degrees: 0.0,
        }),
    );
    let shown = |id| {
        hud.radar
            .iter()
            .find(|e| e.id == id)
            .is_some_and(pyreal_client_contract::radar::showable)
    };
    assert!(shown(OPEN), "the portal in the world is on the radar");
    assert!(!shown(WALLED), "the portal in no cell is on the radar");
}

/// An examine shows the item's answer in hand at once, and the new answer in its place once it
/// comes, as the examine window reads them each frame.
#[test]
fn an_examined_item_shows_its_old_answer_until_the_new_one_replaces_it() {
    use pyreal_client_model::{RecordingRequests, RecordingSink, Weenie, World};
    use pyreal_protocol::types::appraisal::AppraisalProfile;
    use pyreal_rules::weenie::item_type;
    let ring = ObjectId(0x8000_0009);
    let mut world = World::new();
    let mut w = Weenie::new(ring);
    w.pwd.obj_type = item_type::JEWELRY;
    world.tables.weenies.insert(ring, w);
    let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
    let lit = AppraisalProfile {
        success_flag: 1,
        spell_book: Some(vec![0x0A2B]),
        ..AppraisalProfile::default()
    };
    world.set_appraise_info(ring, lit, &mut out);
    world.appraisal.clock = 30.0;
    let hud = Hud::new();
    world.examine_object(&mut req, ring);
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    assert_eq!(view.examine_request(), Some((ring, 1)));
    let old = view
        .appraisal(ring)
        .expect("the answer in hand shows at once");
    assert_eq!(old.magic.spells.map(|s| s.len()), Some(1));
    let bare = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    world.set_appraise_info(ring, bare, &mut out);
    let view = HudView {
        hud: &hud,
        world: &world,
    };
    let new = view.appraisal(ring).expect("the new answer");
    assert!(new.delivery > old.delivery, "a newer delivery");
    assert_eq!(new.magic.spells, None, "its spell has gone");
    assert_eq!(
        view.examine_request(),
        Some((ring, 1)),
        "the same window, updated"
    );
}

/// A contract's place outdoors carries the coordinates its words show, for a waypoint; indoors
/// it says so and has none; with no place it has neither.
#[test]
fn a_contract_s_place_outdoors_carries_the_coordinates_its_words_show() {
    use pyreal_primitives::{CellId, Frame, Position};
    let place = |cell: u32| Position::new(CellId(cell), Frame::default());
    let outdoors = place(0xA9B4_0031);
    let at = contract_coords(outdoors).expect("outdoors");
    let words = contract_location(outdoors).expect("a place");
    assert_eq!(
        words,
        pyreal_client_model::quests::location_string(at.0, at.1)
    );
    assert!(
        at.0 > 0.0 && at.1 > 0.0,
        "Holtburg is north and east: {at:?}"
    );
    let indoors = place(0xA9B4_0150);
    assert_eq!(contract_coords(indoors), None);
    assert_eq!(contract_location(indoors).as_deref(), Some("Indoors"));
    assert_eq!(contract_coords(place(0)), None);
    assert_eq!(contract_location(place(0)), None);
}

#[test]
fn a_scroll_s_appraisal_names_its_school_while_the_player_has_not_trained_it() {
    use pyreal_client_contract::view::SkillEntry;
    use pyreal_client_model::{Qualities, Weenie, World};
    use pyreal_protocol::types::appraisal::AppraisalProfile;
    use pyreal_rules::weenie::item_type;
    const SPELL: u16 = 1183;
    const LIFE: u32 = 2;
    const LIFE_MAGIC: u32 = 33;
    let (player, scroll, gem) = (ObjectId(1), ObjectId(7), ObjectId(8));
    let mut world = World::new();
    world.player = Some(player);
    let mut me = Weenie::new(player);
    me.qualities = Some(Qualities::new());
    world.tables.weenies.insert(player, me);
    let mut s = Weenie::new(scroll);
    s.pwd.obj_type = item_type::WRITABLE;
    s.pwd.spell_id = Some(SPELL);
    world.tables.weenies.insert(scroll, s);
    let mut g = Weenie::new(gem);
    g.pwd.obj_type = item_type::GEM;
    g.pwd.spell_id = Some(SPELL);
    world.tables.weenies.insert(gem, g);
    world.appraisal.set(scroll, AppraisalProfile::default());
    world.appraisal.set(gem, AppraisalProfile::default());
    let mut hud = Hud::new();
    hud.spell_table = Some(pyreal_assets::tables::SpellTable {
        id: pyreal_primitives::DataId(0x0e00_000e),
        spell_buckets: 1,
        spells: [(
            u32::from(SPELL),
            pyreal_assets::tables::SpellBase {
                name: "Revitalize Other I".into(),
                description: String::new(),
                school: LIFE,
                icon: 0,
                category: 0,
                bitfield: 0,
                base_mana: 0,
                base_range_constant: 0.0,
                base_range_mod: 0.0,
                power: 1,
                spell_economy_mod: 0.0,
                formula_version: 0,
                component_loss: 0.0,
                meta_spell_type: 0,
                meta_spell_id: 0,
                duration: None,
                portal_lifetime: None,
                raw_comps: [0; 8],
                comp_key: 0,
                comps: vec![],
                caster_effect: 0,
                target_effect: 0,
                fizzle_effect: 0,
                recovery_interval: 0.0,
                recovery_amount: 0.0,
                display_order: 0,
                non_component_target_type: 0,
                mana_mod: 0,
            },
        )]
        .into_iter()
        .collect(),
        spellset_bucket_index: 0,
        spellsets: Default::default(),
    });
    let school = |hud: &Hud, world: &World, id| {
        HudView { hud, world }
            .appraisal(id)
            .expect("assessed")
            .spell_untrained_school
    };
    assert_eq!(
        school(&hud, &world, scroll),
        None,
        "before the character's description"
    );
    hud.player_desc_received = true;
    assert_eq!(school(&hud, &world, scroll), Some(LIFE), "no Life Magic");
    let skill = |sac| SkillEntry {
        id: LIFE_MAGIC,
        name: "Life Magic".into(),
        description: String::new(),
        icon: None,
        min_level: 0,
        sac,
        level: 10,
        effective: 10,
        vitae: 0,
        formula: Default::default(),
    };
    hud.skills = vec![skill(1)];
    assert_eq!(school(&hud, &world, scroll), Some(LIFE), "untrained");
    hud.skills = vec![skill(2)];
    assert_eq!(school(&hud, &world, scroll), None, "trained");
    hud.skills = vec![skill(3)];
    assert_eq!(school(&hud, &world, scroll), None, "specialized");
    hud.skills.clear();
    assert_eq!(school(&hud, &world, gem), None, "not a scroll");
}

/// Show Skill Formulas reads every skill's formula from each era's own skill table: Magic
/// Defense's divisor fell from 10 to 7 after launch, Leadership and Loyalty lost Self / 4, and
/// by the end of retail Assess Person, Deception and Assess Creature had no attribute part.
/// What a formula gives comes from the player's unenchanted attributes.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the end-of-retail, February 2005 and launch dats: --features retail-dats"
)]
fn every_era_s_skill_formulas_come_from_its_skill_table() {
    use pyreal_client_model::{StatKey, StatType, StatValue, Weenie, World};
    use pyreal_presentation::stats::skill_formula;
    use pyreal_protocol::types::qualities::{Attribute, AttributeCache, SecondaryAttribute, Skill};
    type Row = (u32, &'static str, Option<&'static str>);
    const EOR: [Row; 38] = [
        (6, "Melee Defense", Some("(Quickness + Coordination) / 3")),
        (7, "Missile Defense", Some("(Quickness + Coordination) / 5")),
        (14, "Arcane Lore", Some("Focus / 3")),
        (15, "Magic Defense", Some("(Self + Focus) / 7")),
        (16, "Mana Conversion", Some("(Focus + Self) / 6")),
        (18, "Item Tinkering", Some("(Focus + Coordination) / 2")),
        (19, "Assess Person", None),
        (20, "Deception", None),
        (21, "Healing", Some("(Focus + Coordination) / 3")),
        (22, "Jump", Some("(Strength + Coordination) / 2")),
        (23, "Lockpick", Some("(Coordination + Focus) / 3")),
        (24, "Run", Some("Quickness")),
        (27, "Assess Creature", None),
        (28, "Weapon Tinkering", Some("(Focus + Strength) / 2")),
        (29, "Armor Tinkering", Some("(Focus + Endurance) / 2")),
        (30, "Magic Item Tinkering", Some("Focus")),
        (31, "Creature Enchantment", Some("(Focus + Self) / 4")),
        (32, "Item Enchantment", Some("(Focus + Self) / 4")),
        (33, "Life Magic", Some("(Focus + Self) / 4")),
        (34, "War Magic", Some("(Focus + Self) / 4")),
        (35, "Leadership", None),
        (36, "Loyalty", None),
        (37, "Fletching", Some("(Coordination + Focus) / 3")),
        (38, "Alchemy", Some("(Coordination + Focus) / 3")),
        (39, "Cooking", Some("(Coordination + Focus) / 3")),
        (40, "Salvaging", None),
        (
            41,
            "Two Handed Combat",
            Some("(Strength + Coordination) / 3"),
        ),
        (43, "Void Magic", Some("(Focus + Self) / 4")),
        (44, "Heavy Weapons", Some("(Strength + Coordination) / 3")),
        (45, "Light Weapons", Some("(Strength + Coordination) / 3")),
        (
            46,
            "Finesse Weapons",
            Some("(Quickness + Coordination) / 3"),
        ),
        (47, "Missile Weapons", Some("Coordination / 2")),
        (48, "Shield", Some("(Strength + Coordination) / 2")),
        (49, "Dual Wield", Some("(Coordination + Coordination) / 3")),
        (50, "Recklessness", Some("(Strength + Quickness) / 3")),
        (51, "Sneak Attack", Some("(Coordination + Quickness) / 3")),
        (52, "Dirty Fighting", Some("(Strength + Coordination) / 3")),
        (54, "Summoning", Some("(Endurance + Self) / 3")),
    ];
    const FEB_2005: [Row; 36] = [
        (1, "Axe", Some("(Strength + Coordination) / 3")),
        (2, "Bow", Some("Coordination / 2")),
        (3, "Crossbow", Some("Coordination / 2")),
        (4, "Dagger", Some("(Quickness + Coordination) / 3")),
        (5, "Mace", Some("(Strength + Coordination) / 3")),
        (6, "Melee Defense", Some("(Quickness + Coordination) / 3")),
        (7, "Missile Defense", Some("(Quickness + Coordination) / 5")),
        (9, "Spear", Some("(Strength + Coordination) / 3")),
        (10, "Staff", Some("(Strength + Coordination) / 3")),
        (11, "Sword", Some("(Strength + Coordination) / 3")),
        (12, "Thrown Weapons", Some("Coordination / 2")),
        (13, "Unarmed Combat", Some("(Strength + Coordination) / 3")),
        (14, "Arcane Lore", Some("Focus / 3")),
        (15, "Magic Defense", Some("(Self + Focus) / 7")),
        (16, "Mana Conversion", Some("(Focus + Self) / 6")),
        (18, "Item Tinkering", Some("(Focus + Coordination) / 2")),
        (19, "Assess Person", Some("(Focus + Self) / 2")),
        (20, "Deception", Some("(Focus + Self) / 4")),
        (21, "Healing", Some("(Focus + Coordination) / 3")),
        (22, "Jump", Some("(Strength + Coordination) / 2")),
        (23, "Lockpick", Some("(Coordination + Focus) / 3")),
        (24, "Run", Some("Quickness")),
        (27, "Assess Creature", Some("(Focus + Self) / 2")),
        (28, "Weapon Tinkering", Some("(Focus + Strength) / 2")),
        (29, "Armor Tinkering", Some("(Focus + Endurance) / 2")),
        (30, "Magic Item Tinkering", Some("Focus")),
        (31, "Creature Enchantment", Some("(Focus + Self) / 4")),
        (32, "Item Enchantment", Some("(Focus + Self) / 4")),
        (33, "Life Magic", Some("(Focus + Self) / 4")),
        (34, "War Magic", Some("(Focus + Self) / 4")),
        (35, "Leadership", None),
        (36, "Loyalty", None),
        (37, "Fletching", Some("(Coordination + Focus) / 3")),
        (38, "Alchemy", Some("(Coordination + Focus) / 3")),
        (39, "Cooking", Some("(Coordination + Focus) / 3")),
        (40, "Salvaging", None),
    ];
    const LAUNCH: [Row; 35] = [
        (1, "Axe", Some("(Strength + Coordination) / 3")),
        (2, "Bow", Some("Coordination / 2")),
        (3, "Crossbow", Some("Coordination / 2")),
        (4, "Dagger", Some("(Quickness + Coordination) / 3")),
        (5, "Mace", Some("(Strength + Coordination) / 3")),
        (6, "Melee Defense", Some("(Quickness + Coordination) / 3")),
        (7, "Missile Defense", Some("(Quickness + Coordination) / 5")),
        (9, "Spear", Some("(Strength + Coordination) / 3")),
        (10, "Staff", Some("(Strength + Coordination) / 3")),
        (11, "Sword", Some("(Strength + Coordination) / 3")),
        (12, "Thrown Weapons", Some("Coordination / 2")),
        (13, "Unarmed Combat", Some("(Strength + Coordination) / 3")),
        (14, "Arcane Lore", Some("Focus / 3")),
        (15, "Magic Defense", Some("(Self + Focus) / 10")),
        (16, "Mana Conversion", Some("(Focus + Self) / 6")),
        (18, "Appraise Item", Some("Focus")),
        (19, "Assess Person", Some("(Focus + Self) / 2")),
        (20, "Deception", Some("(Focus + Self) / 4")),
        (21, "Healing", Some("(Focus + Coordination) / 3")),
        (22, "Jump", Some("(Strength + Coordination) / 2")),
        (23, "Lockpick", Some("(Coordination + Focus) / 3")),
        (24, "Run", Some("Quickness")),
        (27, "Assess Creature", Some("(Focus + Self) / 2")),
        (28, "Appraise Weapon", Some("Focus")),
        (29, "Appraise Armor", Some("Focus")),
        (30, "Appraise Magic Item", Some("Focus")),
        (31, "Creature Enchantment", Some("(Focus + Self) / 4")),
        (32, "Item Enchantment", Some("(Focus + Self) / 4")),
        (33, "Life Magic", Some("(Focus + Self) / 4")),
        (34, "War Magic", Some("(Focus + Self) / 4")),
        (35, "Leadership", Some("Self / 4")),
        (36, "Loyalty", Some("Self / 4")),
        (37, "Fletching", Some("(Coordination + Focus) / 3")),
        (38, "Alchemy", Some("(Coordination + Focus) / 3")),
        (39, "Cooking", Some("(Coordination + Focus) / 3")),
    ];
    // Strength 11 to Self 61 by attribute id, every skill trained.
    let attr = |id: u32| 1 + 10 * id;
    let player = ObjectId(0x5000_0001);
    let mut world = World::new();
    world.player = Some(player);
    let mut q = pyreal_client_model::Qualities::new();
    let a = |id| {
        Some(Attribute {
            init_level: attr(id),
            level_from_cp: 0,
            cp_spent: 0,
        })
    };
    q.attributes = Some(AttributeCache {
        flags: 0x1FF,
        strength: a(1),
        endurance: a(2),
        quickness: a(3),
        coordination: a(4),
        focus: a(5),
        self_: a(6),
        health: Some(SecondaryAttribute::default()),
        stamina: Some(SecondaryAttribute::default()),
        mana: Some(SecondaryAttribute::default()),
    });
    for id in 1..=54 {
        q.set(
            StatKey::new(StatType::Skill, id),
            StatValue::Skill(Skill {
                sac: 2,
                ..Skill::default()
            }),
        );
    }
    let mut row = Weenie::new(player);
    row.qualities = Some(q);
    world.tables.weenies.insert(player, row);
    for (era, store, want) in [
        (
            "end of retail",
            pyreal_dat::testing::open_store_or_fail(),
            &EOR[..],
        ),
        (
            "February 2005",
            pyreal_dat::testing::open_classic_store_or_fail(),
            &FEB_2005[..],
        ),
        (
            "launch",
            pyreal_dat::testing::open_launch_store_or_fail(),
            &LAUNCH[..],
        ),
    ] {
        let mut hud = Hud::new();
        hud.player_desc_received = true;
        hud.load_tables(&store, &world);
        hud.rebuild_panel_tables(&world);
        let view = HudView {
            hud: &hud,
            world: &world,
        };
        let got: Vec<_> = hud
            .skills
            .iter()
            .map(|s| (s.id, s.name.clone(), skill_formula(&s.formula)))
            .collect();
        let want: Vec<_> = want
            .iter()
            .map(|(id, name, words)| (*id, (*name).to_owned(), words.map(str::to_owned)))
            .collect();
        assert_eq!(got, want, "{era}");
        for s in &hud.skills {
            let f = s.formula;
            let given = view
                .skill_advancement(s.id)
                .expect("the skill's numbers")
                .from_attributes;
            let term = |id: u32, mult: u32| if id == 0 { 0 } else { mult * attr(id) };
            let sum = term(f.attr1, f.mult1) + term(f.attr2, f.mult2) + f.add;
            assert_eq!(
                given,
                (2 * sum + f.divisor) / (2 * f.divisor),
                "{era} {}",
                s.name
            );
        }
    }
}

/// Every skill's description is its own in each era's skill table, one plain line of text. The
/// texts are the game's, so only their shape and a word of a few is checked.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the end-of-retail, February 2005 and launch dats: --features retail-dats"
)]
fn every_era_s_skills_carry_their_descriptions() {
    use pyreal_client_model::{Weenie, World};
    let player = ObjectId(0x5000_0001);
    let mut world = World::new();
    world.player = Some(player);
    let mut row = Weenie::new(player);
    row.qualities = Some(pyreal_client_model::Qualities::new());
    world.tables.weenies.insert(player, row);
    let skills = |store: &pyreal_dat::RetailDatStore| {
        let mut hud = Hud::new();
        hud.player_desc_received = true;
        hud.load_tables(store, &world);
        hud.rebuild_panel_tables(&world);
        hud.skills
    };
    let eor = skills(&pyreal_dat::testing::open_store_or_fail());
    let feb_2005 = skills(&pyreal_dat::testing::open_classic_store_or_fail());
    let launch = skills(&pyreal_dat::testing::open_launch_store_or_fail());
    assert_eq!((eor.len(), feb_2005.len(), launch.len()), (38, 36, 35));
    for s in eor.iter().chain(&feb_2005).chain(&launch) {
        let d = &s.description;
        assert!((20..200).contains(&d.chars().count()), "{}: {d:?}", s.name);
        assert!(!d.contains(['\n', '\r', '\\']), "{}: {d:?}", s.name);
        assert_eq!(d.trim(), d, "{}", s.name);
    }
    let says = |skills: &[SkillEntry], name: &str, word: &str| {
        let s = skills.iter().find(|s| s.name == name);
        s.unwrap_or_else(|| panic!("no {name}"))
            .description
            .contains(word)
    };
    // The last skills retail added.
    for (name, word) in [
        ("Recklessness", "power bar"),
        ("Sneak Attack", "behind"),
        ("Dirty Fighting", "weaken"),
        ("Dual Wield", "off hand"),
        ("Void Magic", "nether"),
        ("Summoning", "summon"),
    ] {
        assert!(says(&eor, name, word), "{name}");
    }
    // Sneak Attack gave Deception more to do, and its text says so only then.
    assert!(says(&eor, "Deception", "Sneak Attack"));
    assert!(!says(&feb_2005, "Deception", "Sneak Attack"));
    // Skills later eras retired.
    assert!(says(&feb_2005, "Unarmed Combat", "punch"));
    assert!(says(&launch, "Appraise Item", "items"));
}

/// The allegiance window's background asks: the shard's refusal and its not-found line print
/// nothing, and the same lines print when the player caused them.
#[test]
fn the_allegiance_windows_background_refusals_print_nothing() {
    use pyreal_client_model::allegiance::{BranchAccess, NO_ALLEGIANCE_AUTHORITY};
    let err =
        |code| ui_event(&pyreal_protocol::comms::CommunicationWeenieError { error_type: code });
    let line = |text: &str| {
        ui_event(&pyreal_protocol::comms::CommunicationTextboxString {
            text: text.into(),
            text_type: 0,
        })
    };
    let mut h = Hud::new();
    let mut w = pyreal_client_model::World::new();
    let mut sink = pyreal_client_model::NullRequests;
    w.ask_allegiance_branch(&mut sink, ObjectId(10), "Dee", 0.0);
    assert!(h
        .apply_events(&[err(NO_ALLEGIANCE_AUTHORITY)], &mut w)
        .is_empty());
    assert_eq!(
        h.apply_events(&[err(NO_ALLEGIANCE_AUTHORITY)], &mut w)
            .len(),
        1
    );
    w.allegiance_branches.access = BranchAccess::Granted;
    w.ask_allegiance_branch(&mut sink, ObjectId(11), "Eve", 0.0);
    let missing = "Eve not found in this allegiance";
    assert!(h.apply_events(&[line(missing)], &mut w).is_empty());
    assert_eq!(h.apply_events(&[line(missing)], &mut w).len(), 1);
}

/// The shard's refusal of the allegiance window's name prints as it always does and is kept for
/// the window, the 24-hour one with its wait filled in.
#[test]
fn a_refused_allegiance_name_prints_and_is_kept_for_the_window() {
    use pyreal_protocol::comms::{
        CommunicationWeenieError, CommunicationWeenieErrorWithString as WithString,
    };
    let in_use = ui_event(&CommunicationWeenieError { error_type: 0x0569 });
    let too_soon = ui_event(&WithString {
        error_type: 0x056A,
        text: "3 hours".into(),
    });
    for (event, words) in [
        (
            in_use,
            "That allegiance name is already in use. Please choose another name.",
        ),
        (
            too_soon,
            "You may only change your allegiance name once every 24 hours. You may change your \
             allegiance name again in 3 hours.",
        ),
    ] {
        let mut h = Hud::new();
        let mut w = pyreal_client_model::World::new();
        w.name_allegiance(&mut pyreal_client_model::NullRequests, "The Wanderers", 0.0);
        assert_eq!(h.apply_events(&[event], &mut w).len(), 1);
        assert_eq!(
            crate::allegiance_view::roster(&w, None, None).name_refusal,
            Some(("The Wanderers".to_owned(), words.to_owned()))
        );
    }
}

#[test]
fn an_items_arcane_lore_requirement_follows_the_skill_as_buffed_now() {
    use pyreal_client_model::{StatKey, StatType, StatValue, Weenie, World};
    use pyreal_protocol::types::qualities::{Enchantment, Skill, StatMod};
    use pyreal_protocol::{archive::PackedHash, types::appraisal::AppraisalProfile};
    use pyreal_rules::enchant::ench_type;
    const ARCANE_LORE: u32 = 14;
    const BUFF: u32 = 1234;
    let player = ObjectId(0x5000_0001);
    let item = ObjectId(0x8000_0010);
    let mut world = World::new();
    world.player = Some(player);
    let mut row = Weenie::new(player);
    let mut q = pyreal_client_model::Qualities::new();
    q.set(
        StatKey::new(StatType::Skill, ARCANE_LORE),
        StatValue::Skill(Skill {
            sac: 2,
            init_level: 290,
            ..Skill::default()
        }),
    );
    row.qualities = Some(q);
    world.tables.weenies.insert(player, row);
    world.tables.weenies.insert(item, Weenie::new(item));
    let mut profile = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    profile.tables.ints = Some(PackedHash {
        table_size: 8,
        entries: vec![(0x6D, 300)],
    });
    world.appraisal.set(item, profile);
    let mut hud = Hud::new();
    hud.player_desc_received = true;
    hud.skill_table = Some(pyreal_assets::tables::SkillTable {
        id: DataId(0x0E00_0004),
        buckets: 1,
        skills: [(
            ARCANE_LORE,
            pyreal_assets::tables::SkillBase {
                description: String::new(),
                name: "Arcane Lore".into(),
                icon: 0,
                trained_cost: 0,
                specialized_cost: 0,
                category: 0,
                chargen_use: 0,
                min_level: 1,
                formula: pyreal_assets::tables::SkillFormula {
                    w: 0,
                    x: 0,
                    y: 0,
                    z: 1,
                    attr1: 0,
                    attr2: 0,
                },
                upper_bound: 0.0,
                lower_bound: 0.0,
                learn_mod: 1.0,
            },
        )]
        .into_iter()
        .collect(),
    });
    let unmet = |hud: &Hud, world: &World| {
        let p = HudView { hud, world }.appraisal(item).expect("assessed");
        pyreal_presentation::equip::unmet(&p).activation[0]
    };
    assert!(unmet(&hud, &world), "290 is short of 300");
    let buff = Enchantment {
        id: BUFF,
        duration: -1.0,
        smod: StatMod {
            kind: ench_type::SKILL | ench_type::ADDITIVE,
            key: ARCANE_LORE,
            value: 20.0,
        },
        ..Enchantment::default()
    };
    assert!(world.update_player_enchantment(&buff, pyreal_primitives::LocalTime(1.0)));
    assert!(!unmet(&hud, &world), "310 with the buff");
    world.remove_player_enchantment(BUFF);
    assert!(unmet(&hud, &world), "290 again once it is gone");
}

/// Each era's experience table grants one skill credit at its own levels: launch has none at
/// level 32 (Twilight's Gleaming added it), February 2005 none past 125, and the end of retail
/// one at each of 200, 225, 250 and 275. At the cap no later level grants any.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the three eras' dats: --features retail-dats"
)]
fn each_eras_table_names_the_next_skill_credit_level() {
    use pyreal_rules::advancement::next_skill_credit;
    type Want = &'static [(u32, Option<(u32, u32)>)];
    let world = pyreal_client_model::World::default();
    let eor: Want = &[
        (1, Some((2, 1))),
        (10, Some((12, 1))),
        (30, Some((32, 1))),
        (130, Some((140, 1))),
        (200, Some((225, 1))),
        (274, Some((275, 1))),
        (275, None),
    ];
    let feb_2005: Want = &[
        (1, Some((2, 1))),
        (30, Some((32, 1))),
        (120, Some((125, 1))),
        (125, None),
        (126, None),
    ];
    let launch: Want = &[
        (1, Some((2, 1))),
        (29, Some((35, 1))),
        (30, Some((35, 1))),
        (120, Some((125, 1))),
        (126, None),
    ];
    for (era, store, cap, want) in [
        (
            "end of retail",
            pyreal_dat::testing::open_store_or_fail(),
            275,
            eor,
        ),
        (
            "February 2005",
            pyreal_dat::testing::open_classic_store_or_fail(),
            126,
            feb_2005,
        ),
        (
            "launch",
            pyreal_dat::testing::open_launch_store_or_fail(),
            126,
            launch,
        ),
    ] {
        let mut h = Hud::new();
        h.load_tables(&store, &world);
        let v = HudView {
            hud: &h,
            world: &world,
        };
        assert_eq!(GameView::era(&v).expect("a world").level_cap, cap, "{era}");
        let credits = GameView::level_credits(&v);
        assert!(credits.iter().all(|&n| n <= 1), "{era}: one credit a level");
        for &(level, next) in want {
            assert_eq!(
                next_skill_credit(credits, level),
                next,
                "{era} level {level}"
            );
        }
    }
}

/// A fellowship's even shares follow the server's rules: retail's table has no row past ten
/// members, and DreamWeave's twenty share 13.5% each.
#[test]
fn a_fellowship_s_even_shares_follow_the_server_s_rules() {
    use pyreal_client_model::World;
    use pyreal_rules::fellowship::{Fellow, Fellowship};
    let mut world = World::new();
    let mut f = Fellowship {
        share_xp: true,
        even_xp_split: true,
        leader: ObjectId(1),
        ..Fellowship::default()
    };
    for id in 1..=20u32 {
        f.members.insert(
            ObjectId(id),
            Fellow {
                level: 300,
                ..Fellow::default()
            },
        );
    }
    world.fellowship = Some(f);
    let hud = Hud::new();
    let shares = |world: &World| {
        let view = HudView { hud: &hud, world };
        let f = view.fellowship().expect("a fellowship");
        assert!(f
            .members
            .iter()
            .all(|m| m.xp_permille == f.members[0].xp_permille));
        (f.members[0].xp_percent, f.members[0].xp_permille)
    };
    assert_eq!(shares(&world), (0, 0), "retail's table ends at ten");
    world.fellowship_rules = crate::known_servers::facts(Some("dreamweave")).fellowship;
    assert_eq!(shares(&world), (13, 135));
    let drop_to = |world: &mut World, n: u32| {
        let f = world.fellowship.as_mut().expect("a fellowship");
        f.members.retain(|id, _| id.0 <= n);
    };
    drop_to(&mut world, 10);
    assert_eq!(shares(&world), (27, 270));
    drop_to(&mut world, 9);
    assert_eq!(shares(&world), (30, 300), "the server's 0.3 at nine");
    world.fellowship_rules = crate::known_servers::facts(Some("conquest")).fellowship;
    assert_eq!(shares(&world), (31, 320), "Conquest's at nine");
    world.fellowship_rules = pyreal_rules::fellowship::Rules::RETAIL;
    assert_eq!(shares(&world), (31, 311), "retail's 31.11% at nine");
    drop_to(&mut world, 6);
    assert_eq!(
        shares(&world),
        (44, 450),
        "retail's truncated whole percent"
    );
}
