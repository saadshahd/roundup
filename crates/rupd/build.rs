#![allow(
    clippy::disallowed_methods,
    reason = "a build script reads cargo's variables, not the Daemon's"
)]
#[cfg(feature = "ghostty-vt")]
#[path = "../ghostty-vt-sys/build/libdir.rs"]
mod libdir;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "ghostty-vt")]
    libdir::emit(false, true);
}
