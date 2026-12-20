//! The kept assessments' file: written when the character leaves, read when it comes back, and
//! one file per world and character.

use pyreal_client_model::weenie::Weenie;
use pyreal_primitives::ObjectId;
use pyreal_protocol::types::{AppraisalProfile, PublicWeenieDesc};

use super::*;

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0200);

fn enter(app: &mut App<NullShell>, character: &str, sword: bool) {
    app.host_state.entered_character = Some(character.to_owned());
    let world = &mut app.objects.world;
    world.tables.weenies.insert(PLAYER, Weenie::new(PLAYER));
    world.player = Some(PLAYER);
    if sword {
        let mut w = Weenie::new(SWORD);
        w.pwd = PublicWeenieDesc {
            name: "Silver Sword".into(),
            wcid: 351,
            obj_type: 0x1,
            container_id: Some(PLAYER),
            ..PublicWeenieDesc::default()
        };
        world.tables.weenies.insert(SWORD, w);
    }
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn an_assessed_item_is_known_at_once_when_the_character_comes_back() {
    let folder = std::env::temp_dir().join(format!("kept-appraisals-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    enter(&mut app, "Ardent", true);
    app.service_kept_appraisals(false);
    let answer = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    let mut out = pyreal_client_model::RecordingSink::default();
    app.objects
        .world
        .set_appraise_info(SWORD, answer.clone(), &mut out);
    let first = app.objects.world.appraisal.delivery(SWORD);
    app.objects.end_session();
    app.service_kept_appraisals(false);
    let files: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("assessments-"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].ends_with("-Ardent.bin"), "{files:?}");

    // Another character on the same world knows nothing of it.
    enter(&mut app, "Bram", true);
    app.service_kept_appraisals(false);
    assert!(app.objects.world.appraisal.get(SWORD).is_none());
    app.objects.end_session();
    app.service_kept_appraisals(false);

    // The same character, the next session.
    enter(&mut app, "Ardent", true);
    app.service_kept_appraisals(false);
    assert_eq!(app.objects.world.appraisal.get(SWORD), Some(&answer));
    assert!(
        app.objects
            .world
            .appraisal
            .origin(SWORD)
            .unwrap()
            .remembered
    );
    assert!(
        app.objects.world.appraisal.delivery(SWORD) > first,
        "deliveries count on across characters, so the interface never takes it for an old one"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// A client with no interface still opens, stamps and writes the kept assessments in its frame:
/// automation reads their ages.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_client_with_no_interface_keeps_its_assessments() {
    let folder = std::env::temp_dir().join(format!("kept-no-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    let mut shell = NullShell;
    assert!(!shell.has_ui());
    enter(&mut app, "Ardent", true);
    assert!(app.frame(&mut shell));
    let kept = &app.objects.world.appraisal.kept;
    assert!(kept.file.is_some(), "the file was opened in the frame");
    assert!(kept.wall > 0, "the frame stamped the wall clock");

    let answer = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    let mut out = pyreal_client_model::RecordingSink::default();
    app.objects.world.set_appraise_info(SWORD, answer, &mut out);
    app.objects.end_session();
    assert!(app.frame(&mut shell));
    let written = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .any(|n| n.starts_with("assessments-") && n.ends_with("-Ardent.bin"));
    assert!(written, "the frame wrote the file when the character left");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_account_s_storage_s_answers_are_known_to_its_next_character() {
    const VAULT: ObjectId = ObjectId(0x800D_A672);
    let folder = std::env::temp_dir().join(format!("kept-account-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_over_profile(&folder.join("UserPreferences.ini"));
    app.cfg.account = "ethanacct".into();
    let stored = |app: &mut App<NullShell>| {
        enter(app, "Ardent", true);
        let world = &mut app.objects.world;
        if let Some(w) = world.tables.weenies.get_mut(SWORD) {
            w.pwd.container_id = None;
        }
        world.shop.vendor_id = Some(VAULT);
        world.shop.stock = vec![pyreal_client_model::vendor::ItemProfile {
            amount: 1,
            iid: SWORD,
            pwd: PublicWeenieDesc::default(),
        }];
    };
    // Nothing is kept for the account until an interface asks.
    stored(&mut app);
    app.service_kept_appraisals(false);
    assert!(app.objects.world.appraisal.account.file.is_none());
    let _ = app.run_request(
        pyreal_client_contract::UiRequest::AccountStorage {
            kept: true,
            open: Some(VAULT),
        },
        pyreal_primitives::LocalTime(0.0),
        &mut |_| {},
    );
    app.service_kept_appraisals(false);
    let answer = AppraisalProfile {
        success_flag: 1,
        ..AppraisalProfile::default()
    };
    let mut out = pyreal_client_model::RecordingSink::default();
    app.objects
        .world
        .set_appraise_info(SWORD, answer.clone(), &mut out);
    app.objects.end_session();
    app.service_kept_appraisals(false);
    let file = folder.join(pyreal_client_model::appraisal_store::account_file_name(
        &format!("{}:{}", app.cfg.host, app.cfg.port),
        "ethanacct",
    ));
    assert!(file.exists(), "written as the character left");

    // The account's next character: the stored sword's answer is there as it is seen.
    stored(&mut app);
    app.host_state.entered_character = Some("Bram".to_owned());
    app.service_kept_appraisals(false);
    assert_eq!(app.objects.world.appraisal.get(SWORD), Some(&answer));
    let _ = std::fs::remove_dir_all(&folder);
}
