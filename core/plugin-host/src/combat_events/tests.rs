use std::collections::{BTreeMap, BTreeSet};

use pyreal_client_runtime::frame_hook::WireMessage;
use pyreal_plugin_api::combat::{AttackKind, CombatEvent, DamageType, Side};
use pyreal_plugin_api::Value;
use pyreal_protocol::codecs::Dir;
use pyreal_protocol::{Message, Reader};

use super::{CombatTracker, Sight, KILL_WAIT};

/// A world of named creatures at places along a line, for the decoder.
#[derive(Default)]
struct Line {
    /// Each object: its name, whether it is a creature, and where it stands on the line.
    objects: BTreeMap<u32, (String, bool, Option<f32>)>,
    selected: Option<u32>,
    /// Creatures behind a wall from the character.
    hidden: BTreeSet<u32>,
    /// How far each creature is turned from the line to the character, in degrees.
    turned: BTreeMap<u32, f32>,
}

impl Line {
    fn creature(&mut self, id: u32, name: &str, at: f32) {
        self.objects.insert(id, (name.into(), true, Some(at)));
    }
}

impl Sight for Line {
    fn name(&self, id: u32) -> Option<String> {
        self.objects.get(&id).map(|o| o.0.clone())
    }

    fn is_creature(&self, id: u32) -> bool {
        self.objects.get(&id).is_some_and(|o| o.1)
    }

    fn named(&self, name: &str) -> Vec<(u32, Option<f32>)> {
        self.objects
            .iter()
            .filter(|(_, o)| o.1 && o.0 == name)
            .map(|(id, o)| (*id, o.2.map(f32::abs)))
            .collect()
    }

    fn between(&self, a: u32, b: u32) -> Option<f32> {
        Some((self.objects.get(&a)?.2? - self.objects.get(&b)?.2?).abs())
    }

    fn selected(&self) -> Option<u32> {
        self.selected
    }

    fn in_sight(&self, id: u32) -> Option<bool> {
        Some(!self.hidden.contains(&id))
    }

    fn facing(&self, id: u32) -> Option<f32> {
        self.turned.get(&id).copied()
    }
}

fn event<M: Message>(m: &M) -> WireMessage {
    WireMessage {
        dir: Dir::S2c,
        blob: pyreal_protocol::write_blob(m).expect("writes"),
    }
}

fn sent<M: Message>(m: &M) -> WireMessage {
    let body = pyreal_protocol::write_blob(m).expect("writes");
    let mut blob = 0xF7B1_u32.to_le_bytes().to_vec();
    blob.extend(1_u32.to_le_bytes());
    blob.extend(&body);
    WireMessage {
        dir: Dir::C2s,
        blob,
    }
}

fn swing(target: u32) -> WireMessage {
    sent(&pyreal_protocol::combat::CombatTargetedMeleeAttack {
        target: pyreal_primitives::ObjectId(target),
        attack_height: 1,
        power_level: 0.8,
    })
}

fn hit(name: &str, damage: u32) -> WireMessage {
    event(&pyreal_protocol::combat::AttackerNotification {
        defender_name: name.into(),
        damage_type: 0x1,
        percent: 0.3,
        damage,
        ..Default::default()
    })
}

fn struck(name: &str, damage: u32) -> WireMessage {
    event(&pyreal_protocol::combat::DefenderNotification {
        attacker_name: name.into(),
        damage_type: 0x1,
        percent: 0.05,
        damage,
        ..Default::default()
    })
}

fn taken_from(events: &[CombatEvent]) -> Vec<Option<u32>> {
    events
        .iter()
        .filter_map(|e| match e {
            CombatEvent::Damage {
                side: Side::Taken,
                other,
                ..
            } => Some(*other),
            _ => None,
        })
        .collect()
}

