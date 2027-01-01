use super::archive::{self, Member};
use super::build_version;
use super::guard::{self, Entry, Kind};
use super::headers;
use super::notice;
use super::pyreal::{self, Asset};
use super::targets::{self, Os, Target};
use super::tests::pe;
use super::version::{self, Product};
use crate::util::workspace_root;

fn target(triple: &str) -> Target {
    targets::find_pyreal(triple).expect("a release target")
}

const WINDOWS: &str = "x86_64-pc-windows-msvc";
const LINUX: &str = "x86_64-unknown-linux-gnu";
const MAC_ARM: &str = "aarch64-apple-darwin";
const V: &str = "0.2.0";

/// Each platform's release file is named for the version and the platform, and the folder's
/// classification reads it back.
#[test]
fn release_files_are_named_for_version_and_platform_and_read_back() {
    let names: Vec<String> = targets::PYREAL_TRIPLES
        .iter()
        .map(|t| pyreal::release_file_name(target(t), V))
        .collect();
    assert_eq!(
        names,
        [
            "pyreal-0.2.0-windows-x86_64.zip",
            "pyreal-0.2.0-linux-x86_64.tar.gz",
            "Pyreal-0.2.0-macos-aarch64.dmg",
        ]
    );
    for triple in targets::PYREAL_TRIPLES {
        let t = target(triple);
        let name = pyreal::release_file_name(t, V);
        assert_eq!(pyreal::classify(&name, V), Ok(Asset::Client(t)));
        assert_eq!(
            pyreal::classify(&format!("{name}.manifest"), V),
            Ok(Asset::ManifestPart)
        );
        assert_eq!(guard::name_finding(&name), None, "{name}");
    }
    assert_eq!(pyreal::classify("SHA256SUMS", V), Ok(Asset::Index));
    assert_eq!(pyreal::classify("SHA256SUMS.sig", V), Ok(Asset::Index));
    assert!(pyreal::classify("latest.json", V).is_err());
    assert!(pyreal::classify("Dereth-0.2.0-macos-aarch64.app.tar.gz", V).is_err());
    assert_eq!(pyreal::archive_root(target(MAC_ARM)), "Pyreal.app");
    assert_eq!(pyreal::archive_root(target(LINUX)), "Pyreal");
}

/// Every package holds the client and the notices, the Mac bundle its plist too; the base pack only
/// where one was given, where the client looks for it. No plugin tool is in it.
#[test]
fn a_release_holds_the_client_and_the_notices_and_may_hold_the_base_pack() {
    let (mac, mac_optional) = pyreal::contents(target(MAC_ARM));
    assert!(mac_optional.contains(&"Contents/Resources/base-pack.dat".to_owned()));
    assert!(!mac.iter().any(|f| f.ends_with(".dat")));
    for want in [
        "Contents/MacOS/Pyreal",
        "Contents/Resources/NOTICE.txt",
        "Contents/Info.plist",
    ] {
        assert!(mac.contains(&want.to_owned()), "{want}: {mac:?}");
    }
    assert!(mac_optional.contains(&"Contents/Resources/Assets.car".to_owned()));
    let (win, win_optional) = pyreal::contents(target(WINDOWS));
    assert!(win.contains(&"Pyreal.exe".to_owned()));
    assert!(win_optional.contains(&"base-pack.dat".to_owned()));
    let (linux, _) = pyreal::contents(target(LINUX));
    assert!(linux.contains(&"pyreal".to_owned()) && linux.contains(&"LICENSE".to_owned()));
    for t in [WINDOWS, LINUX, MAC_ARM] {
        let (all, _) = pyreal::contents(target(t));
        assert!(!all.iter().any(|f| f.contains("pyreal-client")
            || f.contains("launcher")
            || f.contains("pyreal-plugin")));
    }
}

