//! The scene part of a report: the `@report` line, the player, and every object the world holds
//! around them, each with its id, name, weenie class, setup, flag words, whether Pyreal selects
//! it, place and whether the visible sweep counts it in view, nearest first. With the same data
//! files it is enough to set the scene up again without a picture. `@report` copies the nearest
//! of the same object lines after its own line ([`nearby`](crate::bug_report::scene::nearby)).
//!
//! ```text
//! pyreal scene 2
//! report dereth report 1; loc 0xA9B4002A [...]; ...
//! player 0x50000001 "Tester" loc 0xA9B4002A [142.374573 31.550867 94.005005] -0.996720 0 0 -0.080924
//! objects 2, nearest first
//! 0x80001A2C "Drudge Slinker" wcid 940 setup 0x02000123 flags 00000014/00000408/00000010/0000/00000000 selectable loc 0xA9B4002A [...] ...; 12.4 m; in view
//! 0x80001A31 "Short Sword" wcid 351 setup 0x020001A2 flags 00000000/00000000/00000001/0000/00000000 selectable held by 0x80001A2C at 1; 12.4 m; in view
//! ```
//!
//! `flags` is [`SceneFlags`](crate::bug_report::scene::SceneFlags) in this order: the object description bitfield (0x80 UI hidden), the
//! physics state, the item type, the radar blip color and radar behaviour (two digits each), and
//! the second header. A word the server never sent is 0. Then `selectable` or `unselectable`.

use pyreal_primitives::{DataId, ObjectId, Position};

/// The first line of the part, with its version.
pub const HEADER: &str = "pyreal scene 2";

/// A landblock's side, meters.
const BLOCK: f32 = 192.0;

/// One object as the scene names it.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneObject {
    pub id: ObjectId,
    pub name: String,
    /// 0 when the world never said.
    pub wcid: u32,
    pub setup: Option<DataId>,
    /// Where the server put it, when it stands in a cell.
    pub position: Option<Position>,
    /// What holds it, and at which holding location, when it is held.
    pub held_by: Option<(ObjectId, u32)>,
    /// Whether the visible sweep counts it in view.
    pub in_view: bool,
    /// The flag words the server sent for it.
    pub flags: SceneFlags,
    /// Whether Pyreal selects it on a click (`World::found_object_accepted`).
    pub selectable: bool,
}

/// An object's flag words, as the server sent them; 0 for one it never sent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SceneFlags {
    /// The object description bitfield (`ObjectDescriptionFlag`; 0x80 is UI hidden).
    pub bitfield: u32,
    /// The physics state word.
    pub physics_state: u32,
    /// `ITEM_TYPE`.
    pub item_type: u32,
    /// The radar blip color.
    pub radar_blip: u8,
    /// The radar behaviour (`RadarEnum`).
    pub radar: u8,
    /// The second header word.
    pub header2: u32,
}

impl SceneFlags {
    /// The words as fixed-width hex: `bitfield/physics/item type/blip radar/header2`.
    #[must_use]
    pub fn text(&self) -> String {
        format!(
            "{:08X}/{:08X}/{:08X}/{:02X}{:02X}/{:08X}",
            self.bitfield,
            self.physics_state,
            self.item_type,
            self.radar_blip,
            self.radar,
            self.header2
        )
    }
}

/// Where `p` is in the world, meters, from the landblock grid's south-west corner.
fn world_xyz(p: &Position) -> (f32, f32, f32) {
    let x = f32::from(u8::try_from(p.cell.0 >> 24).unwrap_or(0));
    let y = f32::from(u8::try_from((p.cell.0 >> 16) & 0xFF).unwrap_or(0));
    let o = p.frame.origin;
    (x * BLOCK + o.x, y * BLOCK + o.y, o.z)
}

fn distance(a: &Position, b: &Position) -> f32 {
    let (ax, ay, az) = world_xyz(a);
    let (bx, by, bz) = world_xyz(b);
    ((ax - bx).powi(2) + (ay - by).powi(2) + (az - bz).powi(2)).sqrt()
}

/// A name in quotes, with any quote or line break in it made plain.
fn quoted(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '"' => '\'',
            '\n' | '\r' | '\t' => ' ',
            c => c,
        })
        .collect();
    format!("\"{clean}\"")
}

/// Every object but the player, with its distance from `here`, nearest first; an object held by
/// another is placed by its holder, and one with no place comes last.
fn rows(
    player: Option<ObjectId>,
    here: Option<Position>,
    objects: &[SceneObject],
) -> Vec<(f32, &SceneObject)> {
    let place = |o: &SceneObject| {
        o.position.or_else(|| {
            let (holder, _) = o.held_by?;
            objects.iter().find(|h| h.id == holder)?.position
        })
    };
    let mut rows: Vec<(f32, &SceneObject)> = objects
        .iter()
        .filter(|o| player != Some(o.id))
        .map(|o| {
            let d = match (place(o), here) {
                (Some(a), Some(b)) => distance(&a, &b),
                _ => f32::INFINITY,
            };
            (d, o)
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.0.cmp(&b.1.id.0)));
    rows
}