#[test]
fn a_blow_taken_goes_to_the_one_of_its_name_in_sight_and_facing_the_character() {
    let mut w = Line::default();
    w.creature(1, "Goldenback Tusker", 1.5);
    w.creature(2, "Goldenback Tusker", 2.2);
    w.creature(3, "Goldenback Tusker", 2.0);
    // The nearest stands behind a wall, the next nearest has its back turned.
    w.hidden.insert(1);
    w.turned.insert(3, 170.0);
    w.turned.insert(2, 10.0);
    let mut t = CombatTracker::new();
    let e = t.feed(&[struck("Goldenback Tusker", 12)], &w, 1.0);
    assert_eq!(taken_from(&e), vec![Some(2)]);
    // With nothing known of sight or facing, the nearest.
    let mut plain = Line::default();
    plain.creature(1, "Goldenback Tusker", 1.5);
    plain.creature(2, "Goldenback Tusker", 2.2);
    let e = CombatTracker::new().feed(&[struck("Goldenback Tusker", 12)], &plain, 1.0);
    assert_eq!(taken_from(&e), vec![Some(1)]);
    // The only one of the name is the one, wherever it stands.
    let mut one = Line::default();
    one.creature(4, "Goldenback Tusker", 9.0);
    one.hidden.insert(4);
    let e = CombatTracker::new().feed(&[struck("Goldenback Tusker", 12)], &one, 1.0);
    assert_eq!(taken_from(&e), vec![Some(4)]);
}

#[test]
fn a_blow_taken_goes_to_one_of_its_name_close_by_before_one_far_off_or_with_no_place() {
    let mut w = Line::default();
    // The one hitting stands close, read as behind a wall and turned away.
    w.creature(1, "Tusker Slave", 2.0);
    w.hidden.insert(1);
    w.turned.insert(1, 90.0);
    w.creature(2, "Tusker Slave", 18.0);
    w.turned.insert(2, 10.0);
    let e = CombatTracker::new().feed(&[struck("Tusker Slave", 10)], &w, 1.0);
    assert_eq!(taken_from(&e), vec![Some(1)]);
    // One the client holds with no place never goes ahead of a placed one.
    w.objects.insert(3, ("Tusker Slave".into(), true, None));
    w.turned.insert(2, 90.0);
    let e = CombatTracker::new().feed(&[struck("Tusker Slave", 10)], &w, 1.0);
    assert_eq!(taken_from(&e), vec![Some(1)]);
    w.objects.remove(&1);
    let e = CombatTracker::new().feed(&[struck("Tusker Slave", 10)], &w, 1.0);
    assert_eq!(taken_from(&e), vec![Some(2)]);
}

#[test]
fn a_death_motion_marks_only_its_own_monster_and_the_next_blow_goes_to_one_alive() {
    let mut w = Line::default();
    w.creature(1, "Tusker Slave", 2.0);
    w.creature(2, "Tusker Slave", 3.0);
    let mut t = CombatTracker::new();
    let e = t.feed(&[dies(1)], &w, 1.0);
    assert_eq!(
        e,
        vec![CombatEvent::Health {
            id: 1,
            fraction: 0.0
        }]
    );
    let e = t.feed(&[struck("Tusker Slave", 10)], &w, 1.5);
    assert_eq!(taken_from(&e), vec![Some(2)]);
    // Gone from the client, the dead one's mark goes with it.
    w.objects.remove(&1);
    let e = t.feed(&[struck("Tusker Slave", 10)], &w, 2.0);
    assert_eq!(taken_from(&e), vec![Some(2)]);
}

fn notice(text: &str) -> WireMessage {
    event(&pyreal_protocol::combat::VictimNotificationOther {
        message: text.into(),
    })
}