/// A Windows package may carry DLSS's and FSR's libraries beside the client, with their licences;
/// no other system's may, and none must. Its notice names each one packaged, the NGX code linked
/// into the client and their licences, gives NVIDIA's terms and carries DLSS's own notices.
#[test]
fn a_windows_release_may_hold_the_dlss_and_fsr_libraries_and_their_licences() {
    let (win, win_optional) = pyreal::contents(target(WINDOWS));
    for want in [
        "nvngx_dlss.dll",
        "amd_fidelityfx_loader_dx12.dll",
        "amd_fidelityfx_upscaler_dx12.dll",
        "licences/NVIDIA-DLSS-LICENSE.txt",
        "licences/AMD-FidelityFX-LICENSE.md",
    ] {
        assert!(win_optional.contains(&want.to_owned()), "{want}");
        assert!(!win.contains(&want.to_owned()), "{want} is not required");
    }
    for t in [LINUX, MAC_ARM] {
        let (_, optional) = pyreal::contents(target(t));
        assert!(!optional.iter().any(|f| f.ends_with(".dll")), "{t}");
    }
    let notice = pyreal::vendor_notice(&pyreal::VENDOR_SDKS);
    for v in pyreal::VENDOR_SDKS {
        for (_, packaged) in v.files {
            assert!(notice.contains(packaged), "{packaged}");
        }
    }
    for want in [
        "Pyreal.exe contains NVIDIA's NGX code",
        "not covered by Pyreal's licence",
        "may not modify, reverse engineer or\nredistribute them separately",
        "NVIDIA gives no warranty",
    ] {
        assert!(notice.contains(want), "{want}");
    }
    // The DLSS guide's trademark, copyright and third-party notices (its section 9.5).
    for want in [
        "trademarks of NVIDIA Corporation",
        "Daniel Stenberg",
        "pugixml",
        "Khronos",
    ] {
        assert!(notice.contains(want), "{want}");
    }
    for v in pyreal::VENDOR_SDKS {
        assert!(
            v.about.lines().all(|l| l.chars().count() <= 100),
            "{}",
            v.name
        );
    }
    assert!(pyreal::vendor_notice(&[]).is_empty());
}

/// NOTICE.txt puts only Pyreal's own code under the MIT licence, and names the upscalers packaged
/// as their makers' when there are any, in lines no wider than the rest.
#[test]
fn a_notice_puts_only_pyreals_own_code_under_the_mit_licence() {
    let fonts = Vec::new();
    let facts = |vendors| notice::PyrealFacts {
        version: V,
        target: WINDOWS,
        commit: "0123456789abcdef0123456789abcdef01234567",
        source_url: "https://example.org/pyreal",
        crates: &[],
        mit_licence: "MIT License",
        fonts: &fonts,
        vendors,
    };
    let plain = notice::pyreal_notice(&facts(&[]));
    let plain_words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(plain_words.contains("Pyreal's own code is free software under Dereth's MIT licence"));
    assert!(!plain.contains("makers' property"));
    let names: Vec<&str> = pyreal::VENDOR_SDKS.iter().map(|v| v.name).collect();
    let with = notice::pyreal_notice(&facts(&names));
    let words = with.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains(
        "The parts from NVIDIA DLSS and AMD FidelityFX Super Resolution are their makers' property"
    ));
    let opening = with.split("\n\n\n").next().unwrap_or_default();
    assert!(
        opening.lines().all(|l| l.chars().count() <= 100),
        "{opening}"
    );
}

fn file(path: &str, bytes: &[u8]) -> Entry {
    Entry::file(path, bytes)
}

fn dir(path: &str) -> Entry {
    Entry {
        path: path.to_owned(),
        kind: Kind::Dir,
        size: 0,
        head: Vec::new(),
    }
}