/// One object's line, `d` meters from the player.
fn push_object(out: &mut String, d: f32, o: &SceneObject) {
    out.push_str(&format!("0x{:08X} {}", o.id.0, quoted(&o.name)));
    if o.wcid != 0 {
        out.push_str(&format!(" wcid {}", o.wcid));
    }
    if let Some(s) = o.setup {
        out.push_str(&format!(" setup 0x{:08X}", s.0));
    }
    out.push_str(&format!(" flags {}", o.flags.text()));
    out.push_str(if o.selectable {
        " selectable"
    } else {
        " unselectable"
    });
    match (o.position, o.held_by) {
        (Some(p), _) => out.push_str(&format!(" loc {}", crate::report::loc_text(&p))),
        (None, Some((holder, at))) => {
            out.push_str(&format!(" held by 0x{:08X} at {at}", holder.0));
        }
        (None, None) => out.push_str(" nowhere"),
    }
    if d.is_finite() {
        out.push_str(&format!("; {d:.1} m"));
    }
    out.push_str(if o.in_view { "; in view\n" } else { "\n" });
}

/// The part's text: the report line, the player and the objects, nearest the player first.
/// `player` is the player's id, name and place; an object held by another is placed by its
/// holder.
#[must_use]
pub fn write(
    report_line: &str,
    player: Option<(ObjectId, &str, Position)>,
    objects: &[SceneObject],
) -> String {
    let mut out = String::new();
    out.push_str(HEADER);
    out.push('\n');
    out.push_str("report ");
    out.push_str(report_line);
    out.push('\n');
    if let Some((id, name, p)) = &player {
        out.push_str(&format!(
            "player 0x{:08X} {} loc {}\n",
            id.0,
            quoted(name),
            crate::report::loc_text(p)
        ));
    }
    let rows = rows(
        player.as_ref().map(|(id, _, _)| *id),
        player.as_ref().map(|(_, _, p)| *p),
        objects,
    );
    out.push_str(&format!("objects {}, nearest first\n", rows.len()));
    for (d, o) in rows {
        push_object(&mut out, d, o);
    }
    out
}

/// How far around the player `@report` names objects, meters.
pub const NEARBY_RANGE: f32 = 50.0;

/// The most objects `@report` names.
pub const NEARBY_MOST: usize = 40;

/// What `@report` copies: the report line, unchanged and first, then the objects.
#[derive(Debug, Clone, PartialEq)]
pub struct Nearby {
    pub text: String,
    /// The objects named.
    pub named: usize,
    /// The objects within [`NEARBY_RANGE`], named or not.
    pub within: usize,
}

