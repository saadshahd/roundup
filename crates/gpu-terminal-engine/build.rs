#[path = "../ghostty-vt-sys/build/libdir.rs"]
mod libdir;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    libdir::emit(false, true);
}
