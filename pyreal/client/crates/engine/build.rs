//! Links NGX for the `dlss` feature on Windows, from the DLSS SDK in the folder `DLSS_SDK` names.
//! The SDK stays outside the repository (`src/dlss.rs`).

fn main() {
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
    let lib = std::path::Path::new(&sdk).join("lib/Windows_x86_64/x64");
    assert!(
        lib.join(format!("{name}.lib")).is_file(),
        "no {name}.lib in {}",
        lib.display()
    );
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static={name}");
}
