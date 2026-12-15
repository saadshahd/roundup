//! Ensures the package's tests can load libghostty-vt at runtime: on macOS
//! the dylib carries an `@rpath` install name, so an rpath to its directory
//! must be embedded in the test binaries. Linking itself (-L/-l) is owned by
//! `crates/ghostty-vt-sys`. The logic lives in
//! `../ghostty-vt-sys/build/libdir.rs`.

#[path = "../ghostty-vt-sys/build/libdir.rs"]
mod libdir;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    libdir::emit(false, true);
}
