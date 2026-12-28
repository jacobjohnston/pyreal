//! The records a world publishes apart from its data patch, laid over a store above the world's
//! overlay: a record the published folder holds is read before the overlay's and the base's, it
//! is in none of the iterations, dropping it uncovers what was beneath, and it goes back over a
//! reloaded store. A published folder is refused over another base.
//! Fixture: small containers made in a temp folder with the dat writer.

use std::path::{Path, PathBuf};

use pyreal_dat::container::{CELL_DATFILE, LOCAL_DATFILE, PORTAL_DATFILE};
use pyreal_dat::overlay::{OverlayDir, OverlayError, OverlayWriter};
use pyreal_dat::write::DatWriter;
use pyreal_dat::{ModernDat, RetailDatStore, ITERATION_LIST};
use pyreal_primitives::{AssetSource, DataId};

const KEPT: DataId = DataId(0x0600_0001);
const PATCHED: DataId = DataId(0x0600_0002);
const DELETED: DataId = DataId(0x0600_0003);
const NEW: DataId = DataId(0x0600_F000);
const WORLD: &str = "a world";
const PUBLISHED: &str = "a world's published records";

fn base_set(dir: &Path, kept: &[u8]) {
    let make = |name: &str, block: u32, set: u32, subset: u32, records: &[(DataId, &[u8])]| {
        let mut w =
            DatWriter::create(&dir.join(name), block, set, subset, 0x400 + block * 64).unwrap();
        let all: Vec<u32> = (1..=10).collect();
        w.save(
            ITERATION_LIST,
            &pyreal_dat::iteration::encode(&all),
            1,
            0,
            1,
        )
        .unwrap();
        for (id, bytes) in records {
            w.save(*id, bytes, 1, 5, 1).unwrap();
        }
    };
    make(
        ModernDat::Portal.file_name(),
        0x400,
        PORTAL_DATFILE,
        0,
        &[(KEPT, kept), (PATCHED, b"old"), (DELETED, b"doomed")],
    );
    make(ModernDat::Cell.file_name(), 0x100, CELL_DATFILE, 1, &[]);
    make(ModernDat::Local.file_name(), 0x400, LOCAL_DATFILE, 1, &[]);
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pyreal-published-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("base")).unwrap();
    d
}

/// The world's data patch: one revision replacing a record and deleting another.
fn write_patch(store: &RetailDatStore, dir: &OverlayDir) {
    let portal = store.portal();
    let mut w = OverlayWriter::open_or_create(
        &dir.container(ModernDat::Portal),
        portal,
        "client_portal.dat",
        WORLD,
        1,
    )
    .unwrap();
    w.save(portal, PATCHED, b"patched", 1, 11, 1).unwrap();
    w.tombstone(DELETED, 0, 11).unwrap();
    w.add_iteration(11, 1).unwrap();
    w.flush(1).unwrap();
}

fn publish(store: &RetailDatStore, dir: &OverlayDir, records: &[(DataId, &[u8])]) {
    let mut w = OverlayWriter::open_or_create(
        &dir.container(ModernDat::Portal),
        store.portal(),
        "client_portal.dat",
        PUBLISHED,
        1,
    )
    .unwrap();
    for (id, bytes) in records {
        w.put(*id, bytes, 2, 2079, 1).unwrap();
    }
    w.flush(1).unwrap();
}

