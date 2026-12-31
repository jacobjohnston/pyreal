//! Links NGX for the `dlss` feature on Windows, from the DLSS SDK in the folder `DLSS_SDK` names.
//! The SDK stays outside the repository (`src/dlss.rs`).
//!
//! Writes the shaders with parts of their own to a feature into `OUT_DIR/shaders`, those parts left
//! out without it: from `//#if <feature>` to `//#end`, or to a `//#else` whose lines take their place.

use std::path::Path;

/// The features a shader's part may belong to.
const GATES: [&str; 1] = ["natural-edges"];

/// `wgsl` with the parts of the features `on` and without the others'.
fn gated(name: &str, wgsl: &str, on: &dyn Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(wgsl.len());
    // Whether the part being read is kept.
    let mut part: Option<bool> = None;
    for line in wgsl.split_inclusive('\n') {
        let word = line.trim_end();
        if let Some(gate) = word.strip_prefix("//#if ") {
            assert!(part.is_none(), "{name}: a part inside another");
            assert!(GATES.contains(&gate), "{name}: no feature {gate}");
            part = Some(on(gate));
        } else if word == "//#else" {
            part = Some(!part.unwrap_or_else(|| panic!("{name}: //#else outside a part")));
        } else if word == "//#end" {
            assert!(part.take().is_some(), "{name}: //#end outside a part");
        } else if part != Some(false) {
            out.push_str(line);
        }
    }
    assert!(part.is_none(), "{name}: a part with no end");
    out
}

fn shaders() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/shaders");
    let out = std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR");
    let out = Path::new(&out).join("shaders");
    std::fs::create_dir_all(&out).expect("the build folder");
    let on = |gate: &str| {
        let feature = gate.to_uppercase().replace('-', "_");
        std::env::var_os(format!("CARGO_FEATURE_{feature}")).is_some()
    };
    for file in std::fs::read_dir("src/shaders").expect("src/shaders") {
        let path = file.expect("a shader").path();
        let wgsl = std::fs::read_to_string(&path).expect("a shader's text");
        if wgsl.contains("//#if ") {
            let name = path.file_name().expect("a file's name");
            std::fs::write(out.join(name), gated(&name.to_string_lossy(), &wgsl, &on))
                .expect("the shader written");
        }
    }
}

fn main() {
    shaders();
    println!("cargo:rerun-if-env-changed=DLSS_SDK");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    if !windows || std::env::var_os("CARGO_FEATURE_DLSS").is_none() {
        return;
    }
    let Some(sdk) = std::env::var_os("DLSS_SDK") else {
        panic!("the dlss feature needs DLSS_SDK set to the DLSS SDK's folder");
    };
    // NGX's static-CRT library for a static-CRT build (the release), its DLL-CRT one otherwise.
    let crt_static = std::env::var("CARGO_CFG_TARGET_FEATURE")
        .is_ok_and(|features| features.split(',').any(|f| f == "crt-static"));
    let name = if crt_static {
        "nvsdk_ngx_s"
    } else {
        "nvsdk_ngx_d"
    };
    let lib = Path::new(&sdk).join("lib/Windows_x86_64/x64");
    assert!(
        lib.join(format!("{name}.lib")).is_file(),
        "no {name}.lib in {}",
        lib.display()
    );
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static={name}");
}