/// A bundle passes with exactly its files; a stray file or a data file is refused.
#[test]
fn a_bundle_scan_passes_its_own_files_and_refuses_everything_else() {
    let (required, optional) = pyreal::contents(target(MAC_ARM));
    let mut entries = vec![
        dir(""),
        dir("Contents"),
        dir("Contents/MacOS"),
        dir("Contents/Resources"),
    ];
    entries.extend(required.iter().map(|p| file(p, b"x")));
    let scan = |entries: &[Entry]| {
        guard::scan_tree(
            entries,
            &required,
            &optional,
            pyreal::FILE_CAP,
            pyreal::TOTAL_CAP,
        )
    };
    assert_eq!(scan(&entries), Vec::<String>::new());
    let mut stray = entries.clone();
    stray.push(file("Contents/Resources/extra.txt", b"x"));
    assert!(!scan(&stray).is_empty());
    let mut dat = entries.clone();
    dat.push(file("Contents/Resources/client_portal.dat", b"x"));
    assert!(!scan(&dat).is_empty());
}

/// A written Windows zip reads back under its folder and passes the scan.
#[test]
fn a_written_windows_zip_reads_back_and_passes_the_scan() {
    let w = target(WINDOWS);
    let (required, optional) = pyreal::contents(w);
    let members: Vec<Member> = required
        .iter()
        .map(|n| Member {
            name: n.clone(),
            bytes: n.as_bytes().to_vec(),
            executable: n.ends_with(".exe"),
        })
        .collect();
    let root = pyreal::archive_root(w);
    let bytes = archive::zip_bytes(&root, &members, 1_700_000_000).expect("zip");
    let entries = archive::relative_to_root(archive::zip_entries(&bytes).expect("reads"), &root);
    assert_eq!(
        guard::scan_tree(
            &entries,
            &required,
            &optional,
            pyreal::FILE_CAP,
            pyreal::TOTAL_CAP
        ),
        Vec::<String>::new()
    );
}

/// The bundle's programs are signed before the bundle; an identity signs under the hardened
/// runtime, with the secure timestamp when notarizing, and none signs ad hoc.
#[test]
fn the_programs_are_signed_before_the_bundle_and_an_identity_hardens_them() {
    let nested = ["Contents/MacOS/Pyreal".to_owned()];
    let runs = pyreal::codesign_runs("/x/Pyreal.app", Some("ABCD"), true, &nested);
    assert_eq!(runs.len(), 2);
    assert!(runs[0].last().unwrap().ends_with("Contents/MacOS/Pyreal"));
    assert_eq!(runs[1].last().unwrap(), "/x/Pyreal.app");
    assert!(runs[1].windows(2).any(|w| w == ["--options", "runtime"]));
    assert!(runs.iter().all(|r| r.contains(&"--timestamp".to_owned())));
    let local = pyreal::codesign_runs("/x/Pyreal.app", Some("ABCD"), false, &nested);
    assert!(!local.iter().any(|r| r.contains(&"--timestamp".to_owned())));
    let ad_hoc = pyreal::codesign_runs("/x/Pyreal.app", None, true, &nested);
    assert!(ad_hoc.iter().all(|r| r.contains(&"-".to_owned())));
    assert!(!ad_hoc.iter().any(|r| r.contains(&"runtime".to_owned())));
}

/// RynthSuite's unported rows are built into previews and left out of stable releases, unless
/// asked for either way; gathering builds nothing, so it takes neither.
#[test]
fn rynth_unported_follows_the_version_unless_asked() {
    let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let asked = |a: &[&str]| pyreal::parse_options(&args(a)).map(|o| o.rynth_unported);
    assert_eq!(asked(&[]), Ok(None));
    assert_eq!(asked(&["--rynth-unported"]), Ok(Some(true)));
    assert_eq!(asked(&["--no-rynth-unported"]), Ok(Some(false)));
    assert!(asked(&["--rynth-unported", "--no-rynth-unported"]).is_err());
    assert!(asked(&["--gather", "d", "--rynth-unported"]).is_err());
    assert!(pyreal::rynth_unported(None, "0.5.0-preview.2"));
    assert!(!pyreal::rynth_unported(None, "0.5.0"));
    assert!(!pyreal::rynth_unported(None, "0.5.0-rc.1"));
    assert!(pyreal::rynth_unported(Some(true), "0.5.0"));
    assert!(!pyreal::rynth_unported(Some(false), "0.5.0-preview.2"));
}

