//! A dungeon patrol asked of the travel and taken back: the ask goes out as the travel's request
//! under the id answered, and only the answer to it comes back, once.

use std::sync::Arc;

use pyreal_client_model::cmd::CommandInterp;
use pyreal_client_model::World;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::travel::{TravelEvent, TravelRequest, TravelStatus};
use pyreal_navigation::dungeon::{DunBuildRefusal, PatrolAsk, PatrolOutcome};

use super::Nav;

#[derive(Debug)]
struct NoView;
impl pyreal_client_contract::GameView for NoView {}

fn refused(why: &str) -> Arc<PatrolOutcome> {
    let mut out = PatrolOutcome::refused(DunBuildRefusal::Other, why);
    out.log = vec![String::from("DunNav-Patrol: a line")];
    Arc::new(out)
}

#[test]
fn a_patrol_asked_goes_to_the_travel_and_its_answer_is_taken_once() {
    let (view, world, table) = (NoView, World::new(), CommandInterp::new());
    let mut nav = Nav::default();
    let ask = PatrolAsk::new(0x0289_02A5, 110.0, 92.0, -30.0);
    let id = nav.ask_patrol(ask.clone());

    let mut frame = HookFrame::new(&view, &world, &table, 0.0, 0.0, &[], &[]);
    nav.flush_travel(&mut frame);
    let out = frame.into_output();
    assert_eq!(
        out.travel,
        vec![TravelRequest::DungeonPatrol {
            id,
            ask: Box::new(ask)
        }]
    );

    // An answer to something else is left alone; the patrol's is taken.
    let answer = refused("DunNav-Patrol: dungeon graph is empty.");
    let status = TravelStatus {
        events: vec![
            TravelEvent::DungeonPatrol {
                id: id + 100,
                outcome: refused("not ours"),
            },
            TravelEvent::DungeonPatrol {
                id,
                outcome: Arc::clone(&answer),
            },
        ],
        trip: None,
    };
    let frame =
        HookFrame::new(&view, &world, &table, 0.1, 0.1, &[], &[]).with_travel(&status, None);
    let _ = nav.travel_news(&frame);
    let taken = nav.take_patrols();
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].0, id);
    assert_eq!(taken[0].1, answer);
    assert!(nav.take_patrols().is_empty(), "taken once");

    // Told again, it is no longer waited for.
    let _ = nav.travel_news(&frame);
    assert!(nav.take_patrols().is_empty());
}
