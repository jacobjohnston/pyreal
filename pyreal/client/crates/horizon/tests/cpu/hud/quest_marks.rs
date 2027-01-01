//! The marks over quest givers on a world that sends them (DreamWeave): asked for once, a sign
//! over the name, the quest's title over the selection's, and none while the setting is off.

use pyreal_client_contract::UiRequest;
use pyreal_client_model::server_feed::quest_givers::{QuestGiver, QuestMark};
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{BlipKind, GameState, Nameplate, Relation, Target};
use pyreal_horizon::ui::quest_marks::quest_sign;
use pyreal_primitives::ObjectId;

use crate::Harness;

const NPC: ObjectId = ObjectId(0x7000_0011);

fn beside_a_giver(mark: Option<QuestMark>) -> GameState {
    let giver = mark.map(|mark| QuestGiver {
        mark,
        title: "A Lost Ring".into(),
        hint: "Find the ring.".into(),
    });
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        server_id: Some("dreamweave".into()),
        target: Some(Target {
            id: NPC,
            name: "Aun Laria".into(),
            relation: Relation::Npc,
            ..Target::default()
        }),
        nameplates: vec![Nameplate {
            id: NPC,
            name: "Aun Laria".into(),
            x: 960.0,
            y: 500.0,
            kind: BlipKind::Selected,
            selected: true,
            bounds: Rect::new(920.0, 500.0, 80.0, 200.0),
            distance: Some(12.0),
            nearness: 1.0,
        }],
        quest_givers: giver.into_iter().map(|g| (NPC, g)).collect(),
        ..GameState::default()
    }
}

/// The times the marks were asked for in one frame.
fn asks(h: &mut Harness, state: &GameState) -> usize {
    let whole = [3, 0, 0x57, 0x44, 1, 0, 0, 0, 0, 0, 0, 0];
    h.frame(state)
        .requests
        .iter()
        .filter(|r| matches!(r, UiRequest::DreamWeaveMessage(b) if *b == whole))
        .count()
}

/// The quads of mark `m`'s colour in the last frame.
fn drawn(h: &Harness, m: QuestMark) -> usize {
    let colour = quest_sign(m).0 & 0x00FF_FFFF;
    h.list
        .quads
        .iter()
        .filter(|q| q.colour & 0x00FF_FFFF == colour)
        .count()
}

#[test]
fn the_marks_are_asked_for_once_and_only_while_they_show() {
    let mut h = Harness::with_built_in_art();
    let mut state = beside_a_giver(None);
    state.server_id = None;
    h.ui.options.awareness.quest_markers = false;
    assert_eq!(asks(&mut h, &state) + asks(&mut h, &state), 0);
    state.server_id = Some("dreamweave".into());
    assert_eq!(asks(&mut h, &state) + asks(&mut h, &state), 0);
    h.ui.options.awareness.quest_markers = true;
    let asked: usize = (0..5).map(|_| asks(&mut h, &state)).sum();
    assert_eq!(asked, 1);
}

#[test]
fn a_giver_has_its_sign_over_it_until_the_setting_is_off() {
    let mut h = Harness::with_built_in_art();
    for mark in [
        QuestMark::Available,
        QuestMark::InProgress,
        QuestMark::TurnIn,
    ] {
        let bare = beside_a_giver(None);
        h.frame(&bare);
        h.frame(&bare);
        let before = drawn(&h, mark);
        h.frame(&beside_a_giver(Some(mark)));
        assert!(drawn(&h, mark) > before, "{mark:?}");
    }
    let state = beside_a_giver(Some(QuestMark::TurnIn));
    h.ui.options.awareness.quest_markers = false;
    h.frame(&state);
    h.frame(&state);
    assert_eq!(drawn(&h, QuestMark::TurnIn), 0);
}

/// How many quads the last frame drew over the giver, the mark's lights among them.
fn quads_over(h: &mut Harness, mark: Option<QuestMark>, frames: usize) -> usize {
    let state = beside_a_giver(mark);
    for _ in 0..frames {
        h.frame(&state);
    }
    h.list.quads.len()
}

#[test]
fn a_mark_to_act_on_has_its_lights_and_one_under_way_is_quiet() {
    let mut h = Harness::with_built_in_art();
    let bare = quads_over(&mut h, None, 60);
    let quiet = quads_over(&mut h, Some(QuestMark::InProgress), 60) - bare;
    for mark in [QuestMark::Available, QuestMark::TurnIn] {
        let lit = quads_over(&mut h, Some(mark), 60) - bare;
        assert!(lit >= quiet + 5, "{mark:?}: {lit} and {quiet}");
    }
}

