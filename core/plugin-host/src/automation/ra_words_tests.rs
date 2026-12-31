use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::automation::files::named::{Act, Kind};
use crate::automation::Native;
use pyreal_plugin_api::BotFeature;

/// A folder of its own, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-ra-words-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("a folder");
        Self(p)
    }

    fn login(&self) -> Native {
        Native::open(Some(&self.0), "Thistledown", "Mira")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ra(n: &mut Native, line: &str) -> Result<String, String> {
    let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    n.answer_word("ra", crate::botwords::read("ra", &words)?, false)
}

fn knob(n: &Native, key: &str) -> String {
    n.knobs()
        .into_iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
        .expect("a setting")
}

#[test]
fn a_switch_word_toggles_sets_and_reads_its_setting_and_it_is_kept() {
    let s = Scratch::new();
    let mut n = s.login();
    for (word, key) in [
        ("fightselected", "combat.selected_first"),
        ("debuffall", "combat.debuff_all"),
        ("meleewalls", "combat.melee_through_walls"),
        ("dfheight", "combat.dirty_fighting"),
        ("buffwanddefense", "buff.wand_defense"),
        ("buffitems", "buff.use_items"),
    ] {
        let said = ra(&mut n, &format!("{word} on")).expect(word);
        assert!(said.ends_with(" is on."), "{said}");
        assert_eq!(knob(&n, key), "yes", "{word}");
        ra(&mut n, &format!("{word} toggle")).expect(word);
        assert_eq!(knob(&n, key), "no", "{word}");
        ra(&mut n, &format!("{word} on")).expect(word);
        ra(&mut n, &format!("{word} status")).expect(word);
        assert_eq!(knob(&s.login(), key), "yes", "{word} is kept");
    }
    let was = knob(&n, "rynth.nearby_chests");
    ra(&mut n, "chests").expect("reads");
    assert_eq!(knob(&n, "rynth.nearby_chests"), was);
}

#[test]
fn power_and_height_set_both_kinds_of_attack_as_rynthai_does() {
    let s = Scratch::new();
    let mut n = s.login();
    assert_eq!(
        ra(&mut n, "power 75").expect("taken"),
        "Melee power is 75 percent. Missile power is 75 percent."
    );
    assert_eq!(
        ra(&mut n, "power auto").expect("taken"),
        "Melee power is automatic. Missile power is automatic."
    );
    ra(&mut n, "meleehigh").expect("taken");
    assert_eq!(knob(&s.login(), "combat.melee_height"), "high");
}

#[test]
fn the_buff_profile_word_lists_them_and_refuses_one_there_is_not() {
    let s = Scratch::new();
    let mut n = s.login();
    let said = ra(&mut n, "buffprofile").expect("reads");
    assert!(said.contains("Standard"), "{said}");
    ra(&mut n, "buffprofile none").expect("the built-in list");
    assert!(ra(&mut n, "buffprofile Nobody").is_err());
}

#[test]
fn the_settings_word_asks_the_host_for_what_the_profile_row_does() {
    let s = Scratch::new();
    let mut n = s.login();
    assert!(ra(&mut n, "settings list")
        .expect("reads")
        .starts_with("You have no settings profiles."));
    assert!(ra(&mut n, "settings loadchar Tank").is_err());
    assert!(ra(&mut n, "settings").is_err());
    ra(&mut n, "settings saveas Tank Two").expect("asked");
    let asked = std::mem::take(&mut n.profile_asks);
    let [Act::SaveAs { name, replace }] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!((name.as_str(), *replace), ("Tank Two", false));
    n.named(Kind::Profile, asked[0].clone(), None)
        .expect("saved");
    ra(&mut n, "settings loadchar tank two").expect("asked");
    assert_eq!(n.profile_asks, [Act::Choose("Tank Two".into())]);
}

#[test]
fn the_chest_looter_starts_with_the_macro_stopped_and_needs_rynthsuite_on() {
    let s = Scratch::new();
    let mut n = s.login();
    let start = |n: &mut Native| {
        for (key, value) in [("rynth_chest", "7 Chest"), ("rynth_key", "8 Key")] {
            n.engine
                .set_option(BotFeature::Loot, key, value)
                .expect("picked");
        }
        let said = ra(n, "itemtool chest start");
        if said.is_ok() {
            assert!(n.engine.off_duty_wanted());
            ra(n, "itemtool chest stop").expect("stops");
        }
        said
    };
    assert!(ra(&mut n, "itemtool chest stop").is_err());
    let starts = Ok("The chest looter starts.".to_owned());
    assert_eq!(start(&mut n), starts);
    n.engine
        .set_feature(&mut n.world, BotFeature::Loot, true)
        .expect("allowed");
    n.engine.pause(&mut n.world);
    assert_eq!(start(&mut n), starts);
    n.engine.set_allowed(&mut n.world, false);
    assert!(start(&mut n).is_err());
}
