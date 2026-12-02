//! Every era's data files give the words a spell speaks, joined as the servers join them, and no
//! ordinary sentence is among them.
//! Fixture: the end-of-retail, February 2005 (`PYREAL_TEST_PRETOD_DAT_DIR`) and October 1999
//! (`PYREAL_TEST_LAUNCH_DAT_DIR`) `portal.dat` spell and component tables.

use pyreal_assets::tables::{SpellComponentTable, SpellTable};
use pyreal_assets::Decode;
use pyreal_client_model::chat::spell_words::{joined, joined_in_order, SpellWords};
use pyreal_dat::{ContainerEra, DatFile};
use pyreal_primitives::DataId;

const SPELL_TABLE: DataId = DataId(0x0E00_000E);
const COMPONENT_TABLE: DataId = DataId(0x0E00_000F);
/// Flame Bolt I, whose id every era keeps.
const FLAME_BOLT_I: u32 = 0x5C;

fn tables(
    read: impl Fn(DataId) -> Vec<u8>,
    era: ContainerEra,
) -> (SpellComponentTable, SpellTable) {
    let comps = SpellComponentTable::decode_payload(COMPONENT_TABLE, &read(COMPONENT_TABLE))
        .expect("the component table decodes");
    let spells = SpellTable::decode_payload_in(era, SPELL_TABLE, &read(SPELL_TABLE))
        .expect("the spell table decodes");
    (comps, spells)
}

fn end_of_retail() -> (SpellComponentTable, SpellTable) {
    use pyreal_primitives::AssetSource as _;
    let store = pyreal_dat::testing::open_store_or_fail();
    tables(
        |id| store.read(id).expect("read"),
        store.era_of(SPELL_TABLE),
    )
}

fn february_2005() -> (SpellComponentTable, SpellTable) {
    use pyreal_primitives::AssetSource as _;
    let store = pyreal_dat::testing::open_classic_store_or_fail();
    tables(
        |id| store.read(id).expect("read"),
        store.era_of(SPELL_TABLE),
    )
}

fn october_1999() -> (SpellComponentTable, SpellTable) {
    let path = pyreal_dat::testing::launch_dat_dir()
        .expect("PYREAL_TEST_LAUNCH_DAT_DIR is set")
        .join("portal.dat");
    let file = DatFile::open(&path).expect("opens");
    let era = file.era();
    tables(|id| file.read(id).expect("read"), era)
}

/// The words `spell` speaks, by both joins.
fn words_of(t: &(SpellComponentTable, SpellTable), spell: u32) -> (String, String) {
    let parts: Vec<(u32, &str)> = t.1.spells[&spell]
        .comps
        .iter()
        .filter_map(|c| t.0.components.get(c))
        .map(|c| (c.component_type, c.text.as_str()))
        .collect();
    (joined(&parts), joined_in_order(&parts))
}

/// The checks every era shares: Flame Bolt I speaks two words both joins agree on, every spell's
/// words are held, and plain talk is not.
fn check(t: &(SpellComponentTable, SpellTable)) -> SpellWords {
    let words = SpellWords::from_tables(&t.0, &t.1);
    let (by_type, in_order) = words_of(t, FLAME_BOLT_I);
    assert_eq!(by_type, in_order, "both servers say Flame Bolt I alike");
    assert_eq!(by_type.split(' ').count(), 2, "{by_type:?} is two words");
    assert!(words.contains(&by_type));
    for id in t.1.spells.keys() {
        let (a, b) = words_of(t, *id);
        assert!(a.is_empty() || words.contains(&a), "spell {id:#x}: {a:?}");
        assert!(b.is_empty() || words.contains(&b), "spell {id:#x}: {b:?}");
    }
    for plain in [
        "hello",
        "anyone selling keys?",
        "buff me please",
        "Zojak",
        "",
    ] {
        assert!(!words.contains(plain), "{plain:?} is not spell words");
    }
    assert!(
        !words.contains(&by_type.to_lowercase()),
        "the match is exact"
    );
    words
}

#[test]
fn end_of_retail_spell_words_are_every_spells_words_and_no_plain_talk() {
    check(&end_of_retail());
}

#[test]
fn february_2005_spell_words_are_every_spells_words_and_no_plain_talk() {
    check(&february_2005());
}

#[test]
fn october_1999_spell_words_are_every_spells_words_and_no_plain_talk() {
    let t = october_1999();
    let words = check(&t);
    // A research cast speaks any herb, gem and substance; the 1999 table has 18, 12 and 12.
    assert!(words.len() >= 18 * 12 * 12, "{} lines", words.len());
}