/// A mark is one size and as solid however far its giver is, past where the name is gone too, and
/// from the frame it comes.
#[test]
fn a_mark_is_one_size_near_and_far() {
    let mut h = Harness::with_built_in_art();
    let mut state = beside_a_giver(Some(QuestMark::InProgress));
    state.target = None;
    state.nameplates[0].selected = false;
    state.nameplates[0].kind = BlipKind::Npc;
    let mut sizes = Vec::new();
    for nearness in [1.0, 0.5, 0.0] {
        state.nameplates[0].nearness = nearness;
        h.frame(&state);
        let at = |q: &&pyreal_horizon::draw::Quad| q.colour == 0xFFFF_FFFF && q.dst.w == q.dst.h;
        let over = |q: &&pyreal_horizon::draw::Quad| (q.dst.x + q.dst.w / 2.0 - 960.0).abs() < 1.0;
        let mark = h.list.quads.iter().filter(at).find(over);
        sizes.push(mark.expect("the mark").dst.w);
    }
    assert!(
        sizes[0] > 20.0 && sizes.iter().all(|s| *s == sizes[0]),
        "{sizes:?}"
    );
}

#[test]
fn the_target_bar_s_tooltip_tells_of_the_quest() {
    let mut h = Harness::with_built_in_art();
    let state = beside_a_giver(Some(QuestMark::Available));
    h.frame(&state);
    let bar = h.ui.hud.target_debuff_rects(1, 1.0, h.screen)[0];
    h.move_to(bar.x + 60.0, bar.y - 14.0);
    h.frame(&state);
    let (title, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    assert_eq!(title, "Aun Laria");
    assert_eq!(lines, ["Quest available", "A Lost Ring", "Find the ring."]);
}

/// Pointed at in the world, a mark tells of its quest without the giver being selected, and only what
/// it means where the server named none.
#[test]
fn pointing_at_a_mark_tells_of_its_quest() {
    let mut h = Harness::with_built_in_art();
    let mut state = beside_a_giver(Some(QuestMark::TurnIn));
    state.target = None;
    state.nameplates[0].selected = false;
    state.nameplates[0].kind = BlipKind::Npc;
    // Over the name, which stands on the body's top at 500.
    h.move_to(960.0, 450.0);
    h.frame(&state);
    let sign = quest_sign(QuestMark::TurnIn).1;
    let (title, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    assert_eq!(title, "Aun Laria");
    assert_eq!(lines, [sign, "A Lost Ring", "Find the ring."]);
    for g in state.quest_givers.values_mut() {
        (g.title, g.hint) = (String::new(), String::new());
    }
    h.frame(&state);
    let (_, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    assert_eq!(lines, [sign]);
}

/// Where the server named no quest, the tooltip lists what its catalog has the giver give, those
/// that fit the mark first, and asks for the player's standing in them.
#[test]
fn a_mark_with_no_quest_named_lists_the_giver_s_quests() {
    use pyreal_horizon::ui::panels::dreamweave::quests::{op, request, CatalogEntry, Status};
    let mut h = Harness::with_built_in_art();
    let mut state = beside_a_giver(Some(QuestMark::TurnIn));
    for g in state.quest_givers.values_mut() {
        (g.title, g.hint) = (String::new(), String::new());
    }
    state.quest_giver_wcids = [(NPC, 12050)].into_iter().collect();
    h.move_to(960.0, 440.0);
    let given = |title: &str| CatalogEntry {
        title: title.into(),
        giver: "Aun Laria".into(),
        giver_wcid: 12050,
        ..CatalogEntry::default()
    };
    // The first frame reads what is kept for the character.
    h.frame(&state);
    let quests = &mut h.ui.windows.dreamweave.quests;
    quests.version = 6;
    quests.catalog.held = Some([7; 8]);
    quests.catalog.entries = vec![given("Ice"), given("Fire")];
    state.target = None;
    state.nameplates[0].selected = false;
    state.nameplates[0].kind = BlipKind::Npc;
    let sign = quest_sign(QuestMark::TurnIn).1;
    let mut asked = h.frame(&state).requests;
    let (_, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    assert_eq!(lines, [sign, "Ice", "Fire"]);
    asked.extend(h.frame(&state).requests);
    let whole = request(op::CATALOG, 0, "", Some([7; 8]));
    assert!(asked
        .iter()
        .any(|r| matches!(r, UiRequest::DreamWeaveMessage(b) if *b == whole)));
    let standing = |started| Status {
        started,
        eligible: true,
        ..Status::default()
    };
    h.ui.windows.dreamweave.quests.catalog.status =
        vec![Some(standing(false)), Some(standing(true))];
    h.frame(&state);
    let (_, lines) = h.ui.hud.shown_tip().expect("a tooltip");
    assert_eq!(lines, [sign, "Fire: In progress", "Ice: Available"]);
    // Each after the medallion its standing has over a head.
    let before = |mark| Some((mark, false));
    assert_eq!(
        h.ui.hud.shown_tip_medallions(),
        [
            None,
            before(QuestMark::InProgress),
            before(QuestMark::Available)
        ]
    );
    // And in its standing's colour: blue under way, green ready.
    let colours = h.ui.hud.shown_tip_colours();
    assert_eq!(colours, [0, 0xFF6A_A8E8, 0xFF9F_E08A]);
}
