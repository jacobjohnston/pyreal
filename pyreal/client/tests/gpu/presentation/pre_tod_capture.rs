//! The world of February 2005 (the `portal.dat` and `cell.dat` from before Throne of Destiny)
//! draws under today's screens: the client binary, with no window, given one data folder holding
//! both sets and the Infiltration era, explores Holtburg from the older world set with the
//! end-of-retail files beside it for the interface, and saves one frame. Explore, because the
//! screens before the world show portal space and not a world.
//! The landscape is the older files' own (their hardware region's blended ground), the buildings
//! and scenery the older art, and the screens the end-of-retail ones.
//! Fixture: the retail dats (`PYREAL_TEST_DAT_DIR`), the February 2005 dats
//! (`PYREAL_TEST_PRETOD_DAT_DIR`) and a graphics device; a missing input fails.

use crate::common::client_dir;

use std::process::Command;

/// Holtburg by the road, a player's camera from a report.
const HOLTBURG: &str =
    "camera 0xA9B4 [146.54408 25.145638 97.8691] yaw -5.7061586 pitch -0.3000001";

#[test]
fn the_february_2005_holtburg_draws_under_todays_screens() {
    let dat_dir = client_dir();
    assert!(
        pyreal_dat::testing::have_dats(),
        "the retail dats are this test's interface and there are none at {} -- set \
         PYREAL_TEST_DAT_DIR",
        dat_dir.display()
    );
    if let Some(msg) = pyreal_dat::testing::classic_shortfall() {
        panic!("{msg}");
    }
    // The one folder a player's `--dat-dir` names, holding both sets.
    let both = pyreal_dat::testing::both_sets_dir();

    let scratch = crate::common::TestDir::new("pre-tod-capture");
    let dir = scratch.path();
    let out = dir.join("holtburg-2005.png");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).expect("a scratch home");
    let exe = env!("CARGO_BIN_EXE_pyreal");
    let output = Command::new(exe)
        // Several frames: the landscape a later frame draws is the one a player sees.
        .args([
            "--headless",
            "--frames",
            "3",
            "--explore",
            HOLTBURG,
            "--capture",
        ])
        .arg(&out)
        .arg("--dat-dir")
        .arg(&both)
        .args(["--era", "infiltration"])
        .env("PYREAL_SETTINGS_DIR", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", &home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &home)
        .output()
        .expect("the client starts");
    let log = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "exit {:?}\n{log}",
        output.status.code()
    );
    assert!(!log.contains("WARN") && !log.contains("ERROR"), "{log}");

    // The engine's square round Holtburg, 9 by 9 blocks, every one placed.
    let line = log
        .lines()
        .find(|l| l.contains("the engine loaded"))
        .unwrap_or_else(|| panic!("no load line\n{log}"));
    assert!(line.contains("81 blocks round 0xA9B4"), "{line}");

    // The frame is a picture: many distinct colours, not a cleared target.
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&out).expect("the capture was written"),
    ));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("one frame");
    let bpp = info.color_type.samples();
    let colours: std::collections::BTreeSet<[u8; 3]> = buf[..info.buffer_size()]
        .chunks(bpp)
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    assert!(colours.len() > 1000, "{} colours", colours.len());

    // The ground in front, right of the Explore panel, is the textured landscape and not one
    // shaded colour: the bottom quarter's right quarter holds thousands of colours.
    let (w, h) = (info.width as usize, info.height as usize);
    let ground: std::collections::BTreeSet<[u8; 3]> = (h * 3 / 4..h)
        .flat_map(|y| (w * 3 / 4..w).map(move |x| (y * w + x) * bpp))
        .map(|i| [buf[i], buf[i + 1], buf[i + 2]])
        .collect();
    assert!(ground.len() > 2000, "{} ground colours", ground.len());
}
