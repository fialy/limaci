//! crates/speech links a Swift library (SpeechAnalyzer). The Swift runtime
//! is the system's (/usr/lib/swift); for macOS targets below 12 the linker
//! names its concurrency library @rpath/…, so the binary needs that path,
//! as Xcode adds it. A dependency's build script can't add it here.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // The account tests (src/account_sync_tests.rs) run a real server, a
    // crate the public copy doesn't have: with it they're in, without it
    // out. Only tests ask for this setting. (A path that isn't there would
    // run this script at each build, so `crates` is watched instead.)
    println!("cargo:rustc-check-cfg=cfg(accounts_server)");
    let server = "crates/server/Cargo.toml";
    if std::path::Path::new(server).is_file() {
        println!("cargo:rustc-cfg=accounts_server");
        println!("cargo:rerun-if-changed={server}");
    } else {
        println!("cargo:rerun-if-changed=crates");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
}
