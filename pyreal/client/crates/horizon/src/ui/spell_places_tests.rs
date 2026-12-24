use pyreal_navigation::RecallPlace;
use pyreal_primitives::{CellId, Frame, Quat, Vec3};

use super::*;

fn at(cell: u32, x: f32, y: f32) -> Position {
    Position::new(
        CellId(cell),
        Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
    )
}

fn mark(kind: PlaceKind, name: &str, (ns, ew): (f64, f64)) -> Place {
    Place {
        kind,
        name: name.to_owned(),
        ns,
        ew,
        detail: None,
        on_era_map: true,
        at: None,
        to: None,
    }
}

/// Arwic's landing by its portal.
fn arwic() -> Position {
    at(0xC6A9_001B, 79.2, 57.6)
}

fn said(ties: bool, to: Option<Position>, name: Option<&str>, portal: Option<&str>) -> SpellPlace {
    SpellPlace {
        ties,
        place: RecallPlace {
            to,
            name: name.map(str::to_owned),
            portal: portal.map(str::to_owned),
        },
    }
}

fn text(place: &SpellPlace, marks: &[Place], below: Option<bool>) -> Option<String> {
    line(place, marks, &|_| below)
}

#[test]
fn a_landing_in_a_town_names_it_with_its_coordinates() {
    let (ns, ew) = spot(&arwic());
    let marks = [
        mark(PlaceKind::Town, "Arwic", (ns, ew + 0.5)),
        // A nearer mark that is neither a town nor a landmark names nothing.
        mark(PlaceKind::Cottage, "Arwic Cottage", (ns, ew)),
    ];
    let coords = coords_text_f64((ns, ew));
    assert_eq!(coords, "33.5N 56.8E");
    assert_eq!(
        text(&said(false, Some(arwic()), None, None), &marks, None).as_deref(),
        Some("Destination: Arwic (33.5N 56.8E)")
    );
    assert_eq!(
        text(&said(true, Some(arwic()), None, None), &marks, None).as_deref(),
        Some("Tied to: Arwic (33.5N 56.8E)")
    );
}

#[test]
fn away_from_towns_the_portal_s_name_a_nearby_town_or_the_coordinates_say_where() {
    let (ns, ew) = spot(&arwic());
    let near = [mark(PlaceKind::Town, "Arwic", (ns + 2.0, ew))];
    let far = [mark(PlaceKind::Town, "Arwic", (ns + 9.0, ew))];
    let named = said(false, Some(arwic()), Some("Fort Tethana"), None);
    let bare = said(false, Some(arwic()), None, None);
    let of = |place, marks: &[Place]| text(place, marks, None);
    assert_eq!(
        of(&named, &near).as_deref(),
        Some("Destination: Fort Tethana (33.5N 56.8E)")
    );
    assert_eq!(
        of(&bare, &near).as_deref(),
        Some("Destination: Near Arwic (33.5N 56.8E)")
    );
    assert_eq!(of(&bare, &far).as_deref(), Some("Destination: 33.5N 56.8E"));
}

#[test]
fn a_dungeon_is_named_without_coordinates_and_a_room_in_a_town_is_the_town() {
    let (ns, ew) = spot(&arwic());
    let marks = [mark(PlaceKind::Town, "Arwic", (ns, ew))];
    let inside = at(0xC6A9_0105, 79.2, 57.6);
    let market = said(false, Some(inside), Some("Marketplace"), None);
    assert_eq!(
        text(&market, &marks, Some(true)).as_deref(),
        Some("Destination: Marketplace")
    );
    let nameless = said(false, Some(inside), None, None);
    assert_eq!(
        text(&nameless, &marks, Some(true)).as_deref(),
        Some("Destination: An unnamed dungeon")
    );
    assert_eq!(
        text(&nameless, &marks, Some(false)).as_deref(),
        Some("Destination: Arwic (33.5N 56.8E)")
    );
}

#[test]
fn a_tie_to_a_portal_of_unknown_destination_names_the_portal() {
    let tied = |ties| said(ties, None, Some("Aerlinthe"), Some("Aerlinthe Portal"));
    for ties in [false, true] {
        assert_eq!(
            text(&tied(ties), &[], None).as_deref(),
            Some("Tied to: Aerlinthe Portal")
        );
    }
    assert_eq!(text(&said(false, None, None, None), &[], None), None);
}

#[test]
fn the_lines_follow_what_is_known() {
    let marks = Arc::new(Vec::new());
    let mut lines = SpellLines::default();
    lines.follow(&Arc::default(), &marks, None);
    assert_eq!(lines.line(48), None);
    let known = Arc::new(SpellPlaces::from([(
        48,
        said(false, Some(arwic()), None, None),
    )]));
    lines.follow(&known, &marks, None);
    assert_eq!(lines.line(48), Some("Destination: 33.5N 56.8E"));
    lines.follow(&Arc::default(), &marks, None);
    assert_eq!(lines.line(48), None);
}
