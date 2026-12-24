//! Where the recalls lead as the whole client learns it: the player's own requests, the server's
//! words, and a portal walked into, through to the places the spells' tooltips read.
//! Fixture: the retail dats' Holtburg (landblock 0xA9B4), a body built with no device.

use pyreal_client_contract::chat::interface::ChatMessage;
use pyreal_client_model::Request;
use pyreal_primitives::{ObjectId, Vec3};
use pyreal_protocol::combat::MagicCastTargetedSpell;
use pyreal_protocol::types::AppraisalProfile;

use super::teleport_arrival::{
    create_at, logged_in, object_step, teleport_coming, teleport_to, through_the_tunnel, HOME,
    PLAYER,
};
use super::*;
use crate::travel::{LIFESTONE_RECALL, NO_RECALL};

const PORTAL: ObjectId = ObjectId(0x7A9B_4001);
const STONE: ObjectId = ObjectId(0x7A9B_4002);
const PORTAL_RECALL: u32 = 2645;
const SETUP: u32 = 0x0200_01B3;

/// The client in Holtburg as `Ethangar`, a portal at the character's feet and a lifestone by it.
fn beside_a_portal() -> (App<NullShell>, NullShell) {
    let (mut app, mut shell) = logged_in();
    app.host_state.world_name = Some("DreamWeave".into());
    app.playable_at = Some(app.timer.local_time);
    let feet = Vec3::new(97.0, 96.0, 0.0);
    object_step(
        &mut app,
        &mut shell,
        &create_at(PORTAL, SETUP, 0, HOME, feet),
    );
    object_step(
        &mut app,
        &mut shell,
        &create_at(STONE, SETUP, 0, HOME, feet),
    );
    let weenies = &mut app.objects.world.tables.weenies;
    let mut set = |id, change: &dyn Fn(&mut pyreal_protocol::types::PublicWeenieDesc)| {
        change(&mut weenies.get_mut(id).expect("created").pwd);
    };
    set(PLAYER, &|w| w.name = "Ethangar".into());
    set(PORTAL, &|w| {
        w.name = "Portal to a New Place".into();
        w.wcid = 4_000_001;
        w.bitfield |= 0x0004_0000;
    });
    set(STONE, &|w| {
        w.name = "Life Stone".into();
        w.obj_type = pyreal_rules::weenie::item_type::LIFESTONE;
    });
    for _ in 0..30 {
        assert!(app.frame(&mut shell));
    }
    (app, shell)
}

fn cast(app: &mut App<NullShell>, shell: &mut NullShell, spell: u32, at: ObjectId) {
    app.interaction
        .sent_for_travel
        .push(Request::CastTargetedSpell(MagicCastTargetedSpell {
            target: at,
            spell_id: spell,
        }));
    assert!(app.frame(shell));
}

/// A line of the magic kind, as an ACE server sends one.
fn says(app: &mut App<NullShell>, shell: &mut NullShell, body: &str) {
    let line = ChatMessage {
        ty: pyreal_client_contract::chat::failure::MAGIC_CHAT_TYPE,
        body: body.into(),
        ..ChatMessage::default()
    };
    app.travel_recall_answers(&[], &[line]);
    assert!(app.frame(shell));
}

fn told(app: &App<NullShell>) -> Vec<u32> {
    app.travel.told_spell_places().keys().copied().collect()
}

/// Off to another landblock with nothing asked for, as a portal walked into sends the character.
fn sent_away(app: &mut App<NullShell>, shell: &mut NullShell) {
    object_step(app, shell, &teleport_coming());
    object_step(
        app,
        shell,
        &teleport_to(0xC6A9_0001, Vec3::new(12.0, 12.0, 300.0), 1),
    );
    // The tunnel begins with the frame.
    assert!(app.frame(shell));
    through_the_tunnel(app, shell);
    assert!(app.frame(shell));
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn ties_cast_on_an_ace_server_are_told_to_the_tooltips() {
    let (mut app, mut shell) = beside_a_portal();
    assert!(told(&app).is_empty());
    cast(&mut app, &mut shell, 2644, STONE);
    assert!(told(&app).is_empty(), "the server has not said it took");
    says(
        &mut app,
        &mut shell,
        "You have successfully linked with the life stone.",
    );
    assert_eq!(told(&app), [LIFESTONE_RECALL, 2644]);
    cast(&mut app, &mut shell, 47, PORTAL);
    says(
        &mut app,
        &mut shell,
        "You have successfully linked with the portal.",
    );
    let places = app.travel.told_spell_places();
    assert_eq!(
        places[&48].place.portal.as_deref(),
        Some("Portal to a New Place")
    );
}

/// A portal walked into is found where the body stood, though the teleport has moved the body on.
/// One the player has assessed as closed to Portal Recall leaves that spell as it was.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_portal_walked_into_puts_portal_recall_in_doubt_unless_it_cannot_return_there() {
    for closed in [true, false] {
        let (mut app, mut shell) = beside_a_portal();
        let elsewhere = pyreal_primitives::Position::new(
            pyreal_primitives::CellId(0x2681_001D),
            pyreal_primitives::Frame::default(),
        );
        app.travel.recall_positions("Ethangar", &[(9, elsewhere)]);
        assert!(app.frame(&mut shell));
        assert_eq!(told(&app), [PORTAL_RECALL]);
        if closed {
            let answer = AppraisalProfile {
                success_flag: 1,
                tables: pyreal_protocol::types::PropertyTables {
                    ints: Some(pyreal_protocol::archive::PackedHash {
                        entries: vec![(
                            pyreal_client_contract::panels::examination::PORTAL_BITMASK,
                            NO_RECALL,
                        )],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..AppraisalProfile::default()
            };
            let mut out = pyreal_client_model::RecordingSink::default();
            app.objects
                .world
                .set_appraise_info(PORTAL, answer, &mut out);
        }
        sent_away(&mut app, &mut shell);
        assert_eq!(told(&app).is_empty(), !closed, "closed: {closed}");
    }
}
