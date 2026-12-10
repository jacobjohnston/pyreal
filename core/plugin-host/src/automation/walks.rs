//! The walks Hunting an area weighs the monsters outdoors by: the straight line where the body
//! walks it, else a walking route asked of the travel, one at a time and without moving. Hunting
//! a route asks the same for its start's pick indoors, and asks only whether a straight walk is
//! clear on the dungeon's map for the route in sight after a pause.

use std::cmp::Reverse;
use std::collections::VecDeque;

use pyreal_automation::hunt::{Walked, WalksWanted};
use pyreal_automation::Place;
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_client_runtime::travel::TravelRoute;

use super::{hunt, inventory, Native};

/// A search for walks under way.
#[derive(Debug, Default)]
pub(super) struct WalkAsking {
    search: u64,
    /// The monsters still to be looked at, and where each stands.
    left: VecDeque<(u32, Place)>,
    /// The route asked of the travel and not yet answered: the request's number and the monster.
    out: Option<(u64, u32)>,
    /// Routes asked, to number the next.
    asked: u64,
    /// Only whether each straight walk is clear is asked.
    straight: bool,
}

impl WalkAsking {
    /// Take up `wanted`, when it is not the search under way.
    fn take_up(&mut self, wanted: WalksWanted) {
        if wanted.search == self.search {
            return;
        }
        self.search = wanted.search;
        self.out = None;
        self.straight = wanted.straight;
        self.left = if wanted.straight {
            wanted.to.into()
        } else {
            in_order(&wanted.from, wanted.to)
        };
    }
}

/// The order walks from `from` are asked in. The planning builds the ground over a walk's two
/// ends and keeps the last it built, which serves any walk lying inside it: the walks across the
/// most landblocks are asked first, so that fewer are built.
fn in_order(from: &Place, mut to: Vec<(u32, Place)>) -> VecDeque<(u32, Place)> {
    let apart = |p: &Place| {
        let x = (p.cell >> 24).abs_diff(from.cell >> 24);
        let y = ((p.cell >> 16) & 0xFF).abs_diff((from.cell >> 16) & 0xFF);
        x + y
    };
    to.sort_by_key(|(_, p)| Reverse(apart(p)));
    to.into()
}

/// What the travel's answer says of a walk.
fn walked(route: &Result<TravelRoute, String>) -> Walked {
    match route {
        // A route that stops short of the target says nothing of the whole walk.
        Ok(r) => match r.points.last().filter(|_| r.complete) {
            Some(end) => Walked::Way {
                length: r.length,
                end: inventory::place_of(end),
            },
            None => Walked::Unknown,
        },
        Err(why) if why == "no_route" || why.starts_with("only_by_drop") => Walked::NoWay,
        Err(_) => Walked::Unknown,
    }
}

impl Native {
    /// The walks the area hunt waits for: the travel's answers given to it, and the next monster
    /// looked at, one a frame. Nothing is moved and no action is held.
    pub(super) fn walks_answered(&mut self, frame: &HookFrame<'_>, nav: &mut crate::nav::Nav) {
        for (id, route) in nav.take_walks() {
            if let Some((_, monster)) = self.walks.out.filter(|(asked, _)| *asked == id) {
                self.walks.out = None;
                self.hunt
                    .walk_found(self.walks.search, monster, walked(&route));
            }
        }
        let Some(wanted) = self.hunt.walks_wanted() else {
            self.walks.left.clear();
            self.walks.out = None;
            return;
        };
        self.walks.take_up(wanted);
        if self.walks.out.is_some() {
            return;
        }
        let Some((monster, to)) = self.walks.left.pop_front() else {
            return;
        };
        let Some(here) = frame.places.player() else {
            self.hunt
                .walk_found(self.walks.search, monster, Walked::Unknown);
            return;
        };
        let sealed = frame.places.sealed(here.cell) == Some(true);
        let target = hunt::walk_target(Some(&here), &to, sealed);
        if self.walks.straight {
            // A straight walk on the map (RynthAi's `StraightWalkInSight`): unknown where the map
            // can't say.
            let walked = match frame.places.walkable(&here, &target) {
                Some(true) => Walked::Way {
                    length: inventory::place_of(&here).across(&to),
                    end: to,
                },
                Some(false) => Walked::NoWay,
                None => Walked::Unknown,
            };
            self.hunt.walk_found(self.walks.search, monster, walked);
            return;
        }
        // The walk the hunt would send goes straight here (see its handling), so that is its
        // length, and nothing need be planned.
        if nav.goes_straight(frame, &here, &target, frame.local_time) {
            let length = inventory::place_of(&here).distance(&to);
            self.hunt
                .walk_found(self.walks.search, monster, Walked::Way { length, end: to });
            return;
        }
        self.walks.asked += 1;
        self.walks.out = Some((self.walks.asked, monster));
        nav.ask_walk(self.walks.asked, target);
    }
}

#[cfg(test)]
mod tests {
    use pyreal_automation::hunt::Walked;
    use pyreal_automation::Place;
    use pyreal_client_runtime::travel::TravelRoute;
    use pyreal_primitives::{CellId, Frame, Position, Quat, Vec3};

    use super::{in_order, walked};

    fn at(cell: u32, x: f32) -> Position {
        Position::new(
            CellId(cell),
            Frame::new(Vec3::new(x, 20.0, 3.0), Quat::IDENTITY),
        )
    }

    fn route(length: f32, complete: bool) -> TravelRoute {
        TravelRoute {
            points: vec![at(0xA9B4_0001, 10.0), at(0xA9B4_0019, 90.0)],
            doors: Vec::new(),
            length,
            complete,
        }
    }

    #[test]
    fn a_route_answered_gives_its_length_and_end_and_no_route_says_there_is_no_way() {
        assert_eq!(
            walked(&Ok(route(130.0, true))),
            Walked::Way {
                length: 130.0,
                end: Place {
                    cell: 0xA9B4_0019,
                    x: 90.0,
                    y: 20.0,
                    z: 3.0
                }
            }
        );
        assert_eq!(walked(&Ok(route(130.0, false))), Walked::Unknown);
        assert_eq!(walked(&Err("no_route".into())), Walked::NoWay);
        assert_eq!(
            walked(&Err("only_by_drop: a 4 m drop".into())),
            Walked::NoWay
        );
        for other in ["no_world", "no_position", "too_far", "no_target"] {
            assert_eq!(walked(&Err(other.into())), Walked::Unknown, "{other}");
        }
    }

    #[test]
    fn the_walks_across_the_most_landblocks_are_asked_first() {
        let place = |cell| Place {
            cell,
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let to = vec![
            (1, place(0xA9B4_0001)),
            (2, place(0xAAB4_0001)),
            (3, place(0xA8B5_0001)),
            (4, place(0xA9B4_0002)),
        ];
        let order: Vec<u32> = in_order(&place(0xA9B4_0010), to)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(order, [3, 2, 1, 4]);
    }
}