#[test]
fn a_published_record_is_read_before_the_overlays_and_is_in_no_iteration() {
    let root = scratch("order");
    let base = root.join("base");
    base_set(&base, b"kept");
    pyreal_dat::protect_install(&base);
    let store = RetailDatStore::open_dir(&base).unwrap();
    let patch = OverlayDir::new(&root.join("overlay")).unwrap();
    write_patch(&store, &patch);
    let published = OverlayDir::new(&root.join("published")).unwrap();
    publish(
        &store,
        &published,
        &[(PATCHED, b"published"), (DELETED, b"back"), (NEW, b"new")],
    );

    let patched = store.clone().with_overlay(&patch, Some(WORLD)).unwrap();
    let s = patched
        .clone()
        .with_published(&published, Some(PUBLISHED))
        .unwrap();
    assert!(s.has_published() && s.has_overlay());
    assert_eq!(s.published_dir(), Some(&published));
    // Over the data patch's record, over its deletion, and where nothing was.
    assert_eq!(s.read_portal(PATCHED).unwrap(), b"published");
    assert_eq!(s.read_portal(DELETED).unwrap(), b"back");
    assert_eq!(s.read_portal(NEW).unwrap(), b"new");
    assert_eq!(s.read_portal(KEPT).unwrap(), b"kept");
    assert!(s.exists(NEW) && s.exists(DELETED));
    assert_eq!(s.portal().entry(NEW).map(|e| e.iteration), Some(2079));
    assert_eq!(
        s.portal().iter_ids().collect::<Vec<_>>(),
        vec![KEPT, PATCHED, DELETED, NEW, ITERATION_LIST]
    );
    assert_eq!(s.portal().len(), 5);
    // The iterations are the base's and the data patch's, as without it.
    assert_eq!(
        s.portal().iteration_list().unwrap(),
        patched.portal().iteration_list().unwrap()
    );
    assert_eq!(s.portal().iteration_list().unwrap().last(), Some(&11));
    // The world named is the data patch's, and the files it is written against have neither.
    assert_eq!(s.overlay_world().as_deref(), Some(WORLD));
    assert_eq!(s.portal().base().read(PATCHED).unwrap(), b"old");

    // Laying the data patch again keeps the published records over it.
    let relaid = s
        .clone()
        .without_overlay()
        .with_overlay(&patch, Some(WORLD))
        .unwrap();
    assert_eq!(relaid.read_portal(PATCHED).unwrap(), b"published");
    // A reload reads both again.
    let mut again = s.clone();
    again.reload().unwrap();
    assert_eq!(again.read_portal(PATCHED).unwrap(), b"published");
    assert_eq!(again.read_portal(NEW).unwrap(), b"new");

    // Without them, what was beneath shows.
    let bare = s.without_published();
    assert!(!bare.has_published());
    assert_eq!(bare.read_portal(PATCHED).unwrap(), b"patched");
    assert!(bare.read_portal(DELETED).is_err() && bare.read_portal(NEW).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_record_dropped_from_the_published_folder_uncovers_what_was_beneath() {
    let root = scratch("dropped");
    let base = root.join("base");
    base_set(&base, b"kept");
    let store = RetailDatStore::open_dir(&base).unwrap();
    let published = OverlayDir::new(&root.join("published")).unwrap();
    publish(
        &store,
        &published,
        &[(PATCHED, b"published"), (NEW, b"new")],
    );
    let s = store
        .clone()
        .with_published(&published, Some(PUBLISHED))
        .unwrap();
    assert_eq!(s.read_portal(PATCHED).unwrap(), b"published");
    drop(s);

    let mut w = OverlayWriter::open_or_create(
        &published.container(ModernDat::Portal),
        store.portal(),
        "client_portal.dat",
        PUBLISHED,
        1,
    )
    .unwrap();
    assert!(w.revert(PATCHED).unwrap());
    w.flush(1).unwrap();
    drop(w);
    let s = store
        .clone()
        .with_published(&published, Some(PUBLISHED))
        .unwrap();
    assert_eq!(s.read_portal(PATCHED).unwrap(), b"old");
    assert_eq!(s.read_portal(NEW).unwrap(), b"new");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_published_folder_is_refused_over_another_base_and_under_another_name() {
    let root = scratch("refused");
    let base = root.join("base");
    base_set(&base, b"kept");
    let store = RetailDatStore::open_dir(&base).unwrap();
    let published = OverlayDir::new(&root.join("published")).unwrap();
    publish(&store, &published, &[(NEW, b"new")]);

    assert!(matches!(
        store.clone().with_published(&published, Some("another")),
        Err(OverlayError::OtherWorld { .. })
    ));
    let other = root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    base_set(&other, b"kept, and more");
    let other = RetailDatStore::open_dir(&other).unwrap();
    assert!(matches!(
        other.with_published(&published, Some(PUBLISHED)),
        Err(OverlayError::BaseMismatch { .. })
    ));
    let _ = std::fs::remove_dir_all(&root);
}