/// `@report`'s text: the report line, then the objects within [`NEARBY_RANGE`] of the player,
/// nearest first and at most [`NEARBY_MOST`], each on a line of its own as [`write()`] has them.
/// With none, the line alone.
///
/// ```text
/// dereth report 1; loc 0xA9B4002A [...] ...; build pyreal-client 0.4.4 1f1943a4
/// nearby objects 2 within 50 m, nearest first
/// 0x80001A2C "Drudge Slinker" wcid 940 setup 0x02000123 flags 00000014/00000408/00000010/0000/00000000 selectable loc 0xA9B4002A [...] ...; 12.4 m; in view
/// 0x80001A31 "Short Sword" wcid 351 setup 0x020001A2 flags 00000000/00000000/00000001/0000/00000000 selectable held by 0x80001A2C at 1; 12.4 m; in view
/// ```
///
/// The `flags` field is the module note's.
#[must_use]
pub fn nearby(
    report_line: &str,
    player: Option<(ObjectId, Position)>,
    objects: &[SceneObject],
) -> Nearby {
    let mut text = report_line.to_owned();
    let Some((id, here)) = player else {
        return Nearby {
            text,
            named: 0,
            within: 0,
        };
    };
    let rows: Vec<(f32, &SceneObject)> = rows(Some(id), Some(here), objects)
        .into_iter()
        .filter(|(d, _)| *d <= NEARBY_RANGE)
        .collect();
    let within = rows.len();
    let named = within.min(NEARBY_MOST);
    if named > 0 {
        let count = if named < within {
            format!("{named} of {within}")
        } else {
            named.to_string()
        };
        text.push_str(&format!(
            "\nnearby objects {count} within {NEARBY_RANGE} m, nearest first\n"
        ));
        for (d, o) in &rows[..named] {
            push_object(&mut text, *d, o);
        }
        text.pop();
    }
    Nearby {
        text,
        named,
        within,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::{CellId, Frame, Quat, Vec3};

    fn at(cell: u32, x: f32, y: f32) -> Position {
        Position {
            cell: CellId(cell),
            frame: Frame {
                origin: Vec3::new(x, y, 10.0),
                rotation: Quat::IDENTITY,
            },
        }
    }

    fn object(id: u32, name: &str, position: Option<Position>) -> SceneObject {
        SceneObject {
            id: ObjectId(id),
            name: name.into(),
            wcid: 940,
            setup: Some(DataId(0x0200_0123)),
            position,
            held_by: None,
            in_view: true,
            flags: SceneFlags::default(),
            selectable: true,
        }
    }

    #[test]
    fn the_scene_lists_the_objects_nearest_the_player_first() {
        let player = (
            ObjectId(0x5000_0001),
            "Tester",
            at(0xA9B4_002A, 100.0, 100.0),
        );
        let far = object(
            0x8000_0002,
            "Far Drudge",
            Some(at(0xA9B4_002A, 150.0, 100.0)),
        );
        let near = object(
            0x8000_0003,
            "Near Drudge",
            Some(at(0xA9B4_002A, 103.0, 104.0)),
        );
        let next_block = object(0x8000_0004, "Next Block", Some(at(0xAAB4_002A, 0.0, 100.0)));
        let text = write(
            "dereth report 1; loc x",
            Some(player),
            &[far, next_block, near],
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], HEADER);
        assert_eq!(lines[1], "report dereth report 1; loc x");
        assert!(
            lines[2].starts_with("player 0x50000001 \"Tester\" loc 0xA9B4002A"),
            "{text}"
        );
        assert_eq!(lines[3], "objects 3, nearest first");
        assert!(
            lines[4]
                .starts_with("0x80000003 \"Near Drudge\" wcid 940 setup 0x02000123 flags 00000000/00000000/00000000/0000/00000000 selectable loc 0xA9B4002A"),
            "{text}"
        );
        assert!(lines[4].ends_with("; 5.0 m; in view"), "{text}");
        assert!(
            lines[5].contains("Far Drudge") && lines[5].contains("; 50.0 m"),
            "{text}"
        );
        assert!(
            lines[6].contains("Next Block") && lines[6].contains("; 92.0 m"),
            "{text}"
        );
    }

    #[test]
    fn a_held_object_is_placed_by_its_holder() {
        let player = (
            ObjectId(0x5000_0001),
            "Tester",
            at(0xA9B4_002A, 100.0, 100.0),
        );
        let drudge = object(0x8000_0002, "Drudge", Some(at(0xA9B4_002A, 110.0, 100.0)));
        let mut sword = object(0x8000_0003, "Short \"Sword\"", None);
        sword.held_by = Some((ObjectId(0x8000_0002), 1));
        sword.in_view = false;
        let text = write("r", Some(player), &[sword, drudge]);
        let line = text
            .lines()
            .find(|l| l.contains("Sword"))
            .expect("the sword");
        assert_eq!(line, "0x80000003 \"Short 'Sword'\" wcid 940 setup 0x02000123 flags 00000000/00000000/00000000/0000/00000000 selectable held by 0x80000002 at 1; 10.0 m");
    }

    #[test]
    fn the_player_is_named_once_and_an_unplaced_object_comes_last() {
        let me = ObjectId(0x5000_0001);
        let player = (me, "Tester", at(0xA9B4_002A, 100.0, 100.0));
        let text = write(
            "r",
            Some(player),
            &[
                object(me.0, "Tester", None),
                object(0x8000_0009, "Lost", None),
            ],
        );
        assert_eq!(
            text.lines().filter(|l| l.contains("Tester")).count(),
            1,
            "{text}"
        );
        assert!(
            text.ends_with("0x80000009 \"Lost\" wcid 940 setup 0x02000123 flags 00000000/00000000/00000000/0000/00000000 selectable nowhere; in view\n"),
            "{text}"
        );
    }

    #[test]
    fn report_copies_its_line_first_then_the_nearest_objects_within_range() {
        let me = ObjectId(0x5000_0001);
        let here = at(0xA9B4_002A, 100.0, 100.0);
        let line = "dereth report 1; loc 0xA9B4002A [100 100 10] 1 0 0 0; build x";
        let mut objects = vec![
            object(me.0, "Tester", Some(here)),
            object(
                0x8000_0002,
                "Far Drudge",
                Some(at(0xA9B4_002A, 160.0, 100.0)),
            ),
            object(
                0x8000_0003,
                "Near Drudge",
                Some(at(0xA9B4_002A, 103.0, 104.0)),
            ),
            object(0x8000_0004, "Lost", None),
        ];
        let mut sword = object(0x8000_0005, "Sword", None);
        sword.held_by = Some((ObjectId(0x8000_0003), 1));
        objects.push(sword);
        let got = nearby(line, Some((me, here)), &objects);
        assert_eq!((got.named, got.within), (2, 2));
        let lines: Vec<&str> = got.text.lines().collect();
        assert_eq!(lines[0], line, "the report line first, unchanged");
        assert_eq!(lines[1], "nearby objects 2 within 50 m, nearest first");
        assert_eq!(
            &lines[2..],
            [
                "0x80000003 \"Near Drudge\" wcid 940 setup 0x02000123 flags 00000000/00000000/00000000/0000/00000000 selectable loc 0xA9B4002A [103.000000 104.000000 10.000000] 1.000000 0.000000 0.000000 0.000000; 5.0 m; in view",
                "0x80000005 \"Sword\" wcid 940 setup 0x02000123 flags 00000000/00000000/00000000/0000/00000000 selectable held by 0x80000003 at 1; 5.0 m; in view",
            ]
        );
        assert!(!got.text.ends_with('\n'), "{}", got.text);

        // Nothing near: the line alone.
        let alone = nearby(line, Some((me, here)), &objects[..2]);
        assert_eq!((alone.text.as_str(), alone.named), (line, 0));
        assert_eq!(nearby(line, None, &objects).text, line);
    }

    #[test]
    fn an_object_line_carries_its_flag_words_and_whether_it_is_selectable() {
        let me = ObjectId(0x5000_0001);
        let here = at(0x0007_0155, 75.0, -64.0);
        let mut wall = object(0x7000_7EDC, "Wall", Some(at(0x0007_0156, 84.75, -70.0)));
        wall.wcid = 1_001_088;
        wall.setup = Some(DataId(0x0200_0C2E));
        wall.flags = SceneFlags {
            bitfield: 0x0000_0084,
            physics_state: 0x0000_0018,
            item_type: 0x0000_0080,
            radar_blip: 0x0A,
            radar: 0x01,
            header2: 0x0000_0002,
        };
        wall.selectable = false;
        let got = nearby("dereth report 1", Some((me, here)), &[wall]);
        let line = got.text.lines().nth(2).expect("the wall");
        assert!(
            line.starts_with(
                "0x70007EDC \"Wall\" wcid 1001088 setup 0x02000C2E \
                 flags 00000084/00000018/00000080/0A01/00000002 unselectable loc 0x00070156 "
            ),
            "{line}"
        );
    }

    #[test]
    fn report_names_at_most_the_nearest_few_and_says_how_many_were_near() {
        let me = ObjectId(0x5000_0001);
        let here = at(0xA9B4_002A, 100.0, 100.0);
        let crowd: Vec<SceneObject> = (0..60u16)
            .map(|k| {
                let x = 100.0 + f32::from(k) * 0.5;
                object(
                    0x8000_1000 + u32::from(k),
                    "Drudge",
                    Some(at(0xA9B4_002A, x, 100.0)),
                )
            })
            .collect();
        let got = nearby("dereth report 1", Some((me, here)), &crowd);
        assert_eq!((got.named, got.within), (NEARBY_MOST, 60));
        let lines: Vec<&str> = got.text.lines().collect();
        assert_eq!(
            lines[1],
            format!("nearby objects {NEARBY_MOST} of 60 within 50 m, nearest first")
        );
        assert_eq!(lines.len(), 2 + NEARBY_MOST);
        assert!(lines[2].starts_with("0x80001000 "), "{}", lines[2]);
        assert!(lines.last().unwrap().contains("; 19.5 m;"), "{}", got.text);
    }

    #[test]
    fn a_report_pasted_with_its_objects_reads_as_the_line_alone() {
        use crate::report::VisualReport;
        let me = ObjectId(0x5000_0001);
        let here = at(0xA9B4_002A, 100.0, 100.0);
        let line = "dereth report 1; loc 0xA9B4002A [100 100 10] 1 0 0 0; mode chase; build pyreal-client 0.4.4 1f1943a4";
        let mut camp = object(0x8000_0002, "Camp", Some(at(0xA9B4_002A, 104.0, 100.0)));
        camp.name = "mode free; build none".into();
        let got = nearby(line, Some((me, here)), &[camp]);
        assert_eq!(got.named, 1);
        let alone = VisualReport::parse(line).expect("the line reads");
        let pasted =
            VisualReport::parse(&format!("[12:00] {}\n", got.text)).expect("the paste reads");
        assert_eq!(pasted, alone);
        assert_eq!(pasted.build, "pyreal-client 0.4.4 1f1943a4");
        assert_eq!(pasted.mode, "chase");
    }
}
