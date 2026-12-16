#[path = "build/libdir.rs"]
mod libdir;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build/libdir.rs");

    libdir::emit(true, false);
}
