#[cfg(feature = "ghostty-vt")]
#[path = "../ghostty-vt-sys/build/libdir.rs"]
mod libdir;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // The -sys crate owns the -L and -l directives for the whole graph; the
    // rpath applies only to this package's binary, which loads the dylib.
    #[cfg(feature = "ghostty-vt")]
    libdir::emit(false, true);
}