/// A package needs no base pack, and may be given one; gathering takes nothing that builds.
#[test]
fn the_base_pack_is_a_file_package_pyreal_may_be_given() {
    let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert!(pyreal::parse_options(&args(&[])).is_ok());
    assert!(pyreal::parse_options(&args(&["--base-pack", "p.dat"])).is_ok());
    assert!(pyreal::parse_options(&args(&["--gather", "d"])).is_ok());
    assert!(pyreal::parse_options(&args(&["--gather", "d", "--base-pack", "p"])).is_err());
    assert!(pyreal::parse_options(&args(&["--launcher", "d"])).is_err());
    let missing = std::env::temp_dir().join("no-such-base-pack.dat");
    assert!(pyreal::check_base_pack(&missing).is_err());
}

/// The client carries the version, which names the release's tag.
#[test]
fn the_crates_carry_one_version_which_names_the_tag() {
    let ws = workspace_root();
    let v = Product::Pyreal.version(&ws).expect("the crates agree");
    version::parse_release_version(&v).expect("a release version");
    assert_eq!(Product::Pyreal.tag_for(&v), format!("v{v}"));
    assert_eq!(version::pyreal_manifests(&ws).len(), 1);
}

/// Every file the package reads from the tree is there.
#[test]
fn every_file_the_package_reads_from_the_tree_is_there() {
    let ws = workspace_root();
    for path in [
        "pyreal/about.toml",
        "pyreal/about.hbs",
        "LICENSE",
        "pyreal/client/Cargo.toml",
        "pyreal/client/assets/Pyreal.icon",
        "pyreal/client/assets/Pyreal.icns",
    ] {
        assert!(ws.join(path).exists(), "{path}");
    }
}

/// Pyreal's Windows programs are windowed, carry their icon and link the C runtime in; a console
/// program, one without its icon, or one importing the Visual C++ runtime is refused.
#[test]
fn a_windows_program_is_windowed_with_its_icon_and_a_static_runtime() {
    let w = target(WINDOWS);
    let good = pe(0x8664, 2, &["KERNEL32.dll", "USER32.dll"], &[], true);
    let d = headers::check_app_binary(&good, w, targets::PYREAL_GLIBC_FLOOR).expect("passes");
    assert!(d.contains("windowed"), "{d}");
    let console = pe(0x8664, 3, &["KERNEL32.dll"], &[], true);
    let e =
        headers::check_app_binary(&console, w, targets::PYREAL_GLIBC_FLOOR).expect_err("console");
    assert!(e.iter().any(|p| p.contains("windowed")), "{e:?}");
    let bare = pe(0x8664, 2, &["KERNEL32.dll"], &[], false);
    assert!(headers::check_app_binary(&bare, w, targets::PYREAL_GLIBC_FLOOR).is_err());
    let runtime = pe(0x8664, 2, &["VCRUNTIME140.dll"], &[], true);
    assert!(headers::check_app_binary(&runtime, w, targets::PYREAL_GLIBC_FLOOR).is_err());
}

/// Each Pyreal target builds on its own operating system only.
#[test]
fn dereth_builds_natively_and_names_what_is_missing() {
    let host = |os| targets::Host {
        os: Some(os),
        installed: None,
        glibc: None,
    };
    assert!(targets::plan_pyreal(target(WINDOWS), &host(Os::Windows)).is_ok());
    assert!(targets::plan_pyreal(target(LINUX), &host(Os::Windows)).is_err());
    assert!(targets::plan_pyreal(target(MAC_ARM), &host(Os::Mac)).is_ok());
    let missing = targets::Host {
        installed: Some(vec![WINDOWS.to_owned()]),
        ..host(Os::Mac)
    };
    let e = targets::plan_pyreal(target(MAC_ARM), &missing).expect_err("not installed");
    assert!(e.contains("rustup target add"), "{e}");
    assert!(targets::find_pyreal("aarch64-unknown-linux-gnu").is_err());
    assert!(
        targets::find_pyreal("x86_64-apple-darwin").is_err(),
        "Intel Macs are no longer released for"
    );
}

