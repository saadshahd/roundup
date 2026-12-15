//! Shared by `crates/ghostty-vt-sys/build.rs` and `crates/ghostty-vt/build.rs`
//! via `#[path]`. Locates the libghostty-vt library directory.
//!
//! Resolution order:
//! 1. `GHOSTTY_VT_LIB_DIR` — directory containing `libghostty-vt.dylib`
//!    (macOS) or `libghostty-vt.so` / `.a` (Linux).
//! 2. A `zig-out/lib` directory beside this crate, beside `crates/`, or at
//!    the workspace root (a build produced there is picked up automatically).

use std::env;
use std::path::PathBuf;

pub const ENV_LIB_DIR: &str = "GHOSTTY_VT_LIB_DIR";
pub const ENV_INCLUDE_DIR: &str = "GHOSTTY_VT_INCLUDE_DIR";

pub fn resolve_lib_dir() -> Option<PathBuf> {
    if let Some(dir) = env::var_os(ENV_LIB_DIR) {
        return Some(PathBuf::from(dir));
    }

    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let mut candidates = Vec::new();
    let mut base = manifest.as_path();
    for _ in 0..4 {
        candidates.push(base.join("zig-out/lib"));
        match base.parent() {
            Some(parent) => base = parent,
            None => break,
        }
    }

    candidates
        .into_iter()
        .find(|dir| dir.join("libghostty-vt.dylib").is_file())
}

/// Emit the link directives one crate needs to find and load libghostty-vt.
///
/// `link_search` is needed once per graph (the `-sys` crate); the rpath must
/// be emitted by every package whose tests or binaries load the library,
/// because `cargo:rustc-link-arg` from a build script applies only to its own
/// package.
pub fn emit(link_search: bool, rpath: bool) {
    println!("cargo:rerun-if-env-changed={ENV_LIB_DIR}");
    println!("cargo:rerun-if-env-changed={ENV_INCLUDE_DIR}");

    match resolve_lib_dir() {
        Some(dir) => {
            if link_search {
                println!("cargo:rustc-link-search=native={}", dir.display());
            }
            if rpath && cfg!(target_vendor = "apple") {
                println!("cargo:rustc-link-arg=-Wl,-rpath,{}", dir.display());
            }
        }
        None => {
            println!(
                "cargo:warning=ghostty-vt-sys: {ENV_LIB_DIR} is unset and no libghostty-vt was \
                 found under ./zig-out/lib; set {ENV_LIB_DIR} to the directory holding \
                 libghostty-vt.dylib before building anything that links ghostty-vt"
            );
        }
    }

    if link_search {
        println!("cargo:rustc-link-lib=dylib=ghostty-vt");
    }
}
