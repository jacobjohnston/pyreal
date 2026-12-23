//! The people who open a door for whoever talks to them, where the door itself can't be used: a gate
//! only its lever opens, with the lever out of reach. The server says nowhere who opens what, so
//! the doors are listed here, by where they stand.

use pyreal_primitives::Position;

/// One such door and its person.
struct Opened {
    /// The door's landblock and its place there, metres.
    block: u32,
    at: [f32; 3],
    person: &'static str,
}

const OPENED: [Opened; 1] = [
    // Fort Tethana's gate: "Pulls the lever and opens the main door when spoken to."
    Opened {
        block: 0x2581,
        at: [173.71, 83.94, 220.01],
        person: "Fort Tethana Sentry",
    },
];

/// How far off its listed place a door still is that one, metres.
const SAME_DOOR: f32 = 2.0;

/// The name of the person who opens the door standing at `door` when talked to, when one does.
#[must_use]
pub fn door_opener(door: &Position) -> Option<&'static str> {
    let p = door.frame.origin;
    OPENED
        .iter()
        .find(|o| {
            let [x, y, z] = o.at;
            door.cell.0 >> 16 == o.block
                && (p.x - x).powi(2) + (p.y - y).powi(2) + (p.z - z).powi(2) < SAME_DOOR * SAME_DOOR
        })
        .map(|o| o.person)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};

    #[test]
    fn the_sentry_opens_fort_tethanas_gate_and_no_other_door_there() {
        let at = |cell: u32, x: f32, y: f32| {
            Position::new(
                CellId(cell),
                Frame::new(Vec3::new(x, y, 220.0), Quat::IDENTITY),
            )
        };
        let gate = at(0x2581_003C, 173.7, 83.9);
        assert_eq!(door_opener(&gate), Some("Fort Tethana Sentry"));
        // The inn's door, and the same place in the next landblock.
        assert_eq!(door_opener(&at(0x2581_0033, 156.0, 71.0)), None);
        assert_eq!(door_opener(&at(0x2681_003C, 173.7, 83.9)), None);
    }
}
