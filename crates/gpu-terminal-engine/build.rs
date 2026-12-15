//! Embeds the macOS `@rpath` search directory for `libghostty-vt` in this crate's
//! test binaries, reusing the shared locator from `crates/ghostty-vt-sys`.

#[path = "../ghostty-vt-sys/build/libdir.rs"]
mod libdir;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    libdir::emit(false, true);
}
