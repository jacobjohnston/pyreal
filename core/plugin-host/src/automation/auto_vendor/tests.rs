//! AutoVendor's command words, its settings kept, and where a vendor's profile is found.

use pyreal_automation::VendorSettings;

use super::{own_profile, profile_dirs, profile_file, settings, table, VendorWord};
use crate::automation::files::layout::Files;
use crate::automation::Native;
use crate::botwords::{read, Word};

fn word(line: &str) -> Result<Word, String> {
    let mut words = line.split_whitespace().map(str::to_owned);
    let verb = words.next().unwrap_or_default();
    read(&verb, &words.collect::<Vec<_>>())
}

fn vendor(line: &str) -> VendorWord {
    match word(line) {
        Ok(Word::Vendor(w)) => w,
        other => panic!("{line}: {other:?}"),
    }
}

#[test]
fn utility_belts_vendor_words_read() {
    assert_eq!(vendor("ub autovendor"), VendorWord::Run(None));
    assert_eq!(vendor("ub autovendor quit"), VendorWord::Stop);
    assert_eq!(
        vendor("ub autovendor My Sales.utl"),
        VendorWord::Run(Some("My Sales.utl".into()))
    );
    assert_eq!(
        vendor("ub vendor open"),
        VendorWord::Open {
            who: String::new(),
            partial: true
        }
    );
    assert_eq!(
        vendor("ub vendor open Aun Amanaualuan"),
        VendorWord::Open {
            who: "Aun Amanaualuan".into(),
            partial: false
        }
    );
    assert_eq!(
        vendor("ub vendor openp Aun"),
        VendorWord::Open {
            who: "Aun".into(),
            partial: true
        }
    );
    assert_eq!(vendor("ub vendor opencancel"), VendorWord::OpenCancel);
    assert_eq!(vendor("ub vendor buy"), VendorWord::BuyAll);
    assert_eq!(vendor("ub vendor sellall"), VendorWord::SellAll);
    assert_eq!(
        vendor("ub vendor addbuy 20 Prismatic Taper"),
        VendorWord::AddBuy {
            count: 20,
            item: "Prismatic Taper".into(),
            partial: false
        }
    );
    assert_eq!(
        vendor("ub vendor addsellp Pea"),
        VendorWord::AddSell {
            count: 1,
            item: "Pea".into(),
            partial: true
        }
    );
    for line in ["ub vendor", "ub vendor addsell", "ub vendor haggle"] {
        let why = word(line).expect_err(line);
        assert!(why.starts_with("Usage: /ub vendor"), "{why}");
    }
    assert_eq!(
        word("ub opt set AutoVendor.TestMode false"),
        Ok(Word::VendorOption("vendor.test_mode", Some("false".into())))
    );
    assert_eq!(
        word("ub opt get autovendor.enabled"),
        Ok(Word::VendorOption("vendor.enabled", None))
    );
    assert!(word("ub opt set AutoVendor.Flying true").is_err());
}

#[test]
fn the_options_set_the_settings_and_read_them_back() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    let mut say = |line: &str| {
        let w = word(line).expect(line);
        n.answer_word("ub", w, false).expect(line)
    };
    assert_eq!(
        say("ub opt get AutoVendor.Enabled"),
        "AutoVendor.Enabled is false."
    );
    assert_eq!(
        say("ub opt set AutoVendor.Enabled 1"),
        "AutoVendor.Enabled is true."
    );
    assert_eq!(
        say("ub opt set AutoVendor.Tries 1"),
        "AutoVendor.Tries is 1."
    );
    assert_eq!(
        say("ub opt set AutoVendor.TriesTime 99"),
        "AutoVendor.TriesTime is 500."
    );
    assert!(n.vendor_settings().enabled);
}

#[test]
fn with_the_automations_switch_off_nothing_starts() {
    let mut n = Native::open(None, "Thistledown", "Mira");
    n.engine.set_allowed(&mut n.world, false);
    let w = word("ub vendor open").expect("reads");
    assert_eq!(
        n.answer_word("ub", w, false),
        Err(pyreal_automation::AUTOMATIONS_OFF.to_owned())
    );
}

#[test]
fn the_settings_kept_read_back_and_a_file_without_them_is_off() {
    assert_eq!(settings("").0, VendorSettings::default());
    assert!(!settings("").0.enabled);
    let s = VendorSettings {
        enabled: true,
        buying: false,
        selling: false,
        test_mode: false,
        think: true,
        merchant_info: false,
        main_pack_only: true,
        tries: 9,
        tries_ms: 700,
    };
    assert_eq!(settings(&table(&s).to_string()), (s, None));
}

#[test]
fn a_vendors_profile_is_the_characters_then_the_servers_then_the_suites_then_default() {
    let scratch = std::env::temp_dir().join(format!("pyreal-auto-vendor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let f = Files::new(&scratch.join("suite"), "Thistledown", "Mira");
    let dirs = profile_dirs(&f);
    for d in &dirs {
        std::fs::create_dir_all(d).expect("made");
    }
    let found = |vendor: &str, named: Option<&str>| {
        profile_file(&f, vendor, named)
            .map(|(_, text)| text)
            .map_err(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
    };
    assert_eq!(found("Laurana", None), Err(Some("Laurana.utl".into())));
    std::fs::write(dirs[3].join("default.utl"), "suite default").expect("written");
    assert_eq!(found("Laurana", None), Ok("suite default".into()));
    // RynthAi's own AutoVendor folder, copied whole into the suite.
    std::fs::write(dirs[2].join("default.utl"), "copied default").expect("written");
    assert_eq!(found("Laurana", None), Ok("copied default".into()));
    std::fs::write(dirs[1].join("default.utl"), "server default").expect("written");
    assert_eq!(found("Laurana", None), Ok("server default".into()));
    // The vendor's own file anywhere comes before any default.
    std::fs::write(dirs[3].join("Laurana.utl"), "suite's").expect("written");
    assert_eq!(found("Laurana", None), Ok("suite's".into()));
    std::fs::write(dirs[1].join("Laurana.utl"), "server's").expect("written");
    assert_eq!(found("Laurana", None), Ok("server's".into()));
    std::fs::write(dirs[0].join("Laurana.utl"), "Mira's").expect("written");
    assert_eq!(found("Laurana", None), Ok("Mira's".into()));
    std::fs::write(dirs[1].join("Sales.utl"), "named").expect("written");
    assert_eq!(found("Laurana", Some("Sales")), Ok("named".into()));
    // A name typed is one file's name, never a path out of the folders.
    std::fs::write(scratch.join("secret.utl"), "outside").expect("written");
    assert_eq!(
        found("Laurana", Some("..\\..\\secret")),
        Ok("server default".into())
    );
    std::fs::remove_dir_all(&scratch).expect("cleaned up");
}

#[test]
fn a_profile_is_the_vendors_own_unless_it_is_the_default_one_found_for_it() {
    use std::path::Path;
    assert!(own_profile(Path::new("AutoVendor/Laurana.utl"), None));
    assert!(!own_profile(Path::new("AutoVendor/default.utl"), None));
    assert!(!own_profile(Path::new("AutoVendor/Default.UTL"), None));
    // One named on /ub autovendor is the player's word for this vendor, whatever was found.
    assert!(own_profile(
        Path::new("AutoVendor/default.utl"),
        Some("Sales")
    ));
    assert!(!own_profile(Path::new("AutoVendor/default.utl"), Some(" ")));
}
