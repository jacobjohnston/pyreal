//! Retail's scrolling pictures: setups whose default script sets a texture velocity.

use pyreal_assets::Setup;
use pyreal_dat::DbType;
use pyreal_engine::asset::object::script_scroll;

use crate::decode;

/// Retail sets a texture velocity on eleven setups' parts by their default scripts, each a gentle
/// scroll under two repeats a second.
#[test]
fn retail_setups_scroll_their_pictures_gently() {
    let store = pyreal_dat::testing::open_store_or_fail();
    let mut found = Vec::new();
    for id in store.ids_of(DbType::Setup) {
        let Some(setup) = decode::<Setup>(&store, DbType::Setup, id) else {
            continue;
        };
        let scroll = script_scroll(&store, &setup);
        if scroll.iter().any(Option::is_some) {
            found.push((id, scroll));
        }
    }
    // Flat pools and planes, among them the stepped lava ways at 0x2C30 (0x02001BEF and its kin).
    assert_eq!(found.len(), 11, "{found:?}");
    for (id, scroll) in &found {
        for [u, v] in scroll.iter().flatten() {
            assert!(u.abs() < 2.0 && v.abs() < 2.0, "{id}: {u} {v}");
        }
    }
}
