//! Locates libghostty-vt for linking. The logic lives in `build/libdir.rs`,
//! shared with `crates/ghostty-vt/build.rs`.

#[path = "build/libdir.rs"]
mod libdir;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build/libdir.rs");
    // The -sys crate owns the -L and -l directives for the whole graph; the
    // rpath only helps its own (empty) test set, so it is not needed here.
    libdir::emit(true, false);
}
