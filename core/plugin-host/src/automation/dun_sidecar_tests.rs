//! RynthAi's doorway list tests (`DunRouteTests`' doorway half): the flags survive a save and a
//! load, an edited file gets none, a route the route maker didn't write is never touched, a
//! broken list never breaks loading, and a save again replaces its entry and drops the gone.

use std::path::PathBuf;

use pyreal_automation::{Place, Route, RouteKind, Waypoint};

use super::*;

/// A folder of its own under the system's temporary folder, emptied.
fn fresh(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("pyreal-dun-sidecar-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn route(n: usize) -> Route {
    Route {
        name: "r".into(),
        kind: RouteKind::Once,
        points: (0..n)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                Waypoint::Walk(Place {
                    cell: 0x7E7E_0100,
                    x: i as f32,
                    y: 0.0,
                    z: 0.0,
                })
            })
            .collect(),
    }
}

#[test]
fn the_flags_survive_a_save_and_a_load_and_an_edited_file_gets_none() {
    let dir = fresh("survive");
    std::fs::write(dir.join("Hive exit.nav"), b"route one").unwrap();
    assert_eq!(
        record(&dir, "Hive exit.nav", b"route one", 0x7E7E, 4, vec![1, 2]),
        Ok(None)
    );
    let mut r = route(4);
    let line = restore(&dir, "hive exit.nav", b"route one", &mut r).expect("a line");
    assert!(
        line.contains("2 doorway point(s) restored") && line.contains("7E7E"),
        "{line}"
    );
    assert!(
        matches!(r.points[1], Waypoint::Doorway(_)) && matches!(r.points[2], Waypoint::Doorway(_))
    );
    assert!(matches!(r.points[0], Waypoint::Walk(_)) && matches!(r.points[3], Waypoint::Walk(_)));

    let mut edited = route(4);
    let line = restore(&dir, "Hive exit.nav", b"route one, edited", &mut edited).expect("said");
    assert!(
        line.contains("was changed since the route maker saved it"),
        "{line}"
    );
    assert!(edited.points.iter().all(|p| matches!(p, Waypoint::Walk(_))));

    let mut longer = route(5);
    let line = restore(&dir, "Hive exit.nav", b"route one", &mut longer).expect("said");
    assert!(
        line.contains("has 5 points, the route maker saved 4"),
        "{line}"
    );

    let mut other = route(4);
    assert_eq!(
        restore(&dir, "Mine.nav", b"route one", &mut other),
        None,
        "not one of its routes: nothing said"
    );
    assert!(other.points.iter().all(|p| matches!(p, Waypoint::Walk(_))));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_broken_list_never_breaks_loading_and_the_next_save_writes_a_good_one() {
    let dir = fresh("corrupt");
    std::fs::write(dir.join("A.nav"), b"a").unwrap();
    std::fs::write(dir.join(FILE_NAME), b"{ not json").unwrap();
    let mut r = route(3);
    let line = restore(&dir, "A.nav", b"a", &mut r).expect("said");
    assert!(
        line.contains("is corrupt") && line.contains("runs without doorway points"),
        "{line}"
    );
    let said = record(&dir, "A.nav", b"a", 0x0289, 3, vec![0]).unwrap();
    assert!(said.is_some_and(|s| s.contains("written again")));
    let (list, problem) = read(&dir);
    assert_eq!(problem, None);
    assert_eq!(list.len(), 1);
    assert_eq!(
        restore(&dir, "A.nav", b"a", &mut r).map(|l| l.contains("1 doorway")),
        Some(true)
    );

    // An entry with a wrong field is skipped, the rest read.
    let text = r#"{"version":1,"routes":[{"file":"x.nav","sha256":"00","landblock":"0289","points":2,"doorways":[0]},
        {"file":"A.nav","sha256":"ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb","landblock":"0289","points":3,"doorways":[0,5]}]}"#;
    let (list, problem) = parse(text.as_bytes());
    assert!(list.is_empty(), "a short hash and a doorway past the end");
    assert!(problem.unwrap().contains("2 entry(ies) not understood"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_again_replaces_its_entry_and_drops_the_entries_whose_file_is_gone() {
    let dir = fresh("prune");
    for f in ["b.nav", "A.nav", "gone.nav"] {
        std::fs::write(dir.join(f), f).unwrap();
        record(&dir, f, f.as_bytes(), 0x0289, 2, vec![1]).unwrap();
    }
    std::fs::remove_file(dir.join("gone.nav")).unwrap();
    record(&dir, "B.NAV", b"new", 0x0289, 3, vec![2]).unwrap();
    let (list, _) = read(&dir);
    let names: Vec<&str> = list.iter().map(|e| e.file.as_str()).collect();
    assert_eq!(
        names,
        ["A.nav", "B.NAV"],
        "in name order, the old b dropped, the gone one pruned"
    );
    assert_eq!(list[1].points, 3);
    assert_eq!(list[1].sha256, hash(b"new"));
    let text = std::fs::read_to_string(dir.join(FILE_NAME)).unwrap();
    assert!(
        text.starts_with("{\n  \"about\": \"RynthAi's dungeon route maker"),
        "{text}"
    );
    assert!(text.contains("\"landblock\": \"0289\""), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_hash_is_sha256_in_lower_case_hex() {
    assert_eq!(
        hash(b"a"),
        "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
    );
}
