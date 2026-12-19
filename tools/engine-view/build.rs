//! engine-view's main thread gets the client's 8 MB stack on Windows (`pyreal/client/build.rs`).

/// The main thread's stack, bytes: what Linux and macOS give a program's main thread.
const MAIN_STACK: u32 = 8 << 20;

fn main() {
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let arg = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        format!("/STACK:{MAIN_STACK}")
    } else {
        format!("-Wl,--stack,{MAIN_STACK}")
    };
    println!("cargo:rustc-link-arg-bin=engine-view={arg}");
}
