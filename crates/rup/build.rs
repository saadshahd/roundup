#![allow(clippy::disallowed_methods)] // a build script reads cargo's variables, not the Daemon's
//! HU21: `rup ci setup` pins the roundup commit rup was built from.
#[path = "../../apps/desktop/src-tauri/build_stamp.rs"]
mod build_stamp;

fn main() -> std::io::Result<()> {
    let dir = std::env::current_dir()?;
    println!("cargo:rerun-if-env-changed=ROUNDUP_COMMIT");
    for path in build_stamp::rerun_paths(&dir) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!(
        "cargo:rustc-env=ROUNDUP_BUILD_COMMIT={}",
        std::env::var("ROUNDUP_COMMIT").unwrap_or_else(|_| build_stamp::stamp(&dir, 40))
    );
    Ok(())
}