/// A Linux host whose glibc is newer than the release's floor is refused while the packages are
/// planned, before anything is built, and told where to build instead.
#[test]
fn a_linux_host_with_a_newer_glibc_is_refused_before_anything_is_built() {
    let host = |glibc| targets::Host {
        os: Some(Os::Linux),
        installed: None,
        glibc,
    };
    type Plan = fn(Target, &targets::Host) -> Result<(), String>;
    let plans: [Plan; 1] = [targets::plan_pyreal];
    for plan in plans {
        let e = plan(target(LINUX), &host(Some((2, 39)))).expect_err("too new");
        assert!(
            e.contains("glibc 2.39") && e.contains("2.35 floor") && e.contains("`ubuntu:22.04`"),
            "{e}"
        );
        assert!(plan(target(LINUX), &host(Some((2, 35)))).is_ok());
        assert!(plan(target(LINUX), &host(Some((2, 31)))).is_ok());
        assert!(
            plan(target(LINUX), &host(None)).is_ok(),
            "the header check still holds it"
        );
    }
    assert_eq!(targets::glibc_of("glibc 2.39\n"), Some((2, 39)));
    assert_eq!(targets::glibc_of("glibc 2.35"), Some((2, 35)));
    assert_eq!(targets::glibc_of("musl libc"), None);
}

/// The plugin tool is not a file of the release: it lives with the Dereth project.
#[test]
fn a_plugin_tool_file_is_not_a_file_of_the_release() {
    for name in [
        "pyreal-plugin-0.2.0-windows-x86_64.zip",
        "pyreal-plugin-0.2.0-linux-x86_64.tar.gz",
        "pyreal-plugin-0.2.0-macos-aarch64.tar.gz",
        "pyreal-plugin-0.2.0-macos-aarch64.tar.gz.manifest",
    ] {
        assert!(pyreal::classify(name, V).is_err(), "{name}");
    }
}

