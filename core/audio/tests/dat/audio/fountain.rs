//! The two waves the fountains play are in the data files and decode.
//! Fixture: the shipped retail DAT records.

use pyreal_assets::audio::Wave;
use pyreal_assets::Decode;
use pyreal_audio::{wave, FOUNTAIN_WAVES};
use pyreal_primitives::AssetSource;

#[test]
fn the_fountain_waves_are_a_few_seconds_each() {
    let store = pyreal_dat::testing::open_store_or_fail();
    for id in FOUNTAIN_WAVES {
        let record = store.read(id).expect("the record");
        let w = Wave::decode_payload(id, &record).expect("a wave");
        let s = wave::decode_native(&w, &record).expect("it decodes").source;
        assert!(
            (3.0..4.0).contains(&s.seconds()),
            "{id:?}: {} s",
            s.seconds()
        );
    }
}