/// The death motion of `id`, as the server broadcasts it.
fn dies(id: u32) -> WireMessage {
    use pyreal_protocol::movement::{
        InterpretedMotionState, MovementBody, MovementBuffer, MovementSetObjectMovement,
    };
    let b = MovementBuffer {
        body: MovementBody {
            current_style: 0x3D,
            interpreted: Some(InterpretedMotionState {
                current_style: Some(0x3D),
                forward_command: Some(0x11),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    event(&MovementSetObjectMovement {
        id: pyreal_primitives::ObjectId(id),
        instance_sequence: 1,
        movement: MovementSetObjectMovement::encode_movement(&b).expect("encodes"),
    })
}

fn magic(text: &str) -> WireMessage {
    event(&pyreal_protocol::comms::CommunicationTextboxString {
        text: text.into(),
        text_type: 7,
    })
}

fn kills(events: &[CombatEvent]) -> Vec<(u32, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            CombatEvent::Kill { id, own, .. } => Some((*id, *own)),
            _ => None,
        })
        .collect()
}

fn dealt_to(events: &[CombatEvent]) -> Vec<Option<u32>> {
    events
        .iter()
        .filter_map(|e| match e {
            CombatEvent::Damage {
                side: Side::Dealt,
                other,
                ..
            } => Some(*other),
            _ => None,
        })
        .collect()
}

#[test]
fn a_cleave_naming_three_of_one_name_strikes_three_monsters_and_three_kills_follow() {
    let mut w = Line::default();
    for (id, at) in [(1, 2.0), (2, 3.0), (3, 4.5), (4, 30.0)] {
        w.creature(id, "Mattekar", at);
    }
    let mut t = CombatTracker::new();
    let e = t.feed(
        &[
            swing(2),
            hit("Mattekar", 20),
            hit("Mattekar", 18),
            hit("Mattekar", 15),
        ],
        &w,
        1.0,
    );
    assert_eq!(
        dealt_to(&e),
        vec![Some(2), Some(1), Some(3)],
        "the target first, then nearest to it"
    );
    let e = t.feed(
        &[
            notice("You cleave Mattekar in twain!"),
            dies(2),
            notice("Mattekar is fatally punctured!"),
            dies(1),
            dies(3),
            notice("You smite Mattekar mightily!"),
        ],
        &w,
        1.5,
    );
    let mut k = kills(&e);
    k.sort_unstable();
    assert_eq!(k, vec![(1, true), (2, true), (3, true)]);
    assert_eq!(t.kills, 3);
    // The fourth, never struck, lives on and a death motion repeated is no second kill.
    let e = t.feed(&[dies(2)], &w, 2.0);
    assert!(kills(&e).is_empty());
}

#[test]
fn two_of_one_name_the_first_dies_and_the_second_is_struck_by_its_own_id() {
    let mut w = Line::default();
    w.creature(10, "Drudge Skulker", 2.0);
    w.creature(11, "Drudge Skulker", 3.0);
    let mut t = CombatTracker::new();
    let e = t.feed(&[swing(10), hit("Drudge Skulker", 30)], &w, 1.0);
    assert_eq!(dealt_to(&e), vec![Some(10)]);
    let e = t.feed(
        &[
            notice("You beat Drudge Skulker to a lifeless pulp!"),
            dies(10),
        ],
        &w,
        2.0,
    );
    assert_eq!(kills(&e), vec![(10, true)]);
    w.objects.remove(&10);
    let e = t.feed(&[swing(11), hit("Drudge Skulker", 12)], &w, 3.0);
    assert_eq!(dealt_to(&e), vec![Some(11)]);
    // A blow named for the twin while the first's body still stands goes to the living one.
    let mut w2 = Line::default();
    w2.creature(10, "Drudge Skulker", 2.0);
    w2.creature(11, "Drudge Skulker", 3.0);
    let mut t2 = CombatTracker::new();
    t2.feed(&[swing(10), hit("Drudge Skulker", 30), dies(10)], &w2, 1.0);
    let e = t2.feed(&[hit("Drudge Skulker", 9)], &w2, 1.2);
    assert_eq!(dealt_to(&e), vec![Some(11)]);
}

#[test]
fn a_notice_and_a_death_meet_in_either_order_and_a_death_no_notice_claims_is_another_kill() {
    let mut w = Line::default();
    w.creature(1, "Banderling Guard", 2.0);
    w.creature(2, "Banderling Guard", 9.0);
    let mut t = CombatTracker::new();
    t.feed(&[swing(1), hit("Banderling Guard", 40)], &w, 1.0);
    // The motion first, the notice a moment later.
    assert!(kills(&t.feed(&[dies(1)], &w, 1.1)).is_empty());
    assert_eq!(
        kills(&t.feed(&[notice("You cleave Banderling Guard in twain!")], &w, 1.4)),
        vec![(1, true)]
    );
    // Another's kill: no notice comes, but its health is nothing at once.
    let e = t.feed(&[dies(2)], &w, 2.0);
    assert!(kills(&e).is_empty());
    assert_eq!(
        e,
        vec![CombatEvent::Health {
            id: 2,
            fraction: 0.0
        }]
    );
    assert_eq!(kills(&t.feed(&[], &w, 2.0 + KILL_WAIT)), vec![(2, false)]);
    // A notice that no death follows is let go.
    t.feed(&[notice("You smite Nobody mightily!")], &w, 10.0);
    assert!(kills(&t.feed(&[], &w, 10.0 + KILL_WAIT)).is_empty());
    assert_eq!(t.kills, 1);
}

/// A K'nath has no death to play: its death motion and its removal come in one frame.
#[test]
fn a_monster_gone_in_the_frame_it_dies_in_is_a_kill() {
    let mut line = Line::default();
    line.creature(7, "K'nath Z'bog", 4.0);
    let mut t = CombatTracker::new();
    t.feed(&[swing(7)], &line, 1.0);
    let gone = Line::default();
    let notice = notice("You knock K'nath Z'bog into next Morningthaw!");
    let events = t.feed(&[notice, dies(7)], &gone, 2.0);
    assert_eq!(kills(&events), vec![(7, true)]);
}

#[test]
fn spell_lines_are_hits_drains_resists_and_debuffs_landed_with_their_types() {
    let mut w = Line::default();
    w.creature(7, "Carpenter Wasp", 5.0);
    w.creature(8, "Brown Rabbit", 6.0);
    let mut t = CombatTracker::new();
    let cast = sent(&pyreal_protocol::combat::MagicCastTargetedSpell {
        target: pyreal_primitives::ObjectId(7),
        spell_id: 27,
    });
    let e = t.feed(
        &[
            cast.clone(),
            magic("Carpenter Wasp resists your spell"),
            cast,
            magic("Critical hit! You incinerate Carpenter Wasp for 19 points with Flame Bolt I."),
            magic("With Harm Other I you drain 5 points of health from Brown Rabbit."),
            magic("You cast Imperil Other I on Brown Rabbit"),
            magic("You resist the spell cast by Carpenter Wasp"),
            magic("Carpenter Wasp singes you for 13 points with Flame Bolt I."),
            magic("You cast Armor Self I on yourself"),
        ],
        &w,
        1.0,
    );
    assert!(matches!(
        &e[0],
        CombatEvent::Attack {
            target: 7,
            kind: AttackKind::Magic,
            spell: Some(27),
            ..
        }
    ));
    assert!(matches!(
        &e[1],
        CombatEvent::Resisted {
            side: Side::Dealt,
            other: Some(7),
            ..
        }
    ));
    assert!(matches!(&e[2], CombatEvent::Attack { target: 7, .. }));
    let e: Vec<CombatEvent> = e.into_iter().skip(1).collect();
    assert!(matches!(
        &e[2],
        CombatEvent::Damage {
            side: Side::Dealt,
            other: Some(7),
            amount: 19,
            damage_type: DamageType::Fire,
            critical: true,
            ..
        }
    ));
    assert!(matches!(
        &e[3],
        CombatEvent::Damage {
            other: Some(8),
            amount: 5,
            damage_type: DamageType::Drain,
            ..
        }
    ));
    assert!(
        matches!(&e[4], CombatEvent::Landed { other: Some(8), spell, .. } if spell == "Imperil Other I")
    );
    assert!(matches!(
        &e[5],
        CombatEvent::Resisted {
            side: Side::Taken,
            other: Some(7),
            ..
        }
    ));
    assert!(matches!(
        &e[6],
        CombatEvent::Damage {
            side: Side::Taken,
            other: Some(7),
            amount: 13,
            damage_type: DamageType::Fire,
            ..
        }
    ));
    assert_eq!(e.len(), 7, "a spell on oneself is no combat event: {e:?}");
}

/// Some servers write big hits short; read as no number, the monster looked out of reach.
#[test]
fn spell_lines_with_short_or_grouped_numbers_are_hits_too() {
    let mut w = Line::default();
    w.creature(7, "Ironclaw", 5.0);
    let e = CombatTracker::new().feed(
        &[
            magic("You nick Ironclaw for 48.7K points with Incantation of Force Streak."),
            magic("With Harm Other I you drain 1,234 points of health from Ironclaw."),
            magic("Ironclaw singes you for 1.2M points with Flame Bolt I."),
        ],
        &w,
        1.0,
    );
    let amounts: Vec<u32> = e
        .iter()
        .filter_map(|e| match e {
            CombatEvent::Damage { amount, .. } => Some(*amount),
            _ => None,
        })
        .collect();
    assert_eq!(amounts, [48_700, 1_234, 1_200_000]);
}

#[test]
fn a_debuff_cast_over_another_landed_on_the_monster_too() {
    let mut w = Line::default();
    w.creature(8, "Brown Rabbit", 6.0);
    for also in [
        "",
        ", refreshing Corrosion VI",
        ", surpassing Corrosion V",
        ", but it is surpassed by Corrosion VII",
    ] {
        let line = format!("You cast Corrosion VI on Brown Rabbit{also}");
        let e = CombatTracker::new().feed(&[magic(&line)], &w, 1.0);
        assert!(
            matches!(&e[..], [CombatEvent::Landed { other: Some(8), spell, .. }] if spell == "Corrosion VI"),
            "{line}: {e:?}"
        );
    }
}

// --- Recorded sessions ---------------------------------------------------------------------------

/// A recorded session's messages with its time, and the creatures it created, as the client
/// would know them at each message.
struct Recorded {
    rows: Vec<(f64, WireMessage)>,
}

fn recorded(slug: &str) -> Recorded {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/message-corpus")
        .join(slug)
        .join("blobs.jsonl");
    let text = std::fs::read_to_string(&path).expect("the recording is in the repository");
    let mut rows = Vec::new();
    for line in text.lines() {
        let v = Value::from_json(line).expect("a row");
        let hex = v.get("payload_hex").as_str().unwrap_or_default().to_owned();
        let blob: Vec<u8> = (0..hex.len() / 2)
            .filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
            .collect();
        let dir = if v.get("dir").as_str() == Some("c2s") {
            Dir::C2s
        } else {
            Dir::S2c
        };
        rows.push((
            v.get("t_rel").as_f64().unwrap_or(0.0),
            WireMessage { dir, blob },
        ));
    }
    Recorded { rows }
}

/// Every event the recording gives, each message fed as its own frame at its time, with the
/// world learned from its creates and deletes.
fn replay(slug: &str) -> (Vec<CombatEvent>, BTreeMap<u32, String>) {
    let r = recorded(slug);
    let mut w = Line::default();
    let mut ever = BTreeMap::new();
    let mut t = CombatTracker::new();
    let mut out = Vec::new();
    let mut player = None;
    for (at, m) in &r.rows {
        if m.dir == Dir::S2c {
            let op = u32::from_le_bytes(m.blob[..4].try_into().unwrap_or_default());
            let body = &m.blob[4..];
            if op == 0xF745 || op == 0xF746 {
                if op == 0xF746 {
                    player = u32::from_le_bytes(body[..4].try_into().unwrap_or_default()).into();
                } else if let Ok(c) = pyreal_protocol::objects::ItemCreateObject::read(
                    &mut Reader::with_origin(body, 4),
                ) {
                    let d = &c.0.wdesc;
                    let creature = d.obj_type & pyreal_rules::weenie::item_type::CREATURE != 0
                        && d.bitfield & pyreal_rules::weenie::bitfield::CORPSE == 0
                        && Some(c.0.id.0) != player;
                    w.objects.insert(c.0.id.0, (d.name.clone(), creature, None));
                    ever.insert(c.0.id.0, d.name.clone());
                }
            } else if op == 0xF747 {
                let id = u32::from_le_bytes(body[..4].try_into().unwrap_or_default());
                w.objects.remove(&id);
            }
        }
        out.extend(t.feed(std::slice::from_ref(m), &w, *at));
    }
    out.extend(t.feed(&[], &w, 1.0e9));
    (out, ever)
}

fn count(events: &[CombatEvent], f: impl Fn(&CombatEvent) -> bool) -> usize {
    events.iter().filter(|e| f(e)).count()
}

#[test]
fn a_recorded_melee_fight_gives_its_swings_hits_evades_health_and_the_kill_by_id() {
    let (e, names) = replay("melee-attack-run");
    let chicken = 0x8000_033A;
    let swings = count(
        &e,
        |e| matches!(e, CombatEvent::Attack { target, kind: AttackKind::Melee, .. } if *target == chicken),
    );
    assert!(swings >= 5, "{swings} swings at the chicken");
    let hits: Vec<&CombatEvent> = e
        .iter()
        .filter(|e| {
            matches!(
                e,
                CombatEvent::Damage {
                    side: Side::Dealt,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(hits.len(), 9, "the recording's nine hits");
    for h in &hits {
        assert!(
            matches!(h, CombatEvent::Damage { other: Some(id), name, damage_type: DamageType::Bludgeon, .. } if names.get(id) == Some(name)),
            "{h:?}"
        );
    }
    assert!(hits.iter().any(|h| h.monster() == Some(chicken)));
    assert_eq!(
        count(&e, |e| matches!(
            e,
            CombatEvent::Evaded {
                side: Side::Dealt,
                other: Some(_),
                ..
            }
        )),
        11
    );
    assert!(count(&e, |e| matches!(e, CombatEvent::Health { .. })) >= 30);
    assert!(e.contains(&CombatEvent::Health {
        id: chicken,
        fraction: 0.0
    }));
    let k = kills(&e);
    assert_eq!(k.len(), 3, "the recording's three kills: {k:?}");
    assert_eq!(k[0], (chicken, true));
    assert!(k.iter().all(|(id, own)| *own && names.contains_key(id)));
}

#[test]
fn a_recorded_solo_session_gives_blows_both_ways_spell_lines_and_every_kill_by_id() {
    let (e, names) = replay("long-solo-play");
    let n = |f: &dyn Fn(&CombatEvent) -> bool| count(&e, f);
    assert_eq!(
        n(&|e| matches!(
            e,
            CombatEvent::Damage {
                side: Side::Dealt,
                spell: None,
                ..
            }
        )),
        24
    );
    assert_eq!(
        n(&|e| matches!(
            e,
            CombatEvent::Damage {
                side: Side::Taken,
                spell: None,
                ..
            }
        )),
        21
    );
    assert_eq!(
        n(&|e| matches!(
            e,
            CombatEvent::Evaded {
                side: Side::Dealt,
                ..
            }
        )),
        10
    );
    assert_eq!(
        n(&|e| matches!(
            e,
            CombatEvent::Evaded {
                side: Side::Taken,
                ..
            }
        )),
        25
    );
    assert!(
        n(&|e| matches!(
            e,
            CombatEvent::Resisted {
                side: Side::Dealt,
                ..
            }
        )) >= 1
    );
    assert!(
        n(&|e| matches!(
            e,
            CombatEvent::Damage {
                side: Side::Dealt,
                spell: Some(_),
                damage_type: DamageType::Fire,
                ..
            }
        )) >= 1
    );
    assert!(
        n(
            &|e| matches!(e, CombatEvent::Landed { spell, .. } if spell.starts_with("Imperil Other"))
        ) >= 1
    );
    // Every blow the server named is told by the id of a monster of that name.
    for ev in &e {
        if let CombatEvent::Damage { other, name, .. } | CombatEvent::Evaded { other, name, .. } =
            ev
        {
            assert!(
                other.is_some_and(|id| names.get(&id) == Some(name)),
                "{name} not told by its id: {ev:?}"
            );
        }
    }
    let own: Vec<u32> = kills(&e).into_iter().filter(|k| k.1).map(|k| k.0).collect();
    assert_eq!(own.len(), 12, "the recording's twelve kills: {own:?}");
    let mut once = own.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), 12, "each by its own id");
}

#[test]
fn recorded_spell_lines_name_a_drain_a_resist_and_a_players_bolt() {
    let (e, _) = replay("early-inventory-and-casting");
    assert!(e.iter().any(|e| matches!(
        e,
        CombatEvent::Damage { side: Side::Dealt, damage_type: DamageType::Drain, amount: 5, name, .. } if name == "Brown Rabbit"
    )));
    assert_eq!(kills(&e).iter().filter(|k| k.1).count(), 2);
    let (e, _) = replay("long-movement-run");
    assert!(e.iter().any(|e| matches!(e, CombatEvent::Resisted { side: Side::Taken, name, .. } if name == "Banderling Captain")));
    assert_eq!(
        e.iter()
            .filter(|e| matches!(
                e,
                CombatEvent::Damage {
                    side: Side::Taken,
                    damage_type: DamageType::Fire,
                    spell: Some(_),
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(kills(&e).iter().any(|k| k.1), "the guard cleaved in twain");
}

#[test]
#[ignore = "a timing: run in release under the quiet machine lock"]
fn timing_the_decoder_over_a_recorded_session() {
    let r = recorded("long-solo-play");
    let (_, names) = replay("long-solo-play");
    let mut w = Line::default();
    for (id, n) in &names {
        w.objects.insert(*id, (n.clone(), true, None));
    }
    let rounds = 50;
    let started = std::time::Instant::now();
    let mut events = 0;
    for _ in 0..rounds {
        let mut t = CombatTracker::new();
        for (at, m) in &r.rows {
            events += t.feed(std::slice::from_ref(m), &w, *at).len();
        }
    }
    let took = started.elapsed();
    #[allow(clippy::cast_precision_loss)]
    let per = took.as_secs_f64() / (rounds * r.rows.len()) as f64;
    println!(
        "decoder: {} messages x {rounds}, {:.2} us a message, {events} events",
        r.rows.len(),
        per * 1e6
    );
}

#[test]
fn a_notice_goes_to_the_monster_the_character_struck_when_two_of_its_name_die_together() {
    let mut w = Line::default();
    w.creature(1, "Drudge Skulker", 2.0);
    w.creature(2, "Drudge Skulker", 12.0);
    w.creature(3, "Mattekar", 6.0);
    let mut t = CombatTracker::new();
    // The character strikes the far drudge, then turns on the mattekar; a fellow kills the near
    // drudge as the far one falls to the character's bleeding blow.
    t.feed(&[swing(2), hit("Drudge Skulker", 30)], &w, 1.0);
    t.feed(&[swing(3)], &w, 1.2);
    let e = t.feed(
        &[
            dies(1),
            dies(2),
            notice("You beat Drudge Skulker to a lifeless pulp!"),
        ],
        &w,
        1.5,
    );
    assert_eq!(kills(&e), vec![(2, true)]);
    assert_eq!(kills(&t.feed(&[], &w, 1.5 + KILL_WAIT)), vec![(1, false)]);
}

#[test]
fn a_bolt_landing_after_the_next_cast_went_is_the_targets_among_monsters_of_one_name() {
    // Four drudges; the character casts at the second nearest, and each bolt's hit comes in the
    // frame the next cast goes out, before it or after it.
    let mut w = Line::default();
    for (id, at) in [(1, 3.0), (2, 5.0), (3, 6.0), (4, 9.0)] {
        w.creature(id, "Drudge Skulker", at);
    }
    let mut t = CombatTracker::new();
    let cast = || {
        sent(&pyreal_protocol::combat::MagicCastTargetedSpell {
            target: pyreal_primitives::ObjectId(2),
            spell_id: 27,
        })
    };
    let hit = || magic("You singe Drudge Skulker for 26 points with Flame Bolt I.");
    let mut to = Vec::new();
    to.extend(dealt_to(&t.feed(&[cast()], &w, 1.0)));
    for i in 0..4 {
        let now = 2.6 + f64::from(i) * 1.6;
        let frame = if i % 2 == 0 {
            [cast(), hit()]
        } else {
            [hit(), cast()]
        };
        to.extend(dealt_to(&t.feed(&frame, &w, now)));
    }
    to.extend(dealt_to(&t.feed(&[hit()], &w, 9.0)));
    assert_eq!(to, vec![Some(2); 5]);
    // A resist late the same way is the target's too.
    let e = t.feed(
        &[cast(), magic("Drudge Skulker resists your spell")],
        &w,
        10.0,
    );
    assert!(e.iter().any(|e| matches!(
        e,
        CombatEvent::Resisted {
            side: Side::Dealt,
            other: Some(2),
            ..
        }
    )));
}

#[test]
fn a_spell_cast_with_no_target_goes_at_the_selection_and_its_hits_are_that_monsters() {
    // A spell whose formula names no target is sent untargeted, at what is selected.
    let mut w = Line::default();
    for (id, at) in [(1, 3.0), (2, 5.0), (3, 6.0)] {
        w.creature(id, "Drudge Skulker", at);
    }
    w.selected = Some(3);
    let mut t = CombatTracker::new();
    let cast = || sent(&pyreal_protocol::combat::MagicCastUntargetedSpell { spell_id: 27 });
    let hit = || magic("You singe Drudge Skulker for 26 points with Flame Bolt I.");
    let e = t.feed(&[cast()], &w, 1.0);
    assert!(matches!(
        &e[0],
        CombatEvent::Attack {
            target: 3,
            kind: AttackKind::Magic,
            spell: Some(27),
            ..
        }
    ));
    let mut to = Vec::new();
    to.extend(dealt_to(&t.feed(&[hit(), cast()], &w, 2.6)));
    to.extend(dealt_to(&t.feed(&[hit(), cast()], &w, 4.2)));
    to.extend(dealt_to(&t.feed(&[hit()], &w, 5.8)));
    assert_eq!(to, vec![Some(3); 3]);
}