/// Notarizing takes all three parts of the API key or none, and waits for Apple's answer.
#[test]
fn notarizing_needs_the_whole_key_and_waits_for_the_answer() {
    use super::dmg::Notary;
    let s = |v: &str| Some(v.to_owned());
    assert_eq!(Notary::from_values(None, None, None), Ok(None));
    assert!(Notary::from_values(s("k.p8"), s("ID"), None).is_err());
    let n = Notary::from_values(s("k.p8"), s("ID"), s("ISS"))
        .unwrap()
        .unwrap();
    let args = n.submit_args("P.dmg");
    assert_eq!(args[..3], ["notarytool", "submit", "P.dmg"]);
    assert!(args.windows(2).any(|w| w == ["--key", "k.p8"]));
    assert!(args.windows(2).any(|w| w == ["--key-id", "ID"]));
    assert!(args.windows(2).any(|w| w == ["--issuer", "ISS"]));
    assert!(args.contains(&"--wait".to_owned()));
    assert_eq!(
        super::dmg::submission(r#"{"id":"abc","status":"Accepted","message":"x"}"#),
        Ok(("abc".to_owned(), "Accepted".to_owned()))
    );
    assert!(super::dmg::submission("not json").is_err());
}

/// The index checks a disk image against the size and SHA-256 its manifest part records.
#[test]
fn a_disk_image_is_checked_against_its_manifest_line() {
    let part = "aarch64-apple-darwin\tP.dmg\t12\tabcd\tdisk image\n\
                aarch64-apple-darwin\tP.dmg/Contents/MacOS/Pyreal\t5\tef01\tMach-O\n";
    assert!(super::dmg::recorded(part, "P.dmg", 12, "abcd"));
    assert!(!super::dmg::recorded(part, "P.dmg", 13, "abcd"));
    assert!(!super::dmg::recorded(part, "P.dmg", 12, "ffff"));
    assert!(!super::dmg::recorded(part, "Q.dmg", 12, "abcd"));
}

/// The Finder's settings are written as plists macOS reads back.
#[cfg(target_os = "macos")]
#[test]
fn the_finder_settings_are_plists_macos_reads() {
    use super::finder::Plist;
    let plist = Plist::Dict(vec![
        ("on", Plist::Bool(true)),
        ("n", Plist::Int(2)),
        ("size", Plist::Real(160.0)),
        ("name", Plist::Str("a name longer than fifteen".to_owned())),
        ("data", Plist::Data(vec![7; 40])),
    ]);
    let mut child = std::process::Command::new("plutil")
        .args(["-convert", "xml1", "-o", "-", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("plutil runs");
    std::io::Write::write_all(child.stdin.as_mut().unwrap(), &plist.to_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "plutil refused the plist");
    let xml: String = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .collect();
    for want in [
        "<key>on</key><true/>",
        "<key>n</key><integer>2</integer>",
        "<key>size</key><real>160</real>",
        "<key>name</key><string>anamelongerthanfifteen</string>",
        "<key>data</key><data>BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBw==</data>",
    ] {
        assert!(xml.contains(want), "{want} in {xml}");
    }
}

/// The disk image holds the app, the link, and the window's settings and picture, and the
/// settings name both icons and the picture.
#[cfg(target_os = "macos")]
#[test]
fn the_disk_image_opens_in_the_laid_out_window() {
    use super::{dmg, finder};
    let dir = std::env::temp_dir().join(format!("xtask-dmg-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("tree");
    let app = folder.join("Pyreal.app");
    let resources = app.join("Contents/Resources");
    std::fs::create_dir_all(&resources).unwrap();
    std::fs::copy(
        workspace_root().join("pyreal/client/assets/Pyreal.icns"),
        resources.join("Pyreal.icns"),
    )
    .unwrap();
    std::fs::write(
        app.join("Contents/Info.plist"),
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>\
         <key>CFBundleIconFile</key><string>Pyreal</string></dict></plist>",
    )
    .unwrap();
    let image = dir.join("P.dmg");
    dmg::make(
        &dir.join("scratch"),
        &folder,
        "Pyreal.app",
        &image,
        None,
        None,
    )
    .unwrap();

    let mount = dir.join("mount");
    std::fs::create_dir_all(&mount).unwrap();
    let attach = std::process::Command::new("hdiutil")
        .args([
            "attach",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(&image)
        .status()
        .unwrap();
    assert!(attach.success());
    let top: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&mount)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| {
            !matches!(
                n.as_str(),
                ".fseventsd" | ".Trashes" | ".HFS+ Private Directory Data\r"
            )
        })
        .collect();
    let findings = dmg::top_findings(&top, "Pyreal.app");
    let settings = std::fs::read(mount.join(finder::DS_STORE)).unwrap();
    let _ = std::process::Command::new("hdiutil")
        .args(["detach", "-force"])
        .arg(&mount)
        .status();
    assert_eq!(findings, Vec::<String>::new());
    assert_eq!(settings.len(), finder::placeholder().unwrap().len());
    assert_eq!(&settings[..8], b"\0\0\0\x01Bud1");
    let has = |needle: &[u8]| settings.windows(needle.len()).any(|w| w == needle);
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    assert!(has(&utf16("Pyreal.app")) && has(&utf16("Applications")));
    assert!(has(b"backgroundImageAlias") && has(b"/.background/background-"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An image that lost its settings is laid out again, and given up on after the last try.
#[test]
fn a_disk_image_without_its_settings_is_laid_out_again() {
    use super::dmg::{until_held, LAYOUT_TRIES};
    let mut tries = 0;
    let second = until_held(|| {
        tries += 1;
        Ok(tries == 2)
    });
    assert_eq!((second, tries), (Ok(()), 2));
    tries = 0;
    let never = until_held(|| {
        tries += 1;
        Ok(false)
    });
    assert!(never.is_err() && tries == LAYOUT_TRIES);
}

/// The settings are read off an image that has them, and are none on one that does not.
#[cfg(target_os = "macos")]
#[test]
fn a_disk_image_s_settings_are_looked_for_on_the_image() {
    use super::{dmg, finder};
    let dir = std::env::temp_dir().join(format!("xtask-dmg-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for settings in [None, Some(finder::placeholder().unwrap())] {
        let folder = dir.join(if settings.is_some() {
            "with"
        } else {
            "without"
        });
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a"), b"a").unwrap();
        let image = folder.with_extension("dmg").display().to_string();
        let hdiutil = |args: &[&str]| {
            let status = std::process::Command::new("hdiutil").args(args).status();
            assert!(status.unwrap().success(), "{args:?}");
        };
        let from = folder.display().to_string();
        dmg::create_image(&[
            "create",
            "-srcfolder",
            &from,
            "-fs",
            "HFS+",
            "-format",
            "UDRW",
            "-size",
            "4m",
            "-ov",
            &image,
        ])
        .unwrap();
        if let Some(bytes) = &settings {
            let mount = dir.join("mount");
            std::fs::create_dir_all(&mount).unwrap();
            let at = mount.display().to_string();
            hdiutil(&[
                "attach",
                "-nobrowse",
                "-noautoopen",
                "-mountpoint",
                &at,
                &image,
            ]);
            std::fs::write(mount.join(finder::DS_STORE), bytes).unwrap();
            hdiutil(&["detach", "-force", &at]);
        }
        let found = dmg::settings_on(&dir.join("scratch"), &image).unwrap();
        assert!(found == settings, "{image}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_horizon_typeface_has_its_open_font_licence_beside_the_glyph_pages() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (name, file) in pyreal::HORIZON_FONTS {
        let path = root.join(pyreal::HORIZON_FONT_LICENCES).join(file);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            text.starts_with("Copyright"),
            "{name}: its copyright line first"
        );
        assert!(
            text.contains("SIL OPEN FONT LICENSE Version 1.1"),
            "{name}: the OFL"
        );
    }
}

// ---------------------------------------------------------------- Windows signing

/// A version resource `String` record: lengths, the text type, the key and the value in UTF-16.
fn version_record(key: &str, value: &str) -> Vec<u8> {
    let utf16 = |s: &str| -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    };
    let mut body = utf16(key);
    while !(6 + body.len()).is_multiple_of(4) {
        body.push(0);
    }
    body.extend(utf16(value));
    let words = u16::try_from(value.encode_utf16().count() + 1).expect("short");
    let mut r = Vec::new();
    r.extend(u16::try_from(6 + body.len()).expect("short").to_le_bytes());
    r.extend(words.to_le_bytes());
    r.extend(1u16.to_le_bytes());
    r.extend(body);
    r
}

/// A windowed client with its icon and the version records given.
fn client_with_version(records: &[(&str, &str)]) -> Vec<u8> {
    let mut b = pe(0x8664, 2, &["KERNEL32.dll"], &[], true);
    for (k, v) in records {
        b.extend(version_record(k, v));
    }
    b
}

/// `unsigned` with an Authenticode-shaped signature added as signing tools add it: a new
/// checksum, padding to eight bytes, the certificate table appended and its directory entry set.
fn signed_copy(unsigned: &[u8]) -> Vec<u8> {
    let mut b = unsigned.to_vec();
    let opt = 0x98;
    b[opt + 64..opt + 68].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    while !b.len().is_multiple_of(8) {
        b.push(0);
    }
    let offset = u32::try_from(b.len()).expect("small");
    let table = [0xA5u8; 64];
    b.extend(table);
    b[opt + 112 + 32..opt + 112 + 36].copy_from_slice(&offset.to_le_bytes());
    b[opt + 112 + 36..opt + 112 + 40].copy_from_slice(&64u32.to_le_bytes());
    b
}

/// The version resource script names Pyreal, the version in numbers and in full, and the
/// licence's copyright line; a pre-release keeps its numbers.
#[test]
fn the_version_resource_names_pyreal_and_the_version() {
    let s =
        build_version::resource_script("0.4.0-rc.1", "Copyright (c) 2026 the dereth contributors");
    assert!(s.contains("FILEVERSION 0,4,0,0\n"), "{s}");
    assert!(s.contains("PRODUCTVERSION 0,4,0,0\n"), "{s}");
    assert!(s.contains("VALUE \"ProductName\", \"Pyreal\""), "{s}");
    assert!(
        s.contains("VALUE \"ProductVersion\", \"0.4.0-rc.1\""),
        "{s}"
    );
    assert!(s.contains("VALUE \"FileVersion\", \"0.4.0-rc.1\""), "{s}");
    assert!(
        s.contains("\"Copyright (c) 2026 the dereth contributors\""),
        "{s}"
    );
    let licence = std::fs::read_to_string(workspace_root().join("LICENSE")).expect("LICENSE");
    assert!(build_version::copyright_line(&licence).starts_with("Copyright"));
    assert_eq!(build_version::copyright_line("MIT"), "MIT License");
}

/// The packaging reads the client's version resource and refuses a client that names another
/// product or version, or carries none.
#[test]
fn a_windows_client_must_carry_its_name_and_version() {
    let good = client_with_version(&[
        ("FileVersion", V),
        ("ProductName", "Pyreal"),
        ("ProductVersion", V),
    ]);
    assert_eq!(
        headers::pe_version_string(&good, "ProductName").as_deref(),
        Some("Pyreal")
    );
    assert_eq!(
        headers::pe_version_string(&good, "ProductVersion").as_deref(),
        Some(V)
    );
    pyreal::check_version_resource(&good, V).expect("passes");
    assert!(pyreal::check_version_resource(&good, "0.2.1").is_err());
    let other = client_with_version(&[
        ("FileVersion", V),
        ("ProductName", "Other"),
        ("ProductVersion", V),
    ]);
    assert!(pyreal::check_version_resource(&other, V).is_err());
    let bare = client_with_version(&[]);
    assert!(pyreal::check_version_resource(&bare, V).is_err());
}

/// A signed copy of the built client is accepted; a changed program, an unsigned copy or bytes
/// slipped in before the signature are refused.
#[test]
fn a_signed_client_must_be_the_built_one_with_only_a_signature_added() {
    let built = client_with_version(&[("ProductName", "Pyreal")]);
    let signed = signed_copy(&built);
    assert!(!headers::pe_is_signed(&built).expect("parses"));
    assert!(headers::pe_is_signed(&signed).expect("parses"));
    headers::same_program_signed(&built, &signed).expect("the same program");
    let d = headers::check_app_binary(&signed, target(WINDOWS), targets::PYREAL_GLIBC_FLOOR)
        .expect("passes");
    assert!(d.ends_with("; signed"), "{d}");

    let mut changed = built.clone();
    changed[0x300] ^= 1;
    let e = headers::same_program_signed(&built, &signed_copy(&changed)).expect_err("changed");
    assert!(e.contains("different program"), "{e}");
    assert!(headers::same_program_signed(&built, &built).is_err());
    assert!(headers::same_program_signed(&signed, &signed).is_err());

    let mut extra = built.clone();
    extra.extend(b"extra!!!");
    assert!(headers::same_program_signed(&built, &signed_copy(&extra)).is_err());
}

/// `--signed-client` names one target's client and is no part of gathering.
#[test]
fn the_signed_client_is_one_targets_and_no_part_of_gathering() {
    let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let one = pyreal::parse_options(&args(&["--target", WINDOWS, "--signed-client", "s.exe"]))
        .expect("one target");
    assert_eq!(
        one.signed_client.as_deref(),
        Some(std::path::Path::new("s.exe"))
    );
    assert!(pyreal::parse_options(&args(&[
        "--target",
        WINDOWS,
        "--target",
        LINUX,
        "--signed-client",
        "s.exe"
    ]))
    .is_err());
    assert!(pyreal::parse_options(&args(&["--gather", "d", "--signed-client", "s.exe"])).is_err());
}
